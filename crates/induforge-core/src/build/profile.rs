use super::*;
pub(super) struct PlanarRegion<S>(S);
impl<K: Kernel> Builder<'_, K> {
    pub(super) fn extrude_region(
        &self,
        region: PlanarRegion<K::Shape>,
        height: f64,
    ) -> Result<K::Shape> {
        self.op(Op::Extrude([0., 0., height]), &[&region.0], 0)
    }
    pub(super) fn revolve_region(
        &self,
        region: PlanarRegion<K::Shape>,
        angle: f64,
    ) -> Result<K::Shape> {
        let profile = self.rotate(&region.0, "x", 90.)?;
        self.op(Op::Revolve([0., 0., 1.], angle), &[&profile], 0)
    }
    pub(super) fn slot_region(&self, x: f64, r: f64) -> Result<PlanarRegion<K::Shape>> {
        self.op(
            Op::Profile(
                [-x, -r, 0.],
                vec![
                    Segment::Line([x, -r, 0.]),
                    Segment::Arc([x + r, 0., 0.], [x, r, 0.]),
                    Segment::Line([-x, r, 0.]),
                    Segment::Arc([-x - r, 0., 0.], [-x, -r, 0.]),
                ],
            ),
            &[],
            0,
        )
        .map(PlanarRegion)
    }
}
impl<K: Kernel> Builder<'_, K> {
    pub(super) fn profile(&self, v: &Value, workplane: bool) -> Result<PlanarRegion<K::Shape>> {
        let c = v.call()?;
        let point = |v: &Value| -> Result<Point3> {
            let mut p = super::point(v)?;
            if workplane {
                if p[2].abs() > k::TOL.fuzzy {
                    return Err(invalid("local profiles must lie on the local XY plane"));
                }
                p[2] = 0.;
            }
            Ok(p)
        };
        let (p, segs) = match c.name.as_str() {
            "circle" => return self.op(Op::Circle(radius(c)?), &[], 0).map(PlanarRegion),
            "rect" => {
                let w = c.positive("w")? / 2.;
                let l = c.positive("l")? / 2.;
                (
                    [-w, -l, 0.],
                    vec![
                        Segment::Line([w, -l, 0.]),
                        Segment::Line([w, l, 0.]),
                        Segment::Line([-w, l, 0.]),
                    ],
                )
            }
            "profile" | "polygon" => {
                let points = c.arg("points")?.list()?;
                if points.len() < 3 {
                    return Err(invalid("profile needs start and at least two segments"));
                }
                let mut segments = vec![];
                for p in &points[1..] {
                    segments.push(match p {
                        Value::Call(a) if a.name == "arc" => {
                            Segment::Arc(point(a.arg("mid")?)?, point(a.arg("end")?)?)
                        }
                        Value::Call(a) if a.name == "line" => Segment::Line(point(a.arg("end")?)?),
                        _ => Segment::Line(point(p)?),
                    })
                }
                (point(&points[0])?, segments)
            }
            _ => return Err(invalid("expected closed profile")),
        };
        self.op(Op::Profile(p, segs), &[], 0).map(PlanarRegion)
    }
}
