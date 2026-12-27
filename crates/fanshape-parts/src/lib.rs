//! Local library discovery. Catalogs are for finding candidates, never for resolving
//! an asset during a design build. Only explicit CLI operations mutate the store.
mod catalog;
mod search;
mod store;

pub use search::Filter;
pub use store::{Change, Store, home as user_home};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Component, Path, PathBuf},
};

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Clone, Serialize, Deserialize)]
pub struct Library {
    pub id: String,
    name: String,
    root: PathBuf,
    index: Option<String>,
    adapter: String,
    priority: i32,
    enabled: bool,
    entries: usize,
    snapshot: String,
    stamp: Option<(u64, u64)>,
}

fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn utf8(path: &Path) -> Result<&str> {
    path.to_str()
        .ok_or_else(|| format!("non-UTF-8 path: {}", path.display()).into())
}

// Treat index paths as portable, untrusted data, even when the index is local.
fn relative(s: &str) -> Result<String> {
    let s = s.replace('\\', "/");
    let path = Path::new(&s);
    if s.is_empty()
        || s.contains([':', '\0'])
        || path
            .components()
            .any(|c| !matches!(c, Component::Normal(_)))
    {
        return Err(format!("expected a relative path under the registered root: {s:?}").into());
    }
    Ok(path
        .iter()
        .map(|v| v.to_str().unwrap())
        .collect::<Vec<_>>()
        .join("/"))
}

fn linked(m: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if m.file_attributes() & 0x400 != 0 {
            return true;
        } // includes junctions
    }
    m.is_symlink()
}

/// Enforce the same boundary at use time as at registration (including replaced roots).
fn inside(root: &Path, rel: &str, directory: bool) -> Result<PathBuf> {
    let rel = relative(rel)?;
    let path = root.join(&rel);
    let resolved = path.canonicalize()?;
    if !resolved.starts_with(root)
        || resolved == root
        || (if directory {
            !resolved.is_dir()
        } else {
            !resolved.is_file()
        })
    {
        return Err(format!("not a valid library entry: {rel}").into());
    }
    utf8(&resolved)?;
    Ok(resolved)
}
