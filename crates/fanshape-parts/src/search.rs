use crate::{
    Result, Store,
    catalog::{Part, format, lfs_pointer},
    inside, relative,
};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

#[derive(Debug, Default)]
pub struct Filter {
    pub query: String,
    pub library: Option<String>,
    pub pn: Option<String>,
    pub vendor: Option<String>,
    pub category: Option<String>,
    pub status: Option<String>,
    pub format: Option<String>,
    pub offset: usize,
    pub limit: usize,
}

// Expand individual terms, not the whole query. A match is a lead, never fit evidence.
const ALIASES: &[(&str, &str)] = &[
    ("电机", "motor"),
    ("齿轮", "gear"),
    ("轴承", "bearing"),
    ("舵轮", "swerve"),
    ("传感器", "sensor"),
    ("连接器", "connector"),
    ("支架", "bracket"),
    ("滚轮", "roller"),
    ("同步带轮", "pulley"),
    ("链轮", "sprocket"),
    ("齿轮箱", "gearbox"),
    ("螺丝", "screw"),
    ("螺母", "nut"),
    ("螺栓", "bolt"),
    ("风扇", "fan"),
    ("导轨", "rail"),
    ("联轴器", "coupling"),
    ("电池", "battery"),
    ("轮子", "wheel"),
    ("垫片", "washer"),
    ("机壳", "enclosure"),
];

fn matches_term(text: &str, term: &str) -> bool {
    // Don't let M3 match M30, or 12 match 120. Keep fractional/inch spellings literal.
    text.match_indices(term).any(|(i, _)| {
        let start = term.as_bytes()[0].is_ascii_digit();
        let end = term.as_bytes()[term.len() - 1].is_ascii_digit();
        !(start && i > 0 && text.as_bytes()[i - 1].is_ascii_digit()
            || end
                && text
                    .as_bytes()
                    .get(i + term.len())
                    .is_some_and(u8::is_ascii_digit))
    })
}

fn norm(s: &str) -> String {
    s.to_lowercase().replace('×', "x").replace(" x ", "x")
}

impl Filter {
    fn score(&self, p: &Part, query: &str) -> Option<i32> {
        if self
            .vendor
            .as_ref()
            .is_some_and(|v| !p.vendor.eq_ignore_ascii_case(v))
            || self
                .pn
                .as_ref()
                .is_some_and(|v| !p.pn.eq_ignore_ascii_case(v))
            || self
                .status
                .as_ref()
                .is_some_and(|v| !p.status.eq_ignore_ascii_case(v))
            || self.format.as_ref().is_some_and(|f| {
                !p.format.eq_ignore_ascii_case(f)
                    && !(f.eq_ignore_ascii_case("step") && p.format == "STP")
            })
        {
            return None;
        }
        // Parenthesized examples in a category describe other members of the
        // family too. They must not make a different model match a specific SKU.
        let label = p
            .metadata
            .get("category_cn")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let category = norm(&format!(
            "{} {}",
            p.category,
            label.split(['（', '(']).next().unwrap_or_default()
        ));
        if self
            .category
            .as_ref()
            .is_some_and(|s| !category.contains(&norm(s)))
        {
            return None;
        }
        let name = norm(&p.name);
        // A unit attached to its number (e.g. 20DP, 8mm) is also commonly
        // written with a space. Keep independent numbers separate.
        let compact = if name.contains(' ') {
            let mut previous_digit = false;
            let mut chars = name.chars().peekable();
            let mut result = String::new();
            while let Some(c) = chars.next() {
                if c == ' ' && previous_digit && chars.peek().is_some_and(char::is_ascii_alphabetic)
                {
                    continue;
                }
                previous_digit = c.is_ascii_digit();
                result.push(c);
            }
            result
        } else {
            String::new()
        };
        let pn = norm(&p.pn);
        let mut text = format!("{} {}", norm(&p.vendor), norm(&p.relpath));
        for key in [
            "tags",
            "family",
            "standard",
            "series",
            "aliases",
            "description",
            "material",
            "contains",
            "attributes",
        ] {
            if let Some(value) = p.metadata.get(key) {
                text.push(' ');
                text.push_str(&norm(&value.to_string()));
            }
        }
        let mut score = 0;
        for term in query.split_whitespace() {
            let synonym = ALIASES.iter().find_map(|&(cn, en)| {
                if term == cn {
                    Some(en)
                } else if term == en {
                    Some(cn)
                } else {
                    None
                }
            });
            let has =
                |s: &str| matches_term(s, term) || synonym.is_some_and(|t| matches_term(s, t));
            if synonym.is_some() && has(&category) {
                score += 14;
            } else if has(&name) || has(&pn) || has(&compact) {
                score += 10;
            } else if has(&text) || has(&category) {
                score += 1;
            } else {
                return None;
            }
        }
        if !query.is_empty() {
            if pn == query || name == query {
                score += 100;
            } else if name.starts_with(query) {
                score += 30;
            } else if name.contains(query) {
                score += 10;
            }
        }
        Some(score)
    }
}

