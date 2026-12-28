//! One request, one solved world pose. Never install these checks as build rules.
use super::{Clearance, MAX_CHECKS, Plan};
use crate::{
    Engine,
    proximity::{self, Measurement, State},
};
use fanshape_kernel::{Kernel, TOL, geometry::Frame};
use fanshape_lang::{Error, Result, invalid};
use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};
use std::{collections::BTreeMap, sync::Arc};

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase", deny_unknown_fields)]
pub enum AcceptanceCheck {
    Clearance {
        id: String,
        a: String,
        b: String,
        minimum: f64,
    },
    #[serde(rename = "distance_range")]
    DistanceRange {
        id: String,
        a: String,
        b: String,
        range: [f64; 2],
    },
    Contact {
        id: String,
        a: String,
        b: String,
    },
    #[serde(untagged)]
    Metric(crate::Measurement),
}

impl AcceptanceCheck {
    pub(crate) fn id(&self) -> &str {
        match self {
            Self::Clearance { id, .. }
            | Self::Contact { id, .. }
            | Self::DistanceRange { id, .. } => id,
            Self::Metric(s) => &s.id,
        }
    }
    // Reuse the internal plan's identity, input and unordered-pair budgets.
    // Zero is only a lower bound: a contact decision requires actual contact.
    fn bound(&self) -> Clearance {
        let (id, a, b, min) = match self {
            Self::Clearance { id, a, b, minimum } => (id, a, b, *minimum),
            Self::Contact { id, a, b } => (id, a, b, 0.),
            Self::Metric(s) => (&s.id, &s.a, &s.b, 0.),
            Self::DistanceRange { id, a, b, range } => (id, a, b, range[0]),
        };
        Clearance {
            name: id.clone(),
            a: a.clone(),
            b: b.clone(),
            min,
            line: 0,
        }
    }
    fn decide(&self, m: &Measurement) -> Option<bool> {
        match self {
            Self::Clearance { minimum, .. } => m.meets(*minimum),
            Self::Metric(_) => unreachable!("metrics use solved frames"),
            Self::DistanceRange {
                range: [lo, hi], ..
            } => {
                let lower = m.meets(*lo);
                let upper = match m {
                    Measurement::Complete(f, _) if f.state == State::Contact => Some(true),
                    Measurement::Complete(f, _)
                        if f.state == State::Separated && (f.distance - hi).abs() > TOL.length =>
                    {
                        Some(f.distance < *hi)
                    }
                    _ => None,
                };
                match (lower, upper) {
                    (Some(false), _) | (_, Some(false)) => Some(false),
                    (Some(true), Some(true)) => Some(true),
                    _ => None,
                }
            }
            Self::Contact { .. } => match m {
                Measurement::Complete(f, _) if f.state != State::Uncertain => {
                    Some(f.state == State::Contact)
                }
                _ => None,
            },
        }
    }
}

/// A validated plan can be applied to many independent poses. Only the
/// unique pairs cross the worker boundary; decisions stay with the caller.
pub(crate) struct Inspection<'a> {
    checks: &'a [AcceptanceCheck],
    indices: Vec<Option<(usize, bool)>>,
    pub pairs: Arc<[[String; 2]]>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct PairReadings(Vec<([String; 2], Measurement)>);

impl PairReadings {
    fn capture(pairs: &[[String; 2]], mut measure: impl FnMut(&str, &str) -> Measurement) -> Self {
        Self(
            pairs
                .iter()
                .map(|pair| (pair.clone(), measure(&pair[0], &pair[1])))
                .collect(),
        )
    }

    pub(crate) fn matches(
        &self,
        pairs: &[[String; 2]],
        parts: &BTreeMap<String, fanshape_kernel::ShapeSummary>,
    ) -> bool {
        self.0.len() == pairs.len()
            && self
                .0
                .iter()
                .zip(pairs)
                .all(|((names, reading), expected)| {
                    names == expected
                        && reading.consistent([parts.get(&names[0]), parts.get(&names[1])])
                })
    }
}

impl<K: Kernel> Engine<K> {
    pub(crate) fn measure_pairs(&self, pairs: &[[String; 2]]) -> PairReadings {
        PairReadings::capture(pairs, |a, b| match (self.part(a), self.part(b)) {
            (Ok(a), Ok(b)) => proximity::measure(self.kernel.as_ref(), &a.solid, &b.solid),
            (Err(e), _) | (_, Err(e)) => Measurement::Unchecked(e, None),
        })
    }

