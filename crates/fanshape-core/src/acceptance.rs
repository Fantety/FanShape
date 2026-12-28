//! Requirements on solved geometry, not constraints for the solver. Read-only
//! inspection reports every result; the internal commit gate remains separate.
pub(crate) mod inspection;
mod keepout;
use crate::proximity::{self, Facts, Measurement, State};
use fanshape_kernel::{ShapeSummary, TOL};
use fanshape_lang::{Error, Result, invalid};
pub use inspection::AcceptanceCheck;
pub use keepout::{GaugeShape, Keepout};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

const MAX_CHECKS: usize = 128;
const MAX_PAIRS: usize = 64;

/// One shorthand, one canonical check per actual edge. All consumers still
/// use Inspection for IDs, unordered-pair budgets, measurement and decisions.
pub(crate) fn expand_chains(query: &mut serde_json::Value) -> Result<()> {
    use serde_json::{Value as Json, json};
    if !matches!(
        query["kind"].as_str(),
        Some("acceptance" | "trial" | "study")
    ) {
        return Ok(());
    }
    let Some(rows) = query.get_mut("checks").and_then(Json::as_array_mut) else {
        return Ok(());
    };
    if !rows.iter().any(|r| r["type"] == "contact_chain") {
        return Ok(());
    }
    let mut expanded = Vec::new();
    for row in rows.drain(..) {
        if row["type"] != "contact_chain" {
            expanded.push(row);
        } else {
            let (Some(id), Some(parts)) = (row["id"].as_str(), row["parts"].as_array()) else {
                return Err(invalid("contact_chain requires id and parts:[a,b,...]"));
            };
            if !valid_id(id) || row.as_object().is_none_or(|o| o.len() != 3) || parts.len() < 2 {
                return Err(invalid(
                    "contact_chain takes only id, type and at least two ordered parts",
                ));
            }
            if parts.len() - 1 > MAX_CHECKS - expanded.len() {
                return Err(Error::new(
                    "E_BUDGET",
                    "maximum 128 requirements after contact_chain expansion",
                ));
            }
            for (i, pair) in parts.windows(2).enumerate() {
                expanded.push(
                    json!({"id":format!("{id}:{}", i+1),"type":"contact","a":pair[0],"b":pair[1]}),
                );
            }
        }
        if expanded.len() > MAX_CHECKS {
            return Err(Error::new(
                "E_BUDGET",
                "maximum 128 requirements after contact_chain expansion",
            ));
        }
    }
    *rows = expanded;
    Ok(())
}

pub(crate) fn valid_id(id: &str) -> bool {
    !id.trim().is_empty() && id.len() <= 128 && !id.chars().any(char::is_control)
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Clearance {
    pub name: String,
    pub line: usize,
    pub a: String,
    pub b: String,
    pub min: f64,
}

/// Incomplete measurements have no representation in a success receipt.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Pass {
    requirement: Clearance,
    facts: Facts,
}

