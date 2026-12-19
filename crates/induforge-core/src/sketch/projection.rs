//! Orthogonal projections are immutable construction geometry. All source IDs
//! are rebound by the language DAG or a semantic selector on every rebuild.
use super::*;
use crate::build::{Builder, ProjectionSource};
use induforge_kernel::{
    CurveKind, Point3, TopologyEdge,
    geometry::{cross, dot, norm, sub},
};
use std::{f64::consts::TAU, rc::Rc};

/// Keys are identities of resolved nodes owned by the current draft. This memo
/// is scoped to one profile evaluation and never crosses a revision boundary.
pub(super) struct Sources<'a, 'b, K: Kernel> {
    pub builder: &'a Builder<'b, K>,
    sketches: BTreeMap<*const Call, Rc<Sketch>>,
    solids: BTreeMap<*const Call, ProjectionSource>,
}
fn xy(frame: Option<Frame>, point: Point3) -> [f64; 2] {
    let [x, y, _] = frame.map_or(point, |f| f.local(point));
    [x, y]
}
fn normal(frame: Option<Frame>) -> Point3 {
    frame.map_or([0., 0., 1.], Frame::normal)
}
fn direction(frame: Option<Frame>, vector: Point3) -> [f64; 2] {
    frame.map_or([vector[0], vector[1]], |f| {
        [dot(vector, f.u()), dot(vector, f.v())]
    })
}

