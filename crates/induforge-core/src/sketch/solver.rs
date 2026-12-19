//! Small, bounded systems of scalar equations. Distances are in mm, direction
//! residuals are wrapped radians. Variables are point coordinates and radii.
use induforge_kernel::TOL;
use induforge_lang::{Error, Result};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Term {
    Coordinate(usize),
    Length(usize, usize),
    // Start, end, center, clockwise. This is a length, not a periodic angle row.
    ArcLength(usize, usize, usize, bool),
    Direction(usize, usize),
    // Signed distance from the directed line ab to p.
    Offset(usize, usize, usize),
    // Signed distance along the line ab of the projection of p, measured from a.
    Projection(usize, usize, usize),
}
pub(super) fn length(a: usize, b: usize) -> Term {
    Term::Length(a.min(b), a.max(b))
}
pub(super) fn delta(x: &[f64], a: usize, b: usize) -> (f64, f64) {
    (x[b] - x[a], x[b + 1] - x[a + 1])
}
// The sense is relative to the local sketch normal. Use the same directed
// interval for constraints, trimming, reports and exact three-point arcs.
pub(super) fn sweep((u, v): (f64, f64), (x, y): (f64, f64), cw: bool) -> f64 {
    let cross = u * y - v * x;
    (if cw { -cross } else { cross })
        .atan2(u * x + v * y)
        .rem_euclid(std::f64::consts::TAU)
}
pub(super) fn arc_measure(x: &[f64], a: usize, b: usize, o: usize, cw: bool) -> (f64, f64) {
    let (u, v) = delta(x, o, a);
    let (p, q) = delta(x, o, b);
    // sarc enforces equal radii. The mean is symmetric even at an unsolved iterate.
    ((u.hypot(v) + p.hypot(q)) * 0.5, sweep((u, v), (p, q), cw))
}
impl Term {
    fn variables(self) -> Vec<usize> {
        match self {
            Self::Coordinate(i) => vec![i],
            Self::Length(a, b) | Self::Direction(a, b) => vec![a, a + 1, b, b + 1],
            Self::Offset(a, b, p) | Self::Projection(a, b, p) | Self::ArcLength(a, b, p, _) => {
                vec![a, a + 1, b, b + 1, p, p + 1]
            }
        }
    }
    // Add the exact first derivative, accumulating shared endpoint terms.
    fn evaluate(self, x: &[f64], j: &mut [f64], weight: f64) -> Option<f64> {
        let (a, b) = match self {
            Self::Coordinate(i) => {
                j[i] += weight;
                return Some(x[i]);
            }
            Self::ArcLength(a, b, o, cw) => {
                let (r, theta) = arc_measure(x, a, b, o, cw);
                if theta <= 0. || theta >= std::f64::consts::TAU {
                    return None;
                }
                // d(r θ) = θ dr + r dθ. Differentiation of the directed
                // interval is valid on both sides of π, not across its zero seam.
                let angular = if cw { -r } else { r } * weight;
                for (p, sign) in [(a, -1.), (b, 1.)] {
                    Self::Length(o, p).evaluate(x, j, 0.5 * theta * weight)?;
                    Self::Direction(o, p).evaluate(x, j, sign * angular)?;
                }
                return Some(r * theta);
            }
            Self::Length(a, b)
            | Self::Direction(a, b)
            | Self::Offset(a, b, _)
            | Self::Projection(a, b, _) => (a, b),
        };
        let (dx, dy) = delta(x, a, b);
        let d = dx.hypot(dy);
        if d < TOL.fuzzy {
            return None;
        }
        let (u, v) = (dx / d, dy / d);
        let (f, gx, gy) = match self {
            Self::Length(..) => (d, u, v),
            Self::Direction(..) => (dy.atan2(dx), -v / d, u / d),
            Self::Projection(_, _, p) => {
                let (px, py) = delta(x, a, p);
                let t = (u * py - v * px) / d;
                j[p] += weight * u;
                j[p + 1] += weight * v;
                j[a] -= weight * u;
                j[a + 1] -= weight * v;
                (u * px + v * py, -v * t, u * t)
            }
            Self::Offset(_, _, p) => {
                let (px, py) = delta(x, a, p);
                let t = (px * u + py * v) / d;
                j[p] -= weight * v;
                j[p + 1] += weight * u;
                j[a] += weight * v;
                j[a + 1] -= weight * u;
                (u * py - v * px, t * v, -t * u)
            }
            _ => unreachable!(),
        };
        j[a] -= weight * gx;
        j[a + 1] -= weight * gy;
        j[b] += weight * gx;
        j[b + 1] += weight * gy;
        Some(f)
    }
}
#[derive(Debug)]
pub(super) struct Equation {
    pub line: usize,
    pub label: String,
    pub terms: Vec<(Term, f64)>,
    pub target: f64,
    pub undirected: bool,
}
impl Equation {
    pub fn angular(&self) -> bool {
        matches!(self.terms[0].0, Term::Direction(..))
    }
    fn row(&self, x: &[f64]) -> Result<Row> {
        let mut j = vec![0.; x.len()];
        let mut f = -self.target;
        for &(t, w) in &self.terms {
            f += w * t.evaluate(x, &mut j, w).ok_or_else(|| {
                Error::new(
                    "E_SKETCH_SINGULAR",
                    format!(
                        "{}: undefined direction or sweep; use distinct initial positions",
                        self.label
                    ),
                )
                .at(self.line, &self.label)
            })?;
        }
        if self.angular() {
            // Undirected segment relations hold modulo pi, even with reversed endpoints.
            f = wrap(f, self.undirected)
        }
        Ok(Row { j, f })
    }
}
fn wrap(angle: f64, undirected: bool) -> f64 {
    let factor = if undirected { 2. } else { 1. };
    let a = factor * angle;
    a.sin().atan2(a.cos()) / factor
}
struct Row {
    j: Vec<f64>,
    f: f64,
}
fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}
fn norm(v: &[f64]) -> f64 {
    dot(v, v).sqrt()
}
const RANK_EPS: f64 = 1e-9;
const RESIDUAL: f64 = 1e-8;
pub(super) const MAX_EQUATIONS: usize = 256;

