use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Export {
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
pub(super) struct Options {
    pub selection: Vec<String>,
    pub part: Option<String>,
    pub view: String,
    pub preview: Option<Box<crate::Preview>>,
    pub size: usize,
    profile: bool,
}
impl Options {
    pub fn set_selection(&mut self, names: Option<Vec<String>>) -> Result<()> {
        if let Some(v) = names {
            if self.part.is_some() || v.is_empty() || v.len() > 256 {
                return Err(invalid("selection needs 1..256 names and excludes part"));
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
        })
    }
}
fn export_error(e: impl ToString) -> Error {
    Error::new("E_EXPORT", e.to_string())
}
impl<B: Backend> Session<B> {
    pub(super) fn export(&mut self, args: Export) -> Result<Json> {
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
        )?;
        options.set_selection(args.selection)?;
        let mut reply = json!({});
        if let Some(dir) = args.bundle {
            reply["bundle"] = self.bundle(&dir)?;
        }
        self.outputs(&mut reply, &args.paths, &options);
        Ok(reply)
    }
    pub(super) fn outputs(&mut self, r: &mut Json, paths: &[PathBuf], a: &Options) {
        if paths.is_empty() {
            return;
        }
        let mut exported = vec![];
        let mut failures = vec![];
        let mut timings = vec![];
        for path in paths {
            let timer = crate::Timer::start(a.profile);
            let result = self.write(path, a);
            if a.profile {
                let total = timer.ms();
                let mesh = result.as_ref().ok().copied().flatten();
                timings.push(
                    json!({"path":path,"written":result.is_ok(),"elapsed_ms":total,
                    "triangulation_ms":mesh,"export_ms":mesh.map(|ms|(total-ms).max(0.))}),
                );
            }
            match result {
                Ok(_) => {
                    self.outputs.insert(path.clone(), self.revision);
                    exported.push(path)
                }
                Err(e) => failures.push(json!({"path":path,"error":e})),
            }
        }
        if a.profile {
            r["profile"]["outputs"] = json!(timings);
        }
        r["exports"] = json!(exported);
        if !failures.is_empty() {
            r["error"] = json!(export_error("one or more exports failed"));
            r["failures"] = json!(failures)
        }
    }
    fn write(&mut self, path: &Path, a: &Options) -> Result<Option<f64>> {
        let cur = &self.current.as_ref().ok_or_else(no_design)?.snapshot;
        let extension = ext(path);
        if extension == "iforge" && !cur.radii.is_empty() {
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
            a.profile.then_some(0.)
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
        tmp.persist(path).map_err(export_error)?;
        Ok(mesh)
    }
}
