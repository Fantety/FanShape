//! Finite symmetries are permutations, not similarities of bounding boxes.
use super::*;
use cylinders::axes::Axis;
use std::f64::consts::TAU;

pub(super) fn apply(t: Isometry, p: Point3) -> Point3 {
    t.map(|[a, b, c, d]| dot([a, b, c], p) + d)
}
pub(super) fn map(from: Point3, to: Point3, dir: impl Fn(Vector3) -> Vector3) -> Isometry {
    let shift = sub(to, dir(from));
    let [x, y, z] = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]].map(dir);
    std::array::from_fn(|i| [x[i], y[i], z[i], shift[i]])
}
fn rotation(p: Point3, axis: Vector3, order: usize) -> (Isometry, Json) {
    let f = Frame::axis_angle([0.; 3], axis, TAU / order as f64).unwrap();
    (
        map(p, p, |x| f.direction(x)),
        json!({"kind":"rotational","origin":p,"axis":axis,"order":order,"step_deg":360./order as f64}),
    )
}
fn mirror(p: Point3, n: Vector3) -> (Isometry, Json) {
    let n = canonical(n);
    (
        map(p, p, |x| along(x, n, -2. * dot(x, n))),
        json!({"kind":"mirror","origin":p,"normal":n}),
    )
}
fn central(p: Point3) -> (Isometry, Json) {
    (map(p, p, opposite), json!({"kind":"central","center":p}))
}
fn register(graph: &mut Graph, t: Isometry) -> Result<usize> {
    graph.symmetry_budget.spend(graph.transforms.len())?;
    // Bound displacement on the entire solid, not just coefficient error:
    // a tiny angular delta can move a distant point by several millimetres.
    let [lo, hi] = graph.bbox;
    let extent = std::array::from_fn::<_, 3, _>(|j| lo[j].abs().max(hi[j].abs()));
    if let Some(i) = graph.transforms.iter().position(|m| {
        let bound = std::array::from_fn(|i| {
            (m[i][3] - t[i][3]).abs()
                + (0..3)
                    .map(|j| (m[i][j] - t[i][j]).abs() * extent[j])
                    .sum::<f64>()
        });
        norm(bound) <= TOL.fuzzy
    }) {
        return Ok(i);
    }
    graph.transforms.push(t);
    Ok(graph.transforms.len() - 1)
}
pub(super) fn local(
    graph: &mut Graph,
    points: &[Point3],
    ids: &[String],
    axis: Vector3,
    mut verify: impl FnMut(usize, usize, Isometry) -> bool,
) -> Result<()> {
    let center = layout::mean(points);
    let n = points.len();
    let index = layout::Index::new(points);
    let Some(&source) = points
        .iter()
        .max_by(|a, b| norm(sub(**a, center)).total_cmp(&norm(sub(**b, center))))
    else {
        return Ok(());
    };
    let r = sub(source, center);
    if norm(r) <= TOL.length {
        return Ok(());
    }
    let ids: std::sync::Arc<[String]> = ids.into();
    let mut try_map = |(t, mut v): (Isometry, Json)| -> Result<bool> {
        graph.symmetry_budget.spend(n)?;
        let mut mapping = vec![];
        let mut used = BTreeSet::new();
        let mut error = 0f64;
        for (i, &p) in points.iter().enumerate() {
            let q = apply(t, p);
            let Some(j) = index.lookup(q) else {
                return Ok(false);
            };
            if !used.insert(j) || !verify(i, j, t) {
                return Ok(false);
            }
            mapping.push(j as u32);
            error = error.max(norm(sub(q, points[j])));
        }
        let check = register(graph, t)?;
        v["scope"] = json!("feature_group");
        v["count"] = json!(n);
        v["max_error_mm"] = json!(error);
        graph.add(
            Kind::Symmetry,
            v,
            Json::Null,
            json!({
                "transform":t,
                "basis":"bijective isometry of positions, orientations and local geometry",
                "tolerance_mm":TOL.length,
            }),
        );
        let row = graph.rows.last_mut().unwrap();
        row.check = Some(check);
        row.permutation = Some(Permutation {
            ids: ids.clone(),
            targets: mapping,
        });
        Ok(true)
    };
    let moving = points
        .iter()
        .filter(|&&p| norm(cross(sub(p, center), axis)) > TOL.length)
        .count();
    for order in (2..=moving).rev().filter(|d| moving.is_multiple_of(*d)) {
        if try_map(rotation(center, axis, order))? {
            break;
        }
    }
    try_map(central(center))?;
    // A reflection must take the farthest anchor to another point on its
    // orbit, or fix it. The latter plane contains the radial vector itself.
    let mut normals: Vec<Vector3> = vec![];
    for &p in points {
        if (norm(sub(p, center)) - norm(r)).abs() > TOL.length {
            continue;
        }
        let Some(normal) = unit(if near(source, p) {
            cross(axis, r)
        } else {
            sub(source, p)
        }) else {
            continue;
        };
        if normals.iter().any(|&v| TOL.parallel(dot(v, normal))) {
            continue;
        }
        normals.push(normal);
        try_map(mirror(center, normal))?;
    }
    Ok(())
}
// These seeds have no local proof. Publish one only if the entire transformed
// solid matches. All solid symmetries must fix its volume centroid.
pub(super) fn solid_seeds(
    graph: &mut Graph,
    g: &Topology,
    summary: &ShapeSummary,
    axes: &[Axis],
) -> Result<()> {
    let center = summary.centroid;
    let mut dirs = vec![];
    for axis in axes.iter().map(|a| a.direction).chain(
        g.faces
            .iter()
            .filter(|f| f.face.kind == SurfaceKind::Plane)
            .map(|f| f.face.axis),
    ) {
        graph.symmetry_budget.spend(dirs.len() + 1)?;
        if !dirs.iter().any(|&n| TOL.parallel(dot(axis, n))) {
            dirs.push(canonical(axis));
        }
    }
    graph.symmetry_budget.spend(dirs.len() * g.faces.len())?;
    let mut seed = |(t, v)| -> Result<()> {
        let previous = graph.transforms.len();
        let check = register(graph, t)?;
        if check == previous {
            graph.body_seeds.push((check, v));
        }
        Ok(())
    };
    seed(central(center))?;
    for d in dirs {
        seed(mirror(center, d))?;
        // Infer possible rotation orders from off-axis face-centroid orbits.
        // A continuous surface of revolution has no finite orbit to enumerate.
        let mut ring = vec![];
        let mut max_r = 0.;
        for face in &g.faces {
            let v = sub(face.face.centroid, center);
            let r = norm(cross(v, d));
            if r <= TOL.length {
                continue;
            }
            if r > max_r + TOL.length {
                ring.clear();
                max_r = r;
            }
            if (r - max_r).abs() <= TOL.length {
                ring.push(v);
            }
        }
        if let Some(&first) = ring.first() {
            let n = ring
                .iter()
                .filter(|&&p| dot(sub(p, first), d).abs() <= TOL.length)
                .count();
            if n >= 2 {
                seed(rotation(center, d, n))?;
            }
        }
    }
    Ok(())
}