// Modified Gram-Schmidt with a second pass. Source order makes dependent
// constraint reports deterministic. Test consistency only on the symbolic
// affine combinations of terms, never on a nonlinear linearization.
#[derive(Default)]
struct Basis {
    vectors: Vec<Row>,
    dependent: Vec<usize>,
    conflicts: BTreeSet<usize>,
}
impl Basis {
    fn add(&mut self, index: usize, mut row: Row, check: bool) {
        let size = norm(&row.j);
        for _ in 0..2 {
            for q in &self.vectors {
                let proj = dot(&row.j, &q.j);
                for (v, g) in row.j.iter_mut().zip(&q.j) {
                    *v -= proj * g
                }
                row.f -= proj * q.f;
            }
        }
        let d = norm(&row.j);
        if self.vectors.len() == row.j.len() || d <= size * RANK_EPS {
            self.dependent.push(index);
            if check && row.f.abs() > RESIDUAL {
                self.conflicts.insert(index);
            }
        } else {
            for v in &mut row.j {
                *v /= d
            }
            row.f /= d;
            self.vectors.push(row);
        }
    }
}
fn conflicts(eqs: &[Equation]) -> Vec<usize> {
    let mut ids = BTreeMap::new();
    for eq in eqs {
        for (term, _) in &eq.terms {
            let n = ids.len();
            ids.entry(*term).or_insert(n);
        }
    }
    let mut basis = Basis::default();
    let mut support: Vec<BTreeSet<usize>> = Vec::new();
    for (i, eq) in eqs.iter().enumerate() {
        let mut j = vec![0.; ids.len()];
        for (t, w) in &eq.terms {
            j[ids[t]] += w
        }
        let mut related = BTreeSet::from([i]);
        for (q, indices) in basis.vectors.iter().zip(&support) {
            if dot(&q.j, &j).abs() > RANK_EPS {
                related.extend(indices)
            }
        }
        let old = basis.vectors.len();
        // Periodic rows are not ordinary affine equalities: a cycle of
        // directed angles can sum to a full turn. Compare equivalent rows only.
        if eq.angular() {
            for (k, other) in eqs[..i].iter().enumerate() {
                if other.terms == eq.terms
                    && wrap(eq.target - other.target, eq.undirected || other.undirected).abs()
                        > RESIDUAL
                {
                    return vec![k, i];
                }
            }
            continue;
        }
        basis.add(i, Row { j, f: eq.target }, true);
        if basis.conflicts.contains(&i) {
            return related.into_iter().collect();
        }
        if basis.vectors.len() > old {
            support.push(related)
        }
    }
    Vec::new()
}

