//! Tensor-product cardinal cubic interpolation. No chords or tessellation cross
//! the kernel boundary. The fitting tolerance never determines topology.
use super::*;
use fanshape_lang::Function;
use k::geometry::{along, cross, dot, norm, sub};
use k::{FitReport, Spline, TOL};
type P = Point3;
const ZERO: P = [0.; 3];
fn scale(x: P, s: f64) -> P {
    x.map(|a| a * s)
}
fn distance(a: P, b: P) -> f64 {
    norm(sub(a, b))
}

// Solve C[i-1]+4C[i]+C[i+1]=6P[i]. For a ring, solve the interior
// as an affine function of C[0], then enforce the missing cyclic equation.
// Open endpoints use one-sided cubic second derivatives (exact for cubics).
fn interpolate(p: &[P], periodic: bool) -> Vec<P> {
    let n = p.len() - 1;
    let end = |i: usize, d: isize| {
        let q = |j: isize| p[(i as isize + j * d) as usize];
        std::array::from_fn(|k| (4. * q(0)[k] + 5. * q(1)[k] - 4. * q(2)[k] + q(3)[k]) / 6.)
    };
    let mut c = vec![ZERO; n + 3];
    let mut w = vec![0.; n + 2];
    let mut diag = vec![0.; n + 1];
    if periodic {
        w[1] = 1.;
        w[n + 1] = 1.;
    } else {
        c[1] = end(0, 1);
        c[n + 1] = end(n, -1);
    }
    for i in 2..=n {
        diag[i] = 1. / (4. - diag[i - 1]);
        c[i] = scale(sub(scale(p[i - 1], 6.), c[i - 1]), diag[i]);
        w[i] = -w[i - 1] * diag[i];
    }
    for i in (2..=n).rev() {
        c[i] = along(c[i], c[i + 1], -diag[i]);
        w[i] -= diag[i] * w[i + 1];
    }
    if periodic {
        let first = scale(
            sub(sub(scale(p[0], 6.), c[2]), c[n]),
            1. / (4. + w[2] + w[n]),
        );
        for i in 1..=n + 1 {
            c[i] = along(c[i], first, w[i]);
        }
        c[0] = c[n];
        c[n + 2] = c[2];
    } else {
        c[0] = sub(sub(scale(p[0], 6.), scale(c[1], 4.)), c[2]);
        c[n + 2] = sub(sub(scale(p[n], 6.), scale(c[n + 1], 4.)), c[n]);
    }
    c
}
fn cubic(c: &[P], t: f64) -> P {
    let a = 1. - t;
    let b = [
        a * a * a,
        4. - 6. * t * t + 3. * t * t * t,
        4. - 6. * a * a + 3. * a * a * a,
        t * t * t,
    ];
    scale(
        c.iter().zip(b).fold(ZERO, |p, (&q, w)| along(p, q, w)),
        1. / 6.,
    )
}
// Convert the two outer basis functions to endpoint multiplicity 4.
fn clamp(mut row: Vec<P>, periodic: bool) -> Vec<P> {
    let n = row.len() - 3;
    if periodic {
        row.truncate(n);
    } else {
        row[0] = cubic(&row, 0.);
        row[n + 2] = cubic(&row[n - 1..], 1.);
        row[1] = along(row[1], sub(row[2], row[1]), 1. / 3.);
        row[n + 1] = along(row[n + 1], sub(row[n], row[n + 1]), 1. / 3.);
    }
    row
}
fn columns(grid: &[P], width: usize, op: impl Fn(Vec<P>) -> Vec<P>) -> Vec<P> {
    let mut out = vec![];
    for x in 0..width {
        let col = op(grid[x..].iter().step_by(width).copied().collect());
        if x == 0 {
            out.resize(col.len() * width, ZERO);
        }
        for (y, p) in col.into_iter().enumerate() {
            out[x + y * width] = p;
        }
    }
    out
}
struct Domain<'a> {
    f: &'a Function,
    axes: Vec<[f64; 2]>,
    count: usize,
}
impl Domain<'_> {
    fn at(&mut self, uv: [f64; 2]) -> Result<P> {
        self.count += 1;
        if self.count > 1_500_000 || self.count * self.f.cost() > 64_000_000 {
            return Err(Error::new(
                "E_BUDGET",
                format!("{}: function sampling limit", self.f.name),
            )
            .with_suggestion("simplify the function or increase tol"));
        }
        let mut args = [0.; 2];
        for (i, &[a, b]) in self.axes.iter().enumerate() {
            args[i] = if uv[i] == 1. { b } else { a + (b - a) * uv[i] };
        }
        let p = self.f.evaluate(&args[..self.axes.len()])?;
        if p.iter().any(|x| !x.is_finite() || x.abs() > 1e9) {
            return Err(invalid(format!(
                "{}({args:?}): coordinate outside +/-1e9 mm",
                self.f.name
            )));
        }
        Ok(p)
    }
    fn seam(&mut self, axis: usize, k: usize) -> Result<(f64, bool)> {
        let mut gap: f64 = 0.;
        let mut smooth = true;
        let uv = |x, y| if axis == 0 { [x, y] } else { [y, x] };
        for j in 0..=k {
            let v = j as f64 / k.max(1) as f64;
            let a = self.at(uv(0., v))?;
            let b = self.at(uv(1., v))?;
            gap = gap.max(distance(a, b));
            if gap > TOL.fuzzy {
                continue;
            }
            // One-sided order-three differences avoid treating a C0 kink as periodic.
            let mut tangent = |x: f64, h: f64, p: P| -> Result<P> {
                let mut d = ZERO;
                for (i, w) in [9., -4.5, 1.].into_iter().enumerate() {
                    d = along(d, sub(self.at(uv(x + h * (i + 1) as f64, v))?, p), w);
                }
                Ok(scale(d, h.signum()))
            };
            let l = tangent(0., 1e-5, a)?;
            let r = tangent(1., -1e-5, b)?;
            if norm(l).max(norm(r)) > 1e-10 {
                smooth &= distance(scale(l, 1. / norm(l)), scale(r, 1. / norm(r))) <= TOL.direction;
            }
        }
        Ok((gap, smooth))
    }
}
fn periodic(d: &mut Domain<'_>, c: &Call) -> Result<Vec<bool>> {
    let mut result = vec![];
    for axis in 0..d.axes.len() {
        let (gap, smooth) = d.seam(axis, if d.axes.len() == 2 { 37 } else { 0 })?;
        let closed = gap <= TOL.fuzzy;
        if c.name == "path" && closed != (c.symbol("closed", "false")? == "true") {
            return Err(invalid(format!(
                "{}: path seam gap {gap} mm; closed=true requires matching endpoints and open paths must not return to start",
                d.f.name
            )));
        }
        if closed && !smooth && c.name != "profile" {
            return Err(invalid(format!(
                "{}: axis {axis} seam has mismatched tangent",
                d.f.name
            )));
        }
        if closed {
            // A multiply covered face can pass a topological shell check and
            // integrate to a multiple of the actual volume. Test proper periods
            // in source space, including periods off the dyadic fitting lattice.
            let uv = |s, t| if axis == 0 { [s, t] } else { [t, s] };
            let base = d.at(uv(0., 0.371))?;
            for repeats in 2..=if d.axes.len() == 1 { 2048 } else { 256 } {
                // It suffices to check prime divisors of a repetition count.
                if (2..)
                    .take_while(|k| k * k <= repeats)
                    .any(|k| repeats % k == 0)
                {
                    continue;
                }
                let step = 1. / repeats as f64;
                if distance(base, d.at(uv(step, 0.371))?) > TOL.fuzzy {
                    continue;
                }
                let mut duplicate = true;
                for (s, t) in [(0.127, 0.243), (0.316, 0.638), (0.413, 0.811)] {
                    duplicate &= distance(d.at(uv(s, t))?, d.at(uv(s + step, t))?) <= TOL.fuzzy;
                }
                if duplicate {
                    return Err(invalid(format!(
                        "{}: repeated coverage on axis {axis}; reduce the parameter range",
                        d.f.name
                    )));
                }
            }
        }
        result.push(closed && smooth);
    }
    Ok(result)
}
fn grid(d: &mut Domain<'_>, n: usize, m: usize, per: &[bool]) -> Result<(Vec<P>, bool)> {
    let mut data = Vec::new();
    let mut ends = [true; 4];
    let mut first = vec![];
    let mut seen = std::collections::HashSet::new();
    for j in 0..=m {
        let row = (0..=n)
            .map(|i| d.at([i as f64 / n as f64, j as f64 / m.max(1) as f64]))
            .collect::<Result<Vec<_>>>()?;
        if j == 0 {
            first = row.clone();
        }
        if per[0] && distance(row[0], row[n]) > TOL.fuzzy
            || m > 0
                && per[1]
                && j == m
                && row
                    .iter()
                    .zip(&first)
                    .any(|(&a, &b)| distance(a, b) > TOL.fuzzy)
        {
            return Err(invalid("periodic boundary mismatch"));
        }
        ends[0] &= distance(first[0], row[0]) <= TOL.fuzzy;
        ends[1] &= distance(first[n], row[n]) <= TOL.fuzzy;
        if j == 0 || j == m {
            ends[if j == 0 { 2 } else { 3 }] =
                row.iter().all(|p| distance(row[0], *p) <= TOL.fuzzy);
        }
        if row.windows(2).any(|p| distance(p[0], p[1]) <= TOL.fuzzy)
            && !(m > 0 && (j == 0 && ends[2] || j == m && ends[3]))
        {
            return Err(invalid(format!(
                "{}: degenerate parameter interval at row {j}",
                d.f.name
            )));
        }
        // An interior grid point cannot be a seam or a legitimate pole.
        // This is an early rejection test, not a replacement for B-Rep validation.
        if m == 0 || j > 0 && j < m {
            for (i, p) in row.iter().enumerate().take(n).skip(1) {
                if !seen.insert(p.map(|v| (v / TOL.fuzzy).round() as i64)) {
                    return Err(invalid(format!(
                        "{}: repeated point or self-intersection at ({i},{j})",
                        d.f.name
                    )));
                }
            }
        }
        data.extend(interpolate(&row, per[0]));
    }
    if m == 0 {
        return Ok((data, per[0]));
    }
    let closed = (per[0] || ends[0] && ends[1]) && (per[1] || ends[2] && ends[3]);
    Ok((columns(&data, n + 3, |v| interpolate(&v, per[1])), closed))
}
fn witness(
    d: &mut Domain<'_>,
    data: &[P],
    n: usize,
    m: usize,
    tol: f64,
) -> Result<([f64; 3], [f64; 2])> {
    let mut worst = [0_f64; 3];
    let mut location = [0.; 2];
    let mut reversed = None;
    let surface = m > 0;
    for j in 0..m.max(1) {
        for i in 0..n {
            let sample = |u: f64, v: f64| {
                let row = |y| cubic(&data[(j + y) * (n + 3) + i..], u);
                if surface {
                    cubic(&[row(0), row(1), row(2), row(3)], v)
                } else {
                    row(0)
                }
            };
            // Midpoints and non-dyadic witnesses; no witness is an interpolation node.
            let checks: &[(f64, f64, usize)] = if surface {
                &[
                    (0.5, 0., 0),
                    (0., 0.5, 1),
                    (0.5, 0.5, 2),
                    (0.227013, 0.672419, 2),
                    (0.786319, 0.316573, 2),
                    (1., 0.5, 1),
                    (0.5, 1., 0),
                ]
            } else {
                &[(0.5, 0., 0), (0.2113248654, 0., 0), (0.763191, 0., 0)]
            };
            for &(u, v, axis) in checks {
                let p = d.at([(i as f64 + u) / n as f64, (j as f64 + v) / m.max(1) as f64])?;
                let error = distance(p, sample(u, v));
                if error > worst[0].max(worst[1]).max(worst[2]) {
                    for (index, &[a, b]) in d.axes.iter().enumerate() {
                        let t = if index == 0 {
                            (i as f64 + u) / n as f64
                        } else {
                            (j as f64 + v) / m as f64
                        };
                        location[index] = a + (b - a) * t;
                    }
                }
                worst[axis] = worst[axis].max(error);
            }
            // Check the direction of travel and the oriented normal separately
            // from positional residuals. Refine rather than accept a reversed fit.
            let mut delta = |u, v| -> Result<P> {
                let p = d.at([
                    (i as f64 + 0.5 + u) / n as f64,
                    (j as f64 + 0.5 + v) / m.max(1) as f64,
                ])?;
                let q = d.at([
                    (i as f64 + 0.5 - u) / n as f64,
                    (j as f64 + 0.5 - v) / m.max(1) as f64,
                ])?;
                Ok(sub(p, q))
            };
            let tangent = delta(0.001, 0.)?;
            let du = sub(sample(0.501, 0.5), sample(0.499, 0.5));
            let (actual, fitted) = if surface {
                (
                    cross(tangent, delta(0., 0.001)?),
                    cross(du, sub(sample(0.5, 0.501), sample(0.5, 0.499))),
                )
            } else {
                (tangent, du)
            };
            if norm(actual) == 0. || norm(fitted) == 0. || dot(actual, fitted) <= 0. {
                reversed = Some((i, j));
            }
        }
    }
    // Alias-prone coarse grids can run backwards even on a regular helix.
    // A reversal remaining after positional convergence is not acceptable.
    if let Some((i, j)) = reversed
        && worst.iter().all(|e| *e <= tol)
    {
        return Err(invalid(format!(
            "{}: singular or reversed tangent/normal at interval ({i},{j})",
            d.f.name
        ))
        .with_suggestion("check folds and speed or reduce tol"));
    }
    Ok((worst, location))
}