// Round only the human-readable diagnostic, never the decision or receipt.
fn mm(value: f64) -> String {
    let display = if value != 0. && value.abs() < 1e-9 {
        format!("{value:e}")
    } else {
        format!("{value:.9}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_owned()
    };
    format!("{display} mm")
}

impl Clearance {
    fn pair(&self) -> (&str, &str) {
        if self.a < self.b {
            (&self.a, &self.b)
        } else {
            (&self.b, &self.a)
        }
    }

    fn decide(&self, m: &Measurement) -> Result<Pass> {
        let decision = m.meets(self.min);
        if let (Some(true), Measurement::Complete(facts, _)) = (decision, m) {
            return Ok(Pass {
                requirement: self.clone(),
                facts: *facts,
            });
        }
        let measured = m.distance().map_or_else(|| "unavailable".into(), mm);
        let context = format!(
            "clearance({}, {}): minimum {} mm, measured {measured}",
            self.a, self.b, self.min
        );
        let (code, detail) = match m {
            Measurement::Unchecked(e, closest) => {
                let evidence = if closest.is_some() {
                    "distance_only"
                } else {
                    "no distance"
                };
                let code = match e.code.as_str() {
                    "E_KERNEL" | "E_BUDGET" => e.code.as_str(),
                    _ => "E_CLEARANCE_UNRESOLVED",
                };
                (
                    code,
                    format!("unchecked ({evidence}): {}: {}", e.code, e.reason),
                )
            }
            Measurement::Complete(f, _) if decision == Some(false) => {
                let detail = match f.state {
                    State::Separated => {
                        format!("separated, shortfall {}", mm(self.min - f.distance))
                    }
                    _ => f.state.label().into(),
                };
                ("E_CLEARANCE", detail)
            }
            Measurement::Complete(f, _) => (
                "E_CLEARANCE_UNRESOLVED",
                match f.state {
                    State::Separated => format!("separated, within {} mm of the limit", TOL.length),
                    _ => "uncertain contact or overlap".into(),
                },
            ),
        };
        let mut error = Error::new(code, format!("{context}; {detail}")).at(self.line, &self.name);
        if code.starts_with("E_CLEARANCE") {
            error = error.with_suggestion(
                "review dimensions and solved poses; allow margin beyond the length tolerance",
            );
        }
        Err(error)
    }
}

/// Check both budgets before building geometry. Reversing a pair costs no
/// extra measurement but each named threshold still consumes a declaration.
#[derive(Debug)]
pub(crate) struct Plan<'a> {
    checks: &'a [Clearance],
    names: BTreeMap<&'a str, &'a Clearance>,
}
impl<'a> Plan<'a> {
    pub(crate) fn new(checks: &'a [Clearance]) -> Result<Self> {
        if checks.len() > MAX_CHECKS {
            return Err(Error::new(
                "E_BUDGET",
                format!("maximum {MAX_CHECKS} requirements"),
            ));
        }
        let mut names = BTreeMap::new();
        let mut pairs = BTreeSet::new();
        for c in checks {
            let at = |e: Error| e.at(c.line, &c.name);
            if !valid_id(&c.name) || names.insert(c.name.as_str(), c).is_some() {
                return Err(at(invalid(
                    "expected distinct nonempty check names up to 128 bytes",
                )));
            }
            proximity::check_clearance(c.min).map_err(at)?;
            if c.a == c.b || c.a.trim().is_empty() || c.b.trim().is_empty() {
                return Err(at(invalid(
                    "a check requires two distinct, nonempty object names",
                )));
            }
            pairs.insert(c.pair());
            if pairs.len() > MAX_PAIRS {
                return Err(at(Error::new(
                    "E_BUDGET",
                    format!("maximum {MAX_PAIRS} distinct object pairs"),
                )));
            }
        }
        Ok(Self { checks, names })
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.checks.is_empty()
    }

    pub(crate) fn evaluate(
        &self,
        is_instance: impl Fn(&str) -> bool,
        mut measure: impl FnMut(&str, &str) -> Measurement,
    ) -> Result<Vec<Pass>> {
        let checks = self.checks;
        // Resolve the entire plan before the first closest-point or overlap call.
        for c in checks {
            for name in [&c.a, &c.b] {
                if !is_instance(name) {
                    return Err(Error::selection(
                        name,
                        0,
                        std::iter::empty(),
                        "select a top-level single-solid instance, not a definition, group or leaf",
                    )
                    .at(c.line, &c.name));
                }
            }
        }
        let mut measurements = BTreeMap::new();
        checks
            .iter()
            .map(|c| {
                let (a, b) = c.pair();
                let m = measurements.entry((a, b)).or_insert_with(|| measure(a, b));
                c.decide(m)
            })
            .collect()
    }

