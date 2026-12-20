use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Export {
    paths: Vec<PathBuf>,
    part: Option<String>,
    view: Option<String>,
    size: Option<usize>,
}
pub(super) struct Options {
    part: Option<String>,
    view: String,
    size: usize,
}
impl Options {
    pub(super) fn new(
        part: Option<String>,
        view: Option<String>,
        size: Option<usize>,
        count: usize,
    ) -> Result<Self> {
        if count > 16 {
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
        Ok(Self { part, view, size })
    }
}
fn export_error(e: impl ToString) -> Error {
    Error::new("E_EXPORT", e.to_string())
}
impl<B: Backend> Session<B> {
    pub(super) fn export(&mut self, args: Export) -> Result<Json> {
        if args.paths.is_empty() {
            return Err(invalid("paths must not be empty"));
        }
        let options = Options::new(args.part, args.view, args.size, args.paths.len())?;
        let mut reply = json!({});
        self.outputs(&mut reply, &args.paths, &options);
        Ok(reply)
    }
    pub(super) fn outputs(&mut self, r: &mut Json, paths: &[PathBuf], a: &Options) {
        if paths.is_empty() {
            return;
        }
        let mut exported = vec![];
        let mut failures = vec![];
        for path in paths {
            match self.write(path, a) {
                Ok(()) => {
                    self.outputs.insert(path.clone(), self.revision);
                    exported.push(path)
                }
                Err(e) => failures.push(json!({"path":path,"error":e})),
            }
        }
        r["exports"] = json!(exported);
        if !failures.is_empty() {
            r["error"] = json!(export_error("one or more exports failed"));
            r["failures"] = json!(failures)
        }
    }
    fn write(&mut self, path: &Path, a: &Options) -> Result<()> {
        let cur = &self.current.as_ref().ok_or_else(no_design)?.snapshot;
        let extension = ext(path);
        if !matches!(
            extension.as_str(),
            "iforge" | "step" | "stp" | "brep" | "stl" | "png"
        ) {
            return Err(export_error("unsupported extension"));
        }
        if cur.origin.is_some() && cur.origin == path.canonicalize().ok() {
            return Err(export_error("refusing to overwrite input; save a copy"));
        }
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
        if extension == "iforge" {
            fs::write(&tmp, cur.source.as_bytes()).map_err(export_error)?
        } else {
            self.backend
                .request(Request::Export {
                    path: tmp.to_path_buf(),
                    part: a.part.clone(),
                    view: a.view.clone(),
                    size: a.size,
                })?
                .exported()?;
        }
        if tmp.metadata().map_err(export_error)?.len() == 0 {
            return Err(export_error("empty output"));
        }
        tmp.persist(path).map_err(export_error)?;
        Ok(())
    }
}
