//! Temporary positive volumes for required *empty* space. Never insert these
//! into Engine::parts, export them or mistake a clear AABB for a collision.
use super::{AcceptanceCheck, MAX_CHECKS, MAX_PAIRS, valid_id};
use crate::{Axis, Engine, ValidatedSolid, diagnostic::query_error, proximity};
use fanshape_kernel::{Kernel, Op, Point3, TOL, geometry::Frame};
use fanshape_lang::{Error, Result, invalid};
use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};
use std::collections::BTreeSet;

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase", deny_unknown_fields)]
pub enum GaugeShape {
    Box(Point3),
    Cylinder {
        radius: f64,
        height: f64,
        axis: Axis,
    },
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Keepout {
    pub id: String,
    pub center: Point3,
    pub shape: GaugeShape,
    pub minimum: f64,
}

pub(super) fn validate(checks: &[AcceptanceCheck], gauges: &[Keepout]) -> Result<()> {
    if gauges.len() > 8 || gauges.len() + checks.len() > MAX_CHECKS {
        return Err(Error::new(
            "E_BUDGET",
            "maximum 8 keepouts and 128 total requirements",
        ));
    }
    let mut ids: BTreeSet<_> = checks.iter().map(AcceptanceCheck::id).collect();
    for g in gauges {
        if !valid_id(&g.id) || !ids.insert(&g.id) {
            return Err(invalid(
                "distinct, nonempty ids required across checks and keepouts",
            ));
        }
        proximity::check_clearance(g.minimum)?;
        let (spans, _, _) = g.axes();
        if spans.iter().zip(g.center).any(|(&d, c)| {
            !(2. * TOL.length..=1e9).contains(&d) || !c.is_finite() || c.abs() + d / 2. > 1e9
        }) {
            return Err(invalid(
                "keepout dimensions must exceed tolerance and fit within +/-1e9 mm",
            )
            .at(0, &g.id));
        }
    }
    Ok(())
}

impl Keepout {
    fn axes(&self) -> (Point3, Point3, Point3) {
        let (x, y, z) = ([1., 0., 0.], [0., 1., 0.], [0., 0., 1.]);
        match self.shape {
            GaugeShape::Box(size) => (size, x, y),
            GaugeShape::Cylinder {
                radius,
                height,
                ref axis,
            } => {
                let d = 2. * radius;
                match axis {
                    Axis::X => ([height, d, d], y, z),
                    Axis::Y => ([d, height, d], z, x),
                    Axis::Z => ([d, d, height], x, y),
                }
            }
        }
    }
}

impl<K: Kernel> Engine<K> {
    fn gauge(&self, g: &Keepout) -> Result<ValidatedSolid<K::Shape>> {
        let op = match g.shape {
            GaugeShape::Box(size) => Op::Box(size),
            GaugeShape::Cylinder { radius, height, .. } => Op::Cylinder(radius, height),
        };
        let k = self.kernel.as_ref();
        let local = ValidatedSolid::check(k, k.make(&op, &[], 0).map_err(query_error)?, 1)?;
        let (_, u, v) = g.axes();
        let frame = Frame::new(g.center, u, v).ok_or_else(|| invalid("invalid keepout frame"))?;
        self.place(&local, frame)
    }

    pub(super) fn check_keepouts(&self, gauges: &[Keepout], report: &mut Json) -> Result<()> {
        let mut remaining = MAX_PAIRS - report["distinct_pairs"].as_u64().unwrap() as usize;
        let mut candidate_count = 0;
        for g in gauges {
            let solid = self.gauge(g).map_err(|e| e.at(0, &g.id))?;
            let bbox = solid.summary().bbox;
            let candidates = self.bounds_candidates(bbox, g.minimum + TOL.length);
            if candidates.len() > remaining {
                let reason = format!(
                    "keepout needs {} candidate pairs, {remaining} of {MAX_PAIRS} remaining; split the request or narrow the gauge",
                    candidates.len()
                );
                return Err(Error::new("E_BUDGET", reason).at(0, &g.id));
            }
            remaining -= candidates.len();
            candidate_count += candidates.len();
            let mut pairs = Vec::with_capacity(candidates.len());
            let (mut violations, mut unresolved, mut unchecked) = (0, 0, 0);
            let label = format!("keepout:{}", g.id);
            for name in candidates {
                let measurement =
                    proximity::measure(self.kernel.as_ref(), &solid, &self.parts[name].solid);
                match measurement.meets(g.minimum) {
                    Some(true) => (),
                    Some(false) => violations += 1,
                    None => {
                        unresolved += 1;
                        if matches!(measurement, proximity::Measurement::Unchecked(..)) {
                            unchecked += 1;
                        }
                    }
                }
                pairs.push(measurement.report((&label, name), g.minimum));
            }
            let (key, status) = if violations > 0 {
                ("violations", "violation")
            } else if unresolved > 0 {
                ("unresolved", "unresolved")
            } else {
                ("passed", "pass")
            };
            report[key] = json!(report[key].as_u64().unwrap() + 1);
            // Top-level counts classify requirements, not their individual pairs.
            // A known violation takes precedence; retain partial evidence below.
            if violations == 0 && unchecked > 0 {
                report["unchecked"] = json!(report["unchecked"].as_u64().unwrap() + 1);
            }
            let mut row = json!(g);
            row["type"] = json!("keepout");
            row["status"] = json!(status);
            row["evidence"] = json!({
                "bbox":bbox, "selected":self.parts.len(),
                "excluded_by_bounds":self.parts.len()-pairs.len(),
                "candidate_count":pairs.len(), "pairs":pairs,
                "violations":violations, "unresolved":unresolved, "unchecked":unchecked
            });
            report["results"].as_array_mut().unwrap().push(row);
        }
        report["status"] = json!(if report["violations"] != 0 {
            "violation"
        } else if report["unresolved"] != 0 {
            "unresolved"
        } else {
            "pass"
        });
        report["keepout_count"] = json!(gauges.len());
        report["keepout_pairs"] = json!(candidate_count);
        report["limitations"].as_array_mut().unwrap().push(json!("Keepouts are temporary world-space test volumes against every visible body, not delivered parts. Only the stated pose, extent and minimum are checked."));
        Ok(())
    }
}
