//! Opt-in exchange evidence. Summary pairs are only one possible assignment:
//! refine every candidate edge before deciding occurrence identity.
mod interface;
mod material;
use super::{Target, assign};
use crate::{ExportCheck, ValidatedSolid, acceptance::valid_id};
use fanshape_kernel::{Kernel, TOL};
use fanshape_lang::{Error, Result, invalid};
use serde_json::{Value as Json, json};
use std::collections::BTreeSet;

const MAX_CANDIDATES: usize = 64;
const MAX_INTERFACES: usize = 64;
const MAX_READINGS: usize = 256;
const MAX_FACE_VISITS: usize = 1_048_576;

pub(super) fn validate<S>(q: &mut ExportCheck, targets: &[Target<'_, S>]) -> Result<()> {
    if (q.material || q.interfaces.is_some()) && targets.is_empty() {
        return Err(invalid(
            "material and interfaces require STEP/BREP export comparison",
        ));
    }
    let Some(rules) = &mut q.interfaces else {
        return Ok(());
    };
    if rules.is_empty() {
        return Err(invalid("interfaces cannot be empty"));
    }
    if rules.len() > MAX_INTERFACES {
        return Err(Error::new("E_BUDGET", "at most 64 export interfaces"));
    }
    let mut ids = BTreeSet::new();
    for rule in rules {
        if !valid_id(&rule.id) || !ids.insert(&rule.id) {
            return Err(invalid(
                "export interface IDs must be unique, nonblank and at most 128 bytes without control characters",
            ));
        }
        if !targets.iter().any(|(name, _)| *name == rule.part) {
            return Err(invalid(
                "interface part must be a visible occurrence in the comparison selection",
            ));
        }
        if !rule.tolerance.is_finite() || rule.tolerance < TOL.length {
            return Err(invalid("interface tolerance must be at least 0.000001 mm"));
        }
        rule.face.validate_interface()?;
    }
    Ok(())
}

pub(super) fn request(q: &ExportCheck) -> Json {
    let mut out = json!({"material":q.material,"pairs":[],"limits":{"candidates":MAX_CANDIDATES,
        "interface_readings":MAX_READINGS,"face_visits":MAX_FACE_VISITS}});
    if q.material {
        out["volume_policy"] = json!({"absolute_mm3":TOL.volume,"relative":TOL.relative,"boolean_fuzzy_mm":TOL.fuzzy,
            "integration_relative":TOL.integration,"separation_mm":TOL.length,
            "scope":"Per direction, absolute + relative * own volume. Integration estimates exclude Boolean and manufacturing error; small features may be missed."});
    }
    if let Some(rules) = &q.interfaces {
        out["interfaces"] = json!(rules);
        out["interface_policy"] = json!({"direction_rad":TOL.direction,"absolute_area_mm2":TOL.area,"relative_area":TOL.relative,
            "scope":"Unique world-space analytic face signatures, not boundary identity, fit or design intent. Split/merged faces can differ."});
    }
    out
}

// A contradiction rules out the edge even if another test is unresolved.
fn both(a: Option<bool>, b: Option<bool>) -> Option<bool> {
    match (a, b) {
        (Some(false), _) | (_, Some(false)) => Some(false),
        (Some(true), Some(true)) => Some(true),
        _ => None,
    }
}

pub(super) fn check<K: Kernel>(
    k: &K,
    q: &ExportCheck,
    targets: &[Target<'_, K::Shape>],
    readback: &[ValidatedSolid<K::Shape>],
    candidates: &super::Candidates,
    report: &mut Json,
) {
    let rules = q.interfaces.as_deref().unwrap_or_default();
    let edges: usize = candidates.iter().map(|r| r.len()).sum();
    let mut readings = 0;
    let mut visits = 0;
    for ((part, source), row) in targets.iter().zip(candidates) {
        let n = rules.iter().filter(|r| r.part == *part).count();
        readings += n * row.len();
        visits += n
            * (source.summary().faces as usize
                + row
                    .iter()
                    .map(|&j| readback[j].summary().faces as usize)
                    .sum::<usize>());
    }
    report["evidence"]["work"] =
        json!({"candidates":edges,"interface_readings":readings,"face_visits":visits});
    if edges > MAX_CANDIDATES || readings > MAX_READINGS || visits > MAX_FACE_VISITS {
        report["status"] = json!("unchecked");
        report["reason"] =
            json!("export evidence budget exceeded; narrow the selection or interface list");
        return;
    }
    let mut possible = vec![Vec::new(); targets.len()];
    let mut confirmed = vec![Vec::new(); targets.len()];
    let mut details = Vec::with_capacity(edges);
    for (i, &(part, a)) in targets.iter().enumerate() {
        let selected: Vec<_> = rules.iter().filter(|r| r.part == part).collect();
        let bindings = (!selected.is_empty()).then(|| interface::bind(k, a, &selected));
        for &j in candidates[i].iter() {
            let b = &readback[j];
            let mut edge = json!({"part":part,"member":j+1});
            let mut decision = Some(true);
            if q.material {
                let (matches, data) = material::measure(k, a, b);
                decision = matches;
                edge["material"] = data;
            }
            if let Some(bindings) = &bindings {
                let (matches, data) = interface::compare(k, b, &selected, bindings);
                decision = both(decision, matches);
                edge["interfaces"] = data;
            }
            if decision != Some(false) {
                possible[i].push(j);
            }
            if decision == Some(true) {
                confirmed[i].push(j);
            }
            edge["matches"] = json!(decision);
            details.push(edge);
        }
    }
    let attempts = details
        .iter()
        .filter(|v| v["material"]["method"] == "conservative_subset");
    if attempts.clone().next().is_some() {
        report["evidence"]["subset_attempts"] = json!(attempts.clone().count());
        report["evidence"]["subset_confirmed"] = json!(
            attempts
                .filter(|v| v["material"]["matches"] == true)
                .count()
        );
    }
    report["evidence"]["candidates"] = Json::Array(details);
    match resolve(possible, &confirmed) {
        Ok(owners) => {
            let pairs: Vec<_> = owners
                .iter()
                .enumerate()
                .map(|(j, &i)| json!({"part":targets[i].0,"member":j+1}))
                .collect();
            report["evidence"]["pairs"] = Json::Array(pairs);
            report["checks"]["evidence_match"] = json!(true);
            report["status"] = json!("verified");
        }
        Err((matches, reason)) => {
            report["checks"]["evidence_match"] = json!(matches);
            report["status"] = json!(if matches.is_none() {
                "unchecked"
            } else {
                "failed"
            });
            report["reason"] = json!(reason);
        }
    }
}

fn perfect(rows: &[Vec<usize>]) -> Option<Vec<usize>> {
    let mut owners = vec![None; rows.len()];
    for i in 0..rows.len() {
        if !assign(i, rows, &mut owners, &mut vec![false; rows.len()]) {
            return None;
        }
    }
    owners.into_iter().collect()
}

// At most MAX_CANDIDATES edges. A different perfect matching necessarily
// omits at least one edge of this one. Unknown edges count as possible.
fn resolve(
    mut possible: Vec<Vec<usize>>,
    confirmed: &[Vec<usize>],
) -> std::result::Result<Vec<usize>, (Option<bool>, &'static str)> {
    let owners = perfect(&possible).ok_or((
        Some(false),
        "requested evidence rules out every complete one-to-one assignment",
    ))?;
    for (j, &i) in owners.iter().enumerate() {
        if possible[i].len() > 1 {
            possible[i].retain(|&v| v != j);
            if perfect(&possible).is_some() {
                return Err((
                    None,
                    "multiple possible occurrence assignments after evidence checks",
                ));
            }
            possible[i].push(j);
        }
    }
    if owners
        .iter()
        .enumerate()
        .any(|(j, &i)| !confirmed[i].contains(&j))
    {
        return Err((
            None,
            "the only possible assignment needs unresolved evidence; see candidates",
        ));
    }
    Ok(owners)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resolve_uses_all_possible_edges_but_requires_confirmed_ownership() {
        let one = vec![vec![1], vec![0]];
        let both = vec![vec![0, 1]; 2];
        assert_eq!(resolve(both.clone(), &one).unwrap_err().0, None);
        assert_eq!(resolve(both.clone(), &both).unwrap_err().0, None);
        assert_eq!(
            resolve(one.clone(), &[vec![], vec![0]]).unwrap_err().0,
            None
        );
        assert_eq!(
            resolve(vec![vec![0]; 2], &[vec![0], vec![0]])
                .unwrap_err()
                .0,
            Some(false)
        );
        assert_eq!(
            resolve(vec![vec![0, 1], vec![0]], &one).unwrap(),
            vec![1, 0]
        );
    }
}