// The seed radius alone never bounds an arc: it can itself be the unknown.
// Require an explicit dimension, two fixed points or a rigid distance.
fn arc_conflict(
    x: &[f64],
    eqs: &[Equation],
    groups: &[super::rigid::Group],
) -> Option<(Vec<usize>, String)> {
    let arcs = eqs
        .iter()
        .enumerate()
        .filter_map(|(i, e)| match e.terms.as_slice() {
            [(Term::ArcLength(a, b, o, _), _)] => Some((i, *a, *b, *o)),
            _ => None,
        });
    for (i, a, b, o) in arcs {
        for p in [a, b] {
            let dimension = |term| {
                eqs.iter()
                    .enumerate()
                    .find_map(|(k, e)| match e.terms.as_slice() {
                        [(t, w)] if *t == term => Some((k, e.target / w)),
                        _ => None,
                    })
            };
            let radial = length(o, p);
            let (mut proof, r) = if let Some((k, r)) = dimension(radial) {
                (vec![k], r)
            } else if let Some(g) = groups.iter().find(|g| g.fixes(radial)) {
                let (u, v) = delta(x, o, p);
                (g.equations.clone().collect(), u.hypot(v))
            } else if let [Some((j, ox)), Some((k, oy)), Some((m, px)), Some((n, py))] =
                [o, o + 1, p, p + 1].map(|v| dimension(Term::Coordinate(v)))
            {
                (vec![j, k, m, n], (px - ox).hypot(py - oy))
            } else {
                continue;
            };
            let circumference = std::f64::consts::TAU * r;
            if eqs[i].target >= circumference {
                proof.push(i);
                proof.sort_unstable();
                let reason = format!(
                    "{}={} mm must be less than one circumference ({circumference} mm at radius {r} mm); use scircle for a full turn",
                    eqs[i].label, eqs[i].target
                );
                return Some((proof, reason));
            }
        }
    }
    None
}
// Partition by structural dependencies, including derivatives that happen
// to vanish at the seed. Free variables with no rows need no iteration.
fn blocks(n: usize, eqs: &[Equation]) -> Vec<(Vec<usize>, Vec<usize>)> {
    let mut group: Vec<_> = (0..n).collect();
    for e in eqs {
        let id = group[e.terms[0].0.variables()[0]];
        for (t, _) in &e.terms {
            for v in t.variables() {
                let old = group[v];
                if old != id {
                    for x in &mut group {
                        if *x == old {
                            *x = id
                        }
                    }
                }
            }
        }
    }
    let mut entries = BTreeMap::<usize, (Vec<usize>, Vec<usize>)>::new();
    for (i, e) in eqs.iter().enumerate() {
        entries
            .entry(group[e.terms[0].0.variables()[0]])
            .or_default()
            .1
            .push(i)
    }
    for (i, id) in group.iter().enumerate() {
        if let Some(pair) = entries.get_mut(id) {
            pair.0.push(i)
        }
    }
    entries.into_values().collect()
}

