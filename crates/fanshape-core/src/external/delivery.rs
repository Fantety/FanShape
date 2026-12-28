//! Independent delivery checks. Only the immutable snapshot reaches a reader.
mod evidence;
mod stl;
use super::{Member, Snapshot, asset_error, pinned_copy};
use crate::{Engine, ExportCheck, ExportFormat, ValidatedSolid};
use fanshape_kernel::{Format, Kernel, ShapeSummary, geometry::sub};
use fanshape_lang::{Result, invalid};
use serde_json::{Value as Json, json};
use std::{
    fs,
    io::{Read, Seek, SeekFrom},
    path::Path,
};

pub(super) fn check<K: Kernel>(
    engine: &Engine<K>,
    path: &Path,
    expected: Option<&str>,
    mut q: ExportCheck,
) -> Result<Json> {
    let (kind, ext) = match path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
        .as_str()
    {
        "stl" => (ExportFormat::Stl, "stl"),
        "step" | "stp" => (ExportFormat::Step, "step"),
        "brep" => (ExportFormat::Brep, "brep"),
        _ => {
            return Err(invalid(
                "export checks require binary STL, STEP/STP or BREP",
            ));
        }
    };
    if q.format.is_some_and(|f| f != kind) {
        return Err(invalid("query.format does not match the file extension"));
    }
    let mut targets = Vec::new();
    if let Some(compare) = &q.compare {
        if kind == ExportFormat::Stl {
            return Err(invalid("compare requires an exact STEP/BREP file"));
        }
        if compare.selection.as_ref().is_some_and(Vec::is_empty) {
            return Err(invalid("selection cannot be empty"));
        }
        let names = engine.selection(
            compare.part.as_deref(),
            compare.selection.as_deref().unwrap_or_default(),
        )?;
        targets.extend(
            engine
                .parts
                .iter()
                .filter(|(name, _)| names.binary_search(name).is_ok())
                .map(|(name, p)| (name.as_str(), &p.solid)),
        );
        if targets.is_empty() {
            return Err(invalid(
                "compare requires an active design or CLI --against SOURCE.iforge",
            ));
        }
    }
    evidence::validate(&mut q, &targets)?;
    let file = pinned_copy(
        path,
        expected,
        fanshape_lang::ResourceBudget::current().file_bytes(),
        ext,
    )?;
    let mut report = match kind {
        ExportFormat::Stl => stl::check_stl(&fs::read(&file.copy).map_err(asset_error)?),
        ExportFormat::Step => exact(engine.kernel.as_ref(), &file, Format::Step, &targets, &q)?,
        ExportFormat::Brep => exact(engine.kernel.as_ref(), &file, Format::Brep, &targets, &q)?,
    };
    // The evidence decision always covers the entire selection; pagination
    // applies only to the potentially large per-member and match tables.
    if q.offset.is_some() || q.limit.is_some() {
        if kind == ExportFormat::Stl {
            return Err(invalid("member pagination requires STEP/BREP"));
        }
        let page = crate::spatial::Page::new(
            report["members"].as_array().map_or(0, Vec::len),
            q.offset,
            q.limit,
        );
        if let Some(rows) = report.get_mut("members").and_then(Json::as_array_mut) {
            *rows = rows.drain(page.range()).collect();
        }
        if let Some(rows) = report
            .pointer_mut("/comparison/pairs")
            .and_then(Json::as_array_mut)
        {
            let slice = crate::spatial::Page::new(rows.len(), q.offset, q.limit);
            *rows = rows.drain(slice.range()).collect();
        }
        page.annotate(&mut report);
    }
    report["schema"] = json!("fanshape.export_check.v1");
    report["mode"] = json!("export_check");
    report["format"] = json!(ext);
    report["verified"] = json!(report["status"] == "verified");
    report["asset"] = json!({"sha256":file.digest,"bytes":file.bytes,"format":ext,"units":"mm"});
    annotate_scope(&mut report, kind);
    Ok(report)
}

