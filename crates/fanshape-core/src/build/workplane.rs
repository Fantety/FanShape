use super::*;
pub(super) struct Workplane {
    pub axis: usize,
    pub side: usize,
    rotation: Option<(&'static str, f64)>,
}
impl Workplane {
    pub(super) fn new(face: &str) -> Result<Self> {
        let (axis, side, rotation) = match face {
            "top" => (2, 1, None),
            "bottom" => (2, 0, Some(("x", 180.))),
            "front" => (1, 0, Some(("x", 90.))),
            "back" => (1, 1, Some(("x", -90.))),
            "left" => (0, 0, Some(("y", -90.))),
            "right" => (0, 1, Some(("y", 90.))),
            _ => return Err(invalid("unknown workplane")),
        };
        Ok(Self {
            axis,
            side,
            rotation,
        })
    }
    pub(super) fn position(&self, p: Point3, offset: f64) -> Point3 {
        let sign = if self.side == 1 { 1. } else { -1. };
        match self.axis {
            0 => [offset, p[1], -sign * p[0]],
            1 => [p[0], offset, -sign * p[1]],
            _ => [p[0], sign * p[1], offset],
        }
    }
    pub(super) fn plane(&self, entry: f64, depth: f64) -> k::Plane {
        let mut normal = [0.; 3];
        normal[self.axis] = if self.side == 1 { 1. } else { -1. };
        k::Plane {
            point: self.position([0.; 3], entry - depth * normal[self.axis]),
            normal,
        }
    }
}
impl<K: Kernel> Builder<'_, K> {
    pub(super) fn translate(&self, s: &K::Shape, d: Point3) -> Result<K::Shape> {
        if d == [0.; 3] {
            Ok(s.clone())
        } else {
            self.op(Op::Move(d), &[s], 0)
        }
    }
    pub(super) fn rotate(&self, s: &K::Shape, axis: &str, angle: f64) -> Result<K::Shape> {
        self.op(
            Op::Rotate(inspect::axis(axis).map_err(invalid)?, angle),
            &[s],
            0,
        )
    }
    pub(super) fn orient(&self, s: K::Shape, frame: &Workplane) -> Result<K::Shape> {
        match frame.rotation {
            None => Ok(s),
            Some((axis, angle)) => self.rotate(&s, axis, angle),
        }
    }
    pub(super) fn orient_axis(&self, s: K::Shape, axis: &str) -> Result<K::Shape> {
        let frame = Workplane::new(match axis {
            "x" => "right",
            "y" => "back",
            "z" => "top",
            _ => return Err(invalid("invalid axis")),
        })?;
        self.orient(s, &frame)
    }
    pub(super) fn aligned(
        &mut self,
        s: &K::Shape,
        i: usize,
        f: f64,
        target: f64,
    ) -> Result<K::Shape> {
        let position = |a: &k::ShapeSummary| a.bbox[0][i] + f * a.size[i];
        let mut shift = [0.; 3];
        shift[i] = target - position(&self.info(s)?);
        let moved = self.translate(s, shift)?;
        if (position(&self.info(&moved)?) - target).abs() > k::TOL.position(target) {
            return Err(Error::new(
                "E_MEASUREMENT",
                "alignment failed support verification",
            ));
        }
        self.cache.pending_alignment = Some(shift);
        Ok(moved)
    }
}
