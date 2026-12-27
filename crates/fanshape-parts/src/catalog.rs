use super::{Library, Result, digest, inside, linked, relative, utf8};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Read,
    path::{Path, PathBuf},
};

const MAX_INDEX: u64 = 64 << 20;
const FORMATS: &[&str] = &["STEP", "STP", "BREP", "IFORGE", "STL", "SLDPRT", "SLDASM"];

pub(super) fn format(path: &Path) -> String {
    path.extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_uppercase()
}

// A Git LFS checkout without its objects still has .step files. Do not pass
// pointer text to the geometry worker or report it as an available CAD model.
pub(super) fn lfs_pointer(path: &Path) -> Result<bool> {
    const HEADER: &[u8] = b"version https://git-lfs.github.com/spec/v1";
    if path.metadata()?.len() > 1024 {
        return Ok(false);
    }
    let mut head = Vec::new();
    fs::File::open(path)?
        .take(HEADER.len() as u64)
        .read_to_end(&mut head)?;
    Ok(head == HEADER)
}

#[derive(Serialize, Deserialize)]
pub(super) struct Part {
    pub id: String,
    pub relpath: String,
    pub name: String,
    pub vendor: String,
    pub pn: String,
    pub category: String,
    pub status: String,
    pub format: String,
    pub metadata: BTreeMap<String, Value>,
    pub shared_path: bool,
    pub multiple_models: bool,
}

impl Part {
    fn parse(library: &str, fields: BTreeMap<String, Value>) -> Result<Self> {
        let field = |keys: &[&str]| {
            keys.iter()
                .find_map(|key| match fields.get(*key)? {
                    Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_owned()),
                    Value::Number(n) => Some(n.to_string()),
                    _ => None,
                })
                .unwrap_or_default()
        };
        let relpath = relative(&field(&[
            "relpath",
            "model_path",
            "path",
            "file",
            "filename",
        ]))?;
        let path = Path::new(&relpath);
        let mut name = field(&["name", "title"]);
        if name.is_empty() {
            name = utf8(Path::new(path.file_stem().ok_or("missing filename")?))?.into();
        }
        let vendor = field(&["vendor", "manufacturer", "supplier"]);
        let pn = field(&["pn", "part_number", "sku", "mpn"]);
        let category = field(&["category", "family"]);
        let status = field(&["status_key", "status"]);
        // File type comes from the actual suffix. A directory is not an assembly.
        let format = if field(&["format"]).eq_ignore_ascii_case("dir") {
            "DIR".into()
        } else {
            format(path)
        };
        let key = digest(&serde_json::to_vec(&fields)?);
        Ok(Self {
            id: format!("{library}:{}", &key[..24]),
            relpath,
            name,
            vendor,
            pn,
            category,
            status,
            format,
            metadata: fields,
            shared_path: false,
            multiple_models: false,
        })
    }

    pub fn summary(&self) -> Value {
        json!({"id":self.id,"name":self.name,"pn":self.pn,"vendor":self.vendor,
        "category":self.category,"status":self.status,"format":self.format,"relpath":self.relpath,
        "shared_path":self.shared_path,"multiple_models":self.multiple_models,
        "capability":match self.format.as_str() {
            "STEP"|"STP"|"BREP"=>"inspect_cad", "DIR"=>"choose_variant", "IFORGE"=>"review_source", _=>"index_only"
        }})
    }

    pub fn size(&self) -> Option<u64> {
        self.metadata
            .get("size_bytes")
            .and_then(|n| n.as_u64().or_else(|| n.as_str()?.parse().ok()))
    }
}

// Traverse only at add/refresh for plain folders or when explicitly expanding a package.
fn files(root: &Path, start: PathBuf) -> Result<Vec<String>> {
    let mut pending = vec![start];
    let mut out = vec![];
    while let Some(dir) = pending.pop() {
        for child in fs::read_dir(dir)? {
            let child = child?;
            let path = child.path();
            let m = path.symlink_metadata()?;
            if linked(&m) {
                continue;
            }
            if m.is_dir() {
                pending.push(path);
            } else if m.is_file() && FORMATS.contains(&format(&path).as_str()) {
                let s = utf8(path.strip_prefix(root)?)?;
                let rel = relative(s)?;
                if root.join(&rel) != path {
                    return Err(format!("ambiguous filename: {s}").into());
                }
                out.push(rel);
            }
        }
    }
    out.sort();
    Ok(out)
}

