use super::*;
use fanshape_lang::{Params, set};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Eval {
    #[serde(default)]
    profile: bool,
    code: Option<String>,
    file: Option<PathBuf>,
    set: Option<Params>,
    #[serde(default)]
    out: Vec<PathBuf>,
    part: Option<String>,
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
    pub(super) fn eval(&mut self, args: Eval) -> Result<Json> {
        let options = export::Options::new(
            args.part,
            args.view,
            args.preview,
            args.size,
            &args.out,
            args.profile,
        )?;
        let changes = args.set.filter(|m| !m.is_empty());
        let (mut source, origin, previous) = match (args.code, args.file) {
            (Some(_), Some(_)) => return Err(invalid("code and file are mutually exclusive")),
            (Some(code), None) => (code, None, None),
            (None, Some(p)) => {
                let (text, path) = load_source(&p)?;
                (text, Some(path), None)
            }
            (None, None) => {
                let current = self.current.as_ref().ok_or_else(no_design)?;
                if changes.is_none() {
                    return Err(invalid("provide code, file or set"));
                }
                (
                    current.snapshot.source.to_string(),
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
        let request = if args.profile {
            Request::ProfileBuild(source.clone())
        } else {
            Request::Build(source.clone())
        };
        let mut report = self.backend.request(request)?.built()?;
        let profile = report.profile.take();
        let mut reply = match previous {
            Some(old) => report.changes(old),
            None => json!(report),
        };
        if let Some(timing) = profile {
            reply["profile"] = timing;
        }
        self.remember();
        self.current = Some(Active {
            snapshot: Snapshot {
                source: source.into(),
                origin,
            },
            report,
        });
        self.revision += 1;
        // Export failures do not undo a successful geometry commit.
        self.outputs(&mut reply, &args.out, &options);
        Ok(reply)
    }
}
