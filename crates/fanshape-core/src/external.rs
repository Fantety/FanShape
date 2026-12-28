//! Shared immutable file snapshots and occurrence-level CAD verification.
mod catalog;
mod parallel;
use crate::performance;
use crate::session::{IsolatedTask, task_runner};
mod preview;
pub(crate) use preview::{DisplayBlocks, preview};
mod cache;
mod delivery;
mod tree;
use crate::{ValidatedSolid, query};
use fanshape_kernel::{
    Format, Kernel, Op, ReferenceFile, ReferenceMember, ShapeSummary, ValidationReport,
};
use fanshape_lang::{Error, Result, invalid};
use serde::Serialize;
use serde_json::{Value as Json, json};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::File,
    io::{Read, Write},
    path::{Path, PathBuf},
};

const MIB: u64 = 1024 * 1024;

/// Optional evidence only for formats and sizes that can be read back.
pub(crate) fn delivery_digest(path: &Path) -> Option<String> {
    snapshot(
        path,
        None,
        fanshape_lang::ResourceBudget::current().file_bytes(),
        None,
    )
    .ok()
    .map(|(hash, _)| hash)
}

pub(crate) fn asset_error(e: impl ToString) -> Error {
    Error::new("E_ASSET", e.to_string())
}

#[derive(Default, Serialize)]
pub(crate) struct ReadStats {
    files: usize,
    bytes: u64,
    read_ms: f64,
    digest_ms: f64,
}

/// Hash the actual bytes supplied to the native reader, not a second open of
/// the user path. Copy in bounded chunks to an isolated, fixed-name file.
fn snapshot(
    path: &Path,
    copy: Option<&Path>,
    limit: u64,
    mut stats: Option<&mut ReadStats>,
) -> Result<(String, u64)> {
    let _total = crate::performance::span("snapshot_ms");
    let mut input = File::open(path).map_err(asset_error)?;
    let metadata = input.metadata().map_err(asset_error)?;
    if !metadata.is_file() || metadata.len() > limit {
        return Err(asset_error(format!(
            "expected a regular CAD file up to {} MiB",
            limit / MIB
        )));
    }
    let mut output = copy
        .map(File::create_new)
        .transpose()
        .map_err(asset_error)?;
    let mut hash = Sha256::new();
    let mut bytes = 0;
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let timer = crate::Timer::start(stats.is_some());
        let read_timer = crate::performance::span("file_read_ms");
        let n = input.read(&mut buf).map_err(asset_error)?;
        drop(read_timer);
        if let Some(s) = stats.as_deref_mut() {
            s.read_ms += timer.ms();
        }
        if n == 0 {
            break;
        }
        bytes += n as u64;
        if bytes > limit {
            return Err(asset_error(format!("file exceeds {} MiB", limit / MIB)));
        }
        let timer = crate::Timer::start(stats.is_some());
        {
            let _t = crate::performance::span("digest_ms");
            hash.update(&buf[..n]);
        }
        if let Some(s) = stats.as_deref_mut() {
            s.digest_ms += timer.ms();
        }
        if let Some(f) = &mut output {
            let _t = crate::performance::span("copy_ms");
            f.write_all(&buf[..n]).map_err(asset_error)?;
        }
    }
    if bytes != metadata.len() {
        return Err(asset_error("changing CAD file"));
    }
    let timer = crate::Timer::start(stats.is_some());
    let digest = format!("{:x}", hash.finalize());
    if let Some(s) = stats {
        s.files += 1;
        s.bytes += bytes;
        s.digest_ms += timer.ms();
    }
    crate::performance::add("source_bytes", bytes as f64);
    Ok((digest, bytes))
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

pub(crate) struct Snapshot {
    _dir: tempfile::TempDir,
    pub copy: PathBuf,
    pub digest: String,
    pub bytes: u64,
    ext: &'static str,
}
fn open(path: &Path, expected: Option<&str>, limit: u64) -> Result<(Snapshot, Format)> {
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
    let file = pinned_copy(path, expected, limit, ext)?;
    if file.bytes == 0 {
        return Err(asset_error("empty CAD file"));
    }
    Ok((file, format))
}