fn read_index(path: &Path) -> Result<Vec<u8>> {
    let mut bytes = vec![];
    fs::File::open(path)?
        .take(MAX_INDEX + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_INDEX {
        return Err("index exceeds 64 MiB".into());
    }
    Ok(bytes)
}

impl Library {
    pub(super) fn variants(&self, part: &Part) -> Result<Vec<String>> {
        let start = inside(&self.root, &part.relpath, true)?;
        files(&self.root, start)
    }

    pub(super) fn scan(&self) -> Result<Vec<Part>> {
        let mut parts = vec![];
        if let Some(index) = &self.index {
            let bytes = read_index(&inside(&self.root, index, false)?)?;
            let text = std::str::from_utf8(&bytes)?.trim_start_matches('\u{feff}');
            let mut push = |line: usize, raw: BTreeMap<String, Value>| -> Result<()> {
                let fields = raw
                    .into_iter()
                    .map(|(key, v)| (key.trim().to_ascii_lowercase(), v))
                    .collect();
                parts.push(
                    Part::parse(&self.id, fields)
                        .map_err(|e| format!("{index} row {line}: {e}"))?,
                );
                Ok(())
            };
            match self.adapter.as_str() {
                "step.parts" => {
                    // The source catalog names files by ID. Ignore arbitrary URL and
                    // path fields; a checkout may have only a subset of LFS objects.
                    let rows: Vec<BTreeMap<String, Value>> = serde_json::from_str(text)?;
                    for (i, mut row) in rows.into_iter().enumerate() {
                        let id = row
                            .get("id")
                            .and_then(Value::as_str)
                            .filter(|s| {
                                !s.is_empty()
                                    && s.bytes().all(|b| {
                                        b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-')
                                    })
                            })
                            .ok_or_else(|| format!("invalid step.parts id at row {}", i + 1))?;
                        let relpath = format!("catalog/step/{id}.step");
                        for (field, source) in [("vendor", "manufacturer"), ("pn", "sku")] {
                            if let Some(v) = row
                                .get("attributes")
                                .and_then(|attrs| attrs.get(source))
                                .cloned()
                            {
                                row.insert(field.into(), v);
                            }
                        }
                        row.retain(|key, _| !key.eq_ignore_ascii_case("relpath"));
                        row.insert("relpath".into(), json!(relpath));
                        push(i + 1, row)?;
                    }
                }
                "jsonl" => {
                    for (i, s) in text.lines().enumerate() {
                        if !s.trim().is_empty() {
                            push(
                                i + 1,
                                serde_json::from_str(s)
                                    .map_err(|e| format!("{index} line {}: {e}", i + 1))?,
                            )?;
                        }
                    }
                }
                "csv" => {
                    let mut csv = csv::Reader::from_reader(text.as_bytes());
                    let keys = csv.headers()?.clone();
                    for (i, row) in csv.records().enumerate() {
                        push(
                            i + 2,
                            keys.iter()
                                .zip(row?.iter())
                                .map(|(k, v)| (k.into(), json!(v)))
                                .collect(),
                        )?;
                    }
                }
                _ => return Err("unknown adapter".into()),
            }
        } else {
            for rel in files(&self.root, self.root.clone())? {
                parts.push(Part::parse(
                    &self.id,
                    BTreeMap::from([("relpath".into(), json!(rel))]),
                )?);
            }
        }
        if parts.is_empty() {
            return Err(
                "no indexed entries or supported CAD files; previous registration unchanged".into(),
            );
        }
        // Product, metadata record and file identity are deliberately distinct.
        let mut paths = BTreeMap::new();
        let mut products = BTreeMap::new();
        let mut ids = BTreeSet::new();
        parts.retain(|p| ids.insert(p.id.clone()));
        let product = |p: &Part| (p.vendor.to_lowercase(), p.pn.to_lowercase());
        let key = |p: &Part| {
            if cfg!(windows) {
                p.relpath.to_lowercase()
            } else {
                p.relpath.clone()
            }
        };
        for p in &parts {
            *paths.entry(key(p)).or_insert(0) += 1;
            *products.entry(product(p)).or_insert(0) += 1;
        }
        for p in &mut parts {
            p.shared_path = paths[&key(p)] > 1;
            p.multiple_models = !p.pn.is_empty() && products[&product(p)] > 1;
        }
        Ok(parts)
    }

    pub(super) fn audit(&self, parts: &[Part]) -> Value {
        let mut counts = BTreeMap::new();
        let mut samples = vec![];
        let mut formats = BTreeMap::new();
        let mut models = BTreeSet::new();
        let mut paths = BTreeSet::new();
        let mut products = BTreeSet::new();
        for p in parts {
            *formats.entry(&p.format).or_insert(0) += 1;
            let mut report = |kind: &str| {
                *counts.entry(kind.to_owned()).or_insert(0) += 1;
                if samples.len() < 32 {
                    samples.push(json!({"issue":kind,"id":p.id,"pn":p.pn,"relpath":p.relpath}));
                }
            };
            if p.shared_path {
                paths.insert(&p.relpath);
                report("shared_path");
            }
            if p.multiple_models {
                products.insert((p.vendor.to_lowercase(), p.pn.to_lowercase()));
            }
            let dir = p.format == "DIR";
            if !dir && !matches!(p.format.as_str(), "STEP" | "STP" | "BREP" | "IFORGE") {
                report("index_only");
            }
            match inside(&self.root, &p.relpath, dir) {
                Err(_) => report("unavailable"),
                Ok(_) if dir => match self.variants(p) {
                    Ok(v) if !v.is_empty() => models.extend(v),
                    _ => report("no_variants"),
                },
                Ok(file) => {
                    if self.adapter == "step.parts" && lfs_pointer(&file).unwrap_or(false) {
                        report("lfs_pointer");
                        continue;
                    }
                    if p.size()
                        .is_some_and(|n| file.metadata().is_ok_and(|m| m.len() != n))
                    {
                        report("size_mismatch");
                    }
                    models.insert(p.relpath.clone());
                }
            }
        }
        let cad = models
            .iter()
            .filter(|s| matches!(format(Path::new(s)).as_str(), "STEP" | "STP" | "BREP"))
            .count();
        json!({"id":self.id,"entries":parts.len(),"formats":formats,"cad_files":cad,
            "shared_paths":paths.len(),"multiple_model_products":products.len(),"issues":counts,"samples":samples,"geometry_checked":false})
    }
}
