use super::*;
use induforge_kernel::geometry::Frame;

fn segments(
    points: &[Value],
    point: impl Fn(&Value) -> Result<Point3>,
) -> Result<(Point3, Vec<Segment>)> {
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
    Ok((point(&points[0])?, segments))
}

pub(super) struct PlanarRegion<S>(S, pub(super) Option<Frame>);
impl<K: Kernel> Builder<'_, K> {
    pub(super) fn place(&self, mut shape: K::Shape, frame: Frame) -> Result<K::Shape> {
        for (axis, angle) in ["x", "y", "z"].into_iter().zip(frame.rotations()) {
            if angle != 0. {
                shape = self.rotate(&shape, axis, angle)?;
            }
        }
        self.translate(&shape, frame.origin())
    }
    pub(super) fn sweep(&self, c: &Call) -> Result<K::Shape> {
        let path = c.arg("path")?.call()?;
        let points = path.arg("points")?.list()?;
        if !(2..=129).contains(&points.len()) {
            return Err(invalid("path needs a start and 1..128 segments").at(path.line, "path"));
        }
        self.charge(points.len() * points.len())?;
        let (start, segments) = segments(points, point)?;
        let xdir = c.args.get("xdir").map(point).transpose()?;
        if xdir.is_some_and(|[x, y, z]| x.hypot(y).hypot(z) < k::TOL.fuzzy) {
            return Err(invalid("sweep xdir must be nonzero"));
        }
        let face = self.profile(c.arg("profile")?, true)?;
        self.op(
            Op::Sweep {
                start,
                segments,
                xdir,
            },
            &[&face.0],
            0,
        )
    }
    pub(super) fn loft(&self, c: &Call) -> Result<K::Shape> {
        let sections = c.arg("sections")?.list()?;
        if !(2..=32).contains(&sections.len()) {
            return Err(invalid("loft requires 2..32 sections"));
        }
        self.charge(sections.len() * sections.len())?;
        let mut faces = Vec::new();
        for section in sections {
            let call = section.call()?;
            let PlanarRegion(shape, frame) = if call.name == "section" {
                let face = self.profile(call.arg("profile")?, true)?;
                PlanarRegion(
                    face.0,
                    crate::sketch::read_frame(call).map_err(|e| e.at(call.line, "section"))?,
                )
            } else {
                self.profile(section, false)?
            };
            faces.push(if let Some(frame) = frame {
                self.place(shape, frame)?
            } else {
                shape
            });
        }
        let ruled = c.symbol("ruled", "false")? == "true";
        self.op(Op::Loft { ruled }, &faces.iter().collect::<Vec<_>>(), 0)
    }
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
        .map(|shape| PlanarRegion(shape, None))
    }
}
impl<K: Kernel> Builder<'_, K> {
    pub(super) fn profile(&self, v: &Value, workplane: bool) -> Result<PlanarRegion<K::Shape>> {
        let c = v.call()?;
        if matches!(c.name.as_str(), "sketch" | "region") {
            let (c, id) = crate::sketch::profile_args(c)?;
            let build = || {
                let points = c.arg("points")?.list()?.len();
                self.charge(8 + points * points + c.arg("geometry")?.list()?.len())?;
                let sketch = crate::sketch::Sketch::new(c)?;
                if workplane && sketch.frame.is_some() {
                    return Err(invalid("explicit sketch frame requires extrude or loft"));
                }
                sketch.require_solution()?;
                let shape = sketch
                    .contours(
                        self.kernel,
                        |op, inputs| self.op(op.clone(), inputs, 0),
                        |amount| self.charge(amount),
                    )?
                    .select(id, |op, inputs| self.op(op, inputs, 0))?;
                Ok(PlanarRegion(shape, sketch.frame))
            };
            return build().map_err(|e| e.at(c.line, "sketch"));
        }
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
            "circle" => {
                return self
                    .op(Op::Circle(radius(c)?), &[], 0)
                    .map(|shape| PlanarRegion(shape, None));
            }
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
                self.charge(points.len())?;
                segments(points, point)?
            }
            _ => return Err(invalid("expected closed profile")),
        };
        self.op(Op::Profile(p, segs), &[], 0)
            .map(|shape| PlanarRegion(shape, None))
    }
}
