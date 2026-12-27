//! A joint describes frame B in frame A, never in world axes. The same
//! coordinates are used for initialization, residuals and measured evidence.
use super::*;
use crate::numeric::RESIDUAL;
use fanshape_kernel::geometry::{along, cross, dot};

const X: Vector3 = [1., 0., 0.];
const Y: Vector3 = [0., 1., 0.];
const PITCH_MAX: f64 = 89.999;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Revolute,
    Prismatic,
    Cylindrical,
    Spherical,
    Planar,
}
#[derive(Clone, PartialEq)]
pub(super) struct Joint {
    kind: Kind,
    pub fa: Frame,
    pub fb: Frame,
    pub coordinates: Vec<Coordinate>,
}
#[derive(Clone, PartialEq)]
pub(super) struct Coordinate {
    pub name: &'static str,
    pub target: Option<f64>,
    limit: Option<[f64; 2]>,
}
fn wrapped(degrees: f64) -> f64 {
    (degrees + 180.).rem_euclid(360.) - 180.
}
impl Coordinate {
    fn linear(&self) -> bool {
        matches!(self.name, "travel" | "x" | "y")
    }
    pub fn validate(&self, v: f64) -> Result<()> {
        let max = if self.name == "pitch" {
            PITCH_MAX
        } else if self.linear() {
            1e9
        } else {
            1e6
        };
        if !v.is_finite() || v.abs() > max {
            return Err(invalid(format!("{} must be within ±{max}", self.name)));
        }
        Ok(())
    }
    fn check(&self, m: &Mate, value: f64, tolerance: f64) -> Result<()> {
        if let Some([lo, hi]) = self.limit
            && (value < lo - tolerance || value > hi + tolerance)
        {
            return Err(m.failure(
                "E_JOINT_LIMIT",
                &format!("{}={value} outside [{lo},{hi}]", self.name),
                std::iter::empty(),
            ));
        }
        Ok(())
    }
    fn measure(&self, relative: Frame) -> f64 {
        let v = match self.name {
            "x" => relative.origin()[0],
            "y" => relative.origin()[1],
            "travel" => relative.origin()[2],
            "roll" => relative.rotations()[0],
            "pitch" => relative.rotations()[1],
            _ => relative.rotations()[2],
        };
        if self.linear() || self.name == "pitch" {
            return v;
        }
        // A pose has no turn counter. Preserve an explicit driver's branch;
        // for a passive angle choose the representative nearest the limit center.
        let reference = self
            .target
            .or_else(|| self.limit.map(|[a, b]| (a + b) * 0.5))
            .unwrap_or(0.);
        reference + wrapped(v - reference)
    }
    fn initial(&self, relative: Frame) -> f64 {
        self.target.unwrap_or_else(|| {
            let v = self.measure(relative);
            self.limit.map_or(v, |[lo, hi]| v.clamp(lo, hi))
        })
    }
}
impl Joint {
    pub fn parse(c: &Call, frames: &Reader) -> Result<Option<Self>> {
        let (kind, keys): (_, &[&str]) = match c.name.as_str() {
            "revolute" => (Kind::Revolute, &["angle"]),
            "prismatic" => (Kind::Prismatic, &["travel"]),
            "cylindrical" => (Kind::Cylindrical, &["angle", "travel"]),
            "planar" => (Kind::Planar, &["x", "y", "angle"]),
            "spherical" => (Kind::Spherical, &["roll", "pitch", "yaw"]),
            _ => return Ok(None),
        };
        let frame = |key: &str| -> Result<Frame> {
            match c.args.get(key) {
                Some(v) => frames.required(v.call()?),
                None => Ok(Frame::new(ZERO, X, Y).unwrap()),
            }
        };
        let mut coordinates = vec![];
        for &name in keys {
            let target = c.args.get(name).map(Value::num).transpose()?;
            let limit = if let Some(v) = c.args.get(&format!("{name}_limit")) {
                let [lo, hi] = v.list()? else {
                    return Err(invalid(format!("{name}_limit requires [min,max]")));
                };
                let (lo, hi) = (lo.num()?, hi.num()?);
                if lo >= hi {
                    return Err(invalid(format!(
                        "{name}_limit requires min < max; use a target to lock"
                    )));
                }
                Some([lo, hi])
            } else {
                None
            };
            let entry = Coordinate {
                name,
                target,
                limit,
            };
            for v in target.into_iter().chain(limit.into_iter().flatten()) {
                entry.validate(v)?;
            }
            coordinates.push(entry);
        }
        Ok(Some(Self {
            kind,
            fa: frame("fa")?,
            fb: frame("fb")?,
            coordinates,
        }))
    }
    pub fn position(&self) -> Position {
        match self.kind {
            Kind::Revolute | Kind::Spherical => Position::Point,
            Kind::Prismatic | Kind::Cylindrical => Position::Axis(self.fa.normal()),
            Kind::Planar => Position::Offset(self.fa.normal(), 0.),
        }
    }
    pub fn alignment(&self) -> Option<Angle> {
        (self.kind != Kind::Spherical).then(|| Angle {
            da: self.fa.normal(),
            db: self.fb.normal(),
            radians: 0.,
        })
    }
    pub fn translations(&self) -> impl Iterator<Item = (Vector3, f64)> + '_ {
        self.coordinates.iter().filter_map(|c| {
            Some((
                match c.name {
                    "x" => self.fa.u(),
                    "y" => self.fa.v(),
                    "travel" => self.fa.normal(),
                    _ => return None,
                },
                c.target?,
            ))
        })
    }
    pub fn rotations(&self, a: Frame, b: Frame, mut row: impl FnMut(f64, Vector3)) {
        let a = a.compose(self.fa);
        let b = b.compose(self.fb);
        let relative = a.inverse().compose(b);
        let n = a.normal();
        if self.kind == Kind::Prismatic {
            row(wrapped(relative.rotations()[2]).to_radians(), n);
        }
        for c in &self.coordinates {
            let Some(target) = c.target else { continue };
            if c.linear() {
                continue;
            }
            let axis = if c.name == "angle" {
                n
            } else {
                // Dual basis to the instantaneous Z-Y-X Euler axes (Z_A,
                // Y_after_yaw, X_B). The pole is rejected at verification.
                let x = b.u();
                let d = dot(x, n);
                let scale = (1. - d * d).max(1e-12);
                match c.name {
                    "pitch" => unit(cross(n, x)).unwrap_or(a.v()),
                    "roll" => along(x, n, -d).map(|v| v / scale),
                    _ => along(n, x, -d).map(|v| v / scale),
                }
            };
            row((c.measure(relative) - target).to_radians(), axis);
        }
    }
    fn relative(&self, m: &Mate, poses: &[Frame]) -> Frame {
        poses[m.a]
            .compose(self.fa)
            .inverse()
            .compose(poses[m.b].compose(self.fb))
    }
    fn transform(&self, relative: Frame) -> Frame {
        let mut p = ZERO;
        let mut angles = ZERO;
        for c in &self.coordinates {
            let v = c.initial(relative);
            match c.name {
                "x" => p[0] = v,
                "y" => p[1] = v,
                "travel" => p[2] = v,
                "roll" => angles[0] = v,
                "pitch" => angles[1] = v,
                _ => angles[2] = v,
            }
        }
        let [roll, pitch, yaw] = angles.map(f64::to_radians);
        let offset = Frame::axis_angle(p, Z, yaw)
            .unwrap()
            .compose(Frame::axis_angle(ZERO, Y, pitch).unwrap())
            .compose(Frame::axis_angle(ZERO, X, roll).unwrap());
        self.fa.compose(offset).compose(self.fb.inverse())
    }
    pub fn evidence(&self, m: &Mate, poses: &[Frame]) -> Result<Json> {
        let relative = self.relative(m, poses);
        let singular = self.kind == Kind::Spherical
            && relative.rotations()[1].abs() > PITCH_MAX + RESIDUAL.to_degrees();
        let mut values = serde_json::Map::new();
        for c in &self.coordinates {
            if singular && (c.target.is_some() || c.limit.is_some()) {
                return Err(m.failure(
                    "E_ASSEMBLY_CONVERGENCE",
                    "spherical Euler pole; change joint datums",
                    std::iter::empty(),
                ));
            }
            let v = c.measure(relative);
            c.check(
                m,
                v,
                if c.linear() {
                    RESIDUAL
                } else {
                    RESIDUAL.to_degrees()
                },
            )?;
            let unit = if c.linear() { "mm" } else { "deg" };
            values.insert(
                c.name.into(),
                json!({
                    "value":v, "unit":unit, "target":c.target, "limit":c.limit
                }),
            );
        }
        Ok(json!({"fa":self.fa,"fb":self.fb,"coordinates":values,"singular":singular}))
    }
}

