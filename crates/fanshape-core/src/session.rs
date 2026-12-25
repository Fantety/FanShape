//! Durable transaction boundary. Snapshots contain sources, not native handles.
pub(crate) mod assets;
mod backend;
mod delta;
mod eval;
mod export;
mod history;
mod inspect;
#[cfg(test)]
mod tests;
use crate::acceptance::Clearance;
pub use backend::{Backend, BuildInput, BuildReport, Request, Response};
use fanshape_lang::{Error, RadiusBinding, Result, invalid};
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
    source: Arc<str>,
    checks: Arc<[Clearance]>,
    radii: Arc<[RadiusBinding]>,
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
    outputs: BTreeMap<PathBuf, u64>,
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
fn ext(p: &Path) -> String {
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
            "eval"
                if ["patch", "base_revision"]
                    .iter()
                    .any(|k| arguments.get(*k).is_some_and(Json::is_null)) =>
            {
                Err(invalid(
                    "omit unused patch fields; null is not a patch or revision",
                ))
            }
            "eval" => parse(
                arguments,
                "use code/file, numeric set or patch with base_revision; see topic=parameters",
            )
            .and_then(|a| self.eval(a)),
            "inspect" => {
                let hint = match arguments["query"]["kind"].as_str() {
                    Some("source") => {
                        "supply a local param, let or part name and optional byte offset; see topic=parameters"
                    }
                    Some("export") => "supply file and query.kind=export; see topic=export",
                    Some("reach" | "path") => {
                        "check trajectory, path and clearance fields; see topic=paths"
                    }
                    Some("reference" | "compare") => {
                        "check occurrence ids, file digests and frame fields in topic=reference"
                    }
                    Some("interfaces" | "datums" | "dependencies" | "scene") => {
                        "check definition, name, instance and pagination in topic=scene"
                    }
                    Some("motion") => "check drives, duration, steps and pairs; see topic=motion",
                    Some("sketch") => {
                        "supply name with instance for active projection, or code/file for a draft; see topic=sketches"
                    }
                    Some("structure" | "relations" | "thickness") => {
                        "check allowed fields and limits in topic=structure"
                    }
                    _ => {
                        "check query kind and fields in topic=inspection; omit unused fields, not null"
                    }
                };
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
            .iter()
            .filter_map(|(p, r)| (*r != self.revision).then_some(p))
            .collect();
        if !stale.is_empty() {
            response["stale"] = json!(stale)
        }
        response
    }
}
