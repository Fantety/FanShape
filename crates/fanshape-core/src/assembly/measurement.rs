//! Read-only instruments. Endpoints are definition-local, including on
//! rigid subassembly leaves. Measurements never supply solver equations.
use super::*;
use crate::{Engine, Measurement, MeasurementType};
use fanshape_kernel::{
    Kernel,
    geometry::{cross, dot, norm, sub},
};
use std::collections::BTreeSet;

struct Endpoint {
    root: usize,
    child: Option<Frame>,
}
impl Endpoint {
    fn frame(&self, poses: &[Frame]) -> Frame {
        let root = poses[self.root];
        self.child.map_or(root, |child| root.compose(child))
    }
}
struct Instrument<'a> {
    spec: &'a Measurement,
    a: Endpoint,
    b: Endpoint,
    da: Vector3,
    db: Vector3,
    normal: Vector3,
    min: Option<f64>,
    max: Option<f64>,
    sampled: usize,
    violations: usize,
}
impl<'a> Instrument<'a> {
    fn new(s: &'a Measurement, a: Endpoint, b: Endpoint) -> Result<Self> {
        let signed = matches!(s.kind, MeasurementType::SignedAngle);
        let axis = signed || matches!(s.kind, MeasurementType::AxisAngle);
        let project = matches!(
            s.kind,
            MeasurementType::ProjectedDisplacement | MeasurementType::AxisOffset
        );
        if (axis && (s.pa.is_some() || s.pb.is_some()))
            || s.da.is_some() != (axis || project)
            || s.db.is_some() != axis
            || s.normal.is_some() != signed
            || s.range
                .is_some_and(|[lo, hi]| !lo.is_finite() || !hi.is_finite() || lo > hi)
            || [s.pa, s.pb]
                .into_iter()
                .flatten()
                .flatten()
                .any(|n| !n.is_finite() || n.abs() > 1e9)
        {
            return Err(invalid(format!(
                "{}: invalid measurement fields or range; point_distance uses pa/pb, projected_displacement/axis_offset add da, axis_angle only da/db, signed_angle adds normal",
                s.id
            )));
        }
        let direction = |d| {
            unit(d).ok_or_else(|| invalid(format!("{}: expected a nonzero local direction", s.id)))
        };
        Ok(Instrument {
            spec: s,
            a,
            b,
            da: direction(s.da.unwrap_or(Z))?,
            db: direction(s.db.unwrap_or(Z))?,
            normal: direction(s.normal.unwrap_or(Z))?,
            min: None,
            max: None,
            sampled: 0,
            violations: 0,
        })
    }