// Factor JᵀJ + λI by Cholesky. Rank and degrees of freedom are computed
// separately on J, so damping does not count as a geometric constraint.
fn step(rows: &[Row], cols: &[usize], lambda: f64) -> Option<Vec<f64>> {
    let n = cols.len();
    let mut l = vec![vec![0.; n]; n];
    let mut rhs = vec![0.; n];
    for row in rows {
        for (i, &col) in cols.iter().enumerate() {
            let v = row.j[col];
            if v == 0. {
                continue;
            }
            rhs[i] -= v * row.f;
            for (k, &other) in cols[..=i].iter().enumerate() {
                l[i][k] += v * row.j[other]
            }
        }
    }
    for i in 0..n {
        l[i][i] += lambda;
        for k in 0..=i {
            let a = l[i][k] - dot(&l[i][..k], &l[k][..k]);
            if i == k && a <= 0. {
                return None;
            }
            l[i][k] = if i == k { a.sqrt() } else { a / l[k][k] };
        }
        rhs[i] = (rhs[i] - dot(&l[i][..i], &rhs[..i])) / l[i][i];
    }
    for i in (0..n).rev() {
        let sum: f64 = (i + 1..n).map(|k| l[k][i] * rhs[k]).sum();
        rhs[i] = (rhs[i] - sum) / l[i][i];
    }
    Some(rhs)
}
fn cost(rows: &[Row]) -> f64 {
    rows.iter().map(|r| r.f * r.f).sum()
}
fn iterate(eqs: &[Equation], x: &mut Vec<f64>, cols: &[usize], indices: &[usize]) -> Result<usize> {
    // For optimization express angular error as an arc length at the seed.
    // Keep the weights fixed throughout a solve. Report unscaled radians.
    let weights: Vec<_> = indices
        .iter()
        .map(|&i| match eqs[i].terms[0].0 {
            Term::Direction(a, b) => {
                let (u, v) = delta(x, a, b);
                u.hypot(v).max(1.)
            }
            _ => 1.,
        })
        .collect();
    let evaluate = |at: &[f64]| {
        indices
            .iter()
            .zip(&weights)
            .map(|(&i, &w)| {
                let mut row = eqs[i].row(at)?;
                row.f *= w;
                for v in &mut row.j {
                    *v *= w
                }
                Ok(row)
            })
            .collect::<Result<Vec<_>>>()
    };
    let mut rows = evaluate(x)?;
    let mut damping: f64 = 1e-5;
    for iter in 0..80 {
        if rows.iter().all(|r| r.f.abs() < 1e-11) {
            return Ok(iter);
        }
        if damping > 1e12 {
            return Ok(iter);
        }
        if let Some(delta) = step(&rows, cols, damping) {
            let mut candidate = x.clone();
            for (&i, d) in cols.iter().zip(delta) {
                candidate[i] += d
            }
            if candidate.iter().all(|v| v.abs() <= 1e9)
                && let Ok(next) = evaluate(&candidate)
                && cost(&next) < cost(&rows)
            {
                *x = candidate;
                rows = next;
                damping = (damping * 0.1).max(1e-14);
                continue;
            }
        }
        damping *= 10.;
    }
    Ok(80)
}
// A dependent row can be caused by a special configuration, for example
// a straight linkage. Probe rank away from the solution without changing it.
fn rank_drops(x: &[f64], eqs: &[Equation], rank: usize) -> bool {
    if rank >= eqs.len()
        || rank >= x.len()
        || eqs.iter().all(|e| {
            e.terms
                .iter()
                .all(|(t, _)| matches!(t, Term::Coordinate(_)))
        })
    {
        return false;
    }
    let probe = x
        .iter()
        .enumerate()
        .map(|(i, v)| v + 0.013 * ((i * 17 + 1) as f64).sin())
        .collect::<Vec<_>>();
    let mut nearby = Basis::default();
    for (i, eq) in eqs.iter().enumerate() {
        if let Ok(row) = eq.row(&probe) {
            nearby.add(i, row, false)
        }
        if nearby.vectors.len() > rank {
            return true;
        }
    }
    false
}

#[derive(Clone, Copy, Debug, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum SolveStatus {
    Conflict,
    NotConverged,
    Singular,
    Underconstrained,
    FullyConstrained,
}