pub(crate) fn pinned_copy(
    path: &Path,
    expected: Option<&str>,
    limit: u64,
    ext: &'static str,
) -> Result<Snapshot> {
    pinned_copy_profile(path, expected, limit, ext, None)
}

pub(crate) fn pinned_copy_profile(
    path: &Path,
    expected: Option<&str>,
    limit: u64,
    ext: &'static str,
    stats: Option<&mut ReadStats>,
) -> Result<Snapshot> {
    if expected.is_some_and(|s| s.len() != 64 || !s.bytes().all(|b| b.is_ascii_hexdigit())) {
        return Err(invalid("expected 64 hex digits for sha256"));
    }
    let dir = tempfile::tempdir().map_err(asset_error)?;
    let copy = dir.path().join(format!("model.{ext}"));
    let (digest, bytes) = snapshot(path, Some(&copy), limit, stats)?;
    if expected.is_some_and(|s| !s.eq_ignore_ascii_case(&digest)) {
        return Err(Error::new(
            "E_ASSET_CHANGED",
            format!("SHA-256 mismatch; actual {digest}"),
        ));
    }
    Ok(Snapshot {
        _dir: dir,
        copy,
        digest,
        bytes,
        ext,
    })
}

pub(super) fn inspect<K: Kernel>(
    engine: &crate::Engine<K>,
    path: &Path,
    expected: Option<&str>,
    member: Option<u32>,
    mut q: Option<query::Query>,
    member_timeout_ms: Option<u64>,
) -> Result<Json> {
    if let Some(query::Query::Export(request)) = q {
        if member.is_some() {
            return Err(invalid("export checks do not use the strict member filter"));
        }
        return delivery::check(engine, path, expected, request);
    }
    let k = engine.kernel.as_ref();
    if let Some(query::Query::Tree {}) = q {
        if member.is_some() {
            return Err(invalid("tree uses source paths, not member numbers"));
        }
        let (file, format) = open(
            path,
            expected,
            fanshape_lang::ResourceBudget::current().file_bytes(),
        )?;
        return tree::inspect(k, &file, format);
    }
    if let Some(query::Query::Node {
        path: node,
        reference,
    }) = q
    {
        if member.is_some() || node.is_empty() {
            return Err(invalid("node needs a nonempty source path, not --member"));
        }
        let (file, format) = open(
            path,
            expected,
            fanshape_lang::ResourceBudget::current().file_bytes(),
        )?;
        let mut catalog = Catalog::browse(k, &file, format, &node)?;
        return node_page(k, path, &mut catalog, reference, member_timeout_ms);
    }
    if let Some(query::Query::Batch { queries }) = q {
        if member.is_some() || !(1..=64).contains(&queries.len()) {
            return Err(invalid(
                "batch expects 1..64 tree, node or reference queries, without --member",
            ));
        }
        let (file, format) = open(
            path,
            expected,
            fanshape_lang::ResourceBudget::current().file_bytes(),
        )?;
        return batch(k, path, &file, format, queries, member_timeout_ms);
    }
    if let Some(query::Query::Reference(request)) = q {
        if member.is_some() {
            return Err(invalid(
                "reference uses query.member, not the strict member filter",
            ));
        }
        let (src, format) = open(
            path,
            expected,
            fanshape_lang::ResourceBudget::current().file_bytes(),
        )?;
        let mut catalog = Catalog::browse(k, &src, format, &[])?;
        return page(k, path, &mut catalog, request, member_timeout_ms);
    }
    let (file, format) = open(
        path,
        expected,
        fanshape_lang::ResourceBudget::current().file_bytes(),
    )?;
    let shape = catalog::strict_shape(k, &file, format)?;
    // Validate the aggregate topology first (no stray shells), but perform
    // deep checks per solid: separate members are allowed to touch.
    let count = k.analyze(&shape, false).map_err(asset_error)?.solids;
    if count == 0 {
        return Err(asset_error("expected at least one solid"));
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
            sha256: file.digest,
            bytes: file.bytes,
            format: file.ext,
            units: "mm",
            solids: count,
        },
        members: Vec::new(),
        geometry: None,
    };
    // Keep the original aggregate validation and single-member path. For
    // complete lists only, share checks within the same strict solid map.
    // Reserve room for the native table and retained definition summaries.
    if member.is_none()
        && count > 1
        && count as usize <= fanshape_lang::ResourceBudget::current().bytes() / 4096
        && let Some(table) = k.strict_catalog(&shape).map_err(asset_error)?
    {
        if table.members != count {
            return Err(asset_error("inconsistent strict solid count"));
        }
        catalog::verify_strict(k, &table, &mut report.members)?;
        return Ok(json!(report));
    }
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
            report.geometry = Some(geometry(k, &checked, i, q)?);
        }
    }
    Ok(json!(report))
}

