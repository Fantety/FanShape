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
mod trial;
pub use input::parse_json;
#[cfg(test)]
mod tests;
pub mod text;
pub use crate::acceptance::inspection::PairReadings;
pub use backend::{Backend, BuildReport, ExportReport, Request, Response};
pub(crate) use build::Rules;
pub use build::{AssetDetails, BuildInput, BuildMode, BuildRequest, TrialEvidence};
pub(crate) use export::publish_file;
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
const MAX_SOURCE: usize = 1024 * 1024;
fn check_source(text: &str) -> Result<()> {
    if text.len() > MAX_SOURCE {
        return Err(invalid("source larger than 1 MiB"));
    }
    Ok(())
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
    if fs::metadata(&p).map_err(|e| invalid(e.to_string()))?.len() > MAX_SOURCE as u64 {
        return Err(invalid("source larger than 1 MiB"));
    }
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
