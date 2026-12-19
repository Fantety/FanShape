use super::*;
use induforge_kernel::{Point3, Segment};
use std::f64::consts::TAU;

enum Region {
    Circle(Point3, f64),
    Loop(Point3, Vec<Segment>),
}
impl Region {
    pub fn build<S>(self, mut make: impl FnMut(&Op, &[&S]) -> Result<S>) -> Result<S> {
        match self {
            Self::Loop(p, segs) => make(&Op::Profile(p, segs), &[]),
            Self::Circle(at, r) => {
                let s = make(&Op::Circle(r), &[])?;
                if at == [0.; 3] {
                    Ok(s)
                } else {
                    make(&Op::Move(at), &[&s])
                }
            }
        }
    }
}
fn arc_mid(p: Point3, q: Point3, o: Point3, cw: bool) -> Point3 {
    let t = (p[1] - o[1]).atan2(p[0] - o[0]);
    let angle = solver::sweep((p[0] - o[0], p[1] - o[1]), (q[0] - o[0], q[1] - o[1]), cw);
    let sign = if cw { -1. } else { 1. };
    let mid = t + 0.5 * sign * angle;
    let r = (p[0] - o[0]).hypot(p[1] - o[1]);
    [o[0] + r * mid.cos(), o[1] + r * mid.sin(), 0.]
}
impl Sketch {
    pub(super) fn boundary_ids(&self, member: &str) -> Result<Vec<&str>> {
        self.loops()?
            .into_iter()
            .find(|(ids, _)| ids.contains(&member))
            .map(|(ids, _)| ids)
            .ok_or_else(|| error(format!("{member} is not on a closed sketch boundary")))
    }
    fn loops(&self) -> Result<Vec<(Vec<&str>, Region)>> {
        let x = &self.solution.x;
        let point = |i: usize| [x[i], x[i + 1], 0.];
        let near = |i, j| {
            let (dx, dy) = delta(x, i, j);
            dx.hypot(dy) <= TOL.fuzzy
        };
        let open = |msg: &str| Error::new("E_SKETCH_OPEN", msg);
        let mut edges = vec![];
        let mut loops = vec![];
        for e in &self.model.entities {
            let (a, b, mid) = match e.curve {
                Curve::Line(a, b) => (a, b, None),
                Curve::Ellipse(ellipse) => {
                    ellipse.validate(x).map_err(|err| err.at(e.line, &e.id))?;
                    if let Some(t) = ellipse.trim {
                        (t.a, t.b, None)
                    } else {
                        if !e.construction {
                            loops.push((
                                vec![e.id.as_str()],
                                Region::Loop(point(ellipse.axis), vec![ellipse.segment(x, false)]),
                            ));
                        }
                        continue;
                    }
                }
                Curve::Arc {
                    a,
                    b,
                    center,
                    clockwise,
                } => {
                    if near(a, center) || near(b, center) {
                        return Err(
                            Error::new("E_SKETCH_DEGENERATE", "zero radius").at(e.line, &e.id)
                        );
                    }
                    (
                        a,
                        b,
                        Some(arc_mid(point(a), point(b), point(center), clockwise)),
                    )
                }
                Curve::Circle { center, r } => {
                    if x[r] <= TOL.fuzzy {
                        return Err(Error::new("E_SKETCH_DEGENERATE", "nonpositive radius")
                            .at(e.line, &e.id));
                    }
                    if !e.construction {
                        loops.push((vec![e.id.as_str()], Region::Circle(point(center), x[r])));
                    }
                    continue;
                }
            };
            if near(a, b) {
                return Err(
                    Error::new("E_SKETCH_DEGENERATE", "coincident endpoints").at(e.line, &e.id)
                );
            }
            if !e.construction {
                edges.push((a, b, mid, e))
            }
        }
        self.check_contacts()?;
        if edges.is_empty() && loops.is_empty() {
            return Err(open("no boundary curves"));
        }
        // Each incident endpoint must have exactly one partner. Do this before
        // walking, so a branch cannot be hidden by choosing the first match.
        for &(a, b, _, e) in &edges {
            for v in [a, b] {
                let degree = edges
                    .iter()
                    .filter(|&&(p, q, _, _)| near(v, p) || near(v, q))
                    .count();
                if degree != 2 {
                    return Err(Error::new(
                        "E_SKETCH_OPEN",
                        format!(
                            "endpoint ({}, {}) of {} has degree {degree}, expected 2",
                            x[v],
                            x[v + 1],
                            e.id
                        ),
                    )
                    .at(e.line, &e.id));
                }
            }
        }
        while !edges.is_empty() {
            let mut ids = vec![];
            let start = edges[0].0;
            let mut current = start;
            let mut segments = vec![];
            while !edges.is_empty() {
                let Some(i) = edges
                    .iter()
                    .position(|&(a, b, _, _)| near(a, current) || near(b, current))
                else {
                    return Err(open("disconnected boundary"));
                };
                let (a, b, mid, e) = edges.remove(i);
                let reverse = !near(a, current);
                current = if reverse { a } else { b };
                let last = near(current, start);
                ids.push(e.id.as_str());
                let end = point(if last { start } else { current });
                segments.push(match (e.curve, mid) {
                    (Curve::Ellipse(ellipse), _) => ellipse.segment(x, reverse),
                    (_, Some(m)) => Segment::Arc(m, end),
                    (_, None) => Segment::Line(end),
                });
                if last {
                    break;
                }
            }
            if !near(current, start) {
                return Err(open("open contour"));
            }
            if segments.len() == 2 && segments.iter().all(|s| matches!(s, Segment::Line(_))) {
                return Err(open("duplicate line segment"));
            }
            loops.push((ids, Region::Loop(point(start), segments)));
        }
        if loops.len() > 64 {
            return Err(Error::new("E_BUDGET", "at most 64 contours"));
        }
        Ok(loops)
    }
    pub fn contours<K: Kernel>(
        &self,
        kernel: &K,
        mut make: impl FnMut(&Op, &[&K::Shape]) -> Result<K::Shape>,
        charge: impl FnOnce(usize) -> Result<()>,
    ) -> Result<Contours<'_, K::Shape>> {
        let loops = self.loops()?;
        charge(loops.len() * loops.len())?;
        let mut names = Vec::new();
        let mut shapes = Vec::new();
        for (ids, region) in loops {
            names.push(ids);
            shapes.push(region.build(&mut make)?);
        }
        let nesting = if shapes.len() == 1 {
            vec![induforge_kernel::Nesting::default()]
        } else {
            kernel
                .nesting(&shapes.iter().collect::<Vec<_>>())
                .map_err(|msg| Error::new("E_SKETCH_REGION", msg.message))?
        };
        Ok(Contours {
            names,
            shapes,
            nesting,
        })
    }
}

