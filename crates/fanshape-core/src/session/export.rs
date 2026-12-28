use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Export {
    base_revision: Option<u64>,
    #[serde(default)]
    no_overwrite: bool,
    #[serde(default)]
    skip_verify: bool,
    #[serde(default)]
    profile: bool,
    #[serde(default)]
    paths: Vec<PathBuf>,
    bundle: Option<PathBuf>,
    selection: Option<Vec<String>>,
    part: Option<String>,
    view: Option<String>,
    preview: Option<Box<crate::Preview>>,
    #[serde(default)]
    previews: Vec<crate::Preview>,
    size: Option<usize>,
}
pub(super) struct Output {
    pub path: PathBuf,
    pub revision: u64,
    pub digest: Option<String>,
}

// Compare directory entries, not the objects currently behind them: publishing
// replaces the final entry. Resolve parent aliases even for new destinations.
pub(super) fn target_key(path: &Path) -> PathBuf {
    let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_owned());
    let mut key = absolute.clone();
    for parent in absolute.ancestors().skip(1) {
        if let Ok(root) = parent.canonicalize() {
            key = root;
            for component in absolute.strip_prefix(parent).unwrap().components() {
                if component == std::path::Component::ParentDir {
                    key.pop();
                } else {
                    key.push(component);
                }
            }
            break;
        }
    }
    #[cfg(windows)]
    if let Some(s) = key.to_str() {
        return PathBuf::from(s.to_lowercase());
    }
    key
}

pub fn validate_targets(
    paths: &[PathBuf],
    cache: Option<&Path>,
    bundle: Option<&Path>,
) -> Result<()> {
    let mut targets = Vec::<PathBuf>::new();
    for path in paths
        .iter()
        .map(PathBuf::as_path)
        .chain(cache)
        .chain(bundle)
    {
        let key = target_key(path);
        if targets
            .iter()
            .any(|other| key.starts_with(other) || other.starts_with(&key))
        {
            return Err(invalid(format!(
                "conflicting output targets at {}; use distinct paths outside cache and bundle directories",
                path.display()
            )));
        }
        targets.push(key);
    }
    Ok(())
}

// Never emulate create-only with an existence check followed by replacement.
pub(crate) fn publish_file(
    tmp: tempfile::TempPath,
    path: &Path,
    no_overwrite: bool,
) -> std::io::Result<()> {
    if no_overwrite {
        tmp.persist_noclobber(path)
    } else {
        tmp.persist(path)
    }
    .map_err(|e| e.error)
}

