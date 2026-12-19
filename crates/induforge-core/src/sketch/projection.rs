//! Orthogonal projections are immutable construction geometry. All source IDs
//! are rebound by the language DAG or a semantic selector on every rebuild.
use super::*;
use crate::build::{Builder, ProjectionSource};
use induforge_kernel::{
    CurveKind, Point3, TopologyEdge,
    geometry::{dot, norm, sub},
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
fn flipped(frame: Option<Frame>, axis: Point3) -> Result<bool> {
    let cosine = dot(normal(frame), axis);
    if !TOL.parallel(cosine) {
        return Err(error(
            "cannot project a circle or arc onto an oblique plane; project the center or use a parallel datum",
        ));
    }
    Ok(cosine < 0.)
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
                if let Some(&p) = shared.get(&i) {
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
            let curve = match sketch.model.curve(name)? {
                Curve::Line(a, b) => Curve::Line(point(a, "a")?, point(b, "b")?),
                Curve::Arc {
                    a,
                    b,
                    center,
                    clockwise,
                } => Curve::Arc {
                    a: point(a, "a")?,
                    b: point(b, "b")?,
                    center: point(center, "center")?,
                    clockwise: clockwise ^ flipped(frame, normal(sketch.frame))?,
                },
                Curve::Circle { center, r } => {
                    flipped(frame, normal(sketch.frame))?;
                    Curve::Circle {
                        center: point(center, "center")?,
                        r: dst.reference_scalar(c, sketch.solution.x[r]),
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
        let curve = match (e.kind, e.center, e.axis, e.radius) {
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
            (CurveKind::Circle, Some(center), Some(axis), Some(radius))
                if norm(sub(e.start, e.end)) <= TOL.fuzzy
                    && (e.length - TAU * radius).abs() <= TOL.position(e.length) =>
            {
                flipped(frame, axis)?;
                Curve::Circle {
                    center: self.reference_point(c, format!("{id}_center"), xy(frame, center))?,
                    r: self.reference_scalar(c, radius),
                }
            }
            _ => {
                return Err(error(
                    "project_edge requires a straight edge or full circle",
                ));
            }
        };
        self.reference_curve(c, id.into(), curve)
    }
}
