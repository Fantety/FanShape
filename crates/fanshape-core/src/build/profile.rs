use super::*;
use crate::sketch::Boundaries;
use fanshape_kernel::geometry::Frame;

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

pub(super) struct PlanarRegion<S>(pub(super) S, pub(super) Option<Frame>);
impl<K: Kernel> Builder<'_, K> {
    pub(super) fn place(&self, mut shape: K::Shape, frame: Frame) -> Result<K::Shape> {
        for (axis, angle) in ["x", "y", "z"].into_iter().zip(frame.rotations()) {
            if angle != 0. {
                shape = self.rotate(&shape, axis, angle)?;
            }
        }
        self.translate(&shape, frame.origin())
    }
}

pub(crate) fn sweep_path(
    path: &Call,
    charge: impl Fn(usize) -> Result<()>,
) -> Result<k::SweepPath> {
    if let Value::Function(f) = path.arg("points")? {
        let (start, spline) = fit::fit(path, f, charge)?;
        return Ok(k::SweepPath {
            start,
            closed: spline.fit.closed,
            segments: vec![Segment::Spline(Box::new(spline))],
        });
    }
    let points = path.arg("points")?.list()?;
    if !(2..=129).contains(&points.len()) {
        return Err(invalid("path needs a start and 1..128 segments").at(path.line, "path"));
    }
    charge(points.len() * points.len())?;
    let (start, segments) = segments(points, point)?;
    Ok(k::SweepPath {
        start,
        segments,
        closed: path.symbol("closed", "false")? == "true",
    })
}
pub(crate) fn sweep_route(c: &Call, charge: impl Fn(usize) -> Result<()>) -> Result<k::SweepRoute> {
    let spine = sweep_path(c.arg("path")?.call()?, &charge)?;
    let guide = c
        .args
        .get("guide")
        .map(|v| sweep_path(v.call()?, charge))
        .transpose()?;
    let xdir = c
        .args
        .get("xdir")
        .map(|v| match v {
            // Preserve the original XY shorthand for a sweep's initial direction.
            Value::List(a) if a.len() == 2 => point(v),
            _ => crate::datum::direction(c, "xdir", [0.; 3]),
        })
        .transpose()?;
    if xdir.is_some_and(|[x, y, z]| x.hypot(y).hypot(z) < k::TOL.fuzzy) {
        return Err(invalid("sweep xdir must be nonzero"));
    }
    if let Some(g) = &guide
        && (xdir.is_some() || g.closed != spine.closed)
    {
        return Err(invalid(
            "guide defines local X instead of xdir; both paths must have the same closed flag",
        ));
    }
    let twist_deg = c.default_num("twist", 0.)?;
    if twist_deg.abs() > 1440. {
        return Err(invalid("sweep twist must be within ±1440 degrees"));
    }
    let smooth = c.symbol("smooth", "false")? == "true";
    let profile = c.arg("profile")?;
    let stations = if let Value::List(items) = profile {
        if !(2..=32).contains(&items.len()) || spine.closed {
            return Err(invalid(
                "variable sweep needs 2..32 stations on an open path",
            ));
        }
        let positions = items
            .iter()
            .map(|v| v.call()?.num("t"))
            .collect::<Result<Vec<_>>>()?;
        if positions[0] != 0.
            || positions.last() != Some(&1.)
            || positions.windows(2).any(|pair| pair[0] >= pair[1])
        {
            return Err(invalid(
                "station t must increase strictly from 0 to 1 (arc length fraction)",
            ));
        }
        positions
    } else {
        if smooth {
            return Err(invalid("smooth requires a list of sweep stations"));
        }
        vec![0.]
    };
    Ok(k::SweepRoute {
        spine,
        guide,
        xdir,
        twist_deg,
        stations,
        smooth,
    })
}

pub(crate) fn single_offset(c: &Call) -> Result<Point3> {
    let offsets = pattern(c.args.get("at"))?;
    match offsets.as_slice() {
        [offset] => Ok(*offset),
        _ => Err(invalid(
            "multiple sweep copies; inspect the named path instead",
        )),
    }
}