pub(super) struct Solution {
    pub x: Vec<f64>,
    pub dof: usize,
    pub mobile: Vec<bool>,
    pub dependent: Vec<usize>,
    pub conflicts: Vec<usize>,
    pub conflict_reason: Option<String>,
    pub residuals: Vec<f64>,
    pub status: SolveStatus,
    pub iterations: usize,
    pub components: usize,
}
pub(super) fn solve(
    mut x: Vec<f64>,
    eqs: &[Equation],
    rigid: &[super::rigid::Group],
) -> Result<Solution> {
    if x.len() > 128 || eqs.len() > MAX_EQUATIONS {
        return Err(Error::new(
            "E_BUDGET",
            "sketch exceeds 128 coordinates/radii or 256 scalar equations",
        ));
    }
    if x.iter()
        .chain(eqs.iter().map(|e| &e.target))
        .any(|v| v.abs() > 1e9)
    {
        return Err(Error::new(
            "E_SKETCH",
            "coordinate or dimension outside ±1e9",
        ));
    }
    let (mut conflicts, mut conflict_reason) =
        if let Some((indices, reason)) = arc_conflict(&x, eqs, rigid) {
            (indices, Some(reason))
        } else {
            (conflicts(eqs), None)
        };
    if conflicts.is_empty() {
        // A mismatched internal dimension cannot be repaired by changing pose.
        // Never infer a conflict just from a failed nonlinear iteration.
        'groups: for group in rigid {
            for (i, e) in eqs.iter().enumerate() {
                if !group.equations.contains(&i)
                    && group.fixes_relation(e)
                    && e.row(&x)?.f.abs() > RESIDUAL
                {
                    conflicts.extend(group.equations.clone());
                    conflicts.push(i);
                    conflicts.sort_unstable();
                    conflict_reason = Some(format!(
                        "{} contradicts the initial shape of {}; change group dimensions or membership",
                        e.label, eqs[group.equations.start].label
                    ));
                    break 'groups;
                }
            }
        }
    }
    let groups = blocks(x.len(), eqs);
    let mut iterations = 0;
    for (cols, rows) in &groups {
        iterations += iterate(eqs, &mut x, cols, rows)?;
    }
    let mut basis = Basis::default();
    let mut residuals = vec![];
    for (i, eq) in eqs.iter().enumerate() {
        let mut row = eq.row(&x)?;
        residuals.push(row.f);
        row.f = 0.;
        basis.add(i, row, false);
    }
    let dof = x.len() - basis.vectors.len();
    let mobile = (0..x.len())
        .map(|i| 1. - basis.vectors.iter().map(|q| q.j[i].powi(2)).sum::<f64>() > 1e-10)
        .collect();
    let status = if !conflicts.is_empty() {
        SolveStatus::Conflict
    } else if residuals.iter().any(|v| v.abs() > RESIDUAL) {
        SolveStatus::NotConverged
    } else if rank_drops(&x, eqs, basis.vectors.len()) {
        SolveStatus::Singular
    } else if dof > 0 {
        SolveStatus::Underconstrained
    } else {
        SolveStatus::FullyConstrained
    };
    Ok(Solution {
        x,
        dof,
        mobile,
        dependent: basis.dependent,
        conflicts,
        conflict_reason,
        residuals,
        status,
        iterations,
        components: groups.len(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn analytic_derivatives_match_central_differences() {
        let x = [1.5, 2.4, 4., -3., -9., 8.];
        for t in [
            Term::Coordinate(3),
            length(0, 2),
            Term::Direction(0, 2),
            Term::ArcLength(0, 2, 4, false),
            Term::ArcLength(0, 2, 4, true),
            Term::Offset(2, 0, 4),
            Term::Offset(0, 2, 0),
            Term::Projection(0, 2, 4),
            Term::Projection(2, 0, 2),
        ] {
            let mut j = [0.; 6];
            t.evaluate(&x, &mut j, 1.).unwrap();
            for (i, derivative) in j.iter().enumerate() {
                let eval = |dx| {
                    let mut y = x;
                    y[i] += dx;
                    t.evaluate(&y, &mut [0.; 6], 1.).unwrap()
                };
                let diff = (eval(1e-5) - eval(-1e-5)) / 2e-5;
                assert!((diff - derivative).abs() < 1e-8, "{t:?} component {i}")
            }
        }
    }
}