fn geometry<K: Kernel>(
    k: &K,
    checked: &ValidatedSolid<K::Shape>,
    i: u32,
    q: query::Query,
) -> Result<query::ShapeReport> {
    Ok(match q {
        query::Query::Features { .. }
        | query::Query::Adjacency { .. }
        | query::Query::Structure { .. }
        | query::Query::Relations { .. }
        | query::Query::Thickness { .. } => query::ShapeReport::Analysis(
            crate::analysis::Cache::default().query(k, checked, q, &format!("member/{i}"))?,
        ),
        _ => query::shape(k, checked.shape(), q)?,
    })
}

/// Each catalog lives for one inspect request. All selected occurrences share
/// the same hash-checked bytes, even if the source path changes during a batch.
pub(super) struct Catalog<S> {
    pub file: catalog::Index,
    store: cache::Cache,
    live: Option<ReferenceFile<S>>,
    source: PathBuf,
    format: Format,
    node: Vec<u32>,
    _snapshot: Option<Snapshot>,
    last_read: Option<(u32, S)>,
    locals: BTreeMap<u32, ValidatedSolid<S>>,
    rejected: BTreeMap<u32, Error>,
    prepared: BTreeMap<u32, Result<ValidatedSolid<S>>>,
    prepared_members: BTreeMap<u32, ReferenceMember<S>>,
    readers: u32,
    analysis: BTreeMap<u32, crate::analysis::Cache>,
    verified: BTreeMap<u32, ValidatedSolid<S>>,
    pub digest: String,
    pub bytes: u64,
    ext: &'static str,
}
impl<S: Clone> Catalog<S> {
    pub fn read<K: Kernel<Shape = S>>(
        k: &K,
        path: &Path,
        expected: Option<&str>,
        remaining: u64,
    ) -> Result<Self> {
        let (src, format) = open(
            path,
            expected,
            remaining.min(fanshape_lang::ResourceBudget::current().file_bytes()),
        )?;
        let mut catalog = Self::load(
            k,
            &src.copy,
            src.digest.clone(),
            src.bytes,
            src.ext,
            format,
            (&[], 1),
        )?;
        catalog._snapshot = Some(src);
        Ok(catalog)
    }
    /// Only for supervisor-owned private snapshots, never user file paths.
    /// Verify the descriptor without allocating a second full temporary copy.
    pub fn from_snapshot<K: Kernel<Shape = S>>(
        k: &K,
        path: &Path,
        expected: &str,
        ext: &'static str,
    ) -> Result<Self> {
        let format = match ext {
            "step" => Format::Step,
            "brep" => Format::Brep,
            _ => return Err(asset_error("invalid snapshot format")),
        };
        let (digest, bytes) = snapshot(
            path,
            None,
            fanshape_lang::ResourceBudget::current().file_bytes(),
            None,
        )?;
        if digest != expected || bytes == 0 {
            return Err(Error::new(
                "E_ASSET_CHANGED",
                "invalid private CAD snapshot",
            ));
        }
        Self::load(k, path, digest, bytes, ext, format, (&[], 1))
    }
    pub fn is_verified(&self, i: u32) -> bool {
        self.verified.contains_key(&i)
    }
    pub fn solid<K: Kernel<Shape = S>>(&mut self, k: &K, i: u32) -> Result<ValidatedSolid<S>> {
        if let Some(solid) = self.verified.get(&i) {
            return Ok(solid.clone());
        }
        let item = self.get(k, i)?;
        self.verify_member(k, i, &item)
    }
}

