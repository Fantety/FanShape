use crate::{
    Library, Result,
    catalog::{Part, format},
    digest, inside, utf8,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    env, fs,
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

#[derive(Serialize, Deserialize)]
struct Registry {
    schema_version: u32,
    libraries: Vec<Library>,
}

pub struct Store {
    home: PathBuf,
    pub(super) libraries: Vec<Library>,
}

pub enum Change {
    Add {
        path: PathBuf,
        id: Option<String>,
        name: Option<String>,
        priority: i32,
    },
    Refresh(String),
    Relocate(String, PathBuf),
    Enable(String, bool),
    Priority(String, i32),
    Remove(String),
}

pub fn home() -> Result<PathBuf> {
    let env = |key| {
        env::var_os(key)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    let location = env("FANSHAPE_HOME")
        .or_else(|| {
            if cfg!(windows) {
                env("LOCALAPPDATA").map(|p| p.join("FanShape"))
            } else if cfg!(target_os = "macos") {
                env("HOME").map(|p| p.join("Library/Application Support/FanShape"))
            } else {
                env("XDG_CONFIG_HOME")
                    .or_else(|| env("HOME").map(|p| p.join(".config")))
                    .map(|p| p.join("fanshape"))
            }
        })
        .ok_or("no user config directory; set FANSHAPE_HOME to an absolute path")?;
    if !location.is_absolute() {
        return Err("FanShape home must be absolute".into());
    }
    utf8(&location)?;
    Ok(location)
}

fn save(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut tmp = tempfile::NamedTempFile::new_in(path.parent().ok_or("missing parent")?)?;
    tmp.write_all(bytes)?;
    tmp.as_file().sync_all()?;
    tmp.persist(path)?;
    Ok(())
}

fn source(path: &Path) -> Result<(PathBuf, Option<String>)> {
    let path = path
        .canonicalize()
        .map_err(|e| format!("{}: {e}", path.display()))?;
    utf8(&path)?;
    if path.is_dir() {
        let index = ["index.jsonl", "index.csv", "catalog/parts.json"]
            .into_iter()
            .find(|n| path.join(n).is_file())
            .map(str::to_owned);
        Ok((path, index))
    } else if path.ends_with("catalog/parts.json") && path.is_file() {
        Ok((
            path.parent().unwrap().parent().unwrap().to_owned(),
            Some("catalog/parts.json".into()),
        ))
    } else if path.is_file() && matches!(format(&path).as_str(), "JSONL" | "CSV") {
        Ok((
            path.parent().unwrap().to_owned(),
            Some(utf8(Path::new(path.file_name().unwrap()))?.into()),
        ))
    } else {
        Err("supply a directory, UTF-8 .jsonl/.csv index or step.parts catalog/parts.json".into())
    }
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 80
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
        && !id.starts_with('-')
}

impl Library {
    fn stamp(&self) -> Option<(u64, u64)> {
        let index = self.index.as_ref()?;
        let m = inside(&self.root, index, false).ok()?.metadata().ok()?;
        Some((
            m.len(),
            m.modified()
                .ok()?
                .duration_since(UNIX_EPOCH)
                .ok()?
                .as_nanos() as u64,
        ))
    }

    pub(super) fn status(&self) -> &'static str {
        if !self.enabled {
            "disabled"
        } else if !self.root.is_dir() {
            "offline"
        } else if self.index.is_some() && (self.stamp.is_none() || self.stamp() != self.stamp) {
            "stale"
        } else {
            "ready"
        }
    }

    fn describe(&self) -> Value {
        json!({"id":self.id,"name":self.name,"root":self.root,"index":self.index,"adapter":self.adapter,
            "entries":self.entries,"enabled":self.enabled,"priority":self.priority,"status":self.status()})
    }
}

impl Store {
    pub fn open() -> Result<Self> {
        let home = home()?;
        let path = home.join("libraries.json");
        let libraries = match fs::read(&path) {
            Err(e) if e.kind() == ErrorKind::NotFound => vec![],
            Err(e) => return Err(e.into()),
            Ok(bytes) => {
                let registry: Registry = serde_json::from_slice(&bytes)
                    .map_err(|e| format!("{}: {e}", path.display()))?;
                if registry.schema_version != 1 {
                    return Err("unsupported libraries.json version".into());
                }
                let mut ids = std::collections::BTreeSet::new();
                for lib in &registry.libraries {
                    if !valid_id(&lib.id)
                        || !ids.insert(&lib.id)
                        || !lib.root.is_absolute()
                        || lib.snapshot.len() != 64
                        || !lib.snapshot.bytes().all(|b| b.is_ascii_hexdigit())
                    {
                        return Err("invalid library registration".into());
                    }
                }
                registry.libraries
            }
        };
        Ok(Self { home, libraries })
    }

    pub(super) fn library(&self, id: &str) -> Result<&Library> {
        self.libraries
            .iter()
            .find(|l| l.id == id)
            .ok_or_else(|| format!("unknown library: {id}").into())
    }

    // Doctor must not touch a disconnected share or enumerate private filesystem paths.
    pub fn summary(&self) -> Value {
        let libraries: Vec<_> = self
            .libraries
            .iter()
            .map(|l| json!({"id":l.id,"name":l.name,"enabled":l.enabled,"entries":l.entries}))
            .collect();
        let enabled = self.libraries.iter().filter(|l| l.enabled).count();
        let (status, suggestion) = if libraries.is_empty() {
            (
                "unregistered",
                "No libraries registered. Use an explicit file or ask before library add.",
            )
        } else if enabled == 0 {
            (
                "disabled",
                "All libraries disabled. Request permission before library enable.",
            )
        } else {
            (
                "configured",
                "Run parts search to check live coverage; doctor does not probe remote paths.",
            )
        };
        json!({"registered":libraries.len(),"enabled":enabled,"libraries":libraries,"status":status,"suggestion":suggestion})
    }

    pub fn list(&self) -> Value {
        json!({"home":self.home,"libraries":self.libraries.iter().map(Library::describe).collect::<Vec<_>>()})
    }

    pub fn info(&self, id: &str, check: bool) -> Result<Value> {
        let lib = self.library(id)?;
        let mut result = lib.describe();
        if check {
            result["check"] = lib.audit(&self.load(lib)?);
        }
        Ok(result)
    }

    fn snapshot(&self, key: &str) -> PathBuf {
        self.home.join("indexes").join(format!("{key}.json"))
    }

    pub(super) fn load(&self, lib: &Library) -> Result<Vec<Part>> {
        let bytes = fs::read(self.snapshot(&lib.snapshot))
            .map_err(|e| format!("refresh {}: {e}", lib.id))?;
        if digest(&bytes) != lib.snapshot {
            return Err(format!("index damaged; refresh {}", lib.id).into());
        }
        Ok(serde_json::from_slice(&bytes)?)
    }

    // Single writer; publish immutable snapshots before atomically replacing the small registry.
    pub fn change(change: Change) -> Result<Value> {
        let home = home()?;
        let new_source = match &change {
            Change::Add { path, .. } | Change::Relocate(_, path) => Some(source(path)?),
            _ => None,
        };
        if let Some((root, _)) = &new_source {
            let ancestor = home
                .ancestors()
                .find(|p| p.exists())
                .ok_or("invalid config path")?;
            if ancestor.canonicalize()?.starts_with(root) {
                return Err("keep FANSHAPE_HOME outside the library".into());
            }
        }
        fs::create_dir_all(&home)?;
        let lock = fs::File::options()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(home.join("libraries.lock"))?;
        lock.lock()?;
        let mut store = Self::open()?;
        let mut rescan = false;
        let mut remove = false;
        let mut lib = match change {
            Change::Add {
                id, name, priority, ..
            } => {
                let (root, index) = new_source.unwrap();
                if let Some(l) = store.libraries.iter().find(|l| l.root == root) {
                    if l.index != index || id.as_ref().is_some_and(|i| i != &l.id) {
                        return Err(format!("root already registered as {}", l.id).into());
                    }
                    return Ok(json!({"changed":false,"library":l.describe()}));
                }
                let name = name.unwrap_or_else(|| {
                    root.file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .replace(['_', '-'], " ")
                });
                let id = id.unwrap_or_else(|| {
                    let slug = name
                        .split(|c: char| !c.is_ascii_alphanumeric())
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                        .join("-")
                        .to_ascii_lowercase();
                    if valid_id(&slug) && store.library(&slug).is_err() {
                        slug
                    } else {
                        format!("lib-{}", &digest(root.as_os_str().as_encoded_bytes())[..12])
                    }
                });
                if !valid_id(&id) || store.library(&id).is_ok() {
                    return Err("use a unique --id (1..80 ASCII letters, digits, _ or -)".into());
                }
                rescan = true;
                Library {
                    id,
                    name,
                    root,
                    index,
                    adapter: String::new(),
                    priority,
                    enabled: true,
                    entries: 0,
                    snapshot: String::new(),
                    stamp: None,
                }
            }
            Change::Refresh(id) => {
                rescan = true;
                store.library(&id)?.clone()
            }
            Change::Relocate(id, _) => {
                let mut lib = store.library(&id)?.clone();
                let (root, index) = new_source.unwrap();
                if store.libraries.iter().any(|l| l.root == root && l.id != id) {
                    return Err("target root already registered".into());
                }
                lib.root = root;
                lib.index = index;
                rescan = true;
                lib
            }
            Change::Enable(id, enabled) => Library {
                enabled,
                ..store.library(&id)?.clone()
            },
            Change::Priority(id, priority) => Library {
                priority,
                ..store.library(&id)?.clone()
            },
            Change::Remove(id) => {
                remove = true;
                store.library(&id)?.clone()
            }
        };
        let old = lib.snapshot.clone();
        if rescan {
            if lib.root.canonicalize()? != lib.root {
                return Err("root changed; use library relocate".into());
            }
            lib.adapter = match lib.index.as_deref() {
                Some("catalog/parts.json") => "step.parts".into(),
                Some(i) => format(Path::new(i)).to_ascii_lowercase(),
                None => "folder".into(),
            };
            lib.stamp = lib.stamp();
            let entries = lib.scan()?;
            if lib.stamp() != lib.stamp {
                return Err("index changed while reading; retry".into());
            }
            let bytes = serde_json::to_vec(&entries)?;
            lib.snapshot = digest(&bytes);
            lib.entries = entries.len();
            fs::create_dir_all(home.join("indexes"))?;
            save(&store.snapshot(&lib.snapshot), &bytes)?;
        }
        store.libraries.retain(|l| l.id != lib.id);
        if !remove {
            store.libraries.push(lib.clone());
        }
        store
            .libraries
            .sort_by(|a, b| b.priority.cmp(&a.priority).then(a.id.cmp(&b.id)));
        let registry = Registry {
            schema_version: 1,
            libraries: std::mem::take(&mut store.libraries),
        };
        save(
            &home.join("libraries.json"),
            &serde_json::to_vec_pretty(&registry)?,
        )?;
        if !old.is_empty() && !registry.libraries.iter().any(|l| l.snapshot == old) {
            let _ = fs::remove_file(store.snapshot(&old));
        }
        Ok(json!({"changed":true,"removed":remove,"library":lib.describe()}))
    }
}
