//! Left increments rotate a body about its own origin in world coordinates.
//! Each free body contributes [tx,ty,tz,ωx,ωy,ωz], not Euler coordinates.
use super::sparse::{DENSE, Rank, Row, cost, step};
use super::*;
use crate::numeric::{Basis, RESIDUAL};
use fanshape_kernel::geometry::{along, cross, dot, norm, sub};
use std::{collections::BTreeSet, f64::consts::PI};

struct System<'a> {
    mates: &'a [&'a Mate],
    columns: Vec<Option<usize>>,
    width: usize,
}
impl System<'_> {
    fn equations(&self, m: &Mate, poses: &[Frame], out: &mut Vec<Row>) -> usize {
        let (a, b) = (poses[m.a], poses[m.b]);
        let mut row = |f, dir: Vector3, wa: Vector3, wb: Vector3| {
            let mut j = Vec::with_capacity(2);
            for (body, sign, angular) in [(m.a, -1., wa), (m.b, 1., wb)] {
                if let Some(col) = self.columns[body] {
                    j.push((
                        col,
                        [
                            sign * dir[0],
                            sign * dir[1],
                            sign * dir[2],
                            angular[0],
                            angular[1],
                            angular[2],
                        ],
                    ));
                }
            }
            out.push(Row { f, j });
        };
        let mut distances = 0;
        if let Some(position) = m.position {
            let ra = a.direction(m.pa);
            let rb = b.direction(m.pb);
            let delta = along(sub(b.origin(), a.origin()), rb, 1.);
            let gap = sub(delta, ra);
            // With an A-local measurement direction the direction rotates too:
            // d[n.(B-A)]/dωa = n × (B - origin_a).
            let mut project = |n: Vector3, target, arm| {
                row(dot(n, gap) - target, n, cross(n, arm), cross(rb, n));
                distances += 1;
            };
            match position {
                Position::Point => {
                    for n in [[1., 0., 0.], [0., 1., 0.], Z] {
                        project(n, 0., ra)
                    }
                }
                Position::Distance(value) => project(unit(gap).unwrap_or(a.normal()), value, ra),
                Position::Offset(d, value) => project(a.direction(d), value, delta),
                Position::Axis(d) => {
                    let local = Frame::from_normal(ZERO, d).unwrap();
                    for n in [local.u(), local.v()] {
                        project(a.direction(n), 0., delta)
                    }
                }
            }
            if let Some(joint) = &m.joint {
                for (dir, target) in joint.translations() {
                    project(a.direction(dir), target, delta);
                }
            }
        }
        if let Some(Angle { da, db, radians }) = m.angle {
            let u = a.direction(da);
            let v = b.direction(if radians == PI { db.map(|x| -x) } else { db });
            let axis = cross(u, v);
            let s = norm(axis);
            let angle = s.atan2(dot(u, v));
            let target = if radians == PI { 0. } else { radians };
            // At a pole choose a reproducible tangent, not a zero gradient.
            let t = if s > 1e-12 {
                axis.map(|x| x / s)
            } else {
                Frame::from_normal(ZERO, u).unwrap().u()
            };
            let mut rotate = |f, n: Vector3| row(f, ZERO, n.map(|x| -x), n);
            rotate(angle - target, t);
            // Aligned directions have codimension two (the angle alone has
            // a singular derivative here). Spin about the axis remains free.
            if target == 0. {
                rotate(0., cross(u, t));
            }
        }
        if let Some((fa, fb)) = m.lock {
            let left = a.compose(fa);
            let twist = left.inverse().compose(b.compose(fb)).rotations()[2].to_radians();
            let n = left.normal();
            row(twist, ZERO, n.map(|x| -x), n);
        }
        if let Some(joint) = &m.joint {
            joint.rotations(a, b, |f, n| row(f, ZERO, n.map(|v| -v), n));
        }
        distances
    }
    fn rows(&self, poses: &[Frame]) -> Vec<Row> {
        let mut rows = vec![];
        for m in self.mates {
            self.equations(m, poses, &mut rows);
        }
        rows
    }
    fn apply(&self, poses: &[Frame], delta: &[f64]) -> Option<Vec<Frame>> {
        let mut next = poses.to_vec();
        for (i, col) in self.columns.iter().enumerate() {
            let Some(j) = *col else { continue };
            let base = poses[i];
            let d = |k| [delta[k], delta[k + 1], delta[k + 2]];
            let origin = along(base.origin(), d(j), 1.);
            if origin.iter().any(|x| x.abs() > 1e9) {
                return None;
            }
            let w = d(j + 3);
            let theta = norm(w);
            let axis = if theta == 0. { Z } else { w.map(|x| x / theta) };
            let r = Frame::axis_angle(ZERO, axis, theta)?;
            next[i] = Frame::new(origin, r.direction(base.u()), r.direction(base.v()))?;
        }
        Some(next)
    }
    fn iterate(&self, poses: &mut [Frame]) -> usize {
        if self.width <= DENSE {
            return self.iterate_connected(poses);
        }
        // Fixed bodies (including a floating component's gauge) have no columns.
        // Two mechanisms attached only to the same support can be solved separately.
        // Keep the original physical component for residual, rank and DOF evidence.
        let mut adjacent = vec![Vec::new(); poses.len()];
        for m in self.mates {
            if self.columns[m.a].is_some() && self.columns[m.b].is_some() {
                adjacent[m.a].push(m.b);
                adjacent[m.b].push(m.a);
            }
        }
        let mut block = vec![None; poses.len()];
        let mut groups = Vec::new();
        for (root, col) in self.columns.iter().enumerate() {
            if col.is_none() || block[root].is_some() {
                continue;
            }
            let id = Some(groups.len());
            let mut stack = vec![root];
            block[root] = id;
            let mut bodies = vec![];
            while let Some(a) = stack.pop() {
                bodies.push(a);
                for &b in &adjacent[a] {
                    if block[b].is_none() {
                        block[b] = id;
                        stack.push(b);
                    }
                }
            }
            bodies.sort_unstable();
            groups.push((bodies, Vec::new()));
        }
        if groups.len() <= 1 {
            return self.iterate_connected(poses);
        }
        for &m in self.mates {
            if let Some(i) = block[m.a].or(block[m.b]) {
                groups[i].1.push(m);
            }
        }
        let mut iterations = 0;
        for (bodies, edges) in groups {
            let mut ids = BTreeMap::new();
            let mut local = vec![];
            for &i in &bodies {
                ids.insert(i, local.len());
                local.push(poses[i]);
            }
            let mut endpoint = |i: usize| {
                *ids.entry(i).or_insert_with(|| {
                    local.push(poses[i]);
                    local.len() - 1
                })
            };
            let constraints = edges
                .into_iter()
                .map(|m| Mate {
                    a: endpoint(m.a),
                    b: endpoint(m.b),
                    ..m.clone()
                })
                .collect::<Vec<_>>();
            let members = constraints.iter().collect::<Vec<_>>();
            let columns = (0..local.len())
                .map(|j| (j < bodies.len()).then_some(6 * j))
                .collect();
            let system = System {
                mates: &members,
                columns,
                width: bodies.len() * 6,
            };
            iterations += system.iterate_connected(&mut local);
            for (i, pose) in bodies.into_iter().zip(local) {
                poses[i] = pose;
            }
        }
        iterations
    }
    fn iterate_connected(&self, poses: &mut [Frame]) -> usize {
        let seeds = poses.to_vec();
        let mut iterations = self.descend(poses);
        let mut rows = self.rows(poses);
        // At an exact pole an arbitrary tangent may point into a direction
        // already locked by another mate. A symmetric point set can likewise
        // be stationary at a half-turn. Retry from a bounded, deterministic
        // perturbation of the original seed, never of a previous revision.
        for scale in [0.013, -0.17] {
            if rows.iter().all(|r| r.f.abs() <= RESIDUAL) {
                break;
            }
            let delta = (0..self.width)
                .map(|i| {
                    if i % 6 < 3 {
                        0.
                    } else {
                        scale * ((i * 17 + 1) as f64).sin()
                    }
                })
                .collect::<Vec<_>>();
            let Some(mut trial) = self.apply(&seeds, &delta) else {
                continue;
            };
            iterations += self.descend(&mut trial);
            let candidate = self.rows(&trial);
            if cost(&candidate) < cost(&rows) || candidate.iter().all(|r| r.f.abs() <= RESIDUAL) {
                poses.copy_from_slice(&trial);
                rows = candidate;
            }
        }
        // Damping can leave an exactly representable contact a few ulps
        // apart. Project once onto the independent rows, without damping or
        // snapping coordinates. Keep it only if the nonlinear residual falls.
        let before = cost(&rows);
        if self.width <= DENSE && before > 0. && rows.iter().all(|r| r.f.abs() <= RESIDUAL) {
            let mut basis = Basis::default();
            for (i, row) in rows.into_iter().enumerate() {
                basis.add(i, row.dense(self.width), false);
            }
            let mut delta = vec![0.; self.width];
            for q in basis.vectors {
                for (d, v) in delta.iter_mut().zip(q.j) {
                    *d -= v * q.f;
                }
            }
            if delta.iter().all(|v| v.abs() <= RESIDUAL)
                && let Some(trial) = self.apply(poses, &delta)
            {
                let next = self.rows(&trial);
                if cost(&next) < before && next.iter().all(|r| r.f.abs() <= RESIDUAL) {
                    poses.copy_from_slice(&trial);
                    iterations += 1;
                }
            }
        }
        iterations
    }
    fn descend(&self, poses: &mut [Frame]) -> usize {
        if self.width == 0 {
            return 0;
        }

        let mut damping = 1e-5;
        let mut rows = self.rows(poses);
        for i in 0..80 {
            if rows.iter().all(|r| r.f.abs() < 1e-11) || damping > 1e12 {
                return i;
            }
            if let Some(delta) = step(&rows, self.width, damping)
                && let Some(next) = self.apply(poses, &delta)
            {
                let trial = self.rows(&next);
                if cost(&trial) < cost(&rows) {
                    poses.copy_from_slice(&next);
                    rows = trial;
                    damping = (damping * 0.1).max(1e-14);
                    continue;
                }
            }
            damping *= 10.;
        }
        80
    }
}

