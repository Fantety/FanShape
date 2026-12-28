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

#[derive(Default)]
pub(super) struct Options<'a> {
    pub steps: Option<&'a Path>,
    pub measurements: &'a [crate::Measurement],
    pub rigid: &'a [String],
    pub interference: bool,
}
impl<B: Backend> Session<B> {
    pub(super) fn trial(
        &mut self,
        candidates: &[TrialCandidate],
        checks: &[AcceptanceCheck],
        study: Option<Options<'_>>,
    ) -> Result<Json> {
        let active = self.current.as_ref().ok_or_else(no_design)?;
        let is_study = study.is_some();
        let options = study.unwrap_or_default();
        let requirements = checks.len() + options.rigid.len() + usize::from(options.interference);
        if requirements == 0 {
            return Err(invalid(
                "trial or study requires at least one check, rigid invariant or interference scan",
            ));
        }
        let plan = Inspection::make(checks, is_study)?;
        validate(
            candidates,
            requirements + options.measurements.len(),
            plan.pairs.len(),
        )?;
        if options.rigid.len() > 64 || options.measurements.len() > 64 || requirements > 128 {
            return Err(Error::new(
                "E_BUDGET",
                "study permits 64 rigid invariants, 64 observations and 128 checks per case",
            ));
        }
        let mut ids = BTreeSet::new();
        for check in checks {
            ids.insert(check.id().to_string());
        }
        if options.interference && !ids.insert("study:interference".into()) {
            return Err(invalid("duplicate study:interference id"));
        }
        for name in options.rigid {
            if name.trim().is_empty() || !ids.insert(format!("rigid:{name}")) {
                return Err(invalid(
                    "expected unique nonempty rigid solid names and check ids",
                ));
            }
        }
        for s in options.measurements {
            if !valid_id(&s.id)
                || !ids.insert(s.id.clone())
                || s.range.is_some()
                || s.a.trim().is_empty()
                || s.b.trim().is_empty()
            {
                return Err(invalid(
                    "study measurements require distinct ids, two endpoints and no range; put ranged instruments in checks",
                ));
            }
            s.validate_fields()?;
        }
        let mut steps = options
            .steps
            .map(|p| study_step::Steps::prepare(p, candidates, &active.snapshot))
            .transpose()?;
        let request = Arc::new(StudyRequest {
            stage: None,
            pairs: plan.pairs.clone(),
            rigid: options.rigid.iter().cloned().collect(),
            interference: options.interference,
            endpoints: plan
                .metrics()
                .chain(options.measurements)
                .flat_map(|m| [m.a.clone(), m.b.clone()])
                .collect(),
        });
        let mode = if is_study || !request.endpoints.is_empty() {
            TrialEvidence::Study(request)
        } else {
            TrialEvidence::Pairs(plan.pairs.clone())
        };
        let mut counts = BTreeMap::from([
            ("pass", 0),
            ("violation", 0),
            ("unresolved", 0),
            ("build_failed", 0),
        ]);
        let mut rows = Vec::with_capacity(candidates.len());
        for c in candidates {
            let mut request = mode.clone();
            if let Some(out) = &steps {
                out.bind(&mut request);
            }
            let (status, mut row) = match evaluate(
                &mut self.backend,
                active,
                c,
                &plan,
                request,
                options.measurements,
            ) {
                Ok(row) => row,
                // A transport/receipt failure is not evidence about the design.
                Err(e) if e.code == "E_KERNEL" => return Err(e),
                Err(e) => (
                    "build_failed",
                    json!({"status":"build_failed","error":e,"unchecked":requirements,"unchecked_observations":options.measurements.len()}),
                ),
            };
            *counts.entry(status).or_default() += 1;
            row["id"] = json!(c.id);
            row["set"] = json!(c.set);
            if let Some(out) = &mut steps {
                out.finish(&mut row);
            }
            rows.push(row);
        }
        let mut report =
            json!({"mode":"trial","read_only":true,"base_revision":self.revision,"counts":counts});
        plan.add_scope(&mut report);
        report["status"] = json!(if counts["violation"] > 0 {
            "violation"
        } else if counts["pass"] == candidates.len() {
            "pass"
        } else {
            "unresolved"
        });
        report["complete"] = json!(
            counts["build_failed"] == 0
                && rows.iter().all(|r| r["unresolved"] == 0
                    && r["unchecked_observations"].as_u64().unwrap_or(0) == 0
                    && r["interference"]["complete"] != false)
        );
        if is_study {
            report["mode"] = json!("study");
            report["compiled_source_sha256"] = json!(assets::digest(&active.snapshot.input.source));
            report["scope"] = json!("independent_discrete_cases");
            report["check_ids"] = json!(checks.iter().map(AcceptanceCheck::id).collect::<Vec<_>>());
            report["observation_ids"] = json!(
                options
                    .measurements
                    .iter()
                    .map(|m| &m.id)
                    .collect::<Vec<_>>()
            );
            report["rigid_requested"] = json!(options.rigid.len());
            report["interference_requested"] = json!(options.interference);
            report["rigid_policy"] = json!(
                "same resolved local construction and datum bindings as the base, not just volume; world placement may change"
            );
            report["cases"] = Json::Array(rows);
            if let Some(out) = steps {
                out.append(&mut report);
            }
        } else {
            report["candidates"] = Json::Array(rows);
        }
        Ok(report)
    }
}

fn evaluate(
    backend: &mut impl Backend,
    active: &Active,
    c: &TrialCandidate,
    plan: &Inspection<'_>,
    evidence: TrialEvidence,
    observations: &[crate::Measurement],
) -> Result<(&'static str, Json)> {
    let snapshot = &active.snapshot;
    let source = fanshape_lang::set(&snapshot.input.source, &c.set)?;
    check_source(&source)?;
    let input = BuildInput::new(source, &snapshot.pins, snapshot.input.rules.clone());
    let mode = BuildMode::Trial(evidence);
    let Response::Measured {
        build,
        pairs,
        study,
    } = input.request(mode, false).run(backend)?
    else {
        return Err(Response::mismatch());
    };
    // Numeric substitutions cannot add, drop or rename declarations or asset members.
    if !build.parts.keys().eq(active.report.parts.keys()) {
        return Err(Response::mismatch());
    }
    let frame = |name: &str| study.as_ref().and_then(|s| s.frame(name));
    let (_, mut row) = plan.assess(&pairs, frame);
    if let Some(s) = &study {
        s.append(&mut row, &build, &active.report);
        if let Some(exchange) = &s.exchange {
            row["staged_exchange"] = match exchange {
                Ok(report) => report.clone(),
                Err(error) => {
                    json!({"status":"unchecked","verified":false,"error":error,"reason":error.reason})
                }
            };
        }
        if !observations.is_empty() {
            let readings = observations
                .iter()
                .map(|m| m.reading(frame(&m.a), frame(&m.b)))
                .collect::<Vec<_>>();
            row["unchecked_observations"] = json!(
                readings
                    .iter()
                    .filter(|r| r["status"] != "measured")
                    .count()
            );
            row["measurements"] = json!(readings);
        }
        row["compiled_source_sha256"] = json!(assets::digest(&input.source));
        row["params"] = json!(build.params);
        if let Some(a) = &build.assembly {
            row["dof"] = json!(a.dof);
            row["drift_dof"] = json!(a.drift_dof);
        }
    }
    let status = if row["violations"] != 0 {
        "violation"
    } else if row["unresolved"] != 0 || row["unchecked_observations"].as_u64().unwrap_or(0) != 0 {
        "unresolved"
    } else {
        "pass"
    };
    row["status"] = json!(status);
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