// The deepest decision actually reached, not the requested level or a
// promise of success. Preserve v1 aliases even on early exits.
fn annotate_scope(report: &mut Json, kind: ExportFormat) {
    let interfaces = if report["checks"]["evidence_match"] == true
        && report["evidence"]["interfaces"].is_array()
    {
        "other_interface_positions"
    } else {
        "interface_positions"
    };
    let mut unchecked = vec!["local_geometry", interfaces, "design_intent"];
    let scope = if kind == ExportFormat::Stl {
        unchecked.extend(["exact_geometry", "summary_match", "manufacturability"]);
        if report["checks"]["triangle_data"] == true {
            "mesh"
        } else {
            "file"
        }
    } else {
        report["checks"]["geometry_valid"] = report["checks"]["exact_geometry"].clone();
        report["checks"]["summary_match"] = report["checks"]["source_match"].clone();
        if report["checks"]["summary_match"].is_boolean() {
            "summary"
        } else {
            unchecked.push("summary_match");
            if report["checks"]["geometry_valid"].is_boolean() {
                "geometry"
            } else {
                unchecked.push("exact_geometry");
                "file"
            }
        }
    };
    let scope = if let Some(request) = report.get("evidence") {
        if report["checks"]["evidence_match"].is_null() {
            unchecked.push("requested_evidence");
        }
        if request["candidates"].is_array() {
            "enhanced"
        } else {
            scope
        }
    } else {
        scope
    };
    report["checks"]["shape_match"] = Json::Null;
    report["checks"]["design_intent"] = Json::Null;
    report["verification_scope"] = json!(scope);
    report["unchecked"] = json!(unchecked);
    report["provenance"] = json!({"status":"unknown"});
}

// A permissive STEP reader can salvage a truncated transfer. Require the
// terminator written by our exporter as well as successful root transfer.
fn step_terminated(file: &Snapshot) -> Result<bool> {
    let mut input = fs::File::open(&file.copy).map_err(asset_error)?;
    let mut tail = Vec::new();
    input
        .seek(SeekFrom::Start(file.bytes.saturating_sub(4096)))
        .map_err(asset_error)?;
    input.read_to_end(&mut tail).map_err(asset_error)?;
    Ok(tail.trim_ascii_end().ends_with(b"END-ISO-10303-21;"))
}

