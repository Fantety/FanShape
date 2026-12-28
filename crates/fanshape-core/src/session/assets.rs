//! Supervisor-owned byte snapshots. Only private paths cross the process boundary.
use super::*;
use crate::external::{Snapshot as Blob, asset_error, pinned_copy};
use fanshape_lang::assets;
use std::collections::BTreeSet;

#[derive(Deserialize, Debug, Clone, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub struct Update {
    pub path: Option<String>,
    pub sha256: Option<String>,
    pub member: Option<u32>,
    pub part: Option<String>,
}
pub type Updates = BTreeMap<String, Update>;
fn replace(source: &str, edits: BTreeMap<usize, (usize, String)>) -> String {
    let mut out = source.to_owned();
    for (start, (end, value)) in edits.into_iter().rev() {
        out.replace_range(start..end, &value)
    }
    out
}
pub fn update(source: &str, updates: &Updates) -> Result<String> {
    let refs = assets(source)?;
    if updates.is_empty() {
        return Err(invalid("asset_updates must not be empty"));
    }
    let mut edits = BTreeMap::new();
    for (name, u) in updates {
        let a = refs
            .get(name)
            .ok_or_else(|| invalid(format!("unknown external: {name}")))?;
        if u.sha256
            .as_ref()
            .is_some_and(|s| !s.eq_ignore_ascii_case(&a.sha256))
            && a.member.is_some()
            && u.member.is_none()
        {
            return Err(invalid("confirm member explicitly when refreshing CAD"));
        }
        if u.path.is_none() && u.sha256.is_none() && u.member.is_none() && u.part.is_none() {
            return Err(invalid("empty asset update"));
        }
        for (key, val) in [
            ("path", json!(u.path)),
            ("sha256", json!(u.sha256)),
            ("member", json!(u.member)),
            ("part", json!(u.part)),
        ] {
            if val.is_null() {
                continue;
            }
            let span = a
                .spans
                .get(key)
                .ok_or_else(|| invalid(format!("unexpected {key} update")))?;
            edits.insert(span.start, (span.end, val.to_string()));
        }
    }
    Ok(replace(source, edits))
}
#[derive(Default)]
pub(crate) struct Pins {
    blobs: BTreeMap<String, Arc<Blob>>,
    targets: BTreeMap<String, PathBuf>,
    by_path: BTreeMap<PathBuf, Arc<Blob>>,
    bytes: u64,
}
impl Pins {
    pub fn load(
        source: &str,
        base: &Path,
        origin: Option<&Path>,
        prior: Option<&Snapshot>,
        updates: Option<&Updates>,
        mut stats: Option<&mut crate::external::ReadStats>,
    ) -> Result<Self> {
        let mut pins = Self::default();
        if !source.contains("external") {
            return Ok(pins);
        }
        let mut refreshed = BTreeSet::new();
        let mut pending = vec![(
            String::new(),
            base.to_owned(),
            source.to_owned(),
            BTreeSet::new(),
        )];
        // Repeated references share file bytes, but not paths, queue entries or parse work.
        let budget = ResourceBudget::current();
        let mut expanded = 0usize;
        while let Some((prefix, dir, text, chain)) = pending.pop() {
            for (name, a) in assets(&text)? {
                if chain.len() >= 16 {
                    return Err(Error::new("E_BUDGET", "project exceeds 16 levels"));
                }
                let id = format!("{prefix}{name}");
                let path = dir.join(&a.path);
                let reuse = prior.filter(|_| {
                    !updates.is_some_and(|u| u.contains_key(id.split('/').next().unwrap()))
                });
                let target = reuse
                    .and_then(|p| p.pins.targets.get(&id))
                    .cloned()
                    .map(Ok)
                    .unwrap_or_else(|| {
                        path.canonicalize().map_err(|e| {
                            asset_error(format!("{id} ({}): {e}", path.display())).at(a.line, &name)
                        })
                    })?;
                if chain.contains(&target) || origin == Some(target.as_path()) {
                    return Err(Error::new("E_DEPENDENCY", format!("cyclic project: {id}")));
                }
                let prev = reuse.and_then(|old| old.pins.blobs.get(&a.sha256));
                // An explicit refresh must read disk even if an earlier sibling
                // used a committed snapshot of this path. A path cannot be at two
                // different revisions in the same project.
                let existing = pins.by_path.get(&target);
                if existing.is_some_and(|b| b.digest != a.sha256) {
                    return Err(Error::new(
                        "E_ASSET_CHANGED",
                        format!(
                            "{id}: conflicting versions at {}; refresh all references together",
                            target.display()
                        ),
                    )
                    .at(a.line, &name));
                }
                let blob = if let Some(b) =
                    prev.or_else(|| existing.filter(|_| refreshed.contains(&target)))
                {
                    if b.digest != a.sha256 {
                        return Err(Error::new(
                            "E_ASSET_CHANGED",
                            format!("{id}: actual {}", b.digest),
                        ));
                    }
                    b.clone()
                } else {
                    let cap = if a.format() == "iforge" {
                        ResourceBudget::current().source_bytes() as u64
                    } else {
                        ResourceBudget::current().file_bytes()
                    };
                    refreshed.insert(target.clone());
                    let b = crate::external::pinned_copy_profile(
                        &target,
                        Some(&a.sha256),
                        cap,
                        a.format(),
                        stats.as_deref_mut(),
                    )
                    .map_err(|e| e.at(a.line, &name))?;
                    pins.blobs
                        .get(&a.sha256)
                        .cloned()
                        .or_else(|| prior.and_then(|p| p.pins.blobs.get(&a.sha256).cloned()))
                        .unwrap_or_else(|| Arc::new(b))
                };
                if blob.bytes > ResourceBudget::current().source_bytes() as u64
                    && a.format() == "iforge"
                {
                    return Err(invalid("child source larger than source budget"));
                }
                if blob.copy.extension().is_none_or(|x| x != a.format()) {
                    return Err(invalid("conflicting formats for the same bytes"));
                }
                if pins.blobs.insert(a.sha256.clone(), blob.clone()).is_none() {
                    pins.bytes += blob.bytes;
                }
                if pins.bytes > ResourceBudget::current().bytes() as u64 / 2 {
                    return Err(Error::new(
                        "E_BUDGET",
                        "project exceeds dependency byte budget",
                    ));
                }
                expanded = expanded.saturating_add(512 + id.len() + target.as_os_str().len());
                if a.format() == "iforge" {
                    expanded = expanded.saturating_add(blob.bytes as usize);
                }
                budget.check(
                    "assets",
                    "expanded reference bytes",
                    expanded,
                    budget.bytes() / 4,
                )?;
                pins.by_path.insert(target.clone(), blob.clone());
                pins.targets.insert(id.clone(), target.clone());
                if a.format() == "iforge" {
                    let mut next = chain.clone();
                    next.insert(target.clone());
                    pending.push((
                        format!("{id}/"),
                        target.parent().unwrap().to_owned(),
                        fs::read_to_string(&blob.copy).map_err(asset_error)?,
                        next,
                    ));
                }
            }
        }
        Ok(pins)
    }
    // Only intern bytes *after* verifying every newly opened source path.
    // History and tags own the references; no permanent cache or cleanup pass.
    pub(super) fn share<'a>(&mut self, revisions: impl Iterator<Item = &'a Snapshot>) {
        if self.blobs.is_empty() {
            return;
        }
        for old in revisions {
            for (hash, blob) in &mut self.blobs {
                if let Some(saved) = old
                    .pins
                    .blobs
                    .get(hash)
                    .filter(|b| b.copy.extension() == blob.copy.extension())
                {
                    *blob = saved.clone();
                }
            }
        }
        for blob in self.by_path.values_mut() {
            *blob = self.blobs[&blob.digest].clone();
        }
    }
    pub fn files(&self) -> BTreeMap<String, PathBuf> {
        self.blobs
            .iter()
            .map(|(k, b)| (k.clone(), b.copy.clone()))
            .collect()
    }
}
fn relative(target: &Path, dir: &Path) -> String {
    let n = target
        .components()
        .zip(dir.components())
        .take_while(|(a, b)| a == b)
        .count();
    let mut p = PathBuf::new();
    if n == 0 {
        p.push(target)
    } else {
        for _ in dir.components().skip(n) {
            p.push("..")
        }
        for c in target.components().skip(n) {
            p.push(c)
        }
    }
    let s = p.to_string_lossy().into_owned();
    if cfg!(windows) && !p.is_absolute() {
        s.replace('\\', "/")
    } else {
        s
    }
}
impl Snapshot {
    pub fn protect(&self, path: &Path) -> Result<()> {
        let mut target = path.canonicalize().ok();
        if target.is_none()
            && let Some(name) = path.file_name()
        {
            target = path
                .with_file_name(".")
                .canonicalize()
                .ok()
                .map(|p| p.join(name));
        }
        if target
            .as_ref()
            .is_some_and(|p| self.origin.as_ref() == Some(p) || self.pins.by_path.contains_key(p))
        {
            return Err(Error::new(
                "E_EXPORT",
                "refusing to overwrite input or dependency; save a copy",
            ));
        }
        Ok(())
    }
    pub fn rebase(&self, parent: &Path) -> Result<String> {
        if self.pins.targets.is_empty() {
            return Ok(self.input.source.to_string());
        }
        let dir = parent.canonicalize().map_err(asset_error)?;
        if dir == self.base {
            return Ok(self.input.source.to_string());
        }
        let edits = assets(&self.input.source)?
            .into_iter()
            .map(|(id, a)| {
                let r = &a.spans["path"];
                (
                    r.start,
                    (
                        r.end,
                        json!(relative(&self.pins.targets[&id], &dir)).to_string(),
                    ),
                )
            })
            .collect();
        let text = replace(&self.input.source, edits);
        check_source(&text)?;
        Ok(text)
    }
}
use sha2::{Digest, Sha256};
pub(super) fn digest(text: &str) -> String {
    format!("{:x}", Sha256::digest(text.as_bytes()))
}
fn package_source(
    source: &str,
    root: &Path,
    pins: &Pins,
    prefix: &str,
    manifest: &mut Vec<Json>,
) -> Result<String> {
    let mut changes = Updates::new();
    for (name, a) in assets(source)? {
        let blob = pins
            .blobs
            .get(&a.sha256)
            .ok_or_else(|| asset_error("missing committed snapshot"))?;
        let (path, hash) = if a.format() == "iforge" {
            let child = fs::read_to_string(&blob.copy).map_err(asset_error)?;
            let new = package_source(&child, root, pins, &format!("{prefix}{name}/"), manifest)?;
            let hash = digest(&new);
            let target = format!("projects/{hash}.iforge");
            fs::write(root.join(&target), new).map_err(asset_error)?;
            (target, hash)
        } else {
            let target = format!("assets/{}.{}", a.sha256, a.format());
            if !root.join(&target).exists() {
                fs::copy(&blob.copy, root.join(&target)).map_err(asset_error)?;
            }
            (target, a.sha256.clone())
        };
        manifest
            .push(json!({"name":name,"declaration":format!("{prefix}{name}"),"source":a,"format":a.format(),"target":path,"sha256":hash}));
        changes.insert(
            name,
            Update {
                path: Some(if prefix.is_empty() {
                    path
                } else {
                    format!("../{path}")
                }),
                sha256: Some(hash),
                member: a.member,
                part: a.part,
            },
        );
    }
    if changes.is_empty() {
        return Ok(source.into());
    }
    let out = update(source, &changes)?;
    check_source(&out)?;
    Ok(out)
}
impl<B: Backend> Session<B> {
    pub(super) fn bundle(&mut self, path: &Path) -> Result<Json> {
        if path.exists() {
            return Err(asset_error("bundle destination must not exist"));
        }
        let parent = path
            .parent()
            .filter(|d| !d.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let dir = tempfile::tempdir_in(parent).map_err(asset_error)?;
        let root = dir.path();
        let mut files = vec![];
        for name in ["assets", "projects"] {
            fs::create_dir(root.join(name)).map_err(asset_error)?;
        }
        let cur = &self.current.as_ref().ok_or_else(no_design)?.snapshot;
        if !cur.input.rules.radii.is_empty() {
            return Err(exact_dimensions_only());
        }
        let text = package_source(&cur.input.source, root, &cur.pins, "", &mut files)?;
        fs::write(root.join("main.iforge"), &text).map_err(asset_error)?;
        let manifest = json!({"schema":"fanshape.bundle.v1","version":env!("CARGO_PKG_VERSION"),"entry":"main.iforge","sha256":digest(&text),"dependencies":files});
        fs::write(
            root.join("manifest.json"),
            serde_json::to_vec_pretty(&manifest).map_err(asset_error)?,
        )
        .map_err(asset_error)?;
        let pins = Pins::load(&text, root, None, None, None, None)?;
        BuildInput::new(text, &pins, cur.input.rules.clone())
            .trial(&mut self.backend, TrialEvidence::Validation)?;
        crate::assets::publish_directory(root, path)
            .map_err(|e| asset_error(format!("publishing bundle {}: {e}", path.display())))?;
        Ok(json!({"path":path,"entry":"main.iforge","verified":true,"dependencies":files.len()}))
    }
    pub(super) fn asset_query(
        &mut self,
        file: Option<PathBuf>,
        diff: Option<(String, Update)>,
    ) -> Result<Json> {
        let active = self.current.as_ref().filter(|_| file.is_none());
        let (source, base) = if let Some(file) = file {
            let (s, path) = load_source(&file)?;
            (s, path.parent().unwrap().to_owned())
        } else {
            let old = &active.ok_or_else(no_design)?.snapshot;
            (old.input.source.to_string(), old.base.clone())
        };
        let refs = assets(&source)?;
        let rows = dependency_rows(&source, &base, active)?;
        let Some((name, candidate)) = diff else {
            return Ok(json!({"assets":rows,"active":active.is_some()}));
        };
        let a = refs
            .get(&name)
            .ok_or_else(|| invalid("unknown asset name"))?;
        let path = candidate.path.unwrap_or_else(|| a.path.clone());
        let candidate_path = base.join(&path);
        let new = pinned_copy(
            &candidate_path,
            None,
            ResourceBudget::current().file_bytes(),
            a.format(),
        )?;
        let changes = BTreeMap::from([(
            name.clone(),
            Update {
                path: Some(path),
                sha256: Some(new.digest.clone()),
                member: candidate.member.or(a.member),
                part: candidate.part.or_else(|| a.part.clone()),
            },
        )]);
        let next = update(&source, &changes)?;
        let prior = active.map(|c| &c.snapshot);
        let old = if let Some(old) = prior {
            Some(asset_trial(&mut self.backend, &old.input)?)
        } else {
            asset_candidate(&mut self.backend, &source, &base, None, None).ok()
        };
        let mut report = json!({"name":name,"locked":rows[&name],"candidate_sha256":new.digest,"candidate_bytes":new.bytes,"old_available":old.is_some(),"before":old,"proposed_updates":changes,"member_confirmation_required":a.member.is_some() && new.digest!=a.sha256});
        match asset_candidate(&mut self.backend, &next, &base, prior, Some(&changes)) {
            Ok(r) => {
                if let Some(before) = &old {
                    let before_asset = &before["assets"][&name];
                    let after_asset = &r["assets"][&name];
                    report["changes"] = json!({
                        "content":a.sha256!=new.digest,
                        "member_count":[before_asset["members"],after_asset["members"]],
                        "occurrence":changed_keys(&before_asset["occurrence"],&after_asset["occurrence"]),
                        "geometry":changed_keys(&before_asset["summary"],&after_asset["summary"]),
                        "features":before["features"][&name]!=r["features"][&name],
                        "datums":changed_keys(&before["interfaces"],&r["interfaces"]),
                        "world_parts":changed_keys(&before["build"]["parts"],&r["build"]["parts"]),
                        "assembly":before["build"]["assembly"]!=r["build"]["assembly"]
                    });
                }
                report["after"] = r;
                report["buildable"] = json!(true);
            }
            Err(e) => {
                if a.member.is_some() {
                    let q = crate::Query::parse(
                        json!({"kind":"reference","member":changes[&name].member}),
                    )?;
                    let raw = self
                        .backend
                        .request(Request::External {
                            member_timeout_ms: None,
                            path: candidate_path,
                            sha256: Some(new.digest.clone()),
                            member: None,
                            query: Some(q),
                        })
                        .and_then(Response::report);
                    report["candidate_reference"] = raw.unwrap_or_else(|e| json!({"error":e}));
                }
                report["diagnostic"] = json!(e);
                report["buildable"] = json!(false);
            }
        }
        Ok(report)
    }
}

fn asset_candidate(
    backend: &mut impl Backend,
    source: &str,
    base: &Path,
    old: Option<&Snapshot>,
    updates: Option<&Updates>,
) -> Result<Json> {
    let pins = Pins::load(
        source,
        base,
        old.and_then(|s| s.origin.as_deref()),
        old,
        updates,
        None,
    )?;
    let rules = old.map(|s| s.input.rules.clone()).unwrap_or_default();
    let input = BuildInput::new(source.to_owned(), &pins, rules);
    asset_trial(backend, &input)
}

fn asset_trial(backend: &mut impl Backend, input: &Arc<BuildInput>) -> Result<Json> {
    let (build, details) = input.trial(backend, TrialEvidence::AssetDiff)?;
    let details = details.ok_or_else(Response::mismatch)?;
    Ok(
        json!({"build":build,"interfaces":details.interfaces,"assets":build.assets,"features":details.features}),
    )
}

fn changed_keys<'a>(a: &'a Json, b: &'a Json) -> BTreeSet<&'a String> {
    [a, b]
        .into_iter()
        .filter_map(Json::as_object)
        .flat_map(|o| o.keys())
        .filter(|k| a[*k] != b[*k])
        .collect()
}

// Inspection must not require a successful solve (or even a type-correct part).
// Never traverse a replaced project as though it were the locked revision.
fn dependency_rows(
    source: &str,
    base: &Path,
    active: Option<&Active>,
) -> Result<BTreeMap<String, Json>> {
    let mut rows = BTreeMap::new();
    let mut checked = BTreeMap::new();
    let budget = ResourceBudget::current();
    let mut remaining = budget.bytes() as u64 / 2;
    let mut expanded = 0usize;
    let mut pending = vec![(String::new(), source.to_owned(), base.to_owned(), 0)];
    while let Some((prefix, text, dir, depth)) = pending.pop() {
        let design = match active
            .filter(|a| prefix.is_empty() && !a.snapshot.input.rules.radii.is_empty())
        {
            Some(a) => a
                .report
                .checked_source(text.clone(), &a.snapshot.input.rules.radii),
            None => fanshape_lang::compile(text.clone()),
        }
        .ok();
        let (graph, refs) = match design {
            Some(d) => (Some(d.graph), d.assets),
            None => (None, assets(&text)?),
        };
        for (name, a) in refs {
            if depth >= 16 {
                return Err(Error::new("E_BUDGET", "dependency scan exceeds 16 levels"));
            }
            let id = format!("{prefix}{name}");
            let target = dir.join(&a.path);
            let result = checked.entry(target.clone()).or_insert_with(|| {
                let cap = if a.format() == "iforge" {
                    ResourceBudget::current().source_bytes() as u64
                } else {
                    ResourceBudget::current().file_bytes()
                };
                let b = pinned_copy(&target, None, remaining.min(cap), a.format())?;
                remaining -= b.bytes;
                Ok::<_, Error>(b)
            });
            let mut users = BTreeSet::from([name.clone()]);
            if let Some(design) = &graph {
                loop {
                    let n = users.len();
                    for edge in &design.edges {
                        if users.contains(&edge.to) {
                            users.insert(edge.from.clone());
                        }
                    }
                    if users.len() == n {
                        break;
                    }
                }
            }
            users.remove(&name);
            // This supervisor-side query can run without building the design.
            // Shared file digests do not bound the number of expanded paths.
            expanded = expanded
                .saturating_add(2048 + id.len() + target.as_os_str().len())
                .saturating_add(users.len().saturating_mul(512 + prefix.len()));
            budget.check(
                "assets",
                "dependency evidence",
                expanded,
                budget.bytes() / 4,
            )?;
            let mut row = active
                .and_then(|old| old.report.assets.get(&id))
                .cloned()
                .unwrap_or_else(|| json!({"reference":a,"format":a.format(),"status":"unchecked"}));
            if active.is_some() {
                row["status"] = json!("verified");
            }
            row["identity"] = json!(a.key());
            if let Some(d) = &graph {
                row["consumers"] = json!(
                    users
                        .iter()
                        .filter_map(|s| d.nodes.get(s).map(|n| (format!("{prefix}{s}"), n)))
                        .collect::<BTreeMap<_, _>>()
                );
            }
            row["users"] = json!(
                users
                    .into_iter()
                    .map(|s| format!("{prefix}{s}"))
                    .collect::<Vec<_>>()
            );
            row["users_known"] = json!(graph.is_some());
            row["resolved_path"] = json!(target);
            let mut locked = active
                .and_then(|old| old.snapshot.pins.blobs.get(&a.sha256))
                .map(Arc::as_ref);
            match result {
                Ok(b) => {
                    row["actual_sha256"] = json!(b.digest);
                    row["bytes"] = json!(b.bytes);
                    row["file_status"] = json!(if b.digest == a.sha256 {
                        locked = Some(b);
                        "pinned"
                    } else {
                        "changed"
                    });
                }
                Err(e) => {
                    row["file_status"] = json!("unavailable");
                    row["error"] = json!(e);
                }
            }
            if let Some(b) = locked {
                row["locked_bytes"] = json!(b.bytes);
                if a.format() == "iforge"
                    && b.bytes <= ResourceBudget::current().source_bytes() as u64
                {
                    expanded = expanded.saturating_add(b.bytes as usize);
                    budget.check(
                        "assets",
                        "dependency evidence",
                        expanded,
                        budget.bytes() / 4,
                    )?;
                    let child = fs::read_to_string(&b.copy).map_err(asset_error)?;
                    if let Err(e) = assets(&child) {
                        row["child_error"] = json!(e);
                    } else {
                        let resolved = active
                            .and_then(|old| old.snapshot.pins.targets.get(&id))
                            .cloned()
                            .unwrap_or_else(|| target.canonicalize().unwrap_or(target));
                        pending.push((
                            format!("{id}/"),
                            child,
                            resolved.parent().unwrap().to_owned(),
                            depth + 1,
                        ));
                    }
                }
            }
            rows.insert(id, row);
        }
    }
    Ok(rows)
}
