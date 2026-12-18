//! Durable transaction boundary. Snapshots contain sources, not native handles.
mod backend;
mod eval;
mod export;
mod history;
mod inspect;
#[cfg(test)]
mod tests;
pub use backend::{Backend, BuildReport, Request, Response};
use induforge_lang::{Error, Result, invalid};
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
struct Snapshot {
    source: Arc<str>,
    origin: Option<PathBuf>,
}
pub struct Session<B> {
    backend: B,
    current: Option<Active>,
    history: VecDeque<Option<Snapshot>>,
    tags: BTreeMap<String, Snapshot>,
    revision: u64,
    outputs: BTreeMap<PathBuf, u64>,
}

fn no_design() -> Error {
    invalid("no active design")
}
const MAX_SOURCE: usize = 1024 * 1024;
fn check_source(text: &str) -> Result<()> {
    if text.len() > MAX_SOURCE {
        return Err(invalid("source larger than 1 MiB"));
    }
    Ok(())
}
fn parse<T: serde::de::DeserializeOwned>(args: Json) -> Result<T> {
    if !args.is_object() {
        return Err(invalid("expected an argument object"));
    }
    serde_json::from_value(args).map_err(|e| invalid(e.to_string()))
}
fn ext(p: &Path) -> String {
    p.extension()
        .and_then(|x| x.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}
fn load_source(p: &Path) -> Result<(String, PathBuf)> {
    if ext(p) != "iforge" {
        return Err(invalid("expected .iforge file"));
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
            "eval" => parse(arguments).and_then(|a| self.eval(a)),
            "inspect" => parse(arguments).and_then(|a| self.inspect(a)),
            "tx" => parse(arguments).and_then(|a| self.transaction(a)),
            "export" => parse(arguments).and_then(|a| self.export(a)),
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
