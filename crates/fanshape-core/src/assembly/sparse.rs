//! Two endpoint blocks per row. Never materialize JᵀJ for a large mechanism.
use crate::numeric::{self, Basis, RANK_EPS, dot};
use fanshape_lang::{ResourceBudget, Result};
use std::collections::BTreeMap;
pub(super) const DENSE: usize = 96;
pub(super) struct Row {
    pub f: f64,
    pub j: Vec<(usize, [f64; 6])>,
}
impl Row {
    pub fn dense(&self, width: usize) -> numeric::Row {
        let mut j = vec![0.; width];
        for &(c, v) in &self.j {
            j[c..c + 6].copy_from_slice(&v)
        }
        numeric::Row { j, f: self.f }
    }
    fn scatter(&self, out: &mut [f64], weight: f64) {
        for &(c, block) in &self.j {
            for (i, v) in block.iter().enumerate() {
                out[c + i] += weight * v;
            }
        }
    }
    fn product(&self, x: &[f64]) -> f64 {
        self.j.iter().map(|(c, v)| dot(v, &x[*c..*c + 6])).sum()
    }
}
pub(super) fn cost(rows: &[Row]) -> f64 {
    rows.iter().map(|r| r.f * r.f).sum()
}
/// Matrix-free diagonally preconditioned conjugate gradients on the damped
/// normal equations. Every trial step is checked against the nonlinear cost.
pub(super) fn step(rows: &[Row], width: usize, lambda: f64) -> Option<Vec<f64>> {
    if width <= DENSE {
        return numeric::step(
            &rows.iter().map(|r| r.dense(width)).collect::<Vec<_>>(),
            &(0..width).collect::<Vec<_>>(),
            lambda,
        );
    }
    let mut diag = vec![lambda; width];
    let mut r = vec![0.; width];
    for row in rows {
        row.scatter(&mut r, -row.f);
        for &(c, v) in &row.j {
            for (i, a) in v.iter().enumerate() {
                diag[c + i] += a * a;
            }
        }
    }
    let target = (dot(&r, &r) * 1e-24).max(1e-32);
    let mut x = vec![0.; width];
    let mut z: Vec<_> = r.iter().zip(&diag).map(|(a, d)| a / d).collect();
    let mut p = z.clone();
    let mut ap = vec![0.; width];
    let mut rz = dot(&r, &z);
    for _ in 0..width.saturating_mul(2) {
        if dot(&r, &r) <= target {
            break;
        }
        for (a, v) in ap.iter_mut().zip(&p) {
            *a = v * lambda;
        }
        for row in rows {
            row.scatter(&mut ap, row.product(&p));
        }
        let alpha = rz / dot(&p, &ap);
        if !alpha.is_finite() {
            return None;
        }
        for i in 0..width {
            x[i] += alpha * p[i];
            r[i] -= alpha * ap[i];
            z[i] = r[i] / diag[i];
        }
        let next = dot(&r, &z);
        let beta = next / rz;
        rz = next;
        for i in 0..width {
            p[i] = z[i] + beta * p[i];
        }
    }
    Some(x)
}
/// Rank on the undamped Jacobian, in source order. Pivot rows contain no
/// earlier pivot, so substitution never reintroduces an eliminated column.
pub(super) struct Rank {
    width: usize,
    dense: Basis,
    pivots: BTreeMap<usize, (usize, Vec<(usize, f64)>)>,
    stored: usize,
}
impl Rank {
    pub fn new(width: usize) -> Self {
        Self {
            width,
            dense: Basis::default(),
            pivots: BTreeMap::new(),
            stored: 0,
        }
    }
    pub fn len(&self) -> usize {
        self.dense.vectors.len() + self.pivots.len()
    }
    pub fn add(&mut self, i: usize, row: Row) -> Result<()> {
        if self.width <= DENSE {
            self.dense.add(i, row.dense(self.width), false);
            return Ok(());
        }
        let mut coeff = BTreeMap::new();
        for (c, v) in row.j {
            for (j, a) in v.into_iter().enumerate() {
                if a != 0. {
                    coeff.insert(c + j, a);
                }
            }
        }
        let scale = coeff.values().map(|v| v * v).sum::<f64>().sqrt();
        while let Some((key, (_, values))) = coeff
            .keys()
            .filter_map(|&k| self.pivots.get(&k).map(|p| (k, p)))
            .min_by_key(|(_, p)| p.0)
        {
            let a = coeff.remove(&key).unwrap();
            for &(col, v) in values {
                let t = coeff.entry(col).or_default();
                *t -= a * v;
                if *t == 0. {
                    coeff.remove(&col);
                }
            }
        }
        let Some((&key, &m)) = coeff.iter().max_by(|a, b| a.1.abs().total_cmp(&b.1.abs())) else {
            return Ok(());
        };
        if m.abs() <= scale * RANK_EPS {
            return Ok(());
        }
        coeff.remove(&key);
        self.stored = self.stored.saturating_add(coeff.len());
        let b = ResourceBudget::current();
        b.check(
            "assembly",
            "rank fill",
            self.stored.saturating_mul(16),
            b.bytes() / 4,
        )?;
        self.pivots.insert(
            key,
            (
                self.pivots.len(),
                coeff.into_iter().map(|(k, v)| (k, v / m)).collect(),
            ),
        );
        Ok(())
    }
}