pub(crate) struct Contours<'a, S> {
    names: Vec<Vec<&'a str>>,
    shapes: Vec<S>,
    nesting: Vec<induforge_kernel::Nesting>,
}
impl<S: Clone> Contours<'_, S> {
    fn materials(&self) -> impl Iterator<Item = usize> {
        (0..self.names.len()).filter(|&i| self.nesting[i].depth.is_multiple_of(2))
    }
    fn holes(&self, i: usize) -> impl Iterator<Item = usize> {
        (0..self.names.len()).filter(move |&j| self.nesting[j].parent == Some(i))
    }
    pub(super) fn report(&self) -> Json {
        Json::Array(
            self.materials()
                .map(|i| {
                    json!({
                        "outer":self.names[i],"depth":self.nesting[i].depth,
                        "holes":self.holes(i).map(|j|&self.names[j]).collect::<Vec<_>>()
                    })
                })
                .collect(),
        )
    }
    pub fn boundaries(&self, id: Option<&str>) -> Result<Boundaries<S>> {
        let mut candidates = self
            .materials()
            .filter(|&i| id.is_none_or(|name| self.names[i].contains(&name)));
        let i = candidates.next().ok_or_else(|| {
            Error::new(
                "E_SKETCH_REGION",
                format!(
                    "{} is not an outer material boundary",
                    id.unwrap_or_default()
                ),
            )
        })?;
        if candidates.next().is_some() {
            return Err(Error::new(
                "E_SKETCH_REGION",
                "multiple material regions; select region(sketch, outerCurveId)",
            ));
        }
        Ok(Boundaries {
            outer: self.shapes[i].clone(),
            holes: self
                .holes(i)
                .map(|j| {
                    (
                        self.names[j].iter().map(|s| s.to_string()).collect(),
                        self.shapes[j].clone(),
                    )
                })
                .collect(),
        })
    }
}

/// Preserve provenance before any planar boolean can reorder the wires.
pub(crate) struct Boundaries<S> {
    pub outer: S,
    pub holes: Vec<(Vec<String>, S)>,
}
impl<S> Boundaries<S> {
    pub fn into_face(self, make: impl FnOnce(Op, &[&S]) -> Result<S>) -> Result<S> {
        if self.holes.is_empty() {
            return Ok(self.outer);
        }
        let mut inputs = vec![&self.outer];
        inputs.extend(self.holes.iter().map(|(_, s)| s));
        make(Op::Perforate, &inputs)
    }
}

