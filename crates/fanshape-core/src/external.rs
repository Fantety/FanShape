//! External files are inspection inputs only, never active design dependencies.
use crate::{ValidatedSolid, query};
use fanshape_kernel::{Format, Kernel, Op, ShapeSummary, ValidationReport};
use fanshape_lang::{Error, Result, invalid};
use serde::Serialize;
use serde_json::{Value as Json, json};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{Read, Write},
    path::Path,
};

fn asset_error(e: impl ToString) -> Error {
    Error::new("E_ASSET", e.to_string())
}

/// Hash the actual bytes supplied to the native reader, not a second open of
/// the user path. Copy in bounded chunks to an isolated, fixed-name file.
fn snapshot(path: &Path, copy: &Path) -> Result<(String, u64)> {
    const LIMIT: u64 = 64 * 1024 * 1024;
    let mut input = File::open(path).map_err(asset_error)?;
    let metadata = input.metadata().map_err(asset_error)?;
    if !metadata.is_file() || metadata.len() > LIMIT {
        return Err(asset_error("expected a regular CAD file up to 64 MiB"));
    }
    let mut output = File::create_new(copy).map_err(asset_error)?;
    let mut hash = Sha256::new();
    let mut bytes = 0;
    let mut buf = [0u8; 16384];
    loop {
        let n = input.read(&mut buf).map_err(asset_error)?;
        if n == 0 {
            break;
        }
        bytes += n as u64;
        if bytes > LIMIT {
            return Err(asset_error("file exceeds 64 MiB"));
        }
        hash.update(&buf[..n]);
        output.write_all(&buf[..n]).map_err(asset_error)?;
    }
    if bytes == 0 || bytes != metadata.len() {
        return Err(asset_error("empty or changing CAD file"));
    }
    Ok((format!("{:x}", hash.finalize()), bytes))
}

#[derive(Serialize)]
struct Asset {
    sha256: String,
    bytes: u64,
    format: &'static str,
    units: &'static str,
    solids: u32,
}
#[derive(Serialize)]
struct Member {
    member: u32,
    summary: ShapeSummary,
    validation: ValidationReport,
}
#[derive(Serialize)]
struct ExternalReport {
    asset: Asset,
    members: Vec<Member>,
    #[serde(flatten)]
    geometry: Option<query::ShapeReport>,
}

pub(super) fn inspect<K: Kernel>(
    k: &K,
    path: &Path,
    expected: Option<&str>,
    member: Option<u32>,
    mut q: Option<query::Query>,
) -> Result<Json> {
    let (format, ext) = match path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
        .as_str()
    {
        "step" | "stp" => (Format::Step, "step"),
        "brep" => (Format::Brep, "brep"),
        _ => return Err(
            invalid("external inspection requires STEP or BREP").with_suggestion(
                "use eval file for .iforge or query.file for a sketch draft; see topic=inspection",
            ),
        ),
    };
    if expected.is_some_and(|s| s.len() != 64 || !s.bytes().all(|b| b.is_ascii_hexdigit())) {
        return Err(invalid("expected 64 hex digits for sha256"));
    }
    let dir = tempfile::tempdir().map_err(asset_error)?;
    let copy = dir.path().join(format!("model.{ext}"));
    let (digest, bytes) = snapshot(path, &copy)?;
    if expected.is_some_and(|s| !s.eq_ignore_ascii_case(&digest)) {
        return Err(Error::new(
            "E_ASSET_CHANGED",
            format!("SHA-256 mismatch; actual {digest}"),
        ));
    }
    let shape = k.read(&copy, format).map_err(asset_error)?;
    // Validate the aggregate topology first (no stray shells), but perform
    // deep checks per solid: separate members are allowed to touch.
    let count = k.analyze(&shape, false).map_err(asset_error)?.solids;
    if !(1..=256).contains(&count) {
        return Err(asset_error("expected 1..256 solids"));
    }
    let range = match member {
        Some(i) if i > 0 && i <= count => i..=i,
        Some(_) => return Err(invalid(format!("member must be in 1..={count}"))),
        None if q.is_some() && count > 1 => {
            return Err(Error::selection(
                "members",
                count as usize,
                (1..=count).map(|i| i.to_string()),
                "inspect the file without query, then specify a 1-based member",
            ));
        }
        None => 1..=count,
    };
    let mut report = ExternalReport {
        asset: Asset {
            sha256: digest,
            bytes,
            format: ext,
            units: "mm",
            solids: count,
        },
        members: Vec::new(),
        geometry: None,
    };
    for i in range {
        let s = k
            .make(&Op::Member(i - 1), &[&shape], 0)
            .map_err(asset_error)?;
        let checked =
            ValidatedSolid::check(k, s, 0).map_err(|e| e.at(0, &format!("member {i}")))?;
        report.members.push(Member {
            member: i,
            summary: checked.summary().clone(),
            validation: checked.report().clone(),
        });
        if let Some(q) = q.take() {
            // With a query, the selection above guarantees exactly one member.
            report.geometry = Some(match q {
                query::Query::Features { .. }
                | query::Query::Adjacency { .. }
                | query::Query::Structure { .. }
                | query::Query::Relations { .. }
                | query::Query::Thickness { .. } => {
                    query::ShapeReport::Analysis(crate::analysis::Cache::default().query(
                        k,
                        &checked,
                        q,
                        &format!("member/{i}"),
                    )?)
                }
                _ => query::shape(k, checked.shape(), q)?,
            });
        }
    }
    Ok(json!(report))
}
