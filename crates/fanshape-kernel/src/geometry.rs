//! Right-handed orthonormal frames. Points are in mm; directions carry no translation.
use crate::{Point2, Point3, TOL, Vector3};
use serde::Serialize;

pub fn dot(a: Vector3, b: Vector3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub fn cross([x, y, z]: Vector3, [a, b, c]: Vector3) -> Vector3 {
    [y * c - z * b, z * a - x * c, x * b - y * a]
}
pub fn sub(a: Point3, b: Point3) -> Vector3 {
    std::array::from_fn(|i| a[i] - b[i])
}
#[inline]
pub fn along(p: Point3, v: Vector3, t: f64) -> Point3 {
    std::array::from_fn(|i| p[i] + v[i] * t)
}
pub fn norm([x, y, z]: Vector3) -> f64 {
    x.hypot(y).hypot(z)
}
pub fn unit(v: Vector3) -> Option<Vector3> {
    let n = norm(v);
    (n.is_finite() && n >= TOL.fuzzy).then(|| v.map(|x| x / n))
}
/// A stable representative for an unoriented axis, never for an outward normal.
pub fn canonical(v: Vector3) -> Vector3 {
    let largest = v.iter().copied().map(f64::abs).fold(0., f64::max);
    if v.into_iter()
        .find(|x| x.abs() >= largest - TOL.direction)
        .is_some_and(|x| x < 0.)
    {
        v.map(|x| -x)
    } else {
        v
    }
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq)]
pub struct Frame {
    origin: Point3,
    u: Vector3,
    v: Vector3,
    normal: Vector3,
}
impl Frame {
    pub fn new(origin: Point3, u: Vector3, v: Vector3) -> Option<Self> {
        let (u, v) = (unit(u)?, unit(v)?);
        if !origin.into_iter().all(f64::is_finite) || dot(u, v).abs() > TOL.direction {
            return None;
        }
        let normal = unit(cross(u, v))?;
        Some(Self {
            origin,
            u,
            v: cross(normal, u),
            normal,
        })
    }
    /// Right-handed rotation about the local origin, followed by translation.
    pub fn axis_angle(origin: Point3, axis: Vector3, radians: f64) -> Option<Self> {
        Self::rotation(origin, axis, radians.sin_cos())
    }
    /// Quarter turns about Cartesian axes are signed permutations. Decide on
    /// the original degree input; never snap a nearby angle or a tilted axis.
    pub fn cardinal_turn(origin: Point3, axis: Vector3, degrees: f64) -> Option<Self> {
        if degrees % 90. != 0. || axis.iter().filter(|&&v| v != 0.).count() != 1 {
            return None;
        }
        let turn = ((degrees % 360.) / 90.) as i32;
        let trig = [(0., 1.), (1., 0.), (0., -1.), (-1., 0.)];
        Self::rotation(origin, axis, trig[turn.rem_euclid(4) as usize])
    }
    pub fn axis_degrees(origin: Point3, axis: Vector3, degrees: f64) -> Option<Self> {
        Self::cardinal_turn(origin, axis, degrees)
            .or_else(|| Self::axis_angle(origin, axis, degrees.to_radians()))
    }
    fn rotation(origin: Point3, axis: Vector3, (s, c): (f64, f64)) -> Option<Self> {
        let axis = unit(axis)?;
        let rotate = |p: Vector3| {
            along(
                along(p.map(|x| x * c), cross(axis, p), s),
                axis,
                dot(axis, p) * (1. - c),
            )
        };
        Self::new(origin, rotate([1., 0., 0.]), rotate([0., 1., 0.]))
    }
    pub fn u(self) -> Vector3 {
        self.u
    }
    pub fn v(self) -> Vector3 {
        self.v
    }
    pub fn from_normal(origin: Point3, normal: Vector3) -> Option<Self> {
        let n = unit(normal)?;
        let mut seed = [0.; 3];
        // Resolve near-ties in XYZ order so exchange roundoff cannot rotate
        // the datum by a quarter turn on e.g. an almost horizontal face.
        let min = n.into_iter().map(f64::abs).fold(1., f64::min);
        let least = n.iter().position(|x| x.abs() <= min + TOL.direction)?;
        seed[least] = 1.;
        let v = unit(cross(n, seed))?;
        Self::new(origin, cross(v, n), v)
    }
    pub fn origin(self) -> Point3 {
        self.origin
    }
    pub fn normal(self) -> Vector3 {
        self.normal
    }
    #[inline]
    pub fn direction(self, [x, y, z]: Vector3) -> Vector3 {
        std::array::from_fn(|i| x * self.u[i] + y * self.v[i] + z * self.normal[i])
    }
    #[inline]
    pub fn transform(self, p: Point3) -> Point3 {
        along(self.origin, self.direction(p), 1.)
    }
    pub fn world(self, [x, y]: Point2) -> Point3 {
        self.transform([x, y, 0.])
    }
    pub fn local(self, p: Point3) -> Point3 {
        let d = sub(p, self.origin);
        [dot(self.u, d), dot(self.v, d), dot(self.normal, d)]
    }
    pub fn inverse(self) -> Self {
        let column = |i| [self.u[i], self.v[i], self.normal[i]];
        Self {
            origin: self.local([0.; 3]),
            u: column(0),
            v: column(1),
            normal: column(2),
        }
    }
    /// Transform from the child coordinate system to this frame's parent.
    pub fn compose(self, child: Self) -> Self {
        Self {
            origin: self.transform(child.origin),
            u: self.direction(child.u),
            v: self.direction(child.v),
            normal: self.direction(child.normal),
        }
    }
    // Rz Ry Rx maps the XY basis to u,v and +Z to their cross product.
    pub fn rotations(self) -> [f64; 3] {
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn signed_permutations_preserve_exact_planes_without_snapping_neighbors() {
        let o = [0.; 3];
        let p = [3., -5., 208.];
        for axis in [[1., 0., 0.], [0., -1., 0.], [0., 0., 2.]] {
            for i in -8..=8 {
                let degrees = 90. * f64::from(i);
                let frame = Frame::axis_degrees(o, axis, degrees).unwrap();
                let reference = Frame::axis_angle(o, axis, degrees.to_radians()).unwrap();
                assert_eq!(frame.inverse().transform(frame.transform(p)), p);
                assert!(frame.transform(p).iter().all(|x| x.fract() == 0.));
                assert!(norm(sub(frame.transform(p), reference.transform(p))) < 1e-10);
            }
        }
        assert!(Frame::cardinal_turn(o, [1., 1e-15, 0.], 90.).is_none());
        assert!(Frame::cardinal_turn(o, [1., 0., 0.], 90f64.next_up()).is_none());
        assert!(Frame::cardinal_turn(o, [0.; 3], 0.).is_none());
    }
    #[test]
    fn round_trip_and_composition() {
        let p = [1., 2., 3.];
        let a = Frame::from_normal([4., 5., 6.], [-1., 3., 2.]).unwrap();
        for n in [[0., 0., -1.], [0., 1., 0.], [-4., 2., 0.1]] {
            let b = Frame::from_normal([-2., 1., 8.], n).unwrap();
            assert!(norm(sub(b.normal(), unit(n).unwrap())) < 1e-12);
            assert!(norm(sub(b.local(b.transform(p)), p)) < 1e-12);
            assert!(norm(sub(b.inverse().transform(b.transform(p)), p)) < 1e-12);
            assert!(norm(sub(a.compose(b).transform(p), a.transform(b.transform(p)))) < 1e-12);
        }
        assert!(Frame::from_normal(p, [0.; 3]).is_none());
        assert!(Frame::new(p, p, p).is_none());
        let flat = Frame::from_normal(p, [1e-13, 0., 1.]).unwrap();
        assert!(norm(sub(flat.u, [1., 0., 0.])) < 1e-12);
    }
}