impl Curve {
    fn endpoints(self) -> Option<(usize, usize)> {
        match self {
            Self::Circle { .. } => None,
            Self::Ellipse(e) => e.trim.map(|t| (t.a, t.b)),
            Self::Arc { a, b, .. } | Self::Line(a, b) => Some((a, b)),
        }
    }
    fn contains_contact(self, x: &[f64], contact: [f64; 2]) -> bool {
        let [px, py] = contact;
        match self {
            Self::Circle { .. } => true,
            Self::Ellipse(e) => e.contains(x, contact),
            Self::Line(a, b) => {
                let (u, v) = delta(x, a, b);
                let d = u.hypot(v);
                let t = ((px - x[a]) * u + (py - x[a + 1]) * v) / d;
                t >= -TOL.length && t <= d + TOL.length
            }
            Self::Arc {
                a,
                b,
                center,
                clockwise,
            } => {
                let (u, v) = delta(x, center, a);
                let angle = |end| solver::sweep((u, v), end, clockwise);
                let at = angle((px - x[center], py - x[center + 1]));
                let tol = TOL.length / u.hypot(v);
                at <= angle(delta(x, center, b)) + tol || TAU - at <= tol
            }
        }
    }
}
impl Sketch {
    // The infinite supporting curves may be tangent beyond a trimmed end.
    pub(super) fn check_contacts(&self) -> Result<()> {
        let x = &self.solution.x;
        for &(line, p, curve) in &self.model.incidences {
            if !curve.contains_contact(x, [x[p], x[p + 1]]) {
                return Err(error("point outside trimmed segment or arc").at(line, "on_curve"));
            }
        }
        for &(line, a, b) in &self.model.tangencies {
            let contact = match (a, b) {
                (Curve::Line(i, j), Curve::Ellipse(e)) | (Curve::Ellipse(e), Curve::Line(i, j)) => {
                    e.contact(x, i, j)
                }
                (Curve::Line(i, j), round) | (round, Curve::Line(i, j)) => {
                    let (p, _) = round.circle()?;
                    let (u, v) = delta(x, i, j);
                    let (dx, dy) = delta(x, i, p);
                    let t = (u * dx + v * dy) / (u * u + v * v);
                    [x[i] + u * t, x[i + 1] + v * t]
                }
                _ => {
                    let (p, r) = match a {
                        Curve::Circle { center, r } => (center, x[r]),
                        Curve::Arc { center, a, .. } => {
                            let (u, v) = delta(x, center, a);
                            (center, u.hypot(v))
                        }
                        _ => unreachable!(),
                    };
                    let (q, _) = b.circle()?;
                    let (dx, dy) = delta(x, p, q);
                    let t = r / dx.hypot(dy);
                    [x[p] + dx * t, x[p + 1] + dy * t]
                }
            };
            if !a.contains_contact(x, contact) || !b.contains_contact(x, contact) {
                return Err(
                    error("tangent point outside trimmed segment or arc").at(line, "tangent")
                );
            }
        }
        Ok(())
    }
    // Trace paths in both directions, stopping at a branch or an open end.
    pub(super) fn chains(&self) -> Vec<Json> {
        let x = &self.solution.x;
        let near = |i, j| {
            let (dx, dy) = delta(x, i, j);
            dx.hypot(dy) <= TOL.fuzzy
        };
        let mut remaining: Vec<_> = self
            .model
            .entities
            .iter()
            .filter(|e| !e.construction)
            .collect();
        let mut out = vec![];
        while !remaining.is_empty() {
            let first = remaining.remove(0);
            let Some((mut a, mut b)) = first.curve.endpoints() else {
                out.push(json!({"curves":[first.id],"closed":true}));
                continue;
            };
            let mut names = std::collections::VecDeque::from([&first.id]);
            for reverse in [false, true] {
                while !near(a, b) {
                    let end = if reverse { a } else { b };
                    let mut adjacent = remaining.iter().enumerate().filter_map(|(i, e)| {
                        let (p, q) = e.curve.endpoints()?;
                        if near(p, end) {
                            Some((i, q))
                        } else if near(q, end) {
                            Some((i, p))
                        } else {
                            None
                        }
                    });
                    let Some((index, next)) = adjacent.next() else {
                        break;
                    };
                    if adjacent.next().is_some() {
                        break;
                    }
                    let entity = remaining.remove(index);
                    if reverse {
                        a = next;
                        names.push_front(&entity.id)
                    } else {
                        b = next;
                        names.push_back(&entity.id)
                    }
                }
            }
            out.push(json!({"curves":names,"closed":near(a,b),"start":[x[a],x[a+1]],"end":[x[b],x[b+1]]}));
        }
        out
    }
}
