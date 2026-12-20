//! Bounded dense linear algebra shared by sketch and rigid-body solvers.
use std::collections::BTreeSet;
pub(crate) struct Row {
    pub(crate) j: Vec<f64>,
    pub(crate) f: f64,
}
pub(crate) fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}
fn norm(v: &[f64]) -> f64 {
    dot(v, v).sqrt()
}
pub(crate) const RANK_EPS: f64 = 1e-9;
pub(crate) const RESIDUAL: f64 = 1e-8;

// Modified Gram-Schmidt with a second pass. Source order makes dependent
// constraint reports deterministic. Test consistency only on the symbolic
// affine combinations of terms, never on a nonlinear linearization.
#[derive(Default)]
pub(crate) struct Basis {
    pub(crate) vectors: Vec<Row>,
    pub(crate) dependent: Vec<usize>,
    pub(crate) conflicts: BTreeSet<usize>,
}
impl Basis {
    pub(crate) fn add(&mut self, index: usize, mut row: Row, check: bool) {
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
// Factor JᵀJ + λI by Cholesky. Rank and degrees of freedom are computed
// separately on J, so damping does not count as a geometric constraint.
pub(crate) fn step(rows: &[Row], cols: &[usize], lambda: f64) -> Option<Vec<f64>> {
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
pub(crate) fn cost(rows: &[Row]) -> f64 {
    rows.iter().map(|r| r.f * r.f).sum()
}