impl Store {
    pub fn search(&self, f: &Filter) -> Result<Value> {
        if !(1..=100).contains(&f.limit) {
            return Err("limit must be 1..100".into());
        }
        if let Some(id) = &f.library
            && !self.library(id)?.enabled
        {
            return Err(format!("disabled library: {id}").into());
        }
        let query = norm(f.query.trim());
        let mut found = vec![];
        let mut sources = vec![];
        for lib in self
            .libraries
            .iter()
            .filter(|lib| lib.enabled && f.library.as_ref().is_none_or(|id| id == &lib.id))
        {
            let status = lib.status();
            let entries = match self.load(lib) {
                Ok(v) => v,
                Err(e) => {
                    sources.push(json!({"id":lib.id,"status":"unindexed","reason":e.to_string()}));
                    continue;
                }
            };
            sources.push(json!({"id":lib.id,"status":status}));
            for p in entries {
                if let Some(score) = f.score(&p, &query) {
                    let current = match p.status.as_str() {
                        "active" => 2,
                        "legacy" | "discontinued" => 0,
                        _ => 1,
                    };
                    let rank = (
                        status == "ready",
                        score,
                        !p.shared_path,
                        current,
                        matches!(p.format.as_str(), "STEP" | "STP" | "BREP"),
                        lib.priority,
                    );
                    found.push((rank, lib, status, p));
                }
            }
        }
        found.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then(a.3.name.len().cmp(&b.3.name.len()))
                .then(a.3.id.cmp(&b.3.id))
        });
        let total = found.len();
        let rows: Vec<_> = found
            .into_iter()
            .skip(f.offset)
            .take(f.limit)
            .map(|(_, lib, status, p)| {
                let mut v = p.summary();
                v["library"] = json!(lib.id);
                v["library_status"] = json!(status);
                v
            })
            .collect();
        let next = f.offset + rows.len();
        let ready = sources.iter().filter(|s| s["status"] == "ready").count();
        let (status, suggestion) = if self.libraries.is_empty() {
            (
                "unregistered",
                "No libraries registered. Use an explicit file or ask before library add.",
            )
        } else if sources.is_empty() {
            (
                "disabled",
                "No enabled libraries. Ask before enabling a library.",
            )
        } else if ready == 0 {
            (
                "unavailable",
                "No ready sources. Check sources; cached matches are leads only.",
            )
        } else if ready < sources.len() {
            (
                "partial",
                "Search coverage incomplete. Check each source before interpreting matches.",
            )
        } else if total == 0 {
            (
                "no_match",
                "No match in the searched sources. Check terms or use the specified model.",
            )
        } else {
            (
                "matched",
                "Use parts show and verify the selected model before reuse.",
            )
        };
        Ok(
            json!({"sources":sources,"total":total,"results":rows,"next_offset":(next<total).then_some(next),
            "status":status, "search_available":ready>0,"coverage":{"registered":self.libraries.len(),"selected":sources.len(),"ready":ready},"suggestion":suggestion}),
        )
    }

    fn entry(&self, id: &str) -> Result<(&crate::Library, Part)> {
        let (source, _) = id
            .split_once(':')
            .ok_or("supply a full result id from parts search")?;
        let lib = self.library(source)?;
        if !lib.enabled {
            return Err(format!("disabled library: {source}").into());
        }
        let p = self
            .load(lib)?
            .into_iter()
            .find(|p| p.id == id)
            .ok_or("unknown entry; repeat parts search")?;
        Ok((lib, p))
    }

    pub fn show(&self, id: &str) -> Result<Value> {
        let (lib, p) = self.entry(id)?;
        let mut result = p.summary();
        result["metadata"] = json!(p.metadata);
        result["library_status"] = json!(lib.status());
        if p.format == "DIR" {
            match lib.variants(&p) {
                Ok(files) => result["variants"] = json!(files),
                Err(e) => result["unavailable"] = json!(e.to_string()),
            }
        } else if let Ok(file) = inside(&lib.root, &p.relpath, false) {
            let pointer = lib.adapter == "step.parts" && lfs_pointer(&file)?;
            result["available"] = json!(!pointer);
            result["file"] = json!(file);
            if pointer {
                result["unavailable"] = json!("Git LFS pointer, not model data");
            }
        } else {
            result["available"] = json!(false);
        }
        Ok(result)
    }

    /// Return only an explicit, current, unambiguous exact-CAD candidate.
    pub fn resolve(&self, id: &str, variant: Option<&str>) -> Result<(Value, PathBuf)> {
        let (lib, p) = self.entry(id)?;
        if lib.status() != "ready" {
            return Err("library unavailable or stale; check location and refresh".into());
        }
        if p.shared_path {
            return Err("multiple catalog records share this path; verify identity independently before using inspect".into());
        }
        let rel = match (p.format.as_str(), variant) {
            ("DIR", Some(v)) => {
                let rel = relative(v)?;
                if !lib.variants(&p)?.contains(&rel) {
                    return Err("choose an exact --variant from parts show".into());
                }
                rel
            }
            ("DIR", None) => return Err("package requires --variant from parts show".into()),
            (_, Some(_)) => return Err("--variant is for DIR records only".into()),
            _ => p.relpath.clone(),
        };
        let file = inside(&lib.root, &rel, false)?;
        if !matches!(format(&file).as_str(), "STEP" | "STP" | "BREP")
            || format(&file) != format(Path::new(&rel))
        {
            return Err("prepare requires a STEP/STP/BREP file; review .iforge separately".into());
        }
        let bytes = file.metadata()?.len();
        if lfs_pointer(&file)? {
            return Err(
                "Git LFS pointer, not model data; supply the local STEP object first".into(),
            );
        }
        if variant.is_none() && p.size().is_some_and(|n| n != bytes) {
            return Err("file size differs from library record; check source and refresh".into());
        }
        let mut result = p.summary();
        result["selected_path"] = json!(rel);
        Ok((result, file))
    }
}
