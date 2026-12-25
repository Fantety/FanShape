use super::*;
use fanshape_lang::{Params, PatchMap, apply_patch, set};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Eval {
    // Internal prototype input for full designs. Deliberately absent from the tool schema.
    #[serde(skip)]
    pub(super) checks: Arc<[Clearance]>,
    #[serde(skip)]
    pub(super) radii: Arc<[RadiusBinding]>,
    #[serde(default)]
    profile: bool,
    code: Option<String>,
    patch: Option<String>,
    base_revision: Option<u64>,
    base_dir: Option<PathBuf>,
    mode: Option<String>,
    cache: Option<PathBuf>,
    asset_updates: Option<assets::Updates>,
    file: Option<PathBuf>,
    set: Option<Params>,
    #[serde(default)]
    out: Vec<PathBuf>,
    part: Option<String>,
    selection: Option<Vec<String>>,
    bundle: Option<PathBuf>,
    view: Option<String>,
    preview: Option<Box<crate::Preview>>,
    size: Option<usize>,
}
impl BuildReport {
    fn changes(&self, old: &Self) -> Json {
        let mut params = json!({});
        let mut parts = json!({});
        for (k, v) in &self.params {
            let prev = old.params.get(k);
            if prev != Some(v) {
                params[k] = json!([prev, v]);
            }
        }
        let changed = self
            .assembly
            .as_ref()
            .map_or(&self.rebuilt, |a| &a.changed_instances);
        for name in changed {
            if let Some(cur) = self.parts.get(name) {
                let prev = old.parts.get(name).map(|s| s.volume);
                parts[name] = json!({"size":cur.size,"volume":cur.volume,"previous_volume":prev});
                if self.assembly.is_some() {
                    parts[name]["centroid"] = json!(cur.centroid);
                }
            }
        }
        let mut reply = json!({"valid":self.valid,"changed":params,"parts":parts,"reused_features":self.reused_features});
        if !self.readings.is_empty() {
            reply["readings"] = json!(self.readings);
        }
        if !self.checks.is_empty() {
            reply["checks"] = json!(self.checks);
        }
        if !self.datum_warnings.is_empty() || !old.datum_warnings.is_empty() {
            reply["datum_warnings"] = json!(self.datum_warnings);
        }
        if !self.sketch_solve.is_empty() {
            reply["sketch_solve"] = json!(self.sketch_solve);
        }
        if let Some(scene) = &self.assembly {
            reply["assembly"] = json!(scene);
            reply["rebuilt"] = json!(self.rebuilt);
            reply["validation"] = json!(
                changed
                    .iter()
                    .map(|n| (n, &self.validation[n]))
                    .collect::<BTreeMap<_, _>>()
            );
        } else {
            reply["validation"] = json!(self.validation);
        }
        reply
    }
}
impl<B: Backend> Session<B> {
    pub(super) fn eval(&mut self, mut args: Eval) -> Result<Json> {
        let Some(fragment) = args.patch.take() else {
            if args.base_revision.is_some() {
                return Err(invalid("base_revision requires patch"));
            }
            return self.evaluate(args, None);
        };
        if args.code.is_some()
            || args.file.is_some()
            || args.base_dir.is_some()
            || args.set.is_some()
            || args.asset_updates.is_some()
            || args.cache.is_some()
            || args.bundle.is_some()
            || args.mode.as_deref().is_some_and(|m| m != "exact")
        {
            return Err(invalid(
                "patch requires exact mode, excludes code/file/set/base_dir/asset_updates/cache/bundle",
            ));
        }
        let base = args
            .base_revision
            .ok_or_else(|| invalid("patch requires base_revision"))?;
        let current = self.current.as_ref().ok_or_else(no_design)?;
        if base != self.revision {
            let err = Error::new("E_REVISION", format!("expected revision {base}, active revision {}", self.revision))
                .with_suggestion("inspect the current declaration (query kind=source, name), then edit against its revision; do not blindly retry");
            return Ok(json!({"error":err,"base_revision":base}));
        }
        // The trace lives for this request only. A snapshot is never an edit log.
        let mut map = PatchMap::default();
        let result = apply_patch(&current.snapshot.source, &fragment, &mut map)
            .and_then(|source| self.evaluate(args, Some((source, &map))));
        match result {
            Ok(reply) => Ok(reply),
            Err(e) => {
                let mut edit = json!(map.locate(&e));
                if edit.get("patch_line").is_none() && !map.edits.is_empty() {
                    edit["candidates"] = json!(
                        map.edits
                            .iter()
                            .take(32)
                            .map(|e| json!({"name":e.name,"patch_line":e.patch_line}))
                            .collect::<Vec<_>>()
                    );
                }
                Ok(
                    json!({"error":e,"base_revision":base,"edit":edit,"recovery":"No edit committed; inspect source by name before correcting the patch."}),
                )
            }
        }
    }
    fn evaluate(&mut self, args: Eval, patch: Option<(String, &PatchMap)>) -> Result<Json> {
        let mut options = export::Options::new(
            args.part,
            args.view,
            args.preview,
            args.size,
            &args.out,
            args.profile,
        )?;
        options.set_selection(args.selection)?;
        if args.base_dir.is_some() && args.code.is_none() {
            return Err(invalid("base_dir requires code"));
        }
        let updating = args.asset_updates.is_some();
        let changes = args.set.filter(|m| !m.is_empty());
        let (patched, edits) = patch.unzip();
        let (mut source, origin, previous) = match (args.code, args.file) {
            (Some(_), Some(_)) => return Err(invalid("code and file are mutually exclusive")),
            (Some(code), None) => (code, None, None),
            (None, Some(p)) => {
                let (text, path) = load_source(&p)?;
                (text, Some(path), None)
            }
            (None, None) => {
                let current = self.current.as_ref().ok_or_else(no_design)?;
                if edits.is_none()
                    && changes.is_none()
                    && !updating
                    && args.mode.as_deref() != Some("layout")
                {
                    return Err(invalid("provide code, file or set"));
                }
                (
                    patched.unwrap_or_else(|| current.snapshot.source.to_string()),
                    current.snapshot.origin.clone(),
                    Some(&current.report),
                )
            }
        };
        check_source(&source)?;
        if let Some(changes) = changes {
            source = set(&source, &changes)?;
            check_source(&source)?;
        }
        let base = if previous.is_some() {
            self.current.as_ref().unwrap().snapshot.base.clone()
        } else if let Some(p) = &origin {
            p.parent().unwrap().to_owned()
        } else {
            args.base_dir
                .unwrap_or_else(|| PathBuf::from("."))
                .canonicalize()
                .map_err(crate::external::asset_error)?
        };
        let prior = previous.and_then(|_| self.current.as_ref().map(|a| &a.snapshot));
        let radii = prior.map_or(args.radii, |s| s.radii.clone());
        if !radii.is_empty()
            && (args.mode.as_deref() == Some("layout")
                || args.cache.is_some()
                || args.bundle.is_some()
                || args.out.iter().any(|p| ext(p) == "iforge"))
        {
            return Err(exact_dimensions_only());
        }
        if let Some(updates) = &args.asset_updates {
            source = assets::update(&source, updates)?;
            check_source(&source)?;
        }
        match args.mode.as_deref().unwrap_or("exact") {
            "exact" => (),
            "layout" => {
                if updating || args.bundle.is_some() || args.out.iter().any(|p| ext(p) != "png") {
                    return Err(Error::new(
                        "E_CAPABILITY",
                        "layout permits PNG only; rebuild exact geometry to verify or export",
                    ));
                }
                let dir = args
                    .cache
                    .ok_or_else(|| invalid("layout requires cache directory"))?;
                for path in &args.out {
                    if let Some(active) = &self.current {
                        active.snapshot.protect(path)?;
                    }
                    // A proxy preview cannot be tracked as an export of the active revision.
                    self.outputs.remove(path);
                }
                let layout = crate::layout::Layout {
                    base,
                    source,
                    dir,
                    paths: args.out,
                    part: options.part,
                    selection: options.selection,
                    view: options.view,
                    preview: options.preview,
                    size: options.size,
                };
                return self
                    .backend
                    .request(Request::Layout(Box::new(layout)))?
                    .report();
            }
            _ => return Err(invalid("mode must be exact or layout")),
        }
        let snapshot_timer = crate::Timer::start(args.profile);
        let mut stats = args.profile.then(crate::external::ReadStats::default);
        let pins = if let Some(old) = prior.filter(|_| !updating) {
            old.pins.clone()
        } else {
            let mut pins = assets::Pins::load(
                &source,
                &base,
                origin.as_deref(),
                prior,
                args.asset_updates.as_ref(),
                stats.as_mut(),
            )?;
            pins.share(
                self.history
                    .iter()
                    .flatten()
                    .chain(self.tags.values())
                    .chain(self.current.iter().map(|a| &a.snapshot)),
            );
            Arc::new(pins)
        };
        let snapshot = Snapshot {
            source: source.into(),
            checks: prior.map_or(args.checks, |s| s.checks.clone()),
            radii,
            origin,
            base,
            pins,
        };
        let snapshot_ms = snapshot_timer.ms();
        let mut request = snapshot.request(args.profile, false);
        if let Request::Build { delta, .. } = &mut request {
            *delta = edits.is_some();
        }
        let mut report = self.backend.request(request)?.built(
            &snapshot.checks,
            &snapshot.radii,
            args.profile,
        )?;
        // Also enforce this for in-process/custom backends (no worker envelope).
        if !report.placements_match(edits.is_some()) {
            return Err(Error::new("E_KERNEL", "incomplete placement receipt"));
        }
        let profile = report.profile.take();
        let mut reply = match (previous, edits) {
            (Some(old), Some(map)) => report.delta(old, map, self.revision),
            (Some(old), None) => report.changes(old),
            (None, _) => json!(report),
        };
        if let Some(timing) = profile {
            reply["profile"] = timing;
            if !report.assets.is_empty() {
                reply["profile"]["asset_snapshot_ms"] = json!(snapshot_ms);
                reply["profile"]["asset_io"] = json!(stats);
                reply["profile"]["pinned_files"] = json!(snapshot.pins.files().len());
            }
        }
        if edits.is_none() && !report.assets.is_empty() {
            reply["assets"] = json!(report.assets);
        }
        self.remember();
        self.current = Some(Active { snapshot, report });
        self.revision += 1;
        // Export failures do not undo a successful geometry commit.
        if let Some(dir) = args.cache {
            let source = self.current.as_ref().unwrap().snapshot.source.to_string();
            match self
                .backend
                .request(Request::Prepare { source, dir })
                .and_then(Response::report)
            {
                Ok(r) => reply["cache"] = r,
                Err(e) => reply["error"] = json!(e),
            }
        }
        if let Some(dir) = args.bundle {
            match self.bundle(&dir) {
                Ok(r) => reply["bundle"] = r,
                Err(e) => reply["error"] = json!(e),
            }
        }
        self.outputs(&mut reply, &args.out, &options);
        if edits.is_some() && reply.get("failures").is_some() {
            reply["recovery"] =
                json!("Patch committed; retry only failed paths with export, not eval.");
        }
        Ok(reply)
    }
}
