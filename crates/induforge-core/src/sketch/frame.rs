use super::*;
use induforge_kernel::Point3;
pub(crate) struct Frame {
    pub origin: Point3,
    u: Point3,
    v: Point3,
}
fn vector(c: &Call, key: &str, default: Point3) -> Result<Point3> {
    let Some(v) = c.args.get(key) else {
        return Ok(default);
    };
    let [a, b, d] = v.list()? else {
        return Err(invalid("frame vectors require three coordinates"));
    };
    Ok([a.num()?, b.num()?, d.num()?])
}
fn unit(v: Point3) -> Result<Point3> {
    let n = v[0].hypot(v[1]).hypot(v[2]);
    if !n.is_finite() || n < TOL.fuzzy {
        return Err(error("degenerate sketch axis"));
    }
    Ok(v.map(|x| x / n))
}
impl Frame {
    pub fn read(c: &Call) -> Result<Option<Self>> {
        let inline = ["origin", "u", "v"].iter().any(|k| c.args.contains_key(*k));
        if let Some(frame) = c.args.get("frame") {
            if inline {
                return Err(invalid("frame conflicts with origin/u/v"));
            }
            return Self::read(frame.call()?);
        }
        if !inline {
            return Ok(None);
        }
        let origin = vector(c, "origin", [0.; 3])?;
        if origin.iter().any(|v| v.abs() > 1e9) {
            return Err(error("frame origin outside ±1e9 mm"));
        }
        let u = unit(vector(c, "u", [1., 0., 0.])?)?;
        let v = unit(vector(c, "v", [0., 1., 0.])?)?;
        let dot = u[0] * v[0] + u[1] * v[1] + u[2] * v[2];
        if dot.abs() > TOL.direction {
            return Err(error("sketch u and v must be perpendicular"));
        }
        let v = unit(std::array::from_fn(|i| v[i] - dot * u[i]))?;
        Ok(Some(Self { origin, u, v }))
    }
    pub fn world(&self, [x, y]: [f64; 2]) -> Point3 {
        std::array::from_fn(|i| self.origin[i] + x * self.u[i] + y * self.v[i])
    }
    // Rz Ry Rx maps the XY basis to u,v and +Z to their cross product.
    pub fn rotations(&self) -> [f64; 3] {
        let [x, y, z] = self.u;
        let [vx, vy, vz] = self.v;
        let h = x.hypot(y);
        let (roll, yaw) = if h < 1e-14 {
            (0., (-vx).atan2(vy))
        } else {
            (vz.atan2(x * vy - y * vx), y.atan2(x))
        };
        [roll, (-z).atan2(h), yaw].map(f64::to_degrees)
    }
}
