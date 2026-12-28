//! Definition-local geometry. A rigid group is a collection of leaves, never a
//! fake single solid. Pose composition is deferred until the parent is solved.
use super::*;
use external::{Catalog, asset_error};
use fanshape_kernel::geometry::Frame;
use fanshape_lang::Asset;
use std::path::PathBuf;

/// Both caches and portable projects are complete before they become visible.
/// Windows may transiently deny the rename while a scanner holds a new file.
/// Retry only the rename, never the build or any destructive replacement.
pub(crate) fn publish_directory(stage: &Path, destination: &Path) -> std::io::Result<()> {
    let mut delays = [10, 25, 50, 100, 200].into_iter();
    loop {
        if destination.try_exists()? {
            return Err(std::io::Error::new(
                std::io::ErrorKind::AlreadyExists,
                "destination already exists",
            ));
        }
        match std::fs::rename(stage, destination) {
            Err(e) if cfg!(windows) && matches!(e.raw_os_error(), Some(5 | 32 | 33)) => {
                let Some(delay) = delays.next() else {
                    return Err(e);
                };
                std::thread::sleep(std::time::Duration::from_millis(delay));
            }
            result => return result,
        }
    }
}

pub(super) fn definition<S: Clone>(local: &Part<S>) -> Rc<Definition<S>> {
    Rc::new(Definition {
        cost: 0,
        bindings: vec![],
        features: vec![],
        alignments: vec![],
        sketches: Default::default(),
        local: Rc::new(local.clone()),
    })
}
pub(crate) fn identity() -> Frame {
    Frame::new([0.; 3], [1., 0., 0.], [0., 1., 0.]).unwrap()
}
#[derive(Clone)]
pub(super) struct Leaf<S> {
    pub local: Rc<Part<S>>,
    pub display: Option<external::DisplayBlocks>,
    pub pose: Frame,
    pub definition: String,
    pub key: String,
    pub source: Json,
}
impl<S: Clone> Leaf<S> {
    pub fn native(name: &str, part: &Rc<Part<S>>) -> Self {
        Self {
            local: part.clone(),
            display: None,
            pose: identity(),
            definition: name.into(),
            key: format!("local:{name}"),
            source: json!({"kind":"local"}),
        }
    }
}
pub(super) type Definitions<S> = BTreeMap<String, Rc<Resolved<S>>>;
pub(super) struct Resolved<S> {
    pub id: String,
    pub leaves: BTreeMap<String, Leaf<S>>,
    pub report: Json,
    pub datums: BTreeMap<String, Frame>,
    groups: BTreeMap<String, Frame>,
    relationships: Vec<Json>,
}
pub(super) struct Loader<'a, K: Kernel> {
    files: &'a BTreeMap<String, PathBuf>,
    loaded: BTreeMap<String, Rc<Resolved<K::Shape>>>,
    catalogs: BTreeMap<String, Catalog<K::Shape>>,
    projects: BTreeMap<String, Rc<Engine<K>>>,
    stack: Vec<String>,
    conversion_ms: f64,
    validation_ms: f64,
    members: usize,
}
impl<'a, K: Kernel> Loader<'a, K> {
    pub fn new(files: &'a BTreeMap<String, PathBuf>) -> Self {
        Self {
            files,
            loaded: Default::default(),
            catalogs: Default::default(),
            projects: Default::default(),
            stack: vec![],
            conversion_ms: 0.,
            validation_ms: 0.,
            members: 0,
        }
    }
    pub fn profile(&self) -> Json {
        json!({"conversion_ms":self.conversion_ms,"member_validation_ms":self.validation_ms,"catalogs":self.catalogs.len(),"members":self.members,"projects":self.projects.len(),"definitions":self.loaded.len()})
    }
    pub fn resolve(&mut self, k: Rc<K>, a: &Asset) -> Result<Rc<Resolved<K::Shape>>> {
        let id = a.key();
        if let Some(r) = self.loaded.get(&id) {
            return Ok(r.clone());
        }
        let hash = &a.sha256;
        let path = self
            .files
            .get(hash)
            .ok_or_else(|| asset_error("missing pinned asset"))?;
        let mut leaves = BTreeMap::new();
        let mut datums = BTreeMap::new();
        let mut relationships = vec![];
        let mut groups = BTreeMap::new();
        let mut report = json!({"status":"verified","identity":id,"format":a.format()});
        if a.format() == "iforge" {
            if self.stack.contains(hash) || self.stack.len() >= 16 {
                return Err(Error::new("E_DEPENDENCY", "recursive project dependency"));
            }
            if !self.projects.contains_key(hash) {
                let source = std::fs::read_to_string(path).map_err(asset_error)?;
                use sha2::Digest;
                if source.len() > fanshape_lang::ResourceBudget::current().source_bytes()
                    || &format!("{:x}", sha2::Sha256::digest(source.as_bytes())) != hash
                {
                    return Err(Error::new("E_ASSET_CHANGED", "invalid project snapshot"));
                }
                self.stack.push(hash.clone());
                let mut child = Engine::shared(k.clone());
                child.project(
                    source,
                    BuildOptions::default(),
                    self,
                    &session::Rules::default(),
                )?;
                self.stack.pop();
                self.projects.insert(hash.clone(), Rc::new(child));
            }
            let child = &self.projects[hash];
            if let Some(name) = &a.part {
                let part = child
                    .definitions
                    .get(name)
                    .ok_or_else(|| asset_error(format!("no such child part: {name}")))?;
                leaves.insert(
                    String::new(),
                    Leaf {
                        local: part.local.clone(),
                        display: None,
                        pose: identity(),
                        definition: name.clone(),
                        key: id.clone(),
                        source: json!({"kind":"project_part","sha256":hash,"part":name}),
                    },
                );
            } else {
                for (name, leaf) in &child.leaves {
                    let mut leaf = leaf.clone();
                    if leaf.source["kind"] == "local" {
                        leaf.key = format!("iforge:{hash}:{}", leaf.definition);
                        leaf.source =
                            json!({"kind":"project_part","sha256":hash,"part":leaf.definition});
                    }
                    leaves.insert(name.clone(), leaf);
                }
                groups = child.group_poses();
                relationships = child.relationships();
            }
            for (name, d) in &child.datums {
                let frame = d.resolved.frame;
                match (&d.resolved.target, &a.part) {
                    (datum::Space::Part(owner), Some(target)) if owner == target => {
                        datums.insert(name.clone(), frame);
                    }
                    (datum::Space::Part(owner), None) => {
                        if let Some(scene) = &child.assembly {
                            for (instance, i) in &scene.instances {
                                if &i.definition == owner {
                                    datums.insert(
                                        format!("{instance}/{name}"),
                                        i.pose.compose(frame),
                                    );
                                }
                            }
                        } else {
                            datums.insert(name.clone(), frame);
                        }
                    }
                    (datum::Space::Instance(owner), None) => {
                        if let Some(i) =
                            child.assembly.as_ref().and_then(|s| s.instances.get(owner))
                        {
                            datums.insert(name.clone(), i.pose.compose(frame));
                        }
                    }
                    (datum::Space::World | datum::Space::ConsumerDefined, None) => {
                        datums.insert(name.clone(), frame);
                    }
                    _ => (),
                }
            }
            report["datums"] = json!(datums.keys().collect::<Vec<_>>());
            report["members"] = json!(child.parts.len());
        } else {
            if !self.catalogs.contains_key(hash) {
                let timer = Timer::start(true);
                self.catalogs.insert(
                    hash.clone(),
                    Catalog::from_snapshot(k.as_ref(), path, hash, a.format())?,
                );
                self.conversion_ms += timer.ms();
            }
            let cat = self.catalogs.get_mut(hash).unwrap();
            if a.assembly && cat.file.transferred != cat.file.roots {
                return Err(asset_error("assembly requires all roots"));
            }
            report["bytes"] = json!(cat.bytes);
            report["members"] = json!(cat.file.members);
            report["roots"] = json!(cat.file.roots);
            report["transferred"] = json!(cat.file.transferred);
            report["aggregate_verified"] = json!(a.assembly);
            let range = a.member.map_or(1..=cat.file.members, |i| i..=i);
            let mut definitions = BTreeMap::new();
            for i in range {
                let timer = Timer::start(true);
                let fresh = !cat.is_verified(i);
                let context = |mut e: Error, name: Option<&str>, path: Option<&[u32]>| {
                    let q = json!({"kind":"reference","member":i});
                    e.reason = format!(
                        "member {i} (name={}, path={}): {}",
                        json!(name),
                        json!(path),
                        e.reason
                    )
                    .into();
                    e.with_suggestion(&format!("Inspect the pinned file {} with --sha256 {hash} --query '{q}' --cad-cache DIR --json; use batch for multiple members, tree/node for STEP browsing. Select only verified global members with parts subset.",json!(a.path)))
                };
                let meta = cat.get(k.as_ref(), i).map_err(|e| context(e, None, None))?;
                let solid = cat
                    .verify_member(k.as_ref(), i, &meta)
                    .map_err(|e| context(e, meta.name.as_deref(), Some(&meta.path)))?;
                if fresh {
                    self.members += 1;
                    self.validation_ms += timer.ms();
                }
                let path = if a.assembly {
                    let mut parts = meta
                        .path
                        .iter()
                        .map(|x| format!("node_{x}"))
                        .collect::<Vec<_>>();
                    parts.pop();
                    parts.push(format!("member_{i}"));
                    parts.join("/")
                } else {
                    String::new()
                };
                if !a.assembly {
                    report["occurrence"] = json!(meta);
                    report["summary"] = json!(solid.summary());
                }
                let (solid, pose, id) = if a.assembly
                    && let Some(local) = cat.local_verified(meta.definition)
                {
                    (
                        local.clone(),
                        cat.entry(k.as_ref(), i)?.pose()?,
                        meta.definition,
                    )
                } else {
                    (solid, identity(), i)
                };
                let local = definitions.entry(id).or_insert_with(|| {
                    Rc::new(Part {
                        solid,
                        tags: Default::default(),
                        analysis: Default::default(),
                    })
                });
                let leaf = Leaf {
                    local: local.clone(),
                    display: if a.assembly {
                        external::DisplayBlocks::new(hash, a.format(), id)
                    } else if meta.definition != 0
                        && meta.location == [[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.]]
                    {
                        external::DisplayBlocks::new(hash, a.format(), meta.definition)
                    } else {
                        None
                    },
                    pose,
                    definition: format!("member_{i}"),
                    key: format!("{}:{hash}:{}:{id}", a.format(), a.assembly),
                    source: json!({"kind":"cad","sha256":hash,"format":a.format(),"member":i,"path":meta.path,"name":meta.name}),
                };
                leaves.insert(path, leaf);
            }
        }
        if leaves.is_empty() {
            return Err(asset_error("empty assembly"));
        }
        if a.assembly {
            report["leaves"] = json!(leaves.keys().collect::<Vec<_>>());
        } else {
            report["summary"] = json!(leaves[""].local.solid.summary());
        }
        let data = Rc::new(Resolved {
            id: id.clone(),
            leaves,
            report,
            datums,
            groups,
            relationships,
        });
        self.loaded.insert(id, data.clone());
        Ok(data)
    }
}
/// All exact paths and their ancestors. Prefixes must end at a path separator,
/// so selecting a_10 never selects a_1 or an unrelated sibling.
pub(super) fn selected_paths<'a>(
    names: impl Iterator<Item = &'a str>,
) -> std::collections::BTreeSet<&'a str> {
    names
        .flat_map(|name| {
            name.match_indices('/')
                .map(|(i, _)| &name[..i])
                .chain(std::iter::once(name))
        })
        .collect()
}
pub(crate) fn matches(path: &str, root: &str) -> bool {
    path == root || path.strip_prefix(root).is_some_and(|s| s.starts_with('/'))
}
impl<K: Kernel> Engine<K> {
    pub(super) fn definition_part(
        &self,
        name: &str,
        child: Option<&str>,
    ) -> Result<&Part<K::Shape>> {
        let item = match child {
            Some(path) => self
                .assets
                .get(name)
                .and_then(|a| a.leaves.get(path))
                .map(|l| l.local.as_ref()),
            None => self.definitions.get(name).map(|d| d.local.as_ref()),
        };
        item.ok_or_else(|| {
            Error::new(
                "E_DEPENDENCY",
                format!("expected part definition: {name}; for a rigid assembly specify child"),
            )
        })
    }
    // Paths name occurrences, not shared product definitions. An imported CAD
    // leaf already includes its file transform; synthetic directory nodes are
    // expressed in the file frame. Solved subprojects retain every parent pose.
    pub(super) fn group_poses(&self) -> BTreeMap<String, Frame> {
        let mut poses = BTreeMap::new();
        if let Some(scene) = &self.assembly {
            for (name, instance) in &scene.instances {
                let Some(group) = self
                    .assets
                    .get(&instance.definition)
                    .filter(|g| !g.leaves.contains_key(""))
                else {
                    continue;
                };
                poses.insert(name.clone(), instance.pose);
                for leaf in group.leaves.keys() {
                    for (j, _) in leaf.match_indices('/') {
                        let path = &leaf[..j];
                        poses.entry(format!("{name}/{path}")).or_insert_with(|| {
                            group
                                .groups
                                .get(path)
                                .map_or(instance.pose, |p| instance.pose.compose(*p))
                        });
                    }
                }
            }
        }
        poses
    }
    pub(super) fn relationships(&self) -> Vec<Json> {
        let Some(scene) = &self.assembly else {
            return vec![];
        };
        let mut rows = scene.relationships(None).as_array().unwrap().clone();
        for (name, i) in &scene.instances {
            if let Some(group) = self.assets.get(&i.definition) {
                for rel in &group.relationships {
                    let mut r = rel.clone();
                    r["id"] = json!(format!("{name}/{}", r["id"].as_str().unwrap()));
                    for p in r["endpoints"].as_array_mut().unwrap() {
                        *p = json!(format!("{name}/{}", p.as_str().unwrap()));
                    }
                    rows.push(r);
                }
            }
        }
        rows
    }
}
impl<K: Kernel> Engine<K> {
    pub(super) fn bom(&self, selected: &[String], hierarchical: bool) -> Result<Json> {
        let mut groups: BTreeMap<(&str, &str), Vec<&str>> = BTreeMap::new();
        for (name, l) in &self.leaves {
            if selected.binary_search(name).is_err() {
                continue;
            }
            let parent = if hierarchical {
                name.rsplit_once('/').map_or("world", |(p, _)| p)
            } else {
                "world"
            };
            groups.entry((parent, &l.key)).or_default().push(name);
        }
        if groups.is_empty() {
            return Err(invalid("empty BOM selection"));
        }
        let rows=groups.into_iter().map(|((parent,key),paths)|{
            let l=&self.leaves[paths[0]];let volume=l.local.solid.summary().volume;
            json!({"parent":parent,"key":key,"definition":l.definition,"source":l.source,"quantity":paths.len(),"paths":paths,"volume":volume,"total_volume":volume*paths.len() as f64})
        }).collect::<Vec<_>>();
        Ok(
            json!({"schema":"fanshape.bom.v1","hierarchical":hierarchical,"items":rows,"quantity":rows.iter().map(|r|r["quantity"].as_u64().unwrap()).sum::<u64>()}),
        )
    }
    pub(super) fn selection(
        &self,
        part: Option<&str>,
        selection: &[String],
    ) -> Result<Vec<String>> {
        if part.is_some() && !selection.is_empty() {
            return Err(invalid("part and selection are mutually exclusive"));
        }
        let mut result = std::collections::BTreeSet::new();
        for root in part.into_iter().chain(selection.iter().map(String::as_str)) {
            let roots = self.assembly.as_ref().and_then(|a| a.arrays.get(root));
            for name in roots
                .into_iter()
                .flatten()
                .map(String::as_str)
                .chain(roots.is_none().then_some(root))
            {
                if self.parts.contains_key(name) {
                    result.insert(name.to_owned());
                    continue;
                }
                let prefix = format!("{name}/");
                let mut found = false;
                for (path, _) in self
                    .parts
                    .range(prefix.clone()..)
                    .take_while(|(s, _)| s.starts_with(&prefix))
                {
                    found = true;
                    result.insert(path.clone());
                }
                if !found {
                    self.part(name)?;
                }
            }
        }
        Ok(if result.is_empty() {
            self.parts.keys().cloned().collect()
        } else {
            result.into_iter().collect()
        })
    }
}