impl<K: Kernel> Builder<'_, K> {
    pub(super) fn sweep(&self, c: &Call) -> Result<K::Shape> {
        let k::SweepRoute {
            spine,
            guide,
            xdir,
            twist_deg,
            stations,
            smooth,
        } = sweep_route(c, |cost| self.charge(cost))?;
        for path in std::iter::once(&spine).chain(&guide) {
            if let [Segment::Spline(s)] = path.segments.as_slice() {
                self.cache.fits.borrow_mut().push(s.fit.clone());
            }
        }
        let profile = c.arg("profile")?;
        let faces = if let Value::List(items) = profile {
            self.section_matrix(items)?
        } else {
            // The native pipe uses its own frame law. On a function spine it
            // is equivalent only for an axisymmetric, centered section.
            let analytic = !matches!(spine.segments.as_slice(), [Segment::Spline(_)]);
            if !spine.closed
                && guide.is_none()
                && twist_deg == 0.
                && (analytic || profile.call()?.name == "circle")
            {
                let face = self.profile(profile, true)?;
                return self.op(
                    Op::Sweep {
                        start: spine.start,
                        segments: spine.segments,
                        xdir,
                    },
                    &[&face.0],
                    0,
                );
            }
            let (loops, frame) = self.boundaries(profile, true)?;
            if frame.is_some() {
                return Err(invalid(
                    "sweep requires a local XY profile without a sketch frame",
                ));
            }
            std::iter::once(loops.outer)
                .chain(loops.holes.into_iter().map(|(_, s)| s))
                .collect()
        };
        self.charge(
            faces.len()
                * (spine.segments.len()
                    + guide.as_ref().map_or(0, |g| g.segments.len())
                    + (twist_deg.abs() / 45.).ceil() as usize),
        )?;
        let op = Op::GuidedSweep {
            spine,
            guide,
            xdir,
            twist_deg,
            stations,
            smooth,
        };
        let inputs = faces.iter().collect::<Vec<_>>();
        self.op(op, &inputs, 0)
            .map_err(|mut e| {
                e.suggestion = "check path tangency, guide projection, seam rotation and matching station edges/holes; reduce section size or twist".into();
                e
            })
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
        let (loops, frame) = self.boundaries(v, workplane)?;
        if workplane && frame.is_some() {
            return Err(invalid("explicit sketch frame requires extrude or loft")
                .at(v.call()?.line, "sketch"));
        }
        let face = loops.into_face(|op, inputs| self.op(op, inputs, 0))?;
        Ok(PlanarRegion(face, frame))
    }
    pub(super) fn boundaries(
        &self,
        v: &Value,
        workplane: bool,
    ) -> Result<(Boundaries<K::Shape>, Option<Frame>)> {
        let c = v.call()?;
        if matches!(c.name.as_str(), "sketch" | "region") {
            let (c, id) = crate::sketch::profile_args(c)?;
            let build = || -> Result<_> {
                let sketch = crate::sketch::Sketch::new(c, self)?;
                sketch.require_solution()?;
                let shape = sketch
                    .contours(
                        self.kernel,
                        |op, inputs| self.op(op.clone(), inputs, 0),
                        |amount| self.charge(amount),
                    )?
                    .boundaries(id)?;
                Ok((shape, sketch.frame))
            };
            return build().map_err(|e| e.at(c.line, "sketch"));
        }
        let single = |outer| {
            (
                Boundaries {
                    outer,
                    holes: vec![],
                },
                None,
            )
        };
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
                return self.op(Op::Circle(radius(c)?), &[], 0).map(single);
            }
            "ellipse" => {
                let (major, minor) = (c.positive("major")?, c.positive("minor")?);
                if major < minor || minor <= k::TOL.fuzzy {
                    return Err(invalid(
                        "ellipse requires major >= minor > tolerance (semi-axes)",
                    ));
                }
                let angle = c.default_num("angle", 0.)?.rem_euclid(360.).to_radians();
                (
                    [major * angle.cos(), major * angle.sin(), 0.],
                    vec![Segment::Ellipse {
                        center: [0.; 2],
                        major,
                        minor,
                        angle,
                        start: 0.,
                        sweep: std::f64::consts::TAU,
                    }],
                )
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
            "wrap" => {
                return self
                    .wrap(c)
                    .map(|loops| (loops, None))
                    .map_err(|e| e.at(c.line, "wrap"));
            }
            "profile" | "polygon" => {
                if let Value::Function(f) = c.arg("points")? {
                    let (start, spline) = fit::fit(c, f, |n| self.charge(n))?;
                    self.cache.fits.borrow_mut().push(spline.fit.clone());
                    return self
                        .op(
                            Op::Profile(start, vec![Segment::Spline(Box::new(spline))]),
                            &[],
                            0,
                        )
                        .map(single)
                        .map_err(|e| e.at(c.line, &f.name));
                }
                let points = c.arg("points")?.list()?;
                if points.len() < 3 {
                    return Err(invalid("profile needs start and at least two segments"));
                }
                self.charge(points.len())?;
                segments(points, point)?
            }
            _ => return Err(invalid("expected closed profile")),
        };
        self.op(Op::Profile(p, segs), &[], 0).map(single)
    }
}
