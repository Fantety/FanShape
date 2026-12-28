//! Read-only parameter sweeps: pin one baseline and never feed a trial back
//! into the next build, the session history, or the supervisor replay input.
use super::*;
use crate::{
    AcceptanceCheck, TrialCandidate,
    acceptance::{inspection::Inspection, valid_id},
};
use std::collections::BTreeSet;

const MAX_CANDIDATES: usize = 16;
const MAX_DECISIONS: usize = 512;
const MAX_MEASUREMENTS: usize = 256;
const SUMMARY_LIMIT: usize = 8;

fn validate(candidates: &[TrialCandidate], checks: usize, pairs: usize) -> Result<()> {
    if candidates.is_empty() {
        return Err(invalid("trial requires at least one candidate"));
    }
    let n = candidates.len();
    if n > MAX_CANDIDATES || n * checks > MAX_DECISIONS || n * pairs > MAX_MEASUREMENTS {
        return Err(Error::new(
            "E_BUDGET",
            format!(
                "trial permits up to {MAX_CANDIDATES} candidates, {MAX_DECISIONS} total checks and {MAX_MEASUREMENTS} total pair measurements"
            ),
        ));
    }
    let mut ids = BTreeSet::new();
    for c in candidates {
        if !valid_id(&c.id) || !ids.insert(&c.id) {
            return Err(invalid(
                "expected distinct nonempty candidate ids up to 128 bytes",
            ));
        }
        if c.set.is_empty() || c.set.keys().any(|name| name.trim().is_empty()) {
            return Err(invalid(
                "each candidate needs a nonempty numeric set with named parameters",
            ));
        }
    }
    Ok(())
}

impl<B: Backend> Session<B> {
    pub(super) fn trial(
        &mut self,
        candidates: &[TrialCandidate],
        checks: &[AcceptanceCheck],
    ) -> Result<Json> {
        let active = self.current.as_ref().ok_or_else(no_design)?;
        let plan = Inspection::new(checks)?;
        validate(candidates, checks.len(), plan.pairs.len())?;
        let mut counts = BTreeMap::from([
            ("pass", 0),
            ("violation", 0),
            ("unresolved", 0),
            ("build_failed", 0),
        ]);
        let mut rows = Vec::with_capacity(candidates.len());
        for c in candidates {
            let (status, mut row) = match evaluate(&mut self.backend, active, c, &plan) {
                Ok(row) => row,
                // A transport/receipt failure is not evidence about the design.
                Err(e) if e.code == "E_KERNEL" => return Err(e),
                Err(e) => (
                    "build_failed",
                    json!({"status":"build_failed","error":e,"unchecked":checks.len()}),
                ),
            };
            *counts.entry(status).or_default() += 1;
            row["id"] = json!(c.id);
            row["set"] = json!(c.set);
            rows.push(row);
        }
        let mut report =
            json!({"mode":"trial","read_only":true,"base_revision":self.revision,"counts":counts});
        plan.add_scope(&mut report);
        report["candidates"] = Json::Array(rows);
        Ok(report)
    }
}

fn evaluate(
    backend: &mut impl Backend,
    active: &Active,
    c: &TrialCandidate,
    plan: &Inspection<'_>,
) -> Result<(&'static str, Json)> {
    let snapshot = &active.snapshot;
    let source = fanshape_lang::set(&snapshot.input.source, &c.set)?;
    check_source(&source)?;
    let input = BuildInput::new(source, &snapshot.pins, snapshot.input.rules.clone());
    let mode = BuildMode::Trial(TrialEvidence::Pairs(plan.pairs.clone()));
    let Response::Measured { build, pairs } = input.request(mode, false).run(backend)? else {
        return Err(Response::mismatch());
    };
    // Numeric substitutions cannot add, drop or rename declarations or asset members.
    if !build.parts.keys().eq(active.report.parts.keys()) {
        return Err(Response::mismatch());
    }
    let (status, mut row) = plan.assess(&pairs);
    row["valid"] = json!(build.valid);
    // Cold rebuild lists are not diffs. Report only observed summary differences,
    // never claim geometric equivalence for the remaining solids.
    let mut changed = 0;
    let mut samples = BTreeMap::new();
    for (name, part) in &build.parts {
        if active.report.parts[name] != *part {
            changed += 1;
            if samples.len() < SUMMARY_LIMIT {
                samples.insert(
                    name,
                    json!({"size":part.size,"volume":part.volume,"centroid":part.centroid}),
                );
            }
        }
        if !build.validation[name].warning_sources.is_empty() {
            row["warning_sources"][name] = json!(build.validation[name].warning_sources);
        }
        if !build.validation[name].warnings.is_empty() {
            row["warnings"][name] = json!(build.validation[name].warnings);
        }
    }
    row["geometry"] =
        json!({"solids":build.parts.len(),"changed_summaries":changed,"samples":samples});
    if !build.datum_warnings.is_empty() {
        row["datum_warnings"] = Json::Array(build.datum_warnings);
    }
    Ok((status, row))
}
