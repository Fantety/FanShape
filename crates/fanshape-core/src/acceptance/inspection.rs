//! One request, one solved world pose. Never install these checks as build rules.
use super::{Clearance, MAX_CHECKS, Plan};
use crate::{
    Engine,
    proximity::{self, Measurement, State},
};
use fanshape_kernel::{Kernel, TOL};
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
    Contact {
        id: String,
        a: String,
        b: String,
    },
}

impl AcceptanceCheck {
    // Reuse the internal plan's identity, input and unordered-pair budgets.
    // Zero is only a lower bound: a contact decision requires actual contact.
    fn bound(&self) -> Clearance {
        let (id, a, b, min) = match self {
            Self::Clearance { id, a, b, minimum } => (id, a, b, *minimum),
            Self::Contact { id, a, b } => (id, a, b, 0.),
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
    indices: Vec<(usize, bool)>,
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

    pub(crate) fn acceptance_report(&self, checks: &[AcceptanceCheck]) -> Result<Json> {
        let plan = Inspection::new(checks)?;
        Ok(plan.report(&self.measure_pairs(&plan.pairs)))
    }
}

impl<'a> Inspection<'a> {
    pub fn new(checks: &'a [AcceptanceCheck]) -> Result<Self> {
        if checks.is_empty() {
            return Err(invalid("acceptance requires at least one check"));
        }
        if checks.len() > MAX_CHECKS {
            return Err(Error::new(
                "E_BUDGET",
                format!("maximum {MAX_CHECKS} requirements"),
            ));
        }
        let bounds: Vec<_> = checks.iter().map(AcceptanceCheck::bound).collect();
        Plan::new(&bounds)?;
        let mut pairs = Vec::new();
        let mut index = BTreeMap::new();
        let indices = bounds
            .iter()
            .map(|bound| {
                let (a, b) = bound.pair();
                let i = *index.entry((a, b)).or_insert_with(|| {
                    pairs.push([a.to_owned(), b.to_owned()]);
                    pairs.len() - 1
                });
                (i, bound.a != a)
            })
            .collect();
        Ok(Self {
            checks,
            indices,
            pairs: pairs.into(),
        })
    }

    pub fn add_scope(&self, report: &mut Json) {
        report["scope"] = json!("fixed_world_pose");
        report["units"] = json!("mm");
        report["length_tolerance"] = json!(TOL.length);
        report["distinct_pairs"] = json!(self.pairs.len());
        report["limitations"] = json!([
            "Only the named solid pairs at this pose; contact does not identify a required face or region. No continuous motion proof."
        ]);
    }

    fn report(&self, readings: &PairReadings) -> Json {
        let (_, mut report) = self.assess(readings);
        report["mode"] = json!("acceptance");
        self.add_scope(&mut report);
        report
    }

    // Readings are either captured locally for this plan or checked by BuildRequest.
    pub fn assess(&self, readings: &PairReadings) -> (&'static str, Json) {
        let (mut passed, mut violations, mut unresolved, mut unchecked) = (0, 0, 0, 0);
        let mut results = Vec::with_capacity(self.checks.len());
        for (check, &(index, reversed)) in self.checks.iter().zip(&self.indices) {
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
        Ok(plan.report(&PairReadings::capture(&plan.pairs, measure)))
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