pub(super) fn fit(
    c: &Call,
    f: &Function,
    charge: impl Fn(usize) -> Result<()>,
) -> Result<(P, Spline)> {
    fit_inner(c, f, charge).map_err(|err| err.at(c.line, &f.name))
}
fn fit_inner(c: &Call, f: &Function, charge: impl Fn(usize) -> Result<()>) -> Result<(P, Spline)> {
    let surface = c.name == "surface";
    let keys: &[&str] = if surface { &["u", "v"] } else { &["t"] };
    let axes = keys
        .iter()
        .map(|key| {
            let v = c.arg(key)?.list()?;
            Ok([v[0].num()?, v[1].num()?])
        })
        .collect::<Result<_>>()?;
    let mut d = Domain { f, axes, count: 0 };
    let tol = c.default_num("tol", 0.01)?;
    let start = d.at([0., 0.])?;
    let per = periodic(&mut d, c)?;
    let (mut n, mut m) = (8, if surface { 8 } else { 0 });
    loop {
        let (data, closed) = grid(&mut d, n, m, &per)?;
        let (errors, location) = witness(&mut d, &data, n, m, tol)?;
        let max = errors[0].max(errors[1]).max(errors[2]);
        if max <= tol {
            let mut poles: Vec<_> = data
                .chunks_exact(n + 3)
                .flat_map(|v| clamp(v.to_vec(), per[0]))
                .collect();
            if surface {
                poles = columns(&poles, if per[0] { n } else { n + 3 }, |v| clamp(v, per[1]));
            }
            charge(8 + poles.len().div_ceil(4) + (d.count * f.cost()).div_ceil(4096))?;
            let fit = FitReport {
                function: f.name.clone(),
                kind: c.name.clone(),
                tol,
                max_sample_error: max,
                samples: d.count,
                intervals: if surface { vec![n, m] } else { vec![n] },
                periodic: per,
                closed,
            };
            return Ok((start, Spline { poles, fit }));
        }
        let mixed = errors[0].max(errors[1]) < tol * 0.5;
        if mixed || errors[0] >= tol * 0.5 {
            n *= 2;
        }
        if mixed || errors[1] >= tol * 0.5 {
            m *= 2;
        }
        if n > 4096 || surface && (n > 512 || m > 512 || n * m > 65536) {
            return Err(Error::new("E_BUDGET", format!(
                "{}: fitting error {max} mm at {:?} exceeds tol={tol} mm; refinement {n}x{m} exceeds limit",
                f.name, &location[..keys.len()]
            )).with_suggestion("reduce frequency or parameter span, or increase tol"));
        }
    }
}
impl<K: Kernel> Builder<'_, K> {
    pub(super) fn function_surface(&self, c: &Call) -> Result<K::Shape> {
        let Value::Function(f) = c.arg("f")? else {
            return Err(invalid("expected a surface function"));
        };
        let (_, spline) = fit(c, f, |n| self.charge(n))?;
        let cap = c.symbol("cap", "false")? == "true";
        let thickness = c.args.get("thickness").map(Value::num).transpose()?;
        if !spline.fit.closed && !cap && thickness.is_none() {
            return Err(invalid(format!(
                "{}: open surface; check parameter ranges, use cap=true for planar boundaries or specify thickness",
                f.name
            )));
        }
        if thickness.is_some_and(|t| t.abs() <= TOL.length || spline.fit.closed) {
            return Err(invalid(
                "thickness needs an open surface and magnitude above geometry tolerance",
            ));
        }
        self.cache.fits.borrow_mut().push(spline.fit.clone());
        self.op(
            Op::Surface {
                spline: Box::new(spline),
                cap,
                thickness,
            },
            &[],
            0,
        )
        .map_err(|mut e| {
            e.suggestion = if thickness.is_some() {
                "check offset direction and local curvature; reduce absolute thickness"
            } else {
                "check seams, poles, self-intersections and planarity of open boundaries"
            }
            .into();
            e.at(c.line, &f.name)
        })
    }
}