    fn unit(&self) -> &'static str {
        if matches!(
            self.spec.kind,
            MeasurementType::AxisAngle | MeasurementType::SignedAngle
        ) {
            "deg"
        } else {
            "mm"
        }
    }
    fn sample(&mut self, poses: &[Frame]) -> Json {
        let s = self.spec;
        let a = self.a.frame(poses);
        let b = self.b.frame(poses);
        let delta = sub(
            b.transform(s.pb.unwrap_or(ZERO)),
            a.transform(s.pa.unwrap_or(ZERO)),
        );
        let value = match s.kind {
            MeasurementType::PointDistance => norm(delta),
            MeasurementType::AxisOffset => norm(cross(delta, a.direction(self.da))),
            MeasurementType::ProjectedDisplacement => dot(delta, a.direction(self.da)),
            MeasurementType::AxisAngle => {
                let (da, db) = (a.direction(self.da), b.direction(self.db));
                norm(cross(da, db)).atan2(dot(da, db)).to_degrees()
            }
            MeasurementType::SignedAngle => {
                // n x d is the planar projection rotated by 90 degrees. Rotating
                // both projected axes preserves their right-handed signed angle.
                let n = a.direction(self.normal);
                let (Some(da), Some(db)) = (
                    unit(cross(n, a.direction(self.da))),
                    unit(cross(n, b.direction(self.db))),
                ) else {
                    return json!({"id":s.id,"status":"unresolved","reason":"direction has no stable projection perpendicular to normal"});
                };
                dot(n, cross(da, db)).atan2(dot(da, db)).to_degrees()
            }
        };
        if !value.is_finite() {
            return json!({"id":s.id,"status":"unresolved","reason":"non-finite measurement"});
        }
        self.sampled += 1;
        self.min = Some(self.min.map_or(value, |x| x.min(value)));
        self.max = Some(self.max.map_or(value, |x| x.max(value)));
        let status = match s.range {
            None => "measured",
            Some([lo, hi]) if (lo..=hi).contains(&value) => "pass",
            _ => {
                self.violations += 1;
                "violation"
            }
        };
        json!({"id":s.id,"value":value,"unit":self.unit(),"status":status})
    }
}
pub(super) struct Instruments<'a> {
    rows: Vec<Instrument<'a>>,
    steps: usize,
}
impl<'a> Instruments<'a> {
    pub(super) fn new<K: Kernel>(
        assembly: &Assembly,
        engine: &Engine<K>,
        names: &[String],
        specs: &'a [Measurement],
        steps: usize,
    ) -> Result<Self> {
        if specs.len() > 64 || specs.len().saturating_mul(steps) > 2048 {
            return Err(Error::new(
                "E_BUDGET",
                "up to 64 measurements and 2048 measurement samples",
            ));
        }
        let endpoint = |name: &str| -> Result<Endpoint> {
            let parent = name.split('/').next().unwrap();
            let root = names
                .binary_search_by(|s| s.as_str().cmp(parent))
                .map_err(|_| invalid(format!("unknown measurement instance: {name}")))?;
            let child = if name.contains('/') {
                let leaf = engine
                    .leaves
                    .get(name)
                    .ok_or_else(|| invalid(format!("unknown measurement leaf: {name}")))?;
                Some(assembly.instances[parent].pose.inverse().compose(leaf.pose))
            } else {
                None
            };
            Ok(Endpoint { root, child })
        };
        let mut ids = BTreeSet::new();
        let mut rows = vec![];
        for s in specs {
            if s.id.trim().is_empty()
                || s.id.len() > 128
                || s.id.chars().any(char::is_control)
                || !ids.insert(&s.id)
            {
                return Err(invalid("expected distinct measurement ids of 1..128 bytes"));
            }
            rows.push(Instrument::new(s, endpoint(&s.a)?, endpoint(&s.b)?)?);
        }
        Ok(Self { rows, steps })
    }
    pub(super) fn sample(&mut self, poses: &[Frame], frame: &mut Json) {
        if !self.rows.is_empty() {
            frame["measurements"] =
                Json::Array(self.rows.iter_mut().map(|r| r.sample(poses)).collect());
        }
    }
    pub(super) fn report(&self, report: &mut Json) {
        if self.rows.is_empty() {
            return;
        }
        let mut sums = vec![];
        let (mut passed, mut measured, mut violations, mut unchecked) = (0, 0, 0, 0);
        for r in &self.rows {
            let missing = self.steps - r.sampled;
            let status = if r.violations > 0 {
                "violation"
            } else if missing > 0 {
                "unresolved"
            } else if r.spec.range.is_none() {
                "measured"
            } else {
                "pass"
            };
            if r.spec.range.is_some() {
                passed += r.sampled - r.violations;
            } else {
                measured += r.sampled;
            }
            violations += r.violations;
            unchecked += missing;
            sums.push(json!({
                "id":r.spec.id,"type":r.spec.kind,"unit":r.unit(),"min":r.min,"max":r.max,
                "range":r.spec.range,"sampled":r.sampled,"unchecked":missing,
                "violations":r.violations,"status":status
            }));
        }
        report["measurement_summary"] = Json::Array(sums);
        report["measurement_counts"] = json!({
            "pass":passed,"measured":measured,"violation":violations,"unchecked":unchecked
        });
    }
}
impl Assembly {
    pub(crate) fn measure_pose<K: Kernel>(
        &self,
        engine: &Engine<K>,
        specs: &[Measurement],
        out: &mut Json,
    ) -> Result<()> {
        let names = self.instances.keys().cloned().collect::<Vec<_>>();
        let poses = self.instances.values().map(|i| i.pose).collect::<Vec<_>>();
        let mut instruments = Instruments::new(self, engine, &names, specs, 1)?;
        instruments.sample(&poses, out);
        instruments.report(out);
        Ok(())
    }
}

// The supervisor reuses the same instruments on explicit world-frame witnesses.
impl Measurement {
    fn fixed_instrument(&self) -> Result<Instrument<'_>> {
        Instrument::new(
            self,
            Endpoint {
                root: 0,
                child: None,
            },
            Endpoint {
                root: 1,
                child: None,
            },
        )
    }
    pub(crate) fn validate_fields(&self) -> Result<()> {
        self.fixed_instrument().map(drop)
    }
    pub(crate) fn reading(&self, a: Option<Frame>, b: Option<Frame>) -> Json {
        if let (Some(a), Some(b)) = (a, b) {
            return self
                .fixed_instrument()
                .expect("validated instrument")
                .sample(&[a, b]);
        }
        json!({"id":self.id,"status":"unresolved","reason":"missing assembly endpoint","a":self.a,"b":self.b})
    }
}