// A projected circle keeps its radius along the intersection of the planes.
// The perpendicular radius shrinks by |cos(tilt)|. No sampling or curve fit.
fn projected_circle(frame: Option<Frame>, axis: Point3, r: f64) -> Result<([f64; 2], f64)> {
    let cosine = dot(normal(frame), axis).abs();
    if cosine <= TOL.direction || r * cosine <= TOL.fuzzy {
        return Err(Error::new(
            "E_SKETCH_DEGENERATE",
            "circle projects edge-on or has zero radius",
        ));
    }
    let [x, y] = direction(frame, axis);
    let k = r / x.hypot(y);
    Ok((
        if y < 0. || (y == 0. && x > 0.) {
            [-y * k, x * k]
        } else {
            [y * k, -x * k]
        },
        r * cosine,
    ))
}
// Project both scaled basis vectors. The principal axes of the resulting
// 2-by-2 map are the eigenvectors of M Mᵀ. Recover the smaller singular value
// from the determinant to avoid cancellation at shallow angles.
fn projected_ellipse(
    src: Option<Frame>,
    dst: Option<Frame>,
    (a, b, angle): (f64, f64, f64),
) -> Result<([f64; 2], f64)> {
    let (s, c) = angle.sin_cos();
    let project = |v| direction(dst, src.map_or(v, |f| f.direction(v)));
    let [u, v] = project([a * c, a * s, 0.]);
    let [p, q] = project([-b * s, b * c, 0.]);
    let (xx, yy, xy) = (u * u + p * p, v * v + q * q, u * v + p * q);
    let major = ((xx + yy + (xx - yy).hypot(2. * xy)) * 0.5).sqrt();
    let minor = (u * q - v * p).abs() / major;
    if dot(normal(src), normal(dst)).abs() <= TOL.direction || minor <= TOL.fuzzy {
        return Err(Error::new(
            "E_SKETCH_DEGENERATE",
            "ellipse projects edge-on",
        ));
    }
    // At equal radii any principal direction is valid. Prefer the source
    // axis to keep the datum stable across exchange roundoff.
    let theta = if major - minor <= major * 32. * f64::EPSILON {
        v.atan2(u)
    } else {
        0.5 * (2. * xy).atan2(xx - yy)
    };
    let (s, c) = theta.sin_cos();
    let size = if c * u + s * v < 0. { -major } else { major };
    Ok(([c * size, s * size], minor))
}
impl<'a, 'b, K: Kernel> Sources<'a, 'b, K> {
    pub fn new(builder: &'a Builder<'b, K>) -> Self {
        Self {
            builder,
            sketches: BTreeMap::new(),
            solids: BTreeMap::new(),
        }
    }
    pub fn project(
        &mut self,
        dst: &mut Model,
        frame: Option<Frame>,
        c: &Call,
        depth: usize,
    ) -> Result<()> {
        if !matches!(
            c.name.as_str(),
            "project" | "project_boundary" | "project_edge"
        ) {
            return Err(error(
                "expected project, project_boundary or project_edge in references",
            ));
        }
        let source = c.arg("source")?;
        let src = source.call()?;
        let key = std::ptr::from_ref(src);
        let id = symbol(c, "id")?;
        self.builder.charge(1)?;
        if c.name == "project_edge" {
            let entry = match self.solids.entry(key) {
                std::collections::btree_map::Entry::Occupied(e) => e.into_mut(),
                std::collections::btree_map::Entry::Vacant(e) => {
                    e.insert(self.builder.projection_source(source, depth + 1)?)
                }
            };
            return dst.project_edge(c, frame, id, entry.edge(id, c.arg("selector")?)?);
        }
        let sketch = match self.sketches.get(&key) {
            Some(s) => s.clone(),
            None => {
                let s = Rc::new(Sketch::resolve(src, self, depth + 1)?);
                s.require_solution()?;
                s.check_contacts()?;
                self.sketches.insert(key, s.clone());
                s
            }
        };
        let member = symbol(c, "member")?;
        let project_point = |i: usize| {
            let p = [sketch.solution.x[i], sketch.solution.x[i + 1]];
            xy(frame, sketch.frame.map_or([p[0], p[1], 0.], |f| f.world(p)))
        };
        let boundary = c.name == "project_boundary";
        let ids = if boundary {
            if dot(normal(sketch.frame), normal(frame)).abs() <= TOL.direction {
                return Err(Error::new(
                    "E_SKETCH_DEGENERATE",
                    "boundary projects edge-on",
                ));
            }
            sketch.boundary_ids(member)?
        } else if let Some(&(i, _)) = sketch.model.points.get(member) {
            dst.reference_point(c, id.to_owned(), project_point(i))?;
            return Ok(());
        } else {
            vec![member]
        };
        let mut shared = BTreeMap::new();
        for name in ids {
            let curve_id = if boundary {
                format!("{id}_{name}")
            } else {
                id.to_owned()
            };
            let mut point = |i, role: &str| -> Result<usize> {
                if boundary && let Some(&p) = shared.get(&i) {
                    return Ok(p);
                }
                let suffix = if boundary {
                    sketch
                        .model
                        .points
                        .iter()
                        .find_map(|(name, &(index, _))| (i == index).then_some(name.as_str()))
                        .ok_or_else(|| error("missing boundary point"))?
                } else {
                    role
                };
                let p = dst.reference_point(c, format!("{id}_{suffix}"), project_point(i))?;
                shared.insert(i, p);
                Ok(p)
            };
            let cosine = dot(normal(sketch.frame), normal(frame));
            let source_x = &sketch.solution.x;
            let curve = match sketch.model.curve(name)? {
                Curve::Line(a, b) => Curve::Line(point(a, "a")?, point(b, "b")?),
                Curve::Arc {
                    a,
                    b,
                    center,
                    clockwise,
                } => {
                    let (u, v) = delta(source_x, center, a);
                    let (a, b, center) = (point(a, "a")?, point(b, "b")?, point(center, "center")?);
                    dst.reference_circle(
                        c,
                        &curve_id,
                        frame,
                        normal(sketch.frame),
                        (center, u.hypot(v)),
                        Some(Trim {
                            a,
                            b,
                            clockwise: clockwise ^ (cosine < 0.),
                        }),
                    )?
                }
                Curve::Circle { center, r } => {
                    let center = point(center, "center")?;
                    dst.reference_circle(
                        c,
                        &curve_id,
                        frame,
                        normal(sketch.frame),
                        (center, source_x[r]),
                        None,
                    )?
                }
                Curve::Ellipse(e) => {
                    let center = point(e.center, "center")?;
                    let trim = if let Some(t) = e.trim {
                        Some(Trim {
                            a: point(t.a, "a")?,
                            b: point(t.b, "b")?,
                            clockwise: t.clockwise ^ (cosine < 0.),
                        })
                    } else {
                        None
                    };
                    if TOL.parallel(cosine) {
                        Curve::Ellipse(Ellipse {
                            center,
                            axis: point(e.axis, "axis")?,
                            minor: dst.reference_scalar(c, source_x[e.minor]),
                            trim,
                        })
                    } else {
                        // An oblique projection of the old tip is generally not
                        // the new tip. Retain the original boundary point as well.
                        if boundary {
                            point(e.axis, "axis")?;
                        }
                        dst.reference_ellipse(
                            c,
                            &curve_id,
                            center,
                            projected_ellipse(sketch.frame, frame, e.dimensions(source_x))?,
                            trim,
                        )?
                    }
                }
            };
            dst.reference_curve(c, curve_id, curve)?;
        }
        Ok(())
    }
}
impl Model {
    pub(super) fn require_writable(&self, id: &str) -> Result<()> {
        if self.projected.contains(id) {
            return Err(error(format!(
                "{id} is a read-only projection; drive the source instead"
            )));
        }
        Ok(())
    }
    fn reference_scalar(&mut self, c: &Call, value: f64) -> usize {
        let i = self.seed.len();
        self.seed.push(value);
        self.locked.insert(i);
        self.equation(c, vec![(Coordinate(i), 1.)], value);
        i
    }
    fn reserve_reference(&mut self, id: &str) -> Result<()> {
        if self.points.contains_key(id) || !self.projected.insert(id.to_owned()) {
            return Err(error(format!("duplicate sketch id {id}")));
        }
        Ok(())
    }
    fn reference_point(&mut self, c: &Call, id: String, [x, y]: [f64; 2]) -> Result<usize> {
        self.reserve_reference(&id)?;
        if self.points.len() >= 64 {
            return Err(Error::new(
                "E_BUDGET",
                "sketch exceeds 64 points including projections",
            ));
        }
        let i = self.reference_scalar(c, x);
        self.reference_scalar(c, y);
        self.points.insert(id, (i, c.line));
        Ok(i)
    }
    fn reference_circle(
        &mut self,
        c: &Call,
        id: &str,
        frame: Option<Frame>,
        axis: Point3,
        (center, r): (usize, f64),
        trim: Option<Trim>,
    ) -> Result<Curve> {
        if !TOL.parallel(dot(normal(frame), axis)) {
            return self.reference_ellipse(c, id, center, projected_circle(frame, axis, r)?, trim);
        }
        Ok(match trim {
            Some(Trim { a, b, clockwise }) => Curve::Arc {
                a,
                b,
                center,
                clockwise,
            },
            None => Curve::Circle {
                center,
                r: self.reference_scalar(c, r),
            },
        })
    }
    fn reference_ellipse(
        &mut self,
        c: &Call,
        id: &str,
        center: usize,
        ([dx, dy], minor): ([f64; 2], f64),
        trim: Option<Trim>,
    ) -> Result<Curve> {
        let tip = [self.seed[center] + dx, self.seed[center + 1] + dy];
        let axis = self.reference_point(c, format!("{id}_axis"), tip)?;
        Ok(Curve::Ellipse(Ellipse {
            center,
            axis,
            minor: self.reference_scalar(c, minor),
            trim,
        }))
    }
    fn reference_curve(&mut self, c: &Call, id: String, curve: Curve) -> Result<()> {
        self.reserve_reference(&id)?;
        if self.entities.len() >= 128 {
            return Err(Error::new(
                "E_BUDGET",
                "sketch exceeds 128 curves including projections",
            ));
        }
        let near = |a, b| {
            let (x, y) = delta(&self.seed, a, b);
            x.hypot(y) <= TOL.fuzzy
        };
        if match curve {
            Curve::Line(a, b) => near(a, b),
            Curve::Arc { a, b, center, .. } => near(a, b) || near(a, center) || near(b, center),
            Curve::Circle { r, .. } => self.seed[r] <= TOL.fuzzy,
            Curve::Ellipse(e) => {
                e.validate(&self.seed)?;
                false
            }
        } {
            return Err(Error::new(
                "E_SKETCH_DEGENERATE",
                format!("projection {id} collapses"),
            ));
        }
        self.entities.push(Entity {
            id,
            curve,
            line: c.line,
            construction: true,
        });
        Ok(())
    }
    fn project_edge(
        &mut self,
        c: &Call,
        frame: Option<Frame>,
        id: &str,
        e: &TopologyEdge,
    ) -> Result<()> {
        if e.seam || e.degenerate {
            return Err(error("cannot project a seam or degenerate edge"));
        }
        let curve = match (e.kind, e.center, e.axis) {
            (CurveKind::Line, ..) => {
                let mut a = xy(frame, e.start);
                let mut b = xy(frame, e.end);
                // Do not expose a kernel's arbitrary traversal order as a datum.
                if (a[0] - b[0]).abs() > TOL.fuzzy && a[0] > b[0]
                    || (a[0] - b[0]).abs() <= TOL.fuzzy && a[1] > b[1]
                {
                    std::mem::swap(&mut a, &mut b);
                }
                Curve::Line(
                    self.reference_point(c, format!("{id}_a"), a)?,
                    self.reference_point(c, format!("{id}_b"), b)?,
                )
            }
            (kind @ (CurveKind::Circle | CurveKind::Ellipse), Some(origin), Some(axis)) => {
                // Use the underlying increasing parameter, not the orientation
                // of whichever face happened to visit this edge first.
                let closed = norm(sub(e.start, e.end)) <= TOL.fuzzy;
                let trim = if closed {
                    None
                } else {
                    Some(Trim {
                        a: self.reference_point(c, format!("{id}_a"), xy(frame, e.start))?,
                        b: self.reference_point(c, format!("{id}_b"), xy(frame, e.end))?,
                        clockwise: dot(normal(frame), axis) < 0.,
                    })
                };
                let center = self.reference_point(c, format!("{id}_center"), xy(frame, origin))?;
                if kind == CurveKind::Circle {
                    let r = e
                        .radius
                        .ok_or_else(|| error("missing circular edge radius"))?;
                    if closed && (e.length - TAU * r).abs() > TOL.position(e.length) {
                        return Err(error("ambiguous closed circular edge"));
                    }
                    self.reference_circle(c, id, frame, axis, (center, r), trim)?
                } else {
                    let facts = e
                        .ellipse
                        .ok_or_else(|| error("missing elliptic edge dimensions"))?;
                    if closed && (facts.sweep_param_deg.to_radians() - TAU).abs() > TOL.direction {
                        return Err(error("ambiguous closed elliptic edge"));
                    }
                    let u = facts.major_direction;
                    let src = Frame::new(origin, u, cross(axis, u))
                        .ok_or_else(|| error("invalid elliptic edge frame"))?;
                    let axes = projected_ellipse(
                        Some(src),
                        frame,
                        (facts.major_radius, facts.minor_radius, 0.),
                    )?;
                    self.reference_ellipse(c, id, center, axes, trim)?
                }
            }
            _ => {
                return Err(error(
                    "project_edge requires a straight, circular or elliptic edge",
                ));
            }
        };
        self.reference_curve(c, id.into(), curve)
    }
}