    /// Match by identity, not count. Re-evaluate evidence under the requested
    /// threshold and require consistent facts for every use of the same pair.
    pub(crate) fn verified(
        mut self,
        passes: &[Pass],
        parts: &BTreeMap<String, ShapeSummary>,
    ) -> bool {
        if self.names.len() != passes.len() {
            return false;
        }
        let mut measured = BTreeMap::new();
        passes.iter().all(|pass| {
            let c = &pass.requirement;
            if self.names.remove(c.name.as_str()) != Some(c) {
                return false;
            }
            let (Some(a), Some(b)) = (parts.get(&c.a), parts.get(&c.b)) else {
                return false;
            };
            !c.a.contains('/')
                && !c.b.contains('/')
                && a.solids == 1
                && b.solids == 1
                && pass.facts.proves(a, b, c.min)
                && measured
                    .insert(c.pair(), pass.facts)
                    .is_none_or(|old| old == pass.facts)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fanshape_kernel::Closest;

    fn check(i: usize) -> Clearance {
        Clearance {
            name: format!("gap{i}"),
            line: i + 1,
            a: "root".into(),
            b: format!("item{i}"),
            min: 0.5,
        }
    }

    #[test]
    fn declarations_and_unique_pairs_have_independent_limits() {
        for min in [f64::NAN, f64::INFINITY, -1., 1e9 + 1.] {
            assert_eq!(
                Plan::new(&[Clearance { min, ..check(0) }])
                    .unwrap_err()
                    .code,
                "E_TYPE"
            );
        }
        for c in [
            check(0),
            Clearance {
                name: " ".into(),
                ..check(1)
            },
            Clearance {
                b: "root".into(),
                ..check(1)
            },
        ] {
            assert_eq!(Plan::new(&[check(0), c]).unwrap_err().code, "E_TYPE");
        }
        let mut checks: Vec<_> = (0..MAX_PAIRS).map(check).collect();
        checks.push(check(MAX_PAIRS));
        assert_eq!(Plan::new(&checks).unwrap_err().code, "E_BUDGET");
        checks.pop();
        for i in 0..MAX_PAIRS {
            checks.push(Clearance {
                a: format!("item{i}"),
                b: "root".into(),
                ..check(i + MAX_PAIRS)
            });
        }
        assert_eq!(Plan::new(&checks).unwrap().names.len(), MAX_CHECKS);
        checks.push(Clearance {
            b: "item0".into(),
            ..check(MAX_CHECKS)
        });
        assert_eq!(Plan::new(&checks).unwrap_err().code, "E_BUDGET");
    }

    #[test]
    fn resolve_all_first_then_measure_each_unordered_pair_once_per_candidate() {
        assert!(
            Plan::new(&[])
                .unwrap()
                .evaluate(|_| panic!(), |_, _| panic!())
                .unwrap()
                .is_empty()
        );
        let missing = Plan::new(&[check(0), check(1)])
            .unwrap()
            .evaluate(|n| n != "item1", |_, _| panic!())
            .unwrap_err();
        assert_eq!(missing.code, "E_SELECTION");
        assert_eq!(missing.feature, "gap1");
        let mut calls = 0;
        for min in [0.1, 0.6, 0.7] {
            let reverse = Clearance {
                a: "item0".into(),
                b: "root".into(),
                min,
                ..check(1)
            };
            let result = Plan::new(&[check(0), reverse]).unwrap().evaluate(
                |_| true,
                |a, b| {
                    assert_eq!((a, b), ("item0", "root"));
                    calls += 1;
                    Measurement::Complete(
                        Facts::classify(0.6, 0., 0., true, 1.).unwrap(),
                        [[0.; 3]; 2],
                    )
                },
            );
            match result {
                Ok(passes) => {
                    assert_eq!(min, 0.1);
                    assert_eq!(passes.len(), 2);
                }
                Err(e) => {
                    assert_eq!(e.feature, "gap1");
                    assert_eq!(
                        e.code,
                        if min == 0.6 {
                            "E_CLEARANCE_UNRESOLVED"
                        } else {
                            "E_CLEARANCE"
                        }
                    );
                }
            }
        }
        assert_eq!(calls, 3);
    }

    #[test]
    fn incomplete_or_uncertain_evidence_never_passes_even_at_zero() {
        let c = Clearance {
            min: 0.,
            ..check(0)
        };
        let partial = Measurement::Unchecked(
            Error::new("E_BOOLEAN_FAILED", "overlap failed"),
            Some(Closest {
                distance: 2.,
                points: [[0.; 3], [2., 0., 0.]],
            }),
        );
        let error = c.decide(&partial).unwrap_err();
        assert_eq!(error.code, "E_CLEARANCE_UNRESOLVED");
        for part in [
            "distance_only",
            "2 mm",
            "E_BOOLEAN_FAILED",
            "overlap failed",
        ] {
            assert!(error.reason.contains(part));
        }
        let uncertain = Measurement::Complete(
            Facts::classify(TOL.length, 0., 0., false, 1.).unwrap(),
            [[0.; 3]; 2],
        );
        assert_eq!(
            c.decide(&uncertain).unwrap_err().code,
            "E_CLEARANCE_UNRESOLVED"
        );
        for code in ["E_KERNEL", "E_BUDGET"] {
            let failure = Measurement::Unchecked(Error::new(code, "failed"), None);
            let error = c.decide(&failure).unwrap_err();
            assert_eq!(error.code, code);
            assert!(error.reason.contains("unavailable"));
        }
    }
}
