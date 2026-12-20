//! Encode a proper planar rigid motion with 2n-3 independent dimensions.
//! Unlike a set of pairwise distances, signed offsets cannot flip a triangle
//! and remain well conditioned for collinear or coincident interior points.
use super::*;
use std::{collections::BTreeSet, ops::Range};

pub(super) struct Group {
    pub line: usize,
    pub members: Vec<String>,
    pub equations: Range<usize>,
    points: BTreeSet<usize>,
    radii: BTreeSet<usize>,
}

impl Group {
    pub fn fixes_relation(&self, e: &Equation) -> bool {
        // A difference of two segment directions is pose-independent; the
        // absolute direction of either segment is still free to rotate.
        if let [(Direction(a, b), u), (Direction(c, d), v)] = e.terms.as_slice() {
            return *u == -*v && [a, b, c, d].into_iter().all(|i| self.points.contains(i));
        }
        e.terms.iter().all(|&(t, _)| self.fixes(t))
    }

    // Only quantities invariant under a common proper rotation and translation
    // can be checked against the seed without solving for the group pose.
    pub fn fixes(&self, term: Term) -> bool {
        match term {
            Coordinate(i) => self.radii.contains(&i),
            Direction(..) => false,
            OnEllipse(o, t, r, p) => {
                self.radii.contains(&r) && [o, t, p].iter().all(|i| self.points.contains(i))
            }
            EllipseSupport(o, t, r, a, b) => {
                self.radii.contains(&r) && [o, t, a, b].iter().all(|i| self.points.contains(i))
            }
            Length(a, b) => self.points.contains(&a) && self.points.contains(&b),
            Projection(a, b, p) | Offset(a, b, p) | ArcLength(a, b, p, _) => {
                [a, b, p].iter().all(|i| self.points.contains(i))
            }
        }
    }
}

impl Model {
    pub(super) fn rigid(&mut self, c: &Call) -> Result<()> {
        let mut points = BTreeSet::new();
        let mut radii = BTreeSet::new();
        let mut names = BTreeSet::new();
        let mut members = Vec::new();
        for member in c.arg("members")?.list()? {
            let id = member.symbol()?;
            self.require_writable(id)?;
            if !names.insert(id) {
                return Err(error(format!("duplicate rigid member {id}")));
            }
            members.push(id.to_owned());
            if let Some(&(i, _)) = self.points.get(id) {
                points.insert(i);
                continue;
            }
            match self.curve(id)? {
                Curve::Line(a, b) => points.extend([a, b]),
                Curve::Ellipse(e) => {
                    points.extend([e.center, e.axis]);
                    if let Some(t) = e.trim {
                        points.extend([t.a, t.b]);
                    }
                    radii.insert(e.minor);
                }
                Curve::Arc { a, b, center, .. } => points.extend([a, b, center]),
                Curve::Circle { center, r } => {
                    points.insert(center);
                    radii.insert(r);
                }
            }
        }
        if points.iter().any(|p| self.locked.contains(p)) {
            return Err(error("rigid cannot include read-only projected points"));
        }
        // Pick the widest baseline, independently of member ordering. It sets
        // scale but not the position or absolute direction of the group.
        let mut axis = None;
        let mut span = TOL.fuzzy;
        for &a in &points {
            for &b in points.range(a + 1..) {
                let (x, y) = delta(&self.seed, a, b);
                let d = x.hypot(y);
                if d > span {
                    span = d;
                    axis = Some((a, b, x / d, y / d));
                }
            }
        }
        let Some((a, b, u, v)) = axis else {
            return Err(Error::new(
                "E_SKETCH_DEGENERATE",
                "rigid requires at least two distinct point positions",
            ));
        };
        let first = self.eqs.len();
        self.equation(c, vec![(length(a, b), 1.)], span);
        for &p in &points {
            if p == a || p == b {
                continue;
            }
            let (x, y) = delta(&self.seed, a, p);
            self.equation(c, vec![(Projection(a, b, p), 1.)], u * x + v * y);
            self.equation(c, vec![(Offset(a, b, p), 1.)], u * y - v * x);
        }
        for &r in &radii {
            self.equation(c, vec![(Coordinate(r), 1.)], self.seed[r]);
        }
        self.rigid_groups.push(Group {
            line: c.line,
            members,
            points,
            radii,
            equations: first..self.eqs.len(),
        });
        Ok(())
    }
}