fn member_budget() -> Error {
    Error::new(
        "E_BUDGET",
        "member exceeds topology budget (50000 visits or 32 levels)",
    )
}
fn eligible<S>(item: &ReferenceMember<S>) -> Result<()> {
    if !item.within_budget {
        return Err(member_budget());
    }
    if item.kind != "solid" {
        return Err(asset_error(format!(
            "independent {} is not a solid",
            item.kind
        )));
    }
    if item.bbox.is_none() {
        return Err(asset_error("no finite member bounds"));
    }
    Ok(())
}

fn node_page<K: Kernel>(
    k: &K,
    path: &Path,
    catalog: &mut Catalog<K::Shape>,
    request: Option<query::Reference>,
    timeout: Option<u64>,
) -> Result<Json> {
    let request = request.unwrap_or(query::Reference {
        member: None,
        offset: None,
        limit: None,
        verify: Some(false),
        detail: None,
    });
    let mut report = page(k, path, catalog, request, timeout)?;
    report["mode"] = json!("node");
    report["scope"] = json!("node_local_occurrences");
    report["source_path"] = json!(catalog.node);
    // A node-local ordinal must never escape as a global asset selector.
    for row in report["members"].as_array_mut().unwrap() {
        row.as_object_mut().unwrap().remove("forge_script");
    }
    Ok(report)
}

/// Group by source path without retaining N independent transfer sessions.
/// Only a genuine reference query can trigger a whole-file catalog load.
fn batch<K: Kernel>(
    k: &K,
    path: &Path,
    src: &Snapshot,
    format: Format,
    queries: Vec<Json>,
    timeout: Option<u64>,
) -> Result<Json> {
    use query::Query;
    let mut groups = BTreeMap::<Vec<u32>, Vec<_>>::new();
    let mut tree = None;
    let mut results = vec![Json::Null; queries.len()];
    let budget = fanshape_lang::ResourceBudget::current();
    let mut total = 0usize;
    let mut record = |i: usize, result: Result<Json>| -> Result<()> {
        let value = result.unwrap_or_else(|e| json!({"error":e}));
        total = total.saturating_add(serde_json::to_vec(&value).map_err(asset_error)?.len());
        budget.check("batch", "encoded responses", total, budget.bytes() / 16)?;
        results[i] = value;
        Ok(())
    };
    for (i, raw) in queries.into_iter().enumerate() {
        match Query::parse(raw) {
            Ok(Query::Tree {}) => {
                let result = tree.get_or_insert_with(|| tree::inspect(k, src, format));
                record(i, result.clone())?;
            }
            Ok(Query::Node {
                path: node,
                reference,
            }) if !node.is_empty() => {
                groups.entry(node).or_default().push((i, reference));
            }
            Ok(Query::Reference(r)) => groups.entry(vec![]).or_default().push((i, Some(r))),
            Ok(_) => record(
                i,
                Err(invalid(
                    "batch expects tree, node (nonempty path) or reference queries",
                )),
            )?,
            Err(e) => record(i, Err(e))?,
        }
    }
    for (node, requests) in groups {
        let mut catalog = Catalog::browse(k, src, format, &node);
        if timeout.is_none()
            && let Ok(cat) = &mut catalog
        {
            let selected = requests
                .iter()
                .filter_map(|(_, q)| q.as_ref())
                .filter_map(|q| verification_range(q, cat.file.members))
                .flatten()
                .collect::<std::collections::BTreeSet<_>>();
            cat.prepare(k, selected.into_iter());
        }
        for (i, request) in requests {
            let result = match &mut catalog {
                Err(e) => Err(e.clone()),
                Ok(cat) if node.is_empty() => page(k, path, cat, request.unwrap(), timeout),
                Ok(cat) => node_page(k, path, cat, request, timeout),
            };
            record(i, result)?;
        }
    }
    Ok(json!({"mode":"batch", "results":results}))
}