type Target<'a, S> = (&'a str, &'a ValidatedSolid<S>);
fn exact<K: Kernel>(
    k: &K,
    file: &Snapshot,
    format: Format,
    targets: &[Target<'_, K::Shape>],
    q: &ExportCheck,
) -> Result<Json> {
    let mut report = json!({"status":"failed", "checks":{"file_read":false,"transfer":null,"exact_geometry":null,"source_match":null},
        "comparison_requested":!targets.is_empty(),
        "limitations":["Per-occurrence solid checks, not inter-part clearance, metadata or downstream import certification.",
            "Matching dimensions, placement and volume does not prove shape identity or feature equivalence."]});
    let enhanced = q.material || q.interfaces.is_some();
    if enhanced {
        report["checks"]["evidence_match"] = Json::Null;
        report["evidence"] = evidence::request(q);
    }
    if file.bytes == 0 || (matches!(format, Format::Step) && !step_terminated(file)?) {
        report["reason"] = json!("empty file or missing final STEP terminator");
        return Ok(report);
    }
    let catalog = match k.read_reference(&file.copy, format) {
        Ok(file) => file,
        Err(e) => {
            report["reason"] = json!(e.message);
            return Ok(report);
        }
    };
    report["checks"]["file_read"] = json!(true);
    report["roots"] = json!(catalog.roots);
    report["transferred"] = json!(catalog.transferred);
    report["occurrences"] = json!(catalog.members);
    let complete = catalog.roots > 0 && catalog.roots == catalog.transferred && catalog.members > 0;
    report["checks"]["transfer"] = json!(complete);
    if !complete {
        report["reason"] = json!("empty or incomplete exchange transfer");
        return Ok(report);
    }
    let mut members = Vec::new();
    let mut readback = Vec::new();
    let mut failures = Vec::new();
    let mut budget_only = true;
    super::catalog::verify_delivery(k, &catalog, |member, checked| match checked {
        Ok(s) => {
            members.push(Member {
                member,
                summary: s.summary().clone(),
                validation: s.report().clone(),
            });
            if enhanced {
                readback.push(s);
            }
        }
        Err(e) => {
            budget_only &= e.code == "E_BUDGET";
            let mut row = json!({"member":member,"error":e});
            // The transfer itself can reorder occurrences. Never substitute
            // the nth design name. Reuse this file's catalog, without another
            // transfer, validation attempt or a dependency on the design.
            if let Ok(item) = k.reference_member(&catalog, member) {
                row["occurrence_hint"] = json!({"name":item.name,"path":item.path,
                    "kind":item.kind,"bbox":item.bbox,"verified":false});
            }
            failures.push(row);
        }
    })?;
    report["members"] = json!(members);
    if !failures.is_empty() {
        if budget_only {
            report["status"] = json!("unchecked");
        } else {
            report["checks"]["exact_geometry"] = json!(false);
        }
        report["reason"] = json!("one or more occurrences could not be validated; see failures");
        report["failures"] = json!(failures);
        return Ok(report);
    }
    report["solids"] = json!(members.len());
    report["checks"]["exact_geometry"] = json!(true);
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    let mut volume = 0.;
    for m in &members {
        volume += m.summary.volume;
        for a in 0..3 {
            lo[a] = lo[a].min(m.summary.bbox[0][a]);
            hi[a] = hi[a].max(m.summary.bbox[1][a]);
        }
    }
    report["summary"] = json!({"bbox":[lo,hi],"size":sub(hi,lo),"summed_volume":volume});
    if !targets.is_empty() {
        let (comparison, candidates) = compare(targets, &members)?;
        report["checks"]["source_match"] = comparison["matches"].clone();
        report["comparison"] = comparison;
        if report["checks"]["source_match"] != true {
            report["reason"] = json!(
                "solid count, dimensions, position or volume differ from the selected design"
            );
            return Ok(report);
        }
        if enhanced {
            evidence::check(k, q, targets, &readback, &candidates, &mut report);
            return Ok(report);
        }
    }
    report["status"] = json!("verified");
    Ok(report)
}

// Acceptance thresholds for exchange regression, not manufacturing tolerances.
const LENGTH: f64 = 0.001;
const REL_VOLUME: f64 = 1e-6;
fn delta(a: &ShapeSummary, b: &ShapeSummary) -> (f64, f64) {
    let lengths = |s: &ShapeSummary| {
        [s.size, s.bbox[0], s.bbox[1], s.centroid]
            .into_iter()
            .flatten()
    };
    let max = lengths(a)
        .zip(lengths(b))
        .map(|(x, y)| (x - y).abs())
        .fold(0., f64::max);
    (max, (b.volume - a.volume).abs() / a.volume)
}

// Find a one-to-one assignment, not a greedy nearest match. Coincident copies
// and overlapping tolerance windows both occur in real assemblies.
fn assign(
    i: usize,
    candidates: &[impl AsRef<[usize]>],
    owners: &mut [Option<usize>],
    seen: &mut [bool],
) -> bool {
    // BFS alternating path, without recursion proportional to the part count.
    let mut queue = std::collections::VecDeque::from([i]);
    let mut via = std::collections::BTreeMap::new();
    while let Some(mut row) = queue.pop_front() {
        for &j in candidates[row].as_ref() {
            if std::mem::replace(&mut seen[j], true) {
                continue;
            }
            if let Some(old) = owners[j] {
                via.insert(old, (row, j));
                queue.push_back(old);
                continue;
            }
            owners[j] = Some(row);
            while let Some(&(parent, k)) = via.get(&row) {
                owners[k] = Some(parent);
                row = parent;
            }
            return true;
        }
    }
    false
}
type Candidates = Vec<std::rc::Rc<[usize]>>;
fn compare<S>(targets: &[Target<'_, S>], members: &[Member]) -> Result<(Json, Candidates)> {
    use std::{collections::BTreeMap, rc::Rc};
    // Centroid is a necessary, never sufficient, test. Search neighbouring cells
    // too, then reapply every original length and volume criterion.
    let cell = |s: &ShapeSummary| s.centroid.map(|x| (x / (2. * LENGTH)).floor() as i64);
    let mut cells: BTreeMap<_, Vec<usize>> = BTreeMap::new();
    for (j, m) in members.iter().enumerate() {
        cells.entry(cell(&m.summary)).or_default().push(j);
    }
    let mut candidates = Candidates::with_capacity(targets.len());
    let mut owners = vec![None; members.len()];
    let mut buckets: BTreeMap<_, (Rc<[usize]>, usize)> = BTreeMap::new();
    let mut stored = 0usize;
    for (i, (_, a)) in targets.iter().enumerate() {
        let s = a.summary();
        let key = (
            s.centroid.map(f64::to_bits),
            s.size.map(f64::to_bits),
            s.bbox.map(|p| p.map(f64::to_bits)),
            s.volume.to_bits(),
        );
        let (row, cursor) = buckets.entry(key).or_insert_with(|| {
            let [x, y, z] = cell(s);
            let mut row = vec![];
            for u in x.saturating_sub(1)..=x.saturating_add(1) {
                for v in y.saturating_sub(1)..=y.saturating_add(1) {
                    for w in z.saturating_sub(1)..=z.saturating_add(1) {
                        if let Some(list) = cells.get(&[u, v, w]) {
                            for &j in list {
                                let (len, vol) = delta(s, &members[j].summary);
                                if len <= LENGTH && vol <= REL_VOLUME {
                                    row.push(j)
                                }
                            }
                        }
                    }
                }
            }
            row.sort_unstable();
            stored = stored.saturating_add(row.len());
            (Rc::from(row), 0)
        });
        let budget = fanshape_lang::ResourceBudget::current();
        budget.check(
            "export_check",
            "candidate edges",
            stored.saturating_mul(size_of::<usize>()),
            budget.bytes() / 4,
        )?;
        candidates.push(row.clone());
        while *cursor < row.len() && owners[row[*cursor]].is_some() {
            *cursor += 1;
        }
        if let Some(&j) = row.get(*cursor) {
            owners[j] = Some(i);
            *cursor += 1;
        } else if !row.is_empty() {
            assign(i, &candidates, &mut owners, &mut vec![false; members.len()]);
        }
    }
    let mut matched = vec![None; targets.len()];
    for (j, owner) in owners.iter().enumerate() {
        if let Some(i) = owner {
            matched[*i] = Some(j);
        }
    }
    let mut pairs = Vec::new();
    let mut unmatched = Vec::new();
    for (i, &(part, solid)) in targets.iter().enumerate() {
        let a = solid.summary();
        if let Some(j) = matched[i] {
            let b = &members[j];
            let (len, vol) = delta(a, &b.summary);
            pairs.push(json!({"part":part,"member":b.member,"max_length_delta":len,"size_delta":sub(b.summary.size,a.size),
                "volume_delta":b.summary.volume-a.volume,"relative_volume_error":vol}));
        } else {
            unmatched.push(json!({"part":part,"size":a.size,"bbox":a.bbox,"volume":a.volume}));
        }
    }
    let extra: Vec<_> = members
        .iter()
        .zip(owners)
        .filter_map(|(m, o)| o.is_none().then_some(m.member))
        .collect();
    Ok((
        json!({"matches":unmatched.is_empty() && extra.is_empty(),"expected_solids":targets.len(),"actual_solids":members.len(),
        "length_tolerance":LENGTH,"relative_volume_tolerance":REL_VOLUME,"pairs":pairs,"unmatched":unmatched,"extra_members":extra}),
        candidates,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ambiguous_candidates_can_be_reassigned_but_not_double_counted() {
        let candidates = vec![vec![0, 1], vec![0], vec![1]];
        let mut owners = [None; 2];
        for i in 0..3 {
            assert_eq!(assign(i, &candidates, &mut owners, &mut [false; 2]), i < 2);
        }
        assert_eq!(owners, [Some(1), Some(0)]);
    }
}
