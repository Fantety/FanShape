//! Recognize only complete, equally spaced arrangements. Always verify every
//! member in world space, including the origin, plane and final angular gap.
use super::*;
use std::f64::consts::TAU;

pub(super) fn compatible(a: &Hole, b: &Hole) -> bool {
    let same_recess = match (a.recess, b.recess) {
        (None, None) => true,
        (Some(x), Some(y)) => {
            x.kind == y.kind
                && (x.diameter - y.diameter).abs() <= TOL.length
                && (x.depth - y.depth).abs() <= TOL.length
                && (x.angle.unwrap_or_default() - y.angle.unwrap_or_default())
                    .to_radians()
                    .abs()
                    <= TOL.direction
        }
        _ => false,
    };
    same_recess
        && a.through == b.through
        && (a.diameter - b.diameter).abs() <= TOL.length
        && (a.depth - b.depth).abs() <= TOL.length
        && norm(sub(a.axis, b.axis)) <= TOL.direction
        && dot(a.axis, sub(a.start, b.start)).abs() <= TOL.length
}
pub(super) fn layout(group: &[Point3], axis: Vector3) -> Option<(Json, f64)> {
    let n = group.len();
    let origin = group[0];
    let offset = |h: &Point3| sub(*h, origin);
    let nearest = group
        .iter()
        .skip(1)
        .map(offset)
        .min_by(|a, b| norm(*a).total_cmp(&norm(*b)))?;
    let u = unit(along(nearest, axis, -dot(axis, nearest)))?;
    let v = cross(axis, u);
    let projected: Vec<_> = group
        .iter()
        .map(|h| [dot(offset(h), u), dot(offset(h), v)])
        .collect();
    let levels = |i: usize| {
        let mut values: Vec<_> = projected.iter().map(|p| p[i]).collect();
        values.sort_by(f64::total_cmp);
        values.dedup_by(|a, b| (*a - *b).abs() <= TOL.length);
        values
    };
    let x = levels(0);
    let y = levels(1);
    if x.len() > 1 && x.len() * y.len() == n {
        let pitch = |s: &[f64]| (s[s.len() - 1] - s[0]) / ((s.len() - 1).max(1) as f64);
        let (dx, dy) = (pitch(&x), pitch(&y));
        let base = along(along(origin, u, x[0]), v, y[0]);
        let mut slots = BTreeSet::new();
        let mut error = 0f64;
        for (h, [a, b]) in group.iter().zip(&projected) {
            let i = ((a - x[0]) / dx).round() as usize;
            let j = if y.len() > 1 {
                ((b - y[0]) / dy).round() as usize
            } else {
                0
            };
            if i >= x.len() || j >= y.len() || !slots.insert((i, j)) {
                error = f64::INFINITY;
                break;
            }
            let predicted = along(along(base, u, dx * i as f64), v, dy * j as f64);
            error = error.max(norm(sub(*h, predicted)));
        }
        if error <= TOL.length {
            let mut data = if y.len() == 1 {
                json!({"kind":"linear","origin":base,"direction":u,"pitch":dx})
            } else {
                json!({"kind":"rectangular","origin":base,"u":u,"v":v,"nx":x.len(),"ny":y.len(),"pitch":[dx,dy]})
            };
            if n == 4 && y.len() == 2 && (dx - dy).abs() <= TOL.length {
                data["also_circular"] = json!(true);
                data["center"] = json!(along(along(base, u, dx * 0.5), v, dy * 0.5));
                data["pcd"] = json!(dx.hypot(dy));
                data["step_deg"] = json!(90.);
            }
            return Some((data, error));
        }
    }
    let center = group
        .iter()
        .fold(origin, |p, h| along(p, offset(h), 1. / n as f64));
    let radial = sub(origin, center);
    let radius = norm(radial);
    let u = unit(along(radial, axis, -dot(radial, axis)))?;
    let v = cross(axis, u);
    let step = TAU / n as f64;
    let mut slots = BTreeSet::new();
    let mut error = 0f64;
    for h in group {
        let r = sub(*h, center);
        let index = (dot(v, r).atan2(dot(u, r)) / step).round() as i64;
        if !slots.insert(index.rem_euclid(n as i64)) {
            return None;
        }
        let (sin, cos) = (index as f64 * step).sin_cos();
        let predicted = along(along(center, u, radius * cos), v, radius * sin);
        error = error.max(norm(sub(predicted, *h)));
    }
    (error <= TOL.length).then(|| {
        (
            json!({"kind":"circular", "center":center, "pcd":radius*2.,
            "step_deg":360./n as f64, "start_direction":u}),
            error,
        )
    })
}

pub(super) fn find(holes: &[Hole]) -> Result<Vec<Feature>> {
    let mut groups: Vec<Vec<&Hole>> = vec![];
    let mut budget = 2_000_000usize;
    for h in holes {
        let mut matched = None;
        for g in &mut groups {
            budget = budget
                .checked_sub(1)
                .ok_or_else(|| Error::new("E_BUDGET", "hole pattern comparison limit"))?;
            if compatible(g[0], h) {
                matched = Some(g);
                break;
            }
        }
        if let Some(g) = matched {
            g.push(h)
        } else {
            groups.push(vec![h])
        }
    }
    let mut patterns = vec![];
    for group in groups.into_iter().filter(|g| g.len() >= 3) {
        let Some((mut data, error)) = layout(
            &group.iter().map(|h| h.start).collect::<Vec<_>>(),
            group[0].axis,
        ) else {
            continue;
        };
        let first = group[0];
        data["diameter"] = json!(first.diameter);
        data["axis"] = json!(first.axis);
        data["count"] = json!(group.len());
        data["members"] = json!(group.iter().map(|h| &h.id).collect::<Vec<_>>());
        data["centers"] = json!(group.iter().map(|h| h.start).collect::<Vec<_>>());
        first.describe(&mut data, "hole_kind");
        data["depth"] = json!(first.depth);
        let evidence = json!({"max_error_mm":error,"tolerance_mm":TOL.length,
            "basis":"matching bore and recess dimensions, complete distinct slots"});
        patterns.push(Feature::new(FeatureType::Pattern, data, evidence));
    }
    Ok(patterns)
}