fn page<K: Kernel>(
    k: &K,
    path: &Path,
    catalog: &mut Catalog<K::Shape>,
    q: query::Reference,
    timeout: Option<u64>,
) -> Result<Json> {
    let verify = q.verify.unwrap_or(true);
    let limit = q.limit.unwrap_or(8);
    let max = if verify { 16 } else { 64 };
    if !(1..=max).contains(&limit) {
        return Err(Error::new(
            "E_BUDGET",
            format!("reference limit must be 1..={max} for verify={verify}"),
        ));
    }
    if q.member.is_some() && (q.offset.is_some() || q.limit.is_some()) {
        return Err(invalid("use query.member instead of offset/limit"));
    }
    let mut detail = q.detail.map(query::Query::parse).transpose()?;
    if detail
        .as_ref()
        .is_some_and(|d| !d.is_shape() || q.member.is_none() || !verify)
    {
        return Err(invalid(
            "detail requires a shape query, query.member and verification",
        ));
    }
    let total = catalog.file.members;
    let (start, end) = match q.member {
        Some(i) if (1..=total).contains(&i) => (i - 1, i),
        Some(_) => return Err(invalid(format!("reference member must be in 1..={total}"))),
        None => {
            let offset = q.offset.unwrap_or(0);
            if offset > total {
                return Err(invalid(format!("reference offset exceeds {total}")));
            }
            (offset, offset.saturating_add(limit).min(total))
        }
    };
    if verify && timeout.is_none() && end > start + 1 {
        catalog.prepare(k, start + 1..=end);
    }
    let mut members = Vec::new();
    for i in start + 1..=end {
        // A bad leaf does not suppress the rest of this page. Metadata alone
        // is never evidence that a member is fit for exact analysis.
        // Over-budget blocks are deliberately never stored. The catalog alone
        // is sufficient to reject the member; retransfer cannot make it eligible.
        if let Some(meta) = catalog.file.entries.get(i as usize - 1)
            && !meta.within_budget
        {
            members.push(
                json!({"member":i,"name":meta.name,"path":meta.path,"kind":meta.kind,
                "location":meta.location,"within_budget":false,"bbox":null,
                "status":"unavailable","error":member_budget()}),
            );
            continue;
        }
        let item = match catalog.get(k, i) {
            Ok(item) => item,
            Err(e) => {
                members.push(json!({"member":i,"status":"unavailable","error":e}));
                continue;
            }
        };
        let mut row = json!(item);
        row["member"] = json!(i);
        if let Some(ms) = timeout
            && verify
            && eligible(&item).is_ok()
        {
            match catalog.timed(k, i, &item, ms, detail.take()) {
                Ok(result) => {
                    row["status"] = json!("verified");
                    row["summary"] = result["summary"].clone();
                    row["validation"] = result["validation"].clone();
                    if let Some(v) = result.get("detail") {
                        row["detail"] = v.clone();
                    }
                    row["forge_script"] = json!(format!(
                        "external component_{i} = asset({}, member={i}, sha256=\"{}\")",
                        json!(path),
                        catalog.digest
                    ));
                }
                Err(e) => {
                    row["status"] = json!(if matches!(
                        e.code.as_str(),
                        "E_CHECK_TIMEOUT" | "E_KERNEL" | "E_BUDGET"
                    ) {
                        "indeterminate"
                    } else {
                        "unavailable"
                    });
                    row["error"] = json!(e);
                }
            }
            members.push(row);
            continue;
        }
        let checked = eligible(&item).and_then(|()| {
            if verify {
                catalog.verify_member(k, i, &item).map(Some)
            } else {
                Ok(None)
            }
        });
        match checked {
            Ok(Some(solid)) => {
                row["status"] = json!("verified");
                row["forge_script"] = json!(format!(
                    "external component_{i} = asset({}, member={i}, sha256=\"{}\")",
                    json!(path),
                    catalog.digest
                ));
                row["summary"] = json!(solid.summary());
                row["validation"] = json!(solid.report());
                if let Some(request) = detail.take() {
                    row["detail"] = catalog.detail(k, i, &solid, request)?;
                }
            }
            Ok(None) => row["status"] = json!("unchecked"),
            Err(e) => {
                row["status"] = json!(if item.kind == "solid" || !item.within_budget {
                    "unavailable"
                } else {
                    "reference_only"
                });
                row["error"] = json!(e);
            }
        }
        members.push(row);
    }
    Ok(json!({
        "mode":"reference", "scope":"transferred_occurrences", "aggregate_verified":false,
        "asset":{
            "format":catalog.ext, "sha256":catalog.digest, "bytes":catalog.bytes, "units":"mm",
            "roots":catalog.file.roots, "transferred":catalog.file.transferred
        },
        "total":total, "offset":start, "members":members,
        "guidance":"Reuse --cad-cache DIR and --sha256; batch pages, inspect tree/node for STEP, verify selected global reference members only.",
        "next_offset":(q.member.is_none() && end<total).then_some(end)
    }))
}

