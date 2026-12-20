//! Congruence is verified on the actual bounded faces. Anchor position and
//! coarse signatures only propose rigid transforms; no scaling or reflection.
use super::*;
use induforge_kernel::Joint;
use std::collections::VecDeque;
struct Instance {
    site: Site,
    id: String,
    parameters: Json,
}
fn patch(
    g: &Topology,
    support: u32,
    boundary: &BTreeSet<u32>,
    blocked: &BTreeSet<u32>,
) -> Option<Instance> {
    let base = g.face(support);
    let mut queue = VecDeque::new();
    let mut touched = BTreeSet::new();
    let mut ids = BTreeSet::new();
    let first = *boundary.first()?;
    let joint = g.edge(first).relation;
    let sign = match joint {
        Joint::Convex => -1.,
        Joint::Concave => 1.,
        _ => return None,
    };
    let axis = base.face.axis.map(|x| x * sign);
    if boundary.iter().any(|&i| g.edge(i).relation != joint) {
        return None;
    }
    queue.push_back(other(g, first, support)?);
    while let Some(id) = queue.pop_front() {
        if !ids.insert(id) {
            continue;
        }
        if blocked.contains(&id) || ids.len() > 64 {
            return None;
        }
        let f = g.face(id);
        if dot(sub(f.face.centroid, base.face.centroid), axis) < -TOL.length {
            return None;
        }
        for e in f.edge_ids() {
            if g.edge(e).seam || g.edge(e).degenerate {
                continue;
            }
            let n = other(g, e, id)?;
            if n == support {
                if !boundary.contains(&e) {
                    return None;
                }
                touched.insert(e);
            } else if !ids.contains(&n) {
                queue.push_back(n);
            }
        }
    }
    if touched != *boundary || ids.len() + 1 >= g.faces.len() {
        return None;
    }
    let mut total = 0.;
    let mut origin = base.face.centroid;
    for &id in &ids {
        let f = &g.face(id).face;
        total += f.area;
        origin = along(origin, sub(f.centroid, origin), f.area / total);
    }
    let depth = dot(sub(origin, base.face.centroid), axis);
    if depth <= TOL.length {
        return None;
    }
    let p = along(origin, axis, -depth);
    let site = Site::new(
        "patch",
        p,
        axis,
        depth,
        vec![sign, total.sqrt()],
        ids.iter().copied().collect(),
    );
    Some(Instance {
        site,
        id: format!("patch/{support}/{first}"),
        parameters: json!({"support_face":support,"faces":ids,"boundary_edges":boundary,"material":if sign>0.{"raised"}else{"recessed"},"area":total}),
    })
}
fn collect(g: &Topology, f: &FeatureFacts) -> Vec<Instance> {
    let mut list = vec![];
    let mut blocked = BTreeSet::new();
    for (i, feature) in f.items.iter().enumerate() {
        if let Some(s) = &feature.site {
            blocked.extend(s.faces.iter().copied());
            let mut parameters = feature.data.clone();
            if let Some(c) = feature.evidence.get("contour") {
                parameters["contour"] = c.clone();
            }
            list.push(Instance {
                site: s.clone(),
                id: format!("feature/{}", i + 1),
                parameters,
            });
        }
    }
    for face in g.faces.iter().filter(|f| f.face.kind == SurfaceKind::Plane) {
        for w in face
            .loops
            .iter()
            .filter(|w| !w.outer && w.edges.len() <= 64)
        {
            let edges = w.edges.iter().map(|id| id.unsigned_abs()).collect();
            if let Some(p) = patch(g, face.face.id, &edges, &blocked) {
                // A complete blind circular recess already has a hole identity.
                if f.holes
                    .iter()
                    .any(|h| h.entry == face.face.id && near(h.start, p.site.point))
                {
                    continue;
                }
                blocked.extend(p.site.faces.iter().copied());
                list.push(p);
            }
        }
    }
    list
}
fn compatible(a: &Site, b: &Site) -> bool {
    a.label == b.label
        && (a.depth - b.depth).abs() <= TOL.length
        && a.dimensions.len() == b.dimensions.len()
        && a.dimensions
            .iter()
            .zip(&b.dimensions)
            .all(|(x, y)| (x - y).abs() <= TOL.length)
}
// Retain diagnostic evidence when a local boolean cannot establish congruence.
struct Verifier<'a, K: Kernel> {
    kernel: &'a K,
    shape: &'a K::Shape,
    failure: Option<Json>,
}
impl<K: Kernel> Verifier<'_, K> {
    fn matches(&mut self, a: &Site, b: &Site, t: Isometry) -> bool {
        let tip = |a: &Site| along(a.point, a.axis, a.depth);
        if !compatible(a, b)
            || !near(symmetry::apply(t, a.point), b.point)
            || !near(symmetry::apply(t, tip(a)), tip(b))
        {
            return false;
        }
        if a.label == "boss" {
            return true;
        }
        match self.kernel.equivalent(self.shape, t, &a.faces, &b.faces) {
            Ok(v) => v,
            Err(err) => {
                self.failure.get_or_insert_with(|| {
                    json!({
                        "status":"uncertain","reason":err.to_string(),
                        "source_faces":a.faces,"target_faces":b.faces,
                        "suggestion":"inspect adjacency and trimmed boundary evidence",
                    })
                });
                false
            }
        }
    }
}
fn markers(g: &Topology, s: &Site) -> Vec<Vector3> {
    let mut result = vec![];
    for &id in &s.faces {
        let f = g.face(id);
        for p in std::iter::once(f.face.centroid)
            .chain(f.edge_ids().flat_map(|i| [g.edge(i).start, g.edge(i).end]))
        {
            let v = sub(p, s.point);
            let d = along(v, s.axis, -dot(v, s.axis));
            if norm(d) > TOL.length {
                result.push(d);
            }
        }
    }
    result.sort_by(|a, b| norm(*b).total_cmp(&norm(*a)));
    result
}
fn align<K: Kernel>(
    verifier: &mut Verifier<K>,
    g: &Topology,
    a: &Site,
    b: &Site,
    budget: &mut Budget,
) -> Result<Option<Isometry>> {
    let translate = symmetry::map(a.point, b.point, |x| x);
    if verifier.matches(a, b, translate) {
        return Ok(Some(translate));
    }
    let dirs = markers(g, a);
    let Some(x) = dirs.first() else {
        return Ok(None);
    };
    let u = unit(*x).unwrap();
    let v = cross(a.axis, u);
    let mut seen = vec![];
    for y in markers(g, b) {
        budget.spend(1)?;
        if (norm(y) - norm(*x)).abs() > TOL.length {
            continue;
        }
        let r = unit(y).unwrap();
        if seen.iter().any(|&p| near(p, r)) {
            continue;
        }
        seen.push(r);
        let w = cross(b.axis, r);
        let t = symmetry::map(a.point, b.point, |z| {
            along(
                along(r.map(|x| x * dot(z, u)), w, dot(z, v)),
                b.axis,
                dot(z, a.axis),
            )
        });
        if verifier.matches(a, b, t) {
            return Ok(Some(t));
        }
    }
    Ok(None)
}
pub(super) fn analyze<K: Kernel>(
    graph: &mut Graph,
    g: &Topology,
    f: &FeatureFacts,
    k: &K,
    s: &K::Shape,
) -> Result<()> {
    let instances = collect(g, f);
    let mut verifier = Verifier {
        kernel: k,
        shape: s,
        failure: None,
    };
    let mut budget = Budget::default();
    let mut groups: Vec<Vec<(&Instance, Isometry)>> = vec![];
    'member: for instance in &instances {
        for group in &mut groups {
            budget.spend(1)?;
            let a = &group[0].0.site;
            let b = &instance.site;
            if compatible(a, b)
                && let Some(t) = align(&mut verifier, g, a, b, &mut budget)?
            {
                group.push((instance, t));
                continue 'member;
            }
        }
        groups.push(vec![(instance, symmetry::map([0.; 3], [0.; 3], |v| v))]);
    }
    // Chiral counterparts can share a mirror plane but cannot be copied by
    // a proper rigid transform. Validate the reflection independently.
    for (i, group) in groups.iter().enumerate() {
        let a = group[0].0;
        for other in &groups[i + 1..] {
            let z = other[0].0;
            budget.spend(1)?;
            if !compatible(&a.site, &z.site) {
                continue;
            }
            let points = [a.site.point, z.site.point];
            let sites = [&a.site, &z.site];
            symmetry::local(
                graph,
                &points,
                &[a.id.clone(), z.id.clone()],
                a.site.axis,
                |i, j, t| i != j && verifier.matches(sites[i], sites[j], t),
            )?;
        }
    }
    for group in groups.iter().filter(|g| g.len() > 1) {
        let base = group[0].0;
        let axis = base.site.axis;
        let points: Vec<_> = group.iter().map(|(i, _)| i.site.point).collect();
        let ids: Vec<_> = group.iter().map(|(i, _)| i.id.clone()).collect();
        let transforms: Vec<_> = group.iter().map(|(_, t)| t).collect();
        let translated = transforms.iter().all(|t| {
            (0..3).all(|i| {
                (t[i][i] - 1.).abs() <= TOL.fuzzy
                    && (0..3).all(|j| i == j || t[i][j].abs() <= TOL.fuzzy)
            })
        });
        let (layouts, ambiguous) = layout::find(&points, axis, &mut budget)?;
        let regular = layouts.len() == 1 && layouts[0].indices.len() == group.len();
        let residual = layouts.iter().map(|p| p.error).fold(0., f64::max);
        let mut compact = json!({
            "kind":if group.len()==2{"pair"}else if regular{"array"}else{"discrete"},
            "feature_type":base.site.label,"count":group.len(),"base":base.parameters,
            "origin":points[0],"axis":axis,"orientation":if translated{"fixed"}else{"transformed"},
            "ambiguous_layout":ambiguous,"max_error_mm":residual,
            "patterns":layouts.iter().map(|p|&p.data).collect::<Vec<_>>(),
        });
        if !regular || !translated {
            compact["transforms"] = json!(transforms);
        }
        graph.add(Kind::Repetition,compact,json!(ids),json!({
            "transforms":transforms,"anchors":points,
            "faces":group.iter().map(|(i,_)|&i.site.faces).collect::<Vec<_>>(),
            "patterns":layouts.iter().map(|p|p.indices.iter().map(|&i|&ids[i]).collect::<Vec<_>>()).collect::<Vec<_>>(),
            "basis":"matching directed dimensions and congruent bounded surfaces","tolerance_mm":TOL.length,
        }));
        symmetry::local(graph, &points, &ids, axis, |i, j, t| {
            verifier.matches(&group[i].0.site, &group[j].0.site, t)
        })?;
    }
    if let Some(issue) = verifier.failure {
        graph.incomplete = true;
        graph.limitations.push(issue);
    }
    Ok(())
}