pub(super) struct Options {
    pub selection: Vec<String>,
    pub part: Option<String>,
    pub views: Vec<String>,
    previews: Vec<crate::Preview>,
    pub preview: Option<Box<crate::Preview>>,
    pub size: usize,
    profile: bool,
    no_overwrite: bool,
    pub(super) skip_verify: bool,
}
impl Options {
    fn view(&self, index: usize) -> &str {
        &self.views[if self.views.len() == 1 { 0 } else { index }]
    }
    pub(super) fn set_previews(
        &mut self,
        settings: Vec<crate::Preview>,
        paths: &[PathBuf],
    ) -> Result<()> {
        if settings.is_empty() {
            return Ok(());
        }
        if self.preview.is_some()
            || settings.len() != paths.iter().filter(|p| ext(p) == "png").count()
        {
            return Err(invalid(
                "provide one shared preview or one preview per PNG in output order",
            ));
        }
        for (i, p) in settings.iter().enumerate() {
            p.validate(self.view(i))?;
        }
        self.previews = settings;
        Ok(())
    }
    pub fn set_selection(&mut self, names: Option<Vec<String>>) -> Result<()> {
        if let Some(v) = names {
            if self.part.is_some() || v.is_empty() {
                return Err(invalid(
                    "selection needs at least one name and excludes part",
                ));
            }
            self.selection = v;
        }
        Ok(())
    }
    pub(super) fn new(
        part: Option<String>,
        view: Option<String>,
        preview: Option<Box<crate::Preview>>,
        size: Option<usize>,
        paths: &[PathBuf],
        profile: bool,
        no_overwrite: bool,
    ) -> Result<Self> {
        if paths.len() > 16 {
            return Err(invalid("at most 16 outputs per request"));
        }
        let views: Vec<_> = view
            .as_deref()
            .unwrap_or("quad")
            .split(',')
            .take(17)
            .map(str::to_owned)
            .collect();
        let pngs = paths.iter().filter(|p| ext(p) == "png").count();
        if views.len() > 1 && views.len() != pngs {
            return Err(invalid(
                "provide one shared view or one view per PNG in output order",
            ));
        }
        let size = size.unwrap_or(1024);
        if !(128..=2048).contains(&size)
            || views.iter().any(|view| {
                !matches!(
                    view.as_str(),
                    "quad" | "front" | "back" | "left" | "right" | "top" | "iso"
                )
            })
        {
            return Err(invalid("expected PNG size 128..2048 and a supported view"));
        }
        if let Some(p) = &preview {
            if pngs == 0 {
                return Err(invalid("preview requires a PNG output"));
            }
            for view in &views {
                p.validate(view)?;
            }
        }
        Ok(Self {
            selection: vec![],
            preview,
            previews: Vec::new(),
            part,
            views,
            size,
            profile,
            no_overwrite,
            skip_verify: false,
        })
    }
}
fn export_error(e: impl ToString) -> Error {
    Error::new("E_EXPORT", e.to_string())
}
// All attempted destinations have independent outcomes. A file error must
// not erase an earlier cache/bundle error, nor roll back the design.
struct FileOutcome<'a> {
    path: &'a Path,
    result: Result<ExportReport>,
    exchange: Option<Json>,
    elapsed_ms: Option<f64>,
}
#[derive(Default)]
pub(super) struct Delivery<'a> {
    cache: Option<(PathBuf, Result<Json>)>,
    bundle: Option<(PathBuf, Result<Json>)>,
    files: Vec<FileOutcome<'a>>,
}
impl Delivery<'_> {
    pub(super) fn files_failed(&self) -> bool {
        self.files.iter().any(|file| file.result.is_err())
    }
    pub(super) fn append_to(self, reply: &mut Json) {
        for (key, outcome) in [("cache", self.cache), ("bundle", self.bundle)] {
            match outcome {
                Some((_, Ok(report))) => reply[key] = report,
                Some((path, Err(error))) => {
                    reply["error"] = json!(error);
                    reply["delivery_failures"][key] = json!({"path":path,"error":error});
                }
                None => (),
            }
        }
        if self.files.is_empty() {
            return;
        }
        let mut exported = vec![];
        let mut failures = vec![];
        let mut timings = vec![];
        let mut quality = vec![];
        let mut exchanges = vec![];
        for FileOutcome {
            path,
            result,
            elapsed_ms,
            exchange,
        } in self.files
        {
            if let Some(mut row) = exchange {
                row["path"] = json!(path);
                row["published"] = json!(result.is_ok());
                if let Err(e) = &result
                    && row.get("reason").is_none()
                {
                    row["reason"] = json!(e.reason);
                    row["error"] = json!(e);
                }
                exchanges.push(row);
            }
            if let Some(total) = elapsed_ms {
                let mesh = result.as_ref().ok().and_then(|r| r.mesh_ms);
                timings.push(
                    json!({"path":path,"written":result.is_ok(),"elapsed_ms":total,
                    "triangulation_ms":mesh,"export_ms":mesh.map(|ms|(total-ms).max(0.))}),
                );
            }
            match result {
                Ok(report) => {
                    if let Some(q) = report.quality {
                        let mut row = json!(q);
                        row["path"] = json!(path);
                        quality.push(row);
                    }
                    exported.push(path);
                }
                Err(e) => failures.push(json!({"path":path,"error":e})),
            }
        }
        if !timings.is_empty() {
            reply["profile"]["outputs"] = json!(timings);
        }
        if !quality.is_empty() {
            reply["mesh_quality"] = Json::Array(quality);
        }
        if !exchanges.is_empty() {
            reply["exchange_checks"] = Json::Array(exchanges);
        }
        reply["exports"] = json!(exported);
        if !failures.is_empty() {
            reply["error"] = json!(export_error("one or more exports failed"));
            reply["failures"] = json!(failures);
        }
    }
}
impl<B: Backend> Session<B> {
    /// Digest of the rebased source bytes we published, not a subsequent
    /// reopening of a potentially replaced file in the working directory.
    pub fn saved_source_sha256(&self, path: &Path) -> Option<&str> {
        let output = self.outputs.get(&target_key(path))?;
        if output.revision != self.revision || ext(&output.path) != "iforge" {
            return None;
        }
        output.digest.as_deref()
    }
    pub(super) fn export(&mut self, args: Export) -> Result<Json> {
        if let Some(error) = self.revision_conflict(args.base_revision) {
            return Ok(error);
        }
        if args.paths.is_empty() && args.bundle.is_none() {
            return Err(invalid("paths must not be empty"));
        }
        let mut options = Options::new(
            args.part,
            args.view,
            args.preview,
            args.size,
            &args.paths,
            args.profile,
            args.no_overwrite,
        )?;
        options.skip_verify = args.skip_verify;
        options.set_selection(args.selection)?;
        options.set_previews(args.previews, &args.paths)?;
        validate_targets(&args.paths, None, args.bundle.as_deref())?;
        let mut reply = json!({});
        if let Some(dir) = args.bundle {
            reply["bundle"] = self.bundle(&dir)?;
        }
        // Standalone export retains its precondition: a failed bundle stops
        // before any additional paths are touched.
        self.deliver(None, None, &args.paths, &options)
            .append_to(&mut reply);
        Ok(reply)
    }
    pub(super) fn deliver<'a>(
        &mut self,
        cache: Option<PathBuf>,
        bundle: Option<PathBuf>,
        paths: &'a [PathBuf],
        options: &Options,
    ) -> Delivery<'a> {
        let cache = cache.map(|dir| {
            let result = self
                .current
                .as_ref()
                .ok_or_else(no_design)
                .and_then(|active| {
                    self.backend
                        .request(Request::Prepare {
                            source: active.snapshot.input.source.clone(),
                            dir: dir.clone(),
                        })?
                        .report()
                });
            (dir, result)
        });
        let bundle = bundle.map(|dir| {
            let result = self.bundle(&dir);
            (dir, result)
        });
        let mut files = Vec::with_capacity(paths.len());
        let mut pngs = 0;
        for path in paths {
            // Bind by requested path, not by successful publication. A failed
            // PNG must never shift the camera/style of the following files.
            let index = if ext(path) == "png" {
                pngs += 1;
                pngs - 1
            } else {
                0
            };
            let timer = crate::Timer::start(options.profile);
            let mut exchange = matches!(ext(path).as_str(), "step" | "stp" | "brep")
                .then(|| json!({"status":"not_written", "verified":false}));
            let result = self.write(path, options, index, exchange.as_mut());
            let elapsed_ms = options.profile.then(|| timer.ms());
            files.push(FileOutcome {
                path,
                result,
                exchange,
                elapsed_ms,
            });
        }
        Delivery {
            cache,
            bundle,
            files,
        }
    }
    fn write(
        &mut self,
        path: &Path,
        a: &Options,
        index: usize,
        exchange: Option<&mut Json>,
    ) -> Result<ExportReport> {
        let cur = &self.current.as_ref().ok_or_else(no_design)?.snapshot;
        let extension = ext(path);
        if extension == "iforge" && !cur.input.rules.radii.is_empty() {
            return Err(exact_dimensions_only());
        }
        if !matches!(
            extension.as_str(),
            "iforge" | "step" | "stp" | "brep" | "stl" | "png" | "fscene"
        ) {
            return Err(export_error("unsupported extension"));
        }
        cur.protect(path)?;
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let tmp = tempfile::Builder::new()
            .prefix(".ifg-")
            .suffix(&format!(".{extension}"))
            .tempfile_in(parent)
            .map_err(export_error)?
            .into_temp_path();
        let mut digest = None;
        let mesh = if extension == "iforge" {
            let text = cur.rebase(parent)?;
            digest = Some(assets::digest(&text));
            fs::write(&tmp, text).map_err(export_error)?;
            ExportReport {
                mesh_ms: a.profile.then_some(0.),
                quality: None,
            }
        } else {
            self.backend
                .request(Request::Export {
                    path: tmp.to_path_buf(),
                    part: a.part.clone(),
                    selection: a.selection.clone(),
                    view: a.view(index).to_owned(),
                    preview: if extension == "png" {
                        a.previews
                            .get(index)
                            .or(a.preview.as_deref())
                            .cloned()
                            .map(Box::new)
                    } else {
                        None
                    },
                    size: a.size,
                    profile: a.profile,
                })?
                .exported()?
        };
        if tmp.metadata().map_err(export_error)?.len() == 0 {
            return Err(export_error("empty output"));
        }
        // Hash the exact staged bytes, never a second open of the published path.
        if matches!(extension.as_str(), "step" | "stp" | "brep" | "stl") {
            digest = crate::external::delivery_digest(&tmp);
        }
        if let Some(row) = exchange {
            if a.skip_verify {
                *row = json!({"status":"skipped","verified":false,"reason":"debug only: verification explicitly disabled"});
            } else {
                // Same committed design and selection, but a fresh transfer of the staged bytes.
                // Never substitute a cached reference, build receipt or mesh for file evidence.
                let check = check_exchange(&mut self.backend, &tmp, a, digest.as_deref());
                *row = match check {
                    Ok(report) => report,
                    Err(e) => {
                        json!({"status":"unchecked","verified":false,"reason":e.reason,"error":e})
                    }
                };
                if row["verified"] != true {
                    return Err(export_error(format!(
                        "exchange verification {}: {}",
                        row["status"], row["reason"]
                    )));
                }
            }
        }
        publish_file(tmp, path, a.no_overwrite).map_err(export_error)?;
        self.outputs.insert(
            target_key(path),
            Output {
                path: path.to_owned(),
                revision: self.revision,
                digest,
            },
        );
        Ok(mesh)
    }
}
pub(super) fn check_exchange(
    backend: &mut impl Backend,
    tmp: &Path,
    a: &Options,
    digest: Option<&str>,
) -> Result<Json> {
    let digest =
        digest.ok_or_else(|| export_error("cannot pin staged file within the readback budget"))?;
    let query = crate::Query::Export(crate::ExportCheck {
        compare: Some(crate::ExportComparison {
            part: a.part.clone(),
            selection: (!a.selection.is_empty()).then(|| a.selection.clone()),
        }),
        offset: None,
        limit: None,
        format: None,
        material: false,
        interfaces: None,
    });
    let mut report = backend
        .request(Request::External {
            path: tmp.to_owned(),
            sha256: Some(digest.into()),
            member: None,
            member_timeout_ms: None,
            query: Some(query),
        })?
        .report()?;
    validate_exchange(&report, digest)?;
    // Compact the success tables, never the failures, unmatched rows or warnings.
    if let Some(Json::Array(rows)) = report.as_object_mut().unwrap().remove("members") {
        let warnings: Vec<_> = rows
            .into_iter()
            .filter(|r| {
                r["validation"]["warnings"]
                    .as_array()
                    .is_some_and(|w| !w.is_empty())
            })
            .collect();
        if !warnings.is_empty() {
            report["member_warnings"] = Json::Array(warnings);
        }
    }
    if let Some(c) = report.get_mut("comparison").and_then(Json::as_object_mut) {
        c.remove("pairs");
    }
    Ok(report)
}

pub(super) fn validate_exchange(report: &Json, digest: &str) -> Result<()> {
    if report["mode"] != "export_check"
        || report["asset"]["sha256"] != digest
        || !matches!(
            report["status"].as_str(),
            Some("verified" | "failed" | "warning" | "unchecked")
        )
        || (report["verified"] == true) != (report["status"] == "verified")
        || (report["verified"] == true
            && (report["verification_scope"] != "summary"
                || report["comparison"]["matches"] != true
                || report["solids"].as_u64().is_none_or(|n| n == 0)
                || report["solids"] != report["occurrences"]
                || report["solids"] != report["comparison"]["expected_solids"]
                || report.get("failures").is_some()
                || ["file_read", "transfer", "exact_geometry", "summary_match"]
                    .iter()
                    .any(|k| report["checks"][*k] != true)))
    {
        return Err(export_error("inconsistent exchange verification receipt"));
    }
    Ok(())
}
