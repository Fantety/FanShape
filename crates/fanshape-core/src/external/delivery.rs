//! Independent delivery checks. Only the immutable snapshot reaches a reader.
mod evidence;
mod stl;
use super::{MIB, Member, Snapshot, asset_error, eligible, pinned_copy};
use crate::{Engine, ExportCheck, ExportFormat, ValidatedSolid};
use fanshape_kernel::{Format, Kernel, ShapeSummary, geometry::sub};
use fanshape_lang::{Error, Result, invalid};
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
        if targets.len() > 256 {
            return Err(Error::new(
                "E_BUDGET",
                "compare supports up to 256 visible solids",
            ));
        }
    }
    evidence::validate(&mut q, &targets)?;
    let file = pinned_copy(path, expected, 64 * MIB, ext)?;
    let mut report = match kind {
        ExportFormat::Stl => stl::check_stl(&fs::read(&file.copy).map_err(asset_error)?),
        ExportFormat::Step => exact(engine.kernel.as_ref(), &file, Format::Step, &targets, &q)?,
        ExportFormat::Brep => exact(engine.kernel.as_ref(), &file, Format::Brep, &targets, &q)?,
    };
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
    if catalog.members > 256 {
        report["status"] = json!("unchecked");
        report["reason"] = json!("export check budget: 256 occurrences");
        return Ok(report);
    }
    let mut members = Vec::new();
    let mut readback = Vec::new();
    let mut failures = Vec::new();
    let mut budget_only = true;
    for member in 1..=catalog.members {
        let checked = k
            .reference_member(&catalog, member)
            .map_err(asset_error)
            .and_then(|item| {
                eligible(&item)?;
                ValidatedSolid::check(k, item.shape, 0)
            });
        match checked {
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
                failures.push(json!({"member":member,"error":e}));
            }
        }
    }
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
        let (comparison, candidates) = compare(targets, &members);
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
    candidates: &[Vec<usize>],
    owners: &mut [Option<usize>],
    seen: &mut [bool],
) -> bool {
    for &j in &candidates[i] {
        if seen[j] {
            continue;
        }
        seen[j] = true;
        if owners[j].is_none_or(|old| assign(old, candidates, owners, seen)) {
            owners[j] = Some(i);
            return true;
        }
    }
    false
}
fn compare<S>(targets: &[Target<'_, S>], members: &[Member]) -> (Json, Vec<Vec<usize>>) {
    let candidates: Vec<Vec<usize>> = targets
        .iter()
        .map(|(_, a)| {
            members
                .iter()
                .enumerate()
                .filter_map(|(j, b)| {
                    let (len, vol) = delta(a.summary(), &b.summary);
                    (len <= LENGTH && vol <= REL_VOLUME).then_some(j)
                })
                .collect()
        })
        .collect();
    let mut owners = vec![None; members.len()];
    for i in 0..targets.len() {
        assign(i, &candidates, &mut owners, &mut vec![false; members.len()]);
    }
    let mut pairs = Vec::new();
    let mut unmatched = Vec::new();
    for (i, &(part, solid)) in targets.iter().enumerate() {
        let a = solid.summary();
        if let Some(j) = owners.iter().position(|o| *o == Some(i)) {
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
    (
        json!({"matches":unmatched.is_empty() && extra.is_empty(),"expected_solids":targets.len(),"actual_solids":members.len(),
        "length_tolerance":LENGTH,"relative_volume_tolerance":REL_VOLUME,"pairs":pairs,"unmatched":unmatched,"extra_members":extra}),
        candidates,
    )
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
