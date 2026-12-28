use super::*;
use fanshape_lang::{Params, PatchMap, apply_patch, set};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Eval {
    // Internal prototype input for full designs. Deliberately absent from the tool schema.
    #[serde(skip)]
    pub(super) rules: Rules,
    #[serde(default)]
    profile: bool,
    #[serde(default)]
    summary: bool,
    checks: Option<Json>,
    #[serde(default)]
    require_pass: bool,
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
    #[serde(default)]
    no_overwrite: bool,
    #[serde(default)]
    skip_verify: bool,
    part: Option<String>,
    selection: Option<Vec<String>>,
    bundle: Option<PathBuf>,
    view: Option<String>,
    preview: Option<Box<crate::Preview>>,
    #[serde(default)]
    previews: Vec<crate::Preview>,
    size: Option<usize>,
}
impl<B: Backend> Session<B> {
    pub(super) fn eval(&mut self, mut args: Eval) -> Result<Json> {
        if let Some(error) = self.revision_conflict(args.base_revision) {
            return Ok(error);
        }
        let Some(fragment) = args.patch.take() else {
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
        // The trace lives for this request only. A snapshot is never an edit log.
        let mut map = PatchMap::default();
        let result = apply_patch(&current.snapshot.input.source, &fragment, &mut map)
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
        // Validate the entire plan before committing an edit or touching outputs.
        // The checks are request-local, never persisted as implicit build rules.
        let acceptance = match args.checks {
            Some(value) => {
                if args.mode.as_deref().is_some_and(|mode| mode != "exact") {
                    return Err(invalid("--checks requires exact mode"));
                }
                let crate::Query::Acceptance { checks, keepouts } = crate::Query::parse(value)?
                else {
                    return Err(invalid("--checks requires a kind=acceptance query"));
                };
                crate::acceptance::inspection::Inspection::with_keepouts(&checks, &keepouts)?;
                Some((checks, keepouts))
            }
            None if args.require_pass => return Err(invalid("eval --require-pass needs --checks")),
            None => None,
        };
        let mut options = export::Options::new(
            args.part,
            args.view,
            args.preview,
            args.size,
            &args.out,
            args.profile,
            args.no_overwrite,
        )?;
        options.skip_verify = args.skip_verify;
        options.set_selection(args.selection)?;
        if args.mode.as_deref() == Some("layout")
            && (options.views.len() != 1 || !args.previews.is_empty())
        {
            return Err(invalid("multiple views or previews require exact mode"));
        }
        options.set_previews(args.previews, &args.out)?;
        export::validate_targets(&args.out, args.cache.as_deref(), args.bundle.as_deref())?;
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
                    patched.unwrap_or_else(|| current.snapshot.input.source.to_string()),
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
        let rules = prior.map_or(args.rules, |s| s.input.rules.clone());
        if !rules.radii.is_empty()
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
                    // A failed no-clobber write cannot replace an exact preview.
                    if !args.no_overwrite {
                        self.outputs.remove(&export::target_key(path));
                    }
                }
                let layout = crate::layout::Layout {
                    summary: args.summary,
                    base,
                    source,
                    dir,
                    paths: args.out,
                    no_overwrite: args.no_overwrite,
                    part: options.part,
                    selection: options.selection,
                    view: options.views[0].clone(),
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
            input: BuildInput::new(source, &pins, rules),
            origin,
            base,
            pins,
        };
        let snapshot_ms = snapshot_timer.ms();
        let mut report = snapshot
            .input
            .commit(&mut self.backend, args.profile, edits.is_some())?;
        let profile = report.profile.take();
        let mut reply = match previous {
            Some(old) => {
                let mut delta = report.project_changes(old, edits, self.revision);
                if args.summary {
                    delta["part_count"] = json!(report.parts.len());
                    for key in ["parts", "validation", "rebuilt", "reused_features"] {
                        delta.as_object_mut().unwrap().remove(key);
                    }
                    if let Some(info) = delta.get_mut("truncated").and_then(Json::as_object_mut) {
                        info.remove("parts");
                        info.remove("rebuilt");
                        if info.is_empty() {
                            delta.as_object_mut().unwrap().remove("truncated");
                            delta.as_object_mut().unwrap().remove("more");
                        }
                    }
                    if let Some(a) = delta.get_mut("assembly").and_then(Json::as_object_mut) {
                        a.remove("changed_instances");
                    }
                }
                delta
            }
            // Keep the complete, checked receipt for replay and subsequent queries.
            // Avoid a second per-occurrence JSON tree for summary-only consumers.
            None if args.summary => {
                let mut out = json!({"part_count":report.parts.len(),"valid":report.valid,"params":report.params});
                if !report.datum_warnings.is_empty() {
                    out["datum_warnings"] = json!(report.datum_warnings);
                }
                if !report.sketch_solve.is_empty() {
                    out["sketch_solve"] = json!(report.sketch_solve);
                }
                if let Some(a) = &report.assembly {
                    out["assembly"] = json!({"instances":a.instances,"definitions":a.definitions,"dof":a.dof,"drift_dof":a.drift_dof,"redundant":a.redundant});
                }
                out
            }
            None => json!(report),
        };
        if let Some(timing) = profile {
            reply["profile"] = timing;
            if !report.assets.is_empty() {
                reply["profile"]["asset_snapshot_ms"] = json!(snapshot_ms);
                reply["profile"]["asset_io"] = json!(stats);
                reply["profile"]["pinned_files"] = json!(snapshot.input.files.len());
            }
        }
        if edits.is_none() && !report.assets.is_empty() {
            reply["assets"] = json!(report.assets);
        }
        self.publish(Active { snapshot, report });
        // No error below this boundary is a failed edit. In particular, never
        // project delivery failures back through the patch diagnostic map.
        if let Some((checks, keepouts)) = acceptance {
            // The selected export is not the scope of the design requirements.
            // Query the committed worker, including solved --set and patch poses.
            let expected: Vec<_> = checks
                .iter()
                .map(|c| c.id().to_owned())
                .chain(keepouts.iter().map(|g| g.id.clone()))
                .collect();
            let reading = self
                .backend
                .request(Request::Inspect {
                    part: None,
                    selection: vec![],
                    lint: false,
                    query: Some(crate::Query::Acceptance { checks, keepouts }),
                })
                .and_then(Response::report);
            let mut report = match reading {
                Ok(report)
                    if report["mode"] == "acceptance"
                        && report["results"].as_array().is_some_and(|rows| {
                            rows.len() == expected.len()
                                && rows.iter().zip(&expected).all(|(r, id)| r["id"] == *id)
                        }) =>
                {
                    report
                }
                other => {
                    reply["error"] = json!(other.err().unwrap_or_else(Response::mismatch));
                    reply["delivery_blocked"] = json!(true);
                    return Ok(reply);
                }
            };
            report["revision"] = json!(self.revision);
            let passed = report["status"] == "pass"
                && report["passed"] == expected.len()
                && report["violations"] == 0
                && report["unresolved"] == 0
                && report["unchecked"] == 0
                && report["results"]
                    .as_array()
                    .is_some_and(|rows| rows.iter().all(|r| r["status"] == "pass"));
            reply["acceptance"] = report;
            if args.require_pass && !passed {
                reply["delivery_blocked"] = json!(true);
                reply["exports"] = json!([]);
                reply["recovery"] = json!(
                    "No design, cache, bundle or export was written. Fix the failed requirements and rerun from the original inputs."
                );
                return Ok(reply);
            }
        }
        let delivery = self.deliver(args.cache, args.bundle, &args.out, &options);
        if edits.is_some() && delivery.files_failed() {
            reply["recovery"] =
                json!("Patch committed; retry only failed paths with export, not eval.");
        }
        delivery.append_to(&mut reply);
        Ok(reply)
    }
}
