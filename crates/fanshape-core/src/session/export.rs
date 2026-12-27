use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Export {
    base_revision: Option<u64>,
    #[serde(default)]
    no_overwrite: bool,
    #[serde(default)]
    profile: bool,
    #[serde(default)]
    paths: Vec<PathBuf>,
    bundle: Option<PathBuf>,
    selection: Option<Vec<String>>,
    part: Option<String>,
    view: Option<String>,
    preview: Option<Box<crate::Preview>>,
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

pub(super) fn validate_targets(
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
    pub view: String,
    pub preview: Option<Box<crate::Preview>>,
    pub size: usize,
    profile: bool,
    no_overwrite: bool,
}
impl Options {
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
        let view = view.unwrap_or_else(|| "quad".into());
        let size = size.unwrap_or(1024);
        if !(128..=2048).contains(&size)
            || !matches!(
                view.as_str(),
                "quad" | "front" | "back" | "left" | "right" | "top" | "iso"
            )
        {
            return Err(invalid("expected PNG size 128..2048 and a supported view"));
        }
        if let Some(p) = &preview {
            if !paths.iter().any(|path| ext(path) == "png") {
                return Err(invalid("preview requires a PNG output"));
            }
            p.validate(&view)?;
        }
        Ok(Self {
            selection: vec![],
            preview,
            part,
            view,
            size,
            profile,
            no_overwrite,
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
        for FileOutcome {
            path,
            result,
            elapsed_ms,
        } in self.files
        {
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
        reply["exports"] = json!(exported);
        if !failures.is_empty() {
            reply["error"] = json!(export_error("one or more exports failed"));
            reply["failures"] = json!(failures);
        }
    }
}
impl<B: Backend> Session<B> {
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
        options.set_selection(args.selection)?;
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
        for path in paths {
            let timer = crate::Timer::start(options.profile);
            let result = self.write(path, options);
            let elapsed_ms = options.profile.then(|| timer.ms());
            files.push(FileOutcome {
                path,
                result,
                elapsed_ms,
            });
        }
        Delivery {
            cache,
            bundle,
            files,
        }
    }
    fn write(&mut self, path: &Path, a: &Options) -> Result<ExportReport> {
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
        let mesh = if extension == "iforge" {
            fs::write(&tmp, cur.rebase(parent)?).map_err(export_error)?;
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
                    view: a.view.clone(),
                    preview: if extension == "png" {
                        a.preview.clone()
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
        let digest = match extension.as_str() {
            "step" | "stp" | "brep" | "stl" => crate::external::delivery_digest(&tmp),
            _ => None,
        };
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