    pub(crate) fn acceptance_report(
        &self,
        checks: &[AcceptanceCheck],
        keepouts: &[super::Keepout],
    ) -> Result<Json> {
        let plan = Inspection::with_keepouts(checks, keepouts)?;
        let mut report = plan.report(&self.measure_pairs(&plan.pairs), |name| {
            self.world_frame(name)
        });
        if !keepouts.is_empty() {
            self.check_keepouts(keepouts, &mut report)?;
        }
        Ok(report)
    }
    pub(crate) fn world_frame(&self, name: &str) -> Option<Frame> {
        let assembly = self.assembly.as_ref()?;
        self.leaves
            .get(name)
            .map(|l| l.pose)
            .or_else(|| assembly.instances.get(name).map(|i| i.pose))
    }
}

impl<'a> Inspection<'a> {
    pub(crate) fn with_keepouts(
        checks: &'a [AcceptanceCheck],
        keepouts: &[super::Keepout],
    ) -> Result<Self> {
        if keepouts.is_empty() {
            return Self::new(checks);
        }
        super::keepout::validate(checks, keepouts)?;
        Self::make(checks, true)
    }
    pub fn new(checks: &'a [AcceptanceCheck]) -> Result<Self> {
        Self::make(checks, false)
    }
    pub(crate) fn make(checks: &'a [AcceptanceCheck], allow_empty: bool) -> Result<Self> {
        if checks.is_empty() && !allow_empty {
            return Err(invalid("acceptance requires at least one check"));
        }
        if checks.len() > MAX_CHECKS {
            return Err(Error::new(
                "E_BUDGET",
                format!("maximum {MAX_CHECKS} requirements"),
            ));
        }
        for check in checks {
            match check {
                AcceptanceCheck::Metric(m) => {
                    m.validate_fields()?;
                    if m.range.is_none() {
                        return Err(invalid(
                            "a measurement check requires an inclusive range; use study.measurements for observations",
                        ));
                    }
                }
                AcceptanceCheck::DistanceRange {
                    range: [lo, hi], ..
                } => {
                    proximity::check_clearance(*hi)?;
                    if lo > hi {
                        return Err(invalid("distance_range requires minimum <= maximum"));
                    }
                }
                _ => (),
            }
        }
        let bounds: Vec<_> = checks.iter().map(AcceptanceCheck::bound).collect();
        Plan::new(&bounds)?;
        let mut pairs = Vec::new();
        let mut index = BTreeMap::new();
        let indices = bounds
            .iter()
            .zip(checks)
            .map(|(bound, check)| {
                if matches!(check, AcceptanceCheck::Metric(_)) {
                    return None;
                }
                let (a, b) = bound.pair();
                let i = *index.entry((a, b)).or_insert_with(|| {
                    pairs.push([a.to_owned(), b.to_owned()]);
                    pairs.len() - 1
                });
                Some((i, bound.a != a))
            })
            .collect();
        Ok(Self {
            checks,
            indices,
            pairs: pairs.into(),
        })
    }

    pub(crate) fn metrics(&self) -> impl Iterator<Item = &crate::Measurement> {
        self.checks.iter().filter_map(|c| {
            if let AcceptanceCheck::Metric(m) = c {
                Some(m)
            } else {
                None
            }
        })
    }
    pub fn add_scope(&self, report: &mut Json) {
        report["scope"] = json!("fixed_world_pose");
        report["units"] = json!("mm");
        if self.metrics().next().is_some() {
            report["units"] = json!("mm, deg; see each measurement");
        }
        report["length_tolerance"] = json!(TOL.length);
        let bounds: Vec<_> = self.checks.iter().map(AcceptanceCheck::bound).collect();
        let distinct = bounds
            .iter()
            .map(Clearance::pair)
            .collect::<std::collections::BTreeSet<_>>();
        report["distinct_pairs"] = json!(distinct.len());
        if self.metrics().next().is_some() {
            report["surface_pairs"] = json!(self.pairs.len());
            report["frame_checks"] = json!(self.metrics().count());
        }
        report["limitations"] = json!([
            "Only the requested checks at each pose; contact does not identify a required face or region. No continuous motion proof."
        ]);
    }

    fn report(&self, readings: &PairReadings, frame: impl Fn(&str) -> Option<Frame>) -> Json {
        let (_, mut report) = self.assess(readings, frame);
        report["mode"] = json!("acceptance");
        self.add_scope(&mut report);
        report
    }

