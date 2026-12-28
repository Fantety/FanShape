//! Durable transaction boundary. Snapshots contain sources, not native handles.
pub(crate) mod assets;
mod backend;
mod build;
mod delta;
mod eval;
mod export;
mod history;
mod input;
mod inspect;
mod study;
mod study_step;
mod tasks;
mod trial;
pub use input::parse_json;
pub use study::{StudyReadings, StudyRequest};
pub(crate) use tasks::task_runner;
pub use tasks::{IsolatedTask, install_task_runner};
#[cfg(test)]
mod tests;
pub mod text;
pub use crate::acceptance::inspection::PairReadings;
pub use backend::{Backend, BuildReport, ExportReport, Request, Response};
pub(crate) use build::Rules;
pub use build::{AssetDetails, BuildInput, BuildMode, BuildRequest, TrialEvidence};
pub(crate) use export::publish_file;
pub use export::validate_targets as validate_output_targets;
use fanshape_lang::{Error, Result, invalid};
use serde::Deserialize;
use serde_json::{Value as Json, json};
use std::{
    collections::{BTreeMap, VecDeque},
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

struct Active {
    snapshot: Snapshot,
    report: BuildReport,
}
#[derive(Clone)]
pub(crate) struct Snapshot {
    // The replay input names private files; pins keep their bytes alive.
    input: Arc<BuildInput>,
    origin: Option<PathBuf>,
    base: PathBuf,
    pins: Arc<assets::Pins>,
}
pub struct Session<B> {
    backend: B,
    current: Option<Active>,
    history: VecDeque<Option<Snapshot>>,
    tags: BTreeMap<String, Snapshot>,
    revision: u64,
    outputs: BTreeMap<PathBuf, export::Output>,
}

fn exact_dimensions_only() -> Error {
    Error::new(
        "E_CAPABILITY",
        "internal measured dimensions require an exact rebuild; draft, layout and source-only delivery cannot reproduce them",
    )
}
fn no_design() -> Error {
    invalid("no active design").with_suggestion(
        "eval full code or a .iforge file first; inspect topic=core or an external STEP/BREP file without a design",
    )
}
use fanshape_lang::ResourceBudget;
fn check_source(text: &str) -> Result<()> {
    ResourceBudget::current().check_source(text.len())
}
fn parse<T: serde::de::DeserializeOwned>(args: Json, hint: &str) -> Result<T> {
    if !args.is_object() {
        return Err(invalid("expected an argument object").with_suggestion(hint));
    }
    serde_json::from_value(args).map_err(|e| invalid(e.to_string()).with_suggestion(hint))
}
pub(crate) fn ext(p: &Path) -> String {
    p.extension()
        .and_then(|x| x.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}
fn load_source(p: &Path) -> Result<(String, PathBuf)> {
    if ext(p) != "iforge" {
        return Err(invalid("expected .iforge file").with_suggestion(
            "use .iforge for editable designs; inspect STEP/STP/BREP read-only (topic=inspection)",
        ));
    }
    let p = p.canonicalize().map_err(|e| invalid(e.to_string()))?;
    ResourceBudget::current()
        .check_source(fs::metadata(&p).map_err(|e| invalid(e.to_string()))?.len() as usize)?;
    Ok((
        fs::read_to_string(&p).map_err(|e| invalid(e.to_string()))?,
        p,
    ))
}
impl<B: Backend> Session<B> {
    pub fn new(backend: B) -> Self {
        Self {
            backend,
            current: None,
            history: VecDeque::new(),
            tags: BTreeMap::new(),
            revision: 0,
            outputs: BTreeMap::new(),
        }
    }
    pub fn call(&mut self, name: &str, arguments: Json) -> Json {
        let old = self.revision;
        let result = match name {
            "eval" | "export"
                if arguments.get("base_revision").is_some_and(Json::is_null)
                    || arguments.get("patch").is_some_and(Json::is_null) =>
            {
                Err(invalid(
                    "omit unused fields; null is not a patch or revision",
                ))
            }
            "eval" => parse(
                arguments,
                "use code/file, numeric set or patch with base_revision; see topic=parameters",
            )
            .and_then(|a| self.eval(a)),
            "preview" => parse(
                arguments,
                "use STEP/STP/BREP file and PNG out; see topic=views",
            )
            .and_then(|args| self.preview_cad(args)),
            "inspect" => {
                let hint = crate::Query::hint(arguments["query"]["kind"].as_str());
                parse(arguments, hint).and_then(|a| self.inspect(a))
            }
            "tx" => parse(
                arguments,
                "checkpoint and rollback require tag; undo and reset omit it",
            )
            .and_then(|a| self.transaction(a)),
            "export" => parse(
                arguments,
                "supply paths and optional part, view or size; see topic=export",
            )
            .and_then(|a| self.export(a)),
            _ => Err(invalid("unknown tool")),
        };
        let mut response = match result {
            Ok(r) => r,
            Err(e) => json!({"error":e}),
        };
        response["revision"] = json!(self.revision);
        if response.get("error").is_some() {
            response["state_changed"] = json!(old != self.revision)
        }
        let stale: Vec<_> = self
            .outputs
            .values()
            .filter_map(|o| (o.revision != self.revision).then_some(&o.path))
            .collect();
        if !stale.is_empty() {
            response["stale"] = json!(stale)
        }
        response
    }

    fn revision_conflict(&self, expected: Option<u64>) -> Option<Json> {
        let base = expected.filter(|&base| base != self.revision)?;
        let err = Error::new("E_REVISION", format!("expected revision {base}, active revision {}", self.revision))
            .with_suggestion("inspect the active design (query kind=source for a declaration) before editing or exporting; do not blindly retry");
        Some(json!({"error":err,"base_revision":base}))
    }
}

#[derive(serde::Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct CadPreview {
    #[serde(default)]
    pub(crate) redraw: bool,
    #[serde(default)]
    pub(crate) quick: bool,
    #[serde(default)]
    pub(crate) show_partial: bool,
    #[serde(default)]
    pub(crate) node: Vec<u32>,
    pub(crate) file: PathBuf,
    pub(crate) out: PathBuf,
    pub(crate) sha256: Option<String>,
    #[serde(default)]
    no_overwrite: bool,
    #[serde(default)]
    pub(crate) selection: Vec<String>,
    pub(crate) preview: Option<Box<crate::Preview>>,
    pub(crate) size: usize,
    pub(crate) view: String,
}
impl<B: Backend> Session<B> {
    fn preview_cad(&mut self, mut args: CadPreview) -> Result<Json> {
        if args.show_partial && args.quick {
            return Err(invalid("partial diagnostics require a fine preview"));
        }
        let allow_partial = args.show_partial;
        if ext(&args.out) != "png" || !matches!(ext(&args.file).as_str(), "step" | "stp" | "brep") {
            return Err(invalid(
                "preview requires STEP/STP/BREP input and PNG output",
            ));
        }
        export::validate_targets(&[args.file.clone(), args.out.clone()], None, None)?;
        if args
            .file
            .canonicalize()
            .ok()
            .is_some_and(|src| args.out.canonicalize().ok().as_ref() == Some(&src))
        {
            return Err(invalid("preview output aliases the CAD input"));
        }
        let options = export::Options::new(
            None,
            Some(args.view.clone()),
            args.preview.take(),
            Some(args.size),
            std::slice::from_ref(&args.out),
            false,
            args.no_overwrite,
        )?;
        args.preview = options.preview;
        let out = args.out.clone();
        let no_overwrite = args.no_overwrite;
        let failed = |e: std::io::Error| Error::new("E_EXPORT", e.to_string());
        let tmp = tempfile::Builder::new()
            .suffix(".png")
            .tempfile_in(out.parent().unwrap_or(Path::new(".")))
            .map_err(failed)?
            .into_temp_path();
        args.out = tmp.to_owned();
        let mut report = self
            .backend
            .request(Request::Preview(Box::new(args)))?
            .report()?;
        if report["verified"] != false
            || report["meshed"].as_u64().is_none_or(|n| {
                n == 0 && !(allow_partial && report["partial"].as_u64().is_some_and(|n| n > 0))
            })
        {
            return Err(Response::mismatch());
        }
        publish_file(tmp, &out, no_overwrite).map_err(failed)?;
        report["out"] = json!(out);
        Ok(report)
    }
}
