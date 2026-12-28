//! Derived data is deliberately outside Engine::parts. A layout can return
//! poses and pixels, but cannot issue a build receipt or feed an exact query.
use super::*;
use crate::datum::binding::Surfaces;
use crate::mesh::{COARSE, MeshTarget, PlacedMesh, triangle_budget};
use fanshape_kernel::{CornerNormals, MeshSample, Point3, StyledShape, Triangle, geometry::Frame};
use fanshape_lang::ResourceBudget;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{fs, path::PathBuf};
const SCHEMA: &str = concat!(
    "fanshape.layout.v1/",
    env!("CARGO_PKG_VERSION"),
    "/occt-8.0.2"
);
fn error(e: impl ToString) -> Error {
    Error::new("E_LAYOUT", e.to_string())
}
fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
#[derive(Serialize, Deserialize)]
struct Pose {
    origin: Point3,
    u: Point3,
    v: Point3,
}
impl From<Frame> for Pose {
    fn from(f: Frame) -> Self {
        Self {
            origin: f.origin(),
            u: f.u(),
            v: f.v(),
        }
    }
}
impl Pose {
    fn frame(&self) -> Result<Frame> {
        Frame::new(self.origin, self.u, self.v).ok_or_else(|| error("invalid cache frame"))
    }
}
#[derive(Serialize, Deserialize)]
struct Item {
    #[serde(default)]
    definition: Option<String>,
    geometry: usize,
    pose: Pose,
}
#[derive(Serialize, Deserialize, Default)]
struct DefinitionCache {
    leaves: BTreeMap<String, Item>,
    datums: BTreeMap<String, Pose>,
}
#[derive(Serialize, Deserialize)]
struct Geometry {
    key: String,
    bbox: [Point3; 2],
    centroid: Point3,
    interfaces: Surfaces,
    features: Json,
    mesh_sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    normals_sha256: Option<String>,
    #[serde(default)]
    preview_estimated_mm: Option<f64>,
    #[serde(default)]
    preview_fallback_corners: usize,
    fine_sha256: String,
    #[serde(default)]
    fine_normals_sha256: Option<String>,
    #[serde(default)]
    fine_estimated_mm: Option<f64>,
    #[serde(default)]
    fine_fallback_corners: usize,
    brep_sha256: String,
}
#[derive(Serialize, Deserialize)]
struct Index {
    schema: String,
    source: String,
    definitions: BTreeMap<String, DefinitionCache>,
    geometry: Vec<Geometry>,
    tolerance_mm: [f64; 2],
    assets: BTreeMap<String, Json>,
    representations: Json,
}
fn read(path: &Path, limit: u64) -> Result<Vec<u8>> {
    use std::io::Read;
    let f = fs::File::open(path).map_err(error)?;
    let meta = f.metadata().map_err(error)?;
    if !meta.is_file() || meta.len() > limit {
        return Err(error("invalid cache file or size"));
    }
    let mut data = Vec::with_capacity(meta.len() as usize);
    f.take(limit + 1).read_to_end(&mut data).map_err(error)?;
    if data.len() as u64 != meta.len() {
        return Err(error("changing cache file"));
    }
    Ok(data)
}
impl<K: Kernel> Engine<K> {
    pub(super) fn prepare_cache(&self, source: &str, dir: &Path) -> Result<Json> {
        let timer = Timer::start(true);
        if dir.exists() {
            return Err(error(
                "cache destination already exists; use a new directory",
            ));
        }
        let parent = dir
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let stage = tempfile::tempdir_in(parent).map_err(error)?;
        let root = stage.path();
        let mut index = Index {
            source: source.into(),
            schema: SCHEMA.into(),
            definitions: Default::default(),
            geometry: vec![],
            tolerance_mm: [COARSE, MESH_TOL],
            assets: self.asset_report.clone(),
            representations: json!({
                "scope":"per_definition_leaf", "units":"mm", "source_sha256":hash(source.as_bytes()),
                "member":{"file":"{index}.brep","requires_exact_validation":true},
                "envelope":{"bounds":"definition_aabb","layout":true,"exact":false},
                "interfaces":{"positioning":true,"exact":false},
                "mesh":{"preview_mm":COARSE,"fine_mm":MESH_TOL,"exact":false}
            }),
        };
        let mut lookup = BTreeMap::new();
        let mut warnings = vec![];
        for name in self
            .definitions
            .keys()
            .filter(|n| !self.assets.contains_key(*n))
            .chain(self.assets.keys())
        {
            let mut def = DefinitionCache::default();
            let native;
            let leaves = if let Some(a) = self.assets.get(name) {
                def.datums = a
                    .datums
                    .iter()
                    .map(|(n, f)| (n.clone(), (*f).into()))
                    .collect();
                &a.leaves
            } else {
                native = BTreeMap::from([(
                    String::new(),
                    assets::Leaf::native(name, &self.definitions[name].local),
                )]);
                &native
            };
            for (path, leaf) in leaves {
                let geometry = if let Some(i) = lookup.get(&leaf.key) {
                    *i
                } else {
                    let i = index.geometry.len();
                    let solid = &leaf.local.solid;
                    let brep = root.join(format!("{i}.brep"));
                    self.kernel
                        .write(solid.shape(), &brep, Format::Brep)
                        .map_err(|e| error(e.message))?;
                    let save = |bytes: Vec<u8>, suffix: &str| -> Result<String> {
                        if bytes.len() as u64 > ResourceBudget::current().file_bytes() {
                            return Err(error("oversize mesh cache"));
                        }
                        fs::write(root.join(format!("{i}.{suffix}.json")), &bytes)
                            .map_err(error)?;
                        Ok(hash(&bytes))
                    };
                    let coarse = self
                        .coarse_mesh(solid.shape())
                        .map_err(|e| error(e.message))?;
                    let mesh_sha256 = save(
                        serde_json::to_vec(&coarse.triangles).map_err(error)?,
                        "preview",
                    )?;
                    let normals_sha256 = (!coarse.normals.is_empty())
                        .then(|| {
                            save(
                                serde_json::to_vec(&coarse.normals).map_err(error)?,
                                "normals",
                            )
                        })
                        .transpose()?;
                    let (fine, quality) = self
                        .meshes(
                            &[StyledShape {
                                name,
                                shape: solid.shape(),
                                rgb: [0; 3],
                            }],
                            MeshTarget::FineCache,
                        )
                        .map_err(|e| error(e.reason))?;
                    warnings.extend(quality.warnings);
                    let fine_sha256 = save(
                        serde_json::to_vec(&fine[0].local.triangles).map_err(error)?,
                        "fine",
                    )?;
                    let fine_normals_sha256 = (!fine[0].local.normals.is_empty())
                        .then(|| {
                            save(
                                serde_json::to_vec(&fine[0].local.normals).map_err(error)?,
                                "fine-normals",
                            )
                        })
                        .transpose()?;
                    let features = leaf
                        .local
                        .analysis
                        .query(
                            self.kernel.as_ref(),
                            solid,
                            Query::parse(json!({"kind":"features","limit":32}))?,
                            name,
                        )
                        .unwrap_or_else(|e| json!({"error":e}));
                    index.geometry.push(Geometry {
                        key: leaf.key.clone(),
                        bbox: solid.summary().bbox,
                        centroid: solid.summary().centroid,
                        interfaces: Surfaces::load(self.kernel.as_ref(), solid)?,
                        features,
                        mesh_sha256,
                        normals_sha256,
                        preview_estimated_mm: coarse.estimated_mm,
                        preview_fallback_corners: coarse.fallback_corners,
                        fine_sha256,
                        fine_normals_sha256,
                        fine_estimated_mm: fine[0].local.estimated_mm,
                        fine_fallback_corners: fine[0].local.fallback_corners,
                        brep_sha256: hash(&read(&brep, ResourceBudget::current().file_bytes())?),
                    });
                    lookup.insert(leaf.key.clone(), i);
                    i
                };
                def.leaves.insert(
                    path.clone(),
                    Item {
                        definition: Some(leaf.definition.clone()),
                        geometry,
                        pose: leaf.pose.into(),
                    },
                );
            }
            index.definitions.insert(name.clone(), def);
        }
        let data = serde_json::to_vec(&index).map_err(error)?;
        if data.len() > ResourceBudget::current().bytes() / 16 {
            return Err(error("oversize layout index"));
        }
        fs::write(root.join("index.json"), &data).map_err(error)?;
        fs::write(root.join("index.sha256"), hash(&data)).map_err(error)?;
        assets::publish_directory(root, dir)
            .map_err(|e| error(format!("publishing cache {}: {e}", dir.display())))?;
        Ok(
            json!({"path":dir,"schema":SCHEMA,"definitions":index.definitions.len(),"unique_geometry":lookup.len(),"elapsed_ms":timer.ms(),"tolerance_mm":index.tolerance_mm,"warnings":warnings}),
        )
    }
}
#[derive(Serialize, Deserialize, Debug)]
pub struct Layout {
    #[serde(default)]
    pub summary: bool,
    pub base: PathBuf,
    pub source: String,
    pub dir: PathBuf,
    pub paths: Vec<PathBuf>,
    pub no_overwrite: bool,
    pub selection: Vec<String>,
    pub part: Option<String>,
    pub size: usize,
    pub view: String,
    pub preview: Option<Box<Preview>>,
}
impl Layout {
    pub fn run(self) -> Result<Json> {
        let timer = Timer::start(true);
        let bytes = read(
            &self.dir.join("index.json"),
            (ResourceBudget::current().bytes() / 16) as u64,
        )?;
        if hash(&bytes).as_bytes() != read(&self.dir.join("index.sha256"), 64)? {
            return Err(error("layout index checksum mismatch"));
        }
        let index: Index = serde_json::from_slice(&bytes).map_err(error)?;
        if index.schema != SCHEMA || index.tolerance_mm != [COARSE, MESH_TOL] {
            return Err(error("cache generator or tolerance changed"));
        }
        let (unavailable, source_bytes) = check_dependencies(&self.source, &self.base)?;
        let old = compile(index.source)?;
        let d = compile(self.source)?;
        if !d.parts.keys().eq(old.parts.keys())
            || d.parts
                .iter()
                .any(|(name, v)| !build::dependencies::same_geometry(v, &old.parts[name]))
        {
            return Err(error(
                "definitions changed; run an exact build with a new cache",
            ));
        }
        let mut frames = datum::Reader::default();
        let mut budget = datum::binding::FaceBudget::default();
        let roots = d
            .datums
            .values()
            .chain(d.instances.values())
            .chain(d.mates.iter().map(|(_, v)| v));
        for step in build::dependencies::order(&d.parts, roots)? {
            let build::dependencies::Step::Datum(c) = step else {
                continue;
            };
            if !matches!(
                c.name.as_str(),
                "datum_child" | "datum_plane" | "datum_axis"
            ) {
                frames.prepare(c)?;
                continue;
            }
            let name = &c.references["part"];
            let def = index
                .definitions
                .get(name)
                .ok_or_else(|| error("missing cached definition"))?;
            let binding = if c.name == "datum_child" {
                let n = c.arg("name")?.text()?;
                (
                    def.datums
                        .get(n)
                        .ok_or_else(|| error("missing project interface"))?
                        .frame()?,
                    json!({"cached":true,"name":n}),
                )
            } else {
                let path = c
                    .args
                    .get("child")
                    .map(Value::text)
                    .transpose()?
                    .unwrap_or("");
                let leaf = def
                    .leaves
                    .get(path)
                    .ok_or_else(|| error("missing cached interface source"))?;
                let g = index
                    .geometry
                    .get(leaf.geometry)
                    .ok_or_else(|| error("invalid geometry index"))?;
                let (frame, evidence) = g
                    .interfaces
                    .resolve(c, name, &mut budget)
                    .map_err(|e| e.at(c.line, &c.name))?;
                (leaf.pose.frame()?.compose(frame), evidence)
            };
            frames.insert(c, Some(binding))?;
        }
        let datums = datum::named(&frames, &d.datums, &d.graph)?;
        let (warnings, _) = datum::audit(&d, &frames)?;
        let assembly = assembly::Assembly::solve(&d, &frames, None)?;
        let mut objects = BTreeMap::new();
        let mut place = |name: &str, definition: &str, frame: Frame| -> Result<()> {
            let def = index
                .definitions
                .get(definition)
                .ok_or_else(|| error("missing definition"))?;
            let policy = ResourceBudget::current();
            policy.check(
                "layout",
                "placed envelopes",
                objects
                    .len()
                    .saturating_add(def.leaves.len())
                    .saturating_mul(1024),
                policy.bytes() / 4,
            )?;
            for (child, item) in &def.leaves {
                let path = if child.is_empty() {
                    name.to_string()
                } else {
                    format!("{name}/{child}")
                };
                let pose = frame.compose(item.pose.frame()?);
                let g = index
                    .geometry
                    .get(item.geometry)
                    .ok_or_else(|| error("missing derived geometry"))?;
                let mut lo = [f64::INFINITY; 3];
                let mut hi = [f64::NEG_INFINITY; 3];
                for i in 0..8 {
                    let p = pose.transform(std::array::from_fn(|a| g.bbox[(i >> a) & 1][a]));
                    for j in 0..3 {
                        lo[j] = lo[j].min(p[j]);
                        hi[j] = hi[j].max(p[j]);
                    }
                }
                objects.insert(path, (item.geometry, pose, [lo, hi]));
            }
            Ok(())
        };
        if let Some(scene) = &assembly {
            for (name, i) in &scene.instances {
                place(name, &i.definition, i.pose)?
            }
        } else {
            for (name, v) in &d.parts {
                if v.call()?.name != "asset" {
                    place(name, name, assets::identity())?
                }
            }
        }
        let mut selection = self.selection;
        if let Some(p) = self.part {
            selection.push(p)
        }
        let mut selected = std::collections::BTreeSet::new();
        for root in &selection {
            let members = assembly.as_ref().and_then(|a| a.arrays.get(root));
            for name in members
                .into_iter()
                .flatten()
                .chain(members.is_none().then_some(root))
            {
                if objects.contains_key(name) {
                    selected.insert(name.clone());
                    continue;
                }
                let prefix = format!("{name}/");
                let mut found = false;
                for (path, _) in objects
                    .range(prefix.clone()..)
                    .take_while(|(s, _)| s.starts_with(&prefix))
                {
                    found = true;
                    selected.insert(path.clone());
                }
                if !found {
                    return Err(error("unknown layout selection"));
                }
            }
        }
        let mut items = objects
            .iter()
            .enumerate()
            .filter(|(_, (p, _))| selected.is_empty() || selected.contains(*p))
            .map(|(i, (name, shape))| StyledShape {
                name,
                shape,
                rgb: fanshape_render::color(i),
            })
            .collect::<Vec<_>>();
        let mut preview = self.preview.unwrap_or_default();
        let selection_warnings = preview.select(&mut items, assembly.as_ref(), |name| {
            let (root, child) = name.split_once('/').unwrap_or((name, ""));
            let def = assembly
                .as_ref()
                .map_or(root, |a| a.instances[root].definition.as_str());
            index.definitions[def].leaves[child]
                .definition
                .clone()
                .or_else(|| Some(def.to_string()))
        })?;
        let mut loaded = BTreeMap::new();
        let mut meshes = vec![];
        let mut labels = vec![];
        let mut resident = 0usize;
        let mut quality = MeshQuality::new(COARSE);
        quality.warnings.extend(selection_warnings);
        let pixel_mm = preview.pixel_mm(self.size, &self.view);
        let mut fine_loaded = 0usize;
        if !self.paths.is_empty() {
            for p in &items {
                let (i, pose, _) = *p.shape;
                let g = &index.geometry[i];
                if let std::collections::btree_map::Entry::Vacant(e) = loaded.entry(i) {
                    // An explicit camera span gives a reproducible screen-space
                    // error estimate. Auto-fit and older caches retain preview LOD.
                    let use_fine = pixel_mm.is_some_and(|px| {
                        let coarse = g.preview_estimated_mm.unwrap_or(COARSE);
                        coarse > px && g.fine_estimated_mm.is_some_and(|d| d < coarse)
                    });
                    let (suffix, digest, normal_suffix, normals_hash, estimated_mm, fallback) =
                        if use_fine {
                            fine_loaded += 1;
                            (
                                "fine",
                                &g.fine_sha256,
                                "fine-normals",
                                &g.fine_normals_sha256,
                                g.fine_estimated_mm,
                                g.fine_fallback_corners,
                            )
                        } else {
                            (
                                "preview",
                                &g.mesh_sha256,
                                "normals",
                                &g.normals_sha256,
                                g.preview_estimated_mm,
                                g.preview_fallback_corners,
                            )
                        };
                    let data = read(
                        &self.dir.join(format!("{i}.{suffix}.json")),
                        ResourceBudget::current().file_bytes(),
                    )?;
                    if &hash(&data) != digest {
                        return Err(error("preview checksum mismatch"));
                    }
                    let triangles =
                        serde_json::from_slice::<Vec<Triangle>>(&data).map_err(error)?;
                    if triangles.is_empty()
                        || triangles.len() > triangle_budget().saturating_sub(resident)
                        || fallback > triangles.len() * 3
                        || estimated_mm.is_some_and(|d| d < 0.)
                    {
                        return Err(error("invalid preview mesh"));
                    }
                    let normals = if let Some(expected) = normals_hash {
                        let data = read(
                            &self.dir.join(format!("{i}.{normal_suffix}.json")),
                            ResourceBudget::current().file_bytes(),
                        )?;
                        if &hash(&data) != expected {
                            return Err(error("normal checksum mismatch"));
                        }
                        let ns =
                            serde_json::from_slice::<Vec<CornerNormals>>(&data).map_err(error)?;
                        if ns.len() != triangles.len()
                            || ns.iter().flatten().any(|n| {
                                let len2 = n.iter().map(|v| v * v).sum::<f32>();
                                !len2.is_finite() || (len2 - 1.).abs() > 1e-5
                            })
                        {
                            return Err(error("invalid cached normals"));
                        }
                        ns
                    } else {
                        vec![]
                    };
                    let fallback_corners = if normals.is_empty() {
                        triangles.len() * 3
                    } else {
                        fallback
                    };
                    resident += triangles.len();
                    e.insert(Rc::new(MeshSample {
                        triangles,
                        normals,
                        estimated_mm,
                        fallback_corners,
                    }));
                }
                let local = &loaded[&i];
                labels.push((p.name, p.rgb, pose.transform(g.centroid)));
                quality.record(p.name, local, 0);
                meshes.push(PlacedMesh {
                    local: local.clone(),
                    pose,
                });
            }
        }
        quality.unique_meshes = loaded.len();
        preview.displace(&labels, &mut meshes);
        for path in &self.paths {
            let parent = path
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or(Path::new("."));
            let temp = tempfile::Builder::new()
                .suffix(".png")
                .tempfile_in(parent)
                .map_err(error)?
                .into_temp_path();
            preview.draw(&temp, &labels, &meshes, &self.view, self.size)?;
            crate::session::publish_file(temp, path, self.no_overwrite).map_err(error)?;
        }
        let mesh_quality = self
            .paths
            .iter()
            .map(|path| {
                let mut row = json!(quality);
                row["path"] = json!(path);
                row
            })
            .collect::<Vec<_>>();
        let mut result = json!({"mode":"layout","read_only":true,"verified":false,"unavailable_sources":unavailable,"schema":SCHEMA,"exports":self.paths,
            "mesh_quality":mesh_quality,
            "capabilities":{"interfaces":true,"envelope":true,"mesh":true,"exact":false,"interference":false,"exchange":false},
            "datums":datums,"datum_warnings":warnings,"mesh_tolerance_mm":COARSE,
            "profile":{"elapsed_ms":timer.ms(),"cad_transfers":0,"source_bytes_hashed":source_bytes,"meshes_loaded":loaded.len(),"fine_meshes_loaded":fine_loaded}});
        if self.summary {
            result["part_count"] = json!(items.len());
        } else {
            result["objects"] = json!(items.iter().map(|p|(p.name,json!({"pose":p.shape.1,"envelope":p.shape.2,"key":index.geometry[p.shape.0].key}))).collect::<BTreeMap<_,_>>());
            result["assembly"] = json!(assembly.map(|s| s.inspect(None)));
        }
        Ok(result)
    }
}
// Stream bytes without importing a B-Rep. A missing file can still be reviewed
// offline, but the response explicitly records the unchecked source paths.
fn check_dependencies(source: &str, dir: &Path) -> Result<(Vec<PathBuf>, u64)> {
    use std::io::Read;
    let mut pending = vec![(source.to_owned(), dir.to_owned())];
    let mut seen = BTreeMap::new();
    let mut missing = vec![];
    let policy = ResourceBudget::current();
    let capacity = (policy.bytes() / 2) as u64;
    let mut budget = capacity;
    while let Some((text, dir)) = pending.pop() {
        for a in fanshape_lang::assets(&text)?.into_values() {
            let path = dir.join(&a.path);
            let path = path.canonicalize().unwrap_or(path);
            if let Some(previous) = seen.insert(path.clone(), a.sha256.clone()) {
                if previous != a.sha256 {
                    return Err(error("conflicting source digests"));
                }
                continue;
            }
            policy.check(
                "layout",
                "dependency paths",
                seen.len().saturating_mul(512),
                policy.bytes() / 16,
            )?;
            let file = match fs::File::open(&path) {
                Ok(f) => f,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    missing.push(path);
                    continue;
                }
                Err(e) => return Err(error(e)),
            };
            let mut hash = Sha256::new();
            let n = if a.format() == "iforge" {
                let mut text = String::new();
                let n = file
                    .take(policy.source_bytes() as u64 + 1)
                    .read_to_string(&mut text)
                    .map_err(error)?;
                policy.check_source(n)?;
                hash.update(text.as_bytes());
                pending.push((text, path.parent().unwrap().to_owned()));
                n as u64
            } else {
                std::io::copy(
                    &mut file.take(budget.min(policy.file_bytes()) + 1),
                    &mut hash,
                )
                .map_err(error)?
            };
            policy.check(
                "layout",
                "file bytes",
                n as usize,
                policy.file_bytes() as usize,
            )?;
            budget = budget
                .checked_sub(n)
                .ok_or_else(|| error("layout dependencies exceed byte budget"))?;
            if format!("{:x}", hash.finalize()) != a.sha256 {
                return Err(Error::new(
                    "E_ASSET_CHANGED",
                    format!("layout source changed: {}", path.display()),
                ));
            }
        }
    }
    Ok((missing, capacity - budget))
}
