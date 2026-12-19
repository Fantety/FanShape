//! The vector center -> axis is the oriented major semi-axis. Only the
//! minor radius adds a scalar unknown. Trimming uses eccentric anomaly,
//! not the polar angle of the end points.
use super::*;
use induforge_kernel::{Point2, Segment};
use std::f64::consts::TAU;

#[derive(Clone, Copy)]
pub(super) struct Trim {
    pub a: usize,
    pub b: usize,
    pub clockwise: bool,
}
#[derive(Clone, Copy)]
pub(super) struct Ellipse {
    pub center: usize,
    pub axis: usize,
    pub minor: usize,
    pub trim: Option<Trim>,
}
impl Curve {
    pub(super) fn ellipse(self) -> Result<Ellipse> {
        if let Self::Ellipse(e) = self {
            Ok(e)
        } else {
            Err(error("expected an ellipse or elliptic arc"))
        }
    }
    // A circular projection is the equal-radii limit of an ellipse. Keep the
    // same dimension relation when a parametric tilt passes through zero.
    pub(super) fn axes(self) -> Result<[Term; 2]> {
        match self {
            Self::Ellipse(e) => Ok(e.radii()),
            Self::Circle { .. } | Self::Arc { .. } => Ok([self.circle()?.1; 2]),
            Self::Line(..) => Err(error("equal_axes requires circular or elliptic curves")),
        }
    }
    pub(super) fn center(self) -> Result<usize> {
        match self {
            Self::Circle { center, .. } | Self::Arc { center, .. } => Ok(center),
            Self::Ellipse(e) => Ok(e.center),
            _ => Err(error("expected a curve with a center")),
        }
    }
}
impl Ellipse {
    pub fn radii(self) -> [Term; 2] {
        [length(self.center, self.axis), Coordinate(self.minor)]
    }
    pub fn incidence(self, p: usize) -> Term {
        OnEllipse(self.center, self.axis, self.minor, p)
    }
    pub fn support(self, a: usize, b: usize) -> Term {
        EllipseSupport(self.center, self.axis, self.minor, a, b)
    }
    pub fn dimensions(self, x: &[f64]) -> (f64, f64, f64) {
        let (u, v) = delta(x, self.center, self.axis);
        (u.hypot(v), x[self.minor], v.atan2(u))
    }
    pub fn validate(self, x: &[f64]) -> Result<()> {
        let (a, b, _) = self.dimensions(x);
        if b <= TOL.fuzzy || a <= TOL.fuzzy || b > a + crate::numeric::RESIDUAL {
            return Err(Error::new(
                "E_SKETCH_DEGENERATE",
                "ellipse requires major radius >= minor radius > tolerance",
            ));
        }
        if let Some(t) = self.trim {
            let (u, v) = delta(x, t.a, t.b);
            if u.hypot(v) <= TOL.fuzzy {
                return Err(Error::new(
                    "E_SKETCH_DEGENERATE",
                    "elliptic arc needs distinct endpoints; use sellipse for a full turn",
                ));
            }
        }
        Ok(())
    }
    fn parameter(self, x: &[f64], p: Point2) -> f64 {
        let (a, b, angle) = self.dimensions(x);
        let (s, c) = angle.sin_cos();
        let (u, v) = (p[0] - x[self.center], p[1] - x[self.center + 1]);
        ((v * c - u * s) * a).atan2((u * c + v * s) * b)
    }
    fn interval(self, x: &[f64]) -> (f64, f64) {
        let Some(t) = self.trim else { return (0., TAU) };
        let at = |p: usize| self.parameter(x, [x[p], x[p + 1]]);
        let start = at(t.a);
        let sign = if t.clockwise { -1. } else { 1. };
        (start, sign * ((at(t.b) - start) * sign).rem_euclid(TAU))
    }
    pub fn segment(self, x: &[f64], reverse: bool) -> Segment {
        let (major, minor, angle) = self.dimensions(x);
        let (start, sweep) = self.interval(x);
        Segment::Ellipse {
            center: [x[self.center], x[self.center + 1]],
            major,
            // Equal-radius constraints may leave a sub-residual inversion.
            minor: minor.min(major),
            angle,
            start: if reverse { start + sweep } else { start },
            sweep: if reverse { -sweep } else { sweep },
        }
    }
    pub fn contains(self, x: &[f64], p: Point2) -> bool {
        let Some(t) = self.trim else { return true };
        let (start, sweep) = self.interval(x);
        let at = ((self.parameter(x, p) - start) * sweep.signum()).rem_euclid(TAU);
        at <= sweep.abs()
            || [t.a, t.b]
                .into_iter()
                .any(|i| (x[i] - p[0]).hypot(x[i + 1] - p[1]) <= TOL.length)
    }
    // The contact point of an ellipse and a tangent is generally NOT the
    // orthogonal projection of its center onto the supporting line.
    pub fn contact(self, x: &[f64], i: usize, j: usize) -> Point2 {
        let (a, b, angle) = self.dimensions(x);
        let (s, c) = angle.sin_cos();
        let (dx, dy) = delta(x, i, j);
        let (u, v) = delta(x, i, self.center);
        let side = (dy * u - dx * v).signum();
        let (p, q) = (a * (dx * s - dy * c), b * (dx * c + dy * s));
        let k = side / p.hypot(q);
        [
            x[self.center] + k * (a * p * c - b * q * s),
            x[self.center + 1] + k * (a * p * s + b * q * c),
        ]
    }
    pub fn report(self, x: &[f64]) -> Json {
        let (a, b, angle) = self.dimensions(x);
        let mut data = json!({"kind":"ellipse","major_radius":a,"minor_radius":b,"angle_deg":angle.to_degrees(),
            "center":[x[self.center],x[self.center+1]],"axis_point":[x[self.axis],x[self.axis+1]]});
        if let Some(t) = self.trim {
            let (start, sweep) = self.interval(x);
            data["kind"] = json!("elliptic_arc");
            data["clockwise"] = json!(t.clockwise);
            data["start_param_deg"] = json!(start.to_degrees().rem_euclid(360.));
            data["sweep_param_deg"] = json!(sweep.abs().to_degrees());
            data["start"] = json!([x[t.a], x[t.a + 1]]);
            data["end"] = json!([x[t.b], x[t.b + 1]]);
        }
        data
    }
}