// Propagate exact joint transforms down a spanning forest from fixed bodies.
// Preserve passive coordinates from the previous *relative* pose, even when
// an upstream driver moves. All constraints are then solved and checked together.
pub(super) fn seed(
    group: &[usize],
    mates: &[&Mate],
    grounded: &[bool],
    poses: &mut [Frame],
) -> Result<()> {
    let joints = mates
        .iter()
        .filter_map(|&m| Some((m, m.joint.as_ref()?)))
        .collect::<Vec<_>>();
    if joints.is_empty() {
        return Ok(());
    }
    for (m, j) in &joints {
        for c in &j.coordinates {
            if let Some(v) = c.target {
                c.validate(v)?;
                // Preserve inclusive endpoints under arithmetic such as 0.1 + 0.2.
                c.check(m, v, 8. * f64::EPSILON * v.abs().max(1.))?;
            }
        }
    }
    let old = poses.to_vec();
    let mut known = grounded.to_vec();
    let mut adjacency = vec![vec![]; poses.len()];
    for (i, (m, _)) in joints.iter().enumerate() {
        adjacency[m.a].push(i);
        adjacency[m.b].push(i);
    }
    let mut queue = std::collections::VecDeque::new();
    queue.extend(group.iter().copied().filter(|&i| known[i]));
    let mut roots = group.iter().copied();
    loop {
        let parent = if let Some(i) = queue.pop_front() {
            i
        } else if let Some(i) = roots.find(|&i| !known[i]) {
            known[i] = true;
            i
        } else {
            break;
        };
        for &index in &adjacency[parent] {
            let (m, j) = joints[index];
            let child = if parent == m.a { m.b } else { m.a };
            if known[child] {
                continue;
            }
            let t = j.transform(j.relative(m, &old));
            let delta = if parent == m.a { t } else { t.inverse() };
            let p = poses[parent].compose(delta);
            if p.origin().iter().any(|v| v.abs() > 1e9) {
                return Err(invalid("joint pose outside ±1e9 mm").at(m.line, &m.name));
            }
            poses[child] = Frame::new(p.origin(), p.u(), p.v())
                .ok_or_else(|| invalid("invalid joint pose"))?;
            known[child] = true;
            queue.push_back(child);
        }
    }
    Ok(())
}