    // Readings are either captured locally for this plan or checked by BuildRequest.
    pub fn assess(
        &self,
        readings: &PairReadings,
        frame: impl Fn(&str) -> Option<Frame>,
    ) -> (&'static str, Json) {
        let (mut passed, mut violations, mut unresolved, mut unchecked) = (0, 0, 0, 0);
        let mut results = Vec::with_capacity(self.checks.len());
        for (check, &pair) in self.checks.iter().zip(&self.indices) {
            if let AcceptanceCheck::Metric(m) = check {
                let evidence = m.reading(frame(&m.a), frame(&m.b));
                let mut row = json!(m);
                match evidence["status"].as_str() {
                    Some("pass") => passed += 1,
                    Some("violation") => violations += 1,
                    _ => {
                        unresolved += 1;
                        unchecked += 1;
                    }
                }
                row["measured"] = evidence["value"].clone();
                row["status"] = evidence["status"].clone();
                row["unit"] = evidence["unit"].clone();
                row["evidence"] = evidence;
                results.push(row);
                continue;
            }
            let (index, reversed) = pair.expect("planned surface pair");
            let ([a, b], m) = &readings.0[index];
            let mut evidence = m.evidence(if reversed { (b, a) } else { (a, b) });
            if reversed
                && let Some(points) = evidence.get_mut("closest").and_then(Json::as_array_mut)
            {
                points.reverse();
            }
            let mut row = json!(check);
            row["measured"] = json!(m.distance());
            row["evidence"] = evidence;
            row["status"] = json!(match check.decide(m) {
                Some(true) => {
                    passed += 1;
                    "pass"
                }
                Some(false) => {
                    violations += 1;
                    if let AcceptanceCheck::Clearance { minimum, .. } = check
                        && let Measurement::Complete(f, _) = m
                        && f.state == State::Separated
                    {
                        row["shortfall"] = json!(*minimum - f.distance);
                    }
                    "violation"
                }
                None => {
                    unresolved += 1;
                    if matches!(m, Measurement::Unchecked(..)) {
                        unchecked += 1;
                    }
                    "unresolved"
                }
            });
            results.push(row);
        }
        let status = if violations > 0 {
            "violation"
        } else if unresolved > 0 {
            "unresolved"
        } else {
            "pass"
        };
        (
            status,
            json!({"status":status,"passed":passed,"violations":violations,"unresolved":unresolved,
        "unchecked":unchecked,"results":results}),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proximity::Facts;
    use fanshape_kernel::Closest;

    fn batch(
        checks: &[AcceptanceCheck],
        measure: impl FnMut(&str, &str) -> Measurement,
    ) -> Result<Json> {
        let plan = Inspection::new(checks)?;
        Ok(plan.report(&PairReadings::capture(&plan.pairs, measure), |_| None))
    }

    #[test]
    fn reversed_pair_shares_work_but_orders_witnesses_and_applies_each_rule() {
        let checks = serde_json::from_value::<Vec<AcceptanceCheck>>(json!([
            {"id":"fits","type":"clearance","a":"b","b":"a","minimum":0.5},
            {"id":"limit","type":"clearance","a":"a","b":"b","minimum":0.6},
            {"id":"too_close","type":"clearance","a":"a","b":"b","minimum":1.0},
            {"id":"seat","type":"contact","a":"a","b":"b"}
        ]))
        .unwrap();
        let mut calls = 0;
        let report = batch(&checks, |a, b| {
            calls += 1;
            assert_eq!((a, b), ("a", "b"));
            Measurement::Complete(
                Facts::classify(0.6, 0., 0., true, 1.).unwrap(),
                [[0.; 3], [0.6, 0., 0.]],
            )
        })
        .unwrap();
        assert_eq!(calls, 1);
        assert_eq!(report["passed"], 1);
        assert_eq!(report["violations"], 2);
        assert_eq!(report["unresolved"], 1);
        assert_eq!(report["unchecked"], 0);
        assert_eq!(report["status"], "violation");
        let results = &report["results"];
        assert_eq!(results[0]["evidence"]["closest"][0][0], 0.6);
        assert_eq!(results[1]["evidence"]["closest"][0][0], 0.0);
        assert_eq!(results[2]["shortfall"], 0.4);
        assert_eq!(results[3]["status"], "violation");
        let partial = batch(&checks, |_, _| {
            Measurement::Unchecked(
                Error::new("E_KERNEL", "no overlap evidence"),
                Some(Closest {
                    distance: 0.6,
                    points: [[0.; 3], [0.6, 0., 0.]],
                }),
            )
        })
        .unwrap();
        assert_eq!(partial["status"], "unresolved");
        assert_eq!(partial["unchecked"], 4);
        assert_eq!(partial["results"][0]["evidence"]["distance_only"], true);
    }

    #[test]
    fn invalid_or_over_budget_plans_do_not_start_measurements() {
        let run = |checks: Vec<AcceptanceCheck>| {
            batch(&checks, |_, _| panic!("unexpected measurement"))
                .unwrap_err()
                .code
        };
        let seat = |i: usize| AcceptanceCheck::Contact {
            id: format!("seat{i}"),
            a: "base".into(),
            b: format!("p{i}"),
        };
        assert_eq!(run(vec![]), "E_TYPE");
        assert_eq!(run(vec![seat(1), seat(1)]), "E_TYPE");
        assert_eq!(run((0..65).map(seat).collect()), "E_BUDGET");
        assert_eq!(run((0..129).map(seat).collect()), "E_BUDGET");
    }
}