// Only use pose-independent identities as conflict certificates. A large
// residual after a bounded nonlinear solve is NOT by itself a contradiction.
fn incompatible(m: &Mate, k: &Mate) -> bool {
    let swapped = (m.a, m.b) == (k.b, k.a);
    if !swapped && (m.a, m.b) != (k.a, k.b) {
        return false;
    }
    let (pa, pb) = if swapped { (k.pb, k.pa) } else { (k.pa, k.pb) };
    if let (Some(x), Some(y)) = (m.angle, k.angle) {
        let (a, b) = if swapped { (y.db, y.da) } else { (y.da, y.db) };
        // Two exact alignments must preserve the included local angle.
        if (x.radians == 0. || x.radians == PI) && (y.radians == 0. || y.radians == PI) {
            let sign = if x.radians == y.radians { 1. } else { -1. };
            if (dot(x.da, a) - sign * dot(x.db, b)).abs() > RESIDUAL {
                return true;
            }
        }
        if (x.da == a || x.da == a.map(|v| -v)) && (x.db == b || x.db == b.map(|v| -v)) {
            let target = if (x.da == a) != (x.db == b) {
                PI - y.radians
            } else {
                y.radians
            };
            if (x.radians - target).abs() > RESIDUAL {
                return true;
            }
        }
    }
    match (m.position, k.position) {
        (Some(Position::Distance(x)), Some(Position::Distance(y))) if pa == m.pa && pb == m.pb => {
            (x - y).abs() > RESIDUAL
        }
        (Some(Position::Distance(x)), Some(Position::Point))
        | (Some(Position::Point), Some(Position::Distance(x)))
            if pa == m.pa && pb == m.pb =>
        {
            x.abs() > RESIDUAL
        }
        (Some(Position::Point), Some(Position::Point)) => {
            (norm(sub(m.pa, pa)) - norm(sub(m.pb, pb))).abs() > RESIDUAL
        }
        (Some(Position::Offset(a, x)), Some(Position::Offset(b, y)))
            if !swapped && pb == m.pb && (a == b || a == b.map(|v| -v)) =>
        {
            let other = if a == b { y } else { -y };
            (x - other - dot(a, sub(pa, m.pa))).abs() > RESIDUAL
        }
        (Some(Position::Point), Some(Position::Offset(_, v)))
        | (Some(Position::Offset(_, v)), Some(Position::Point))
            if pa == m.pa && pb == m.pb =>
        {
            v.abs() > RESIDUAL
        }
        _ => false,
    }
}

