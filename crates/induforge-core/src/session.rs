//! Durable transaction boundary. Snapshots contain sources, not native handles.
use crate::{Engine, Kernel};
use induforge_lang::{Error, Params, Result, invalid, set, spec};
use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};
use std::{
    collections::{BTreeMap, VecDeque},
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

#[derive(Serialize, Deserialize, Debug)]
pub enum Request {
    Probe,
    Build(String),
    Sketch {
        source: String,
        name: String,
    },
    External {
        path: PathBuf,
        sha256: Option<String>,
        member: Option<u32>,
        query: Option<Json>,
    },
    Clear,
    Inspect {
        part: Option<String>,
        lint: bool,
        query: Option<Json>,
    },
    Export {
        path: PathBuf,
        part: Option<String>,
        view: String,
        size: usize,
    },
}
pub trait Backend {
    fn request(&mut self, request: Request) -> Result<Json>;
}
impl<K: Kernel> Backend for Engine<K> {
    fn request(&mut self, r: Request) -> Result<Json> {
        match r {
            Request::Probe => self.probe(),
            Request::Build(s) => self.rebuild(s),
            Request::Sketch { source, name } => {
                crate::sketch::inspect(&self.kernel, &source, &name)
            }
            Request::External {
                path,
                sha256,
                member,
                query,
            } => crate::external::inspect(
                &self.kernel,
                &path,
                sha256.as_deref(),
                member,
                query.as_ref(),
            ),
            Request::Clear => {
                self.parts.clear();
                Ok(json!({}))
            }
            Request::Inspect { part, lint, query } => {
                self.inspect(part.as_deref(), lint, query.as_ref())
            }
            Request::Export {
                path,
                part,
                view,
                size,
            } => self.export(&path, part.as_deref(), &view, size),
        }
    }
}
#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Args {
    code: Option<String>,
    file: Option<PathBuf>,
    sha256: Option<String>,
    member: Option<u32>,
    set: Option<Params>,
    out: Vec<PathBuf>,
    paths: Vec<PathBuf>,
    part: Option<String>,
    view: Option<String>,
    size: Option<usize>,
    topic: Option<String>,
    query: Option<Json>,
    lint: bool,
    action: Option<String>,
    tag: Option<String>,
}
#[derive(Clone)]
struct Snapshot {
    source: Arc<str>,
    origin: Option<PathBuf>,
}
pub struct Session<B> {
    backend: B,
    current: Option<Snapshot>,
    history: VecDeque<Option<Snapshot>>,
    tags: BTreeMap<String, Snapshot>,
    revision: u64,
    outputs: BTreeMap<PathBuf, u64>,
    summary: Json,
}
fn export_error(e: impl ToString) -> Error {
    Error::new("E_EXPORT", e.to_string())
}
fn ext(p: &Path) -> String {
    p.extension()
        .and_then(|x| x.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}
fn load_source(p: &Path) -> Result<(String, Option<PathBuf>)> {
    if ext(p) != "iforge" {
        return Err(invalid("expected .iforge file"));
    }
    let p = p.canonicalize().map_err(|e| invalid(e.to_string()))?;
    if fs::metadata(&p).map_err(|e| invalid(e.to_string()))?.len() > 1048576 {
        return Err(invalid("source larger than 1 MiB"));
    }
    Ok((
        fs::read_to_string(&p).map_err(|e| invalid(e.to_string()))?,
        Some(p),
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
            summary: Json::Null,
        }
    }
    pub fn call(&mut self, name: &str, arguments: Json) -> Json {
        let old = self.revision;
        let allowed: &[&str] = match name {
            "eval" => &["code", "file", "set", "out", "view", "size", "part"],
            "inspect" => &["part", "query", "lint", "topic", "file", "member", "sha256"],
            "tx" => &["action", "tag"],
            "export" => &["paths", "part", "view", "size"],
            _ => &[],
        };
        let extra = arguments
            .as_object()
            .and_then(|o| o.keys().find(|k| !allowed.contains(&k.as_str())))
            .cloned();
        let mut response = match serde_json::from_value(arguments)
            .map_err(|e| invalid(e.to_string()))
            .and_then(|a| match extra {
                Some(field) => Err(invalid(format!("unexpected argument {field} for {name}"))),
                None => self.execute(name, a),
            }) {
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
    fn remember(&mut self) {
        if self.history.len() == 32 {
            self.history.pop_front();
        }
        self.history.push_back(self.current.clone());
    }
    fn execute(&mut self, name: &str, a: Args) -> Result<Json> {
        if a.out.len() > 16 || a.paths.len() > 16 {
            return Err(invalid("at most 16 outputs per request"));
        }
        if a.size.is_some_and(|s| !(128..=2048).contains(&s))
            || a.view.as_deref().is_some_and(|v| {
                !matches!(
                    v,
                    "quad" | "front" | "back" | "left" | "right" | "top" | "iso"
                )
            })
        {
            return Err(invalid("expected PNG size 128..2048 and a supported view"));
        }
        match name {
            "eval" => {
                let (mut src, origin) = match (&a.code, &a.file) {
                    (Some(_), Some(_)) => {
                        return Err(invalid("code and file are mutually exclusive"));
                    }
                    (Some(code), None) => (code.clone(), None),
                    (None, Some(p)) => load_source(p)?,
                    (None, None) => {
                        let cur = self
                            .current
                            .as_ref()
                            .ok_or_else(|| invalid("no active design"))?;
                        if a.set.as_ref().is_none_or(|m| m.is_empty()) {
                            return Err(invalid("provide code, file or set"));
                        }
                        (cur.source.to_string(), cur.origin.clone())
                    }
                };
                if src.len() > 1024 * 1024 {
                    return Err(invalid("source larger than 1 MiB"));
                }
                if let Some(changes) = a.set.as_ref().filter(|m| !m.is_empty()) {
                    src = set(&src, changes)?
                }
                let next = self.backend.request(Request::Build(src.clone()))?;
                self.remember();
                self.revision += 1;
                self.current = Some(Snapshot {
                    source: src.into(),
                    origin,
                });
                let old = std::mem::replace(&mut self.summary, next.clone());
                let mut reply = next;
                if a.code.is_none() && a.file.is_none() {
                    let mut params = json!({});
                    let mut parts = json!({});
                    for (k, v) in self.summary["params"].as_object().unwrap() {
                        if old["params"][k] != *v {
                            params[k] = json!([old["params"][k], v]);
                        }
                    }
                    for n in self.summary["rebuilt"].as_array().unwrap() {
                        let n = n.as_str().unwrap();
                        let cur = &self.summary["parts"][n];
                        let prev = &old["parts"][n];
                        parts[n] = json!({"size":cur["size"],"volume":cur["volume"],"previous_volume":prev["volume"]});
                    }
                    reply = json!({"valid":true,"changed":params,"parts":parts,"validation":self.summary["validation"],"reused_features":self.summary["reused_features"]});
                }
                self.outputs(&mut reply, &a.out, &a);
                Ok(reply)
            }
            "inspect" => {
                if let Some(path) = a.file {
                    if a.part.is_some()
                        || a.topic.is_some()
                        || a.lint
                        || a.query.as_ref().is_some_and(|q| {
                            !matches!(
                                q["kind"].as_str().or_else(|| q.as_str()),
                                Some("section" | "edges" | "faces")
                            )
                        })
                    {
                        return Err(invalid(
                            "external inspection accepts member, sha256 and faces/edges/section query only",
                        ));
                    }
                    return self.backend.request(Request::External {
                        path,
                        sha256: a.sha256,
                        member: a.member,
                        query: a.query,
                    });
                }
                if a.sha256.is_some() || a.member.is_some() {
                    return Err(invalid("member and sha256 require an external file"));
                }
                if let Some(t) = a.topic {
                    if a.query.is_some() || a.lint || a.part.is_some() {
                        return Err(invalid("use topic alone"));
                    }
                    return Ok(
                        json!({"spec":spec(&t).ok_or_else(||invalid("unknown spec topic"))?}),
                    );
                }
                if let Some(q) = a.query.as_ref().filter(|q| q["kind"] == "sketch") {
                    if a.lint
                        || a.part.is_some()
                        || q.as_object()
                            .unwrap()
                            .keys()
                            .any(|k| !matches!(k.as_str(), "kind" | "name" | "code" | "file"))
                    {
                        return Err(invalid(
                            "use sketch query with name and optional code or file",
                        ));
                    }
                    let name = q["name"]
                        .as_str()
                        .ok_or_else(|| invalid("expected sketch name"))?
                        .to_owned();
                    let source = match (q.get("code"), q.get("file")) {
                        (Some(Json::String(s)), None) => s.clone(),
                        (None, Some(Json::String(path))) => load_source(Path::new(path))?.0,
                        (None, None) => self
                            .current
                            .as_ref()
                            .ok_or_else(|| invalid("no active design, supply code or file"))?
                            .source
                            .to_string(),
                        _ => return Err(invalid("expected either code or file")),
                    };
                    if source.len() > 1048576 {
                        return Err(invalid("source larger than 1 MiB"));
                    }
                    return self.backend.request(Request::Sketch { source, name });
                }
                if self.current.is_none() {
                    return Err(invalid("no active design"));
                }
                let mut r = self.backend.request(Request::Inspect {
                    part: a.part,
                    lint: a.lint,
                    query: a.query,
                })?;
                r["params"] = self.summary["params"].clone();
                Ok(r)
            }
            "export" => {
                if a.paths.is_empty() {
                    return Err(invalid("paths must not be empty"));
                }
                let mut reply = json!({});
                self.outputs(&mut reply, &a.paths, &a);
                Ok(reply)
            }
            "tx" => {
                let action = a.action.as_deref().unwrap_or("");
                let tag = || {
                    a.tag
                        .as_ref()
                        .filter(|t| !t.is_empty())
                        .ok_or_else(|| invalid("expected tag"))
                };
                let target = match action {
                    "checkpoint" => {
                        let t = tag()?;
                        if t.len() > 128 || (self.tags.len() >= 64 && !self.tags.contains_key(t)) {
                            return Err(invalid("maximum 64 checkpoints, 128 bytes per tag"));
                        }
                        self.tags.insert(
                            t.clone(),
                            self.current
                                .clone()
                                .ok_or_else(|| invalid("no active design"))?,
                        );
                        return Ok(json!({"checkpoint":t}));
                    }
                    "rollback" => Some(
                        self.tags
                            .get(tag()?)
                            .ok_or_else(|| invalid("unknown checkpoint"))?
                            .clone(),
                    ),
                    "undo" => self
                        .history
                        .back()
                        .ok_or_else(|| invalid("undo stack empty"))?
                        .clone(),
                    "reset" => None,
                    _ => return Err(invalid("unknown tx action")),
                };
                self.summary = self.backend.request(match &target {
                    Some(s) => Request::Build(s.source.to_string()),
                    None => Request::Clear,
                })?;
                match action {
                    "undo" => {
                        self.history.pop_back();
                    }
                    "reset" => {
                        self.outputs.clear();
                        self.tags.clear();
                        self.history.clear();
                    }
                    _ => self.remember(),
                };
                self.current = target;
                self.revision += 1;
                Ok(json!({"action":action,"active":self.current.is_some()}))
            }
            _ => Err(invalid("unknown tool")),
        }
    }
    fn outputs(&mut self, r: &mut Json, paths: &[PathBuf], a: &Args) {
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
    fn write(&mut self, path: &Path, a: &Args) -> Result<()> {
        let cur = self
            .current
            .as_ref()
            .ok_or_else(|| invalid("no active design"))?;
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
            self.backend.request(Request::Export {
                path: tmp.to_path_buf(),
                part: a.part.clone(),
                view: a.view.clone().unwrap_or_else(|| "quad".into()),
                size: a.size.unwrap_or(1024),
            })?;
        }
        if tmp.metadata().map_err(export_error)?.len() == 0 {
            return Err(export_error("empty output"));
        }
        tmp.persist(path).map_err(export_error)?;
        Ok(())
    }
}