fn verification_range(q: &query::Reference, total: u32) -> Option<std::ops::RangeInclusive<u32>> {
    if !q.verify.unwrap_or(true)
        || q.detail.as_ref().is_some_and(|v| {
            q.member.is_none() || !query::Query::parse(v.clone()).is_ok_and(|d| d.is_shape())
        })
    {
        return None;
    }
    if let Some(i) = q.member {
        return (q.offset.is_none() && q.limit.is_none() && (1..=total).contains(&i))
            .then_some(i..=i);
    }
    let start = q.offset.unwrap_or(0);
    let limit = q.limit.unwrap_or(8);
    (start < total && (1..=16).contains(&limit))
        .then(|| start + 1..=start.saturating_add(limit).min(total))
}

pub(crate) fn isolated<K: Kernel>(k: &K, task: IsolatedTask) -> Result<Json> {
    match task {
        IsolatedTask::StepPartition {
            source,
            output,
            rank,
            readers,
            subset,
        } => {
            let (shape, labels) = if let Some((digest, count, ids)) = subset {
                if parallel::handoff(&source, fanshape_lang::ResourceBudget::current())?.0 != digest
                {
                    return Err(asset_error("corrupted STEP subset"));
                }
                k.planned_step(&source, rank, readers, count, &[ids])
            } else {
                k.step_partition(&source, rank, readers)
            }
            .map_err(asset_error)?;
            k.write_binary(&shape, &output).map_err(asset_error)?;
            let budget = fanshape_lang::ResourceBudget::current();
            let (hash, bytes) = parallel::handoff(&output, budget)?;
            Ok(json!({"labels":labels,"sha256":hash,"bytes":bytes}))
        }
        IsolatedTask::CheckMember {
            source,
            member,
            definition,
            location,
            detail,
        } => {
            let shape = k.read_binary(&source).map_err(asset_error)?;
            let mut checked = ValidatedSolid::check(k, shape, 0)?;
            if definition != 0 {
                let pose = catalog::pose(definition, location)?;
                let occurrence = k.occurrence(checked.shape(), pose).map_err(asset_error)?;
                checked = checked.placed(k, occurrence, pose)?;
            }
            let mut record = json!({"summary":checked.summary(),"validation":checked.report()});
            if let Some(q) = detail {
                record["detail"] = json!(geometry(k, &checked, member, *q)?);
            }
            Ok(record)
        }
    }
}