pub(super) fn solve(
    group: &[usize],
    mates: &[&Mate],
    grounded: &[bool],
    names: &[String],
    poses: &mut [Frame],
    evidence: &mut BTreeMap<String, Evidence>,
) -> Result<Component> {
    // A floating connected component has six global rigid modes. Hold one
    // seed as a numerical gauge, but restore all six in the DOF report.
    let floating = !group.iter().any(|&i| grounded[i]);
    let drift_dof = if floating { 6 } else { 0 };
    let mut columns = vec![None; names.len()];
    let mut width = 0;
    for &body in group {
        if !grounded[body] && !(floating && body == group[0]) {
            columns[body] = Some(width);
            width += 6;
        }
    }
    let system = System {
        mates,
        columns,
        width,
    };
    let mut pairs: BTreeMap<_, Vec<&Mate>> = BTreeMap::new();
    for &m in mates {
        if m.ground() {
            continue;
        }
        if grounded[m.a] && grounded[m.b] {
            let mut rows = vec![];
            system.equations(m, poses, &mut rows);
            if rows.iter().any(|r| r.f.abs() > RESIDUAL) {
                let grounds = mates
                    .iter()
                    .filter(|k| k.ground() && [m.a, m.b].contains(&k.a))
                    .map(|k| k.name.clone());
                return Err(m.failure(
                    "E_ASSEMBLY_CONFLICT",
                    "mate violated between grounded instances",
                    grounds,
                ));
            }
        }
        let prior = pairs.entry((m.a.min(m.b), m.a.max(m.b))).or_default();
        if let Some(k) = prior.iter().find(|k| incompatible(m, k)) {
            return Err(m.failure(
                "E_ASSEMBLY_CONFLICT",
                &format!("incompatible with {}", k.name),
                std::iter::once(k.name.clone()),
            ));
        }
        prior.push(m);
    }
    let iterations = system.iterate(poses);
    let mut basis = Rank::new(width);
    let mut fixed = BTreeSet::new();
    let mut failed = vec![];
    for (i, m) in mates.iter().enumerate() {
        let mut rows = vec![];
        let count = system.equations(m, poses, &mut rows);
        let max = |rows: &[Row]| rows.iter().map(|r| r.f.abs()).fold(0., f64::max);
        let residual_mm = max(&rows[..count]);
        let residual_rad = max(&rows[count..]);
        if residual_mm.max(residual_rad) > RESIDUAL {
            failed.push((*m, residual_mm, residual_rad));
        }
        let equations = if m.ground() { 6 } else { rows.len() };
        let rank_gain = if m.ground() {
            if fixed.insert(m.a) { 6 } else { 0 }
        } else {
            let before = basis.len();
            for row in rows {
                basis.add(i, row)?;
            }
            basis.len() - before
        };
        evidence.insert(
            m.name.clone(),
            Evidence {
                kind: m.kind.clone(),
                line: m.line,
                a: names[m.a].clone(),
                b: (!m.ground()).then(|| names[m.b].clone()),
                rank_gain,
                equations,
                residual_mm,
                residual_rad,
                joint: None,
            },
        );
    }
    if !failed.is_empty() {
        failed.sort_by(|a, b| b.1.max(b.2).total_cmp(&a.1.max(a.2)));
        let (m, mm, rad) = failed[0];
        return Err(m.failure(
            "E_ASSEMBLY_CONVERGENCE",
            &format!("residual {mm:.3e} mm, {rad:.3e} rad after {iterations} iterations"),
            failed[1..].iter().map(|(m, _, _)| m.name.clone()),
        ));
    }
    for m in mates {
        if let Some(joint) = &m.joint {
            evidence.get_mut(&m.name).unwrap().joint = Some(joint.evidence(m, poses)?);
        }
    }
    Ok(Component {
        bodies: group.to_vec(),
        members: group.iter().map(|&i| names[i].clone()).collect(),
        dof: width - basis.len() + drift_dof,
        drift_dof,
        iterations,
    })
}
