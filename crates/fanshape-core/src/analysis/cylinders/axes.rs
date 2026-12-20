//! A line is not a shaft. Connectivity requires the same verified annular
//! transition on both complete walls, not just two touching axial intervals.
use super::*;
use crate::{
    RelationType as Kind,
    analysis::structure::{Budget, Graph},
};

pub(in crate::analysis) struct Axis {
    pub origin: Point3,
    pub direction: Vector3,
    pub radius: f64,
    pub supports: BTreeSet<u32>,
}
fn offset(p: Point3, o: Point3, d: Vector3) -> f64 {
    norm(cross(sub(p, o), d))
}
fn same(a: &Wall, b: &Wall) -> bool {
    TOL.parallel(dot(a.axis, b.axis))
        && b.centers
            .iter()
            .all(|&p| offset(p, a.centers[0], a.axis) <= TOL.position(norm(p)))
        && a.centers
            .iter()
            .all(|&p| offset(p, b.centers[0], b.axis) <= TOL.position(norm(p)))
}
fn cone(g: &Topology, f: &TopologyFace, o: Point3, d: Vector3) -> Option<[(Point3, f64); 2]> {
    if f.face.kind != SurfaceKind::Cone || !TOL.parallel(dot(d, f.face.axis)) {
        return None;
    }
    let mut rims: Vec<(Point3, f64, f64)> = vec![];
    for e in f
        .edge_ids()
        .map(|i| g.edge(i))
        .filter(|e| !e.seam && !e.degenerate)
    {
        if e.kind != CurveKind::Circle || !TOL.parallel(dot(d, e.axis?)) {
            return None;
        }
        let p = e.center?;
        let r = e.radius?;
        if offset(p, o, d) > TOL.position(norm(p)) {
            return None;
        }
        if let Some(row) = rims
            .iter_mut()
            .find(|row| near(row.0, p) && (row.1 - r).abs() <= TOL.length)
        {
            row.2 += e.length;
        } else {
            rims.push((p, r, e.length));
        }
    }
    if rims.len() != 2
        || rims
            .iter()
            .any(|&(_, r, l)| (TAU * r - l).abs() > TOL.position(l))
    {
        return None;
    }
    rims.sort_by(|a, b| dot(sub(a.0, o), d).total_cmp(&dot(sub(b.0, o), d)));
    Some([(rims[0].0, rims[0].1), (rims[1].0, rims[1].1)])
}
pub(in crate::analysis) fn analyze(
    graph: &mut Graph,
    g: &Topology,
    facts: &FeatureFacts,
) -> Result<Vec<Axis>> {
    let mut budget = Budget::default();
    let mut groups: Vec<Vec<&Checked>> = vec![];
    let owners: BTreeMap<_, _> = facts
        .walls
        .iter()
        .flat_map(|c| c.wall.faces.iter().map(move |&f| (f, c)))
        .collect();
    // A counterbore's annulus is not a blind bottom. Only a proven physical
    // hole has a termination; all of its coaxial segments share that identity.
    let bores: BTreeMap<_, _> = facts
        .holes
        .iter()
        .flat_map(|h| h.wall_faces.iter().map(move |&face| (face, h)))
        .collect();
    let mut partial = 0;
    for c in &facts.walls {
        if c.rims.is_err() {
            partial += 1;
            continue;
        }
        let mut found = false;
        for group in &mut groups {
            budget.spend(1)?;
            if same(&group[0].wall, &c.wall) {
                group.push(c);
                found = true;
                break;
            }
        }
        if !found {
            groups.push(vec![c]);
        }
    }
    if partial > 0 {
        graph.limitations.push(json!({"reason":"excluded incomplete cylindrical walls","count":partial,"suggestion":"inspect cylinder evidence"}));
    }
    let mut axes = vec![];
    for mut group in groups {
        let axis = group[0].wall.axis;
        let seed = group[0].wall.centers[0];
        let t = |p| dot(sub(p, seed), axis);
        let mut lo = 0f64;
        let mut hi = 0f64;
        let mut residual = 0f64;
        let mut supports = BTreeSet::new();
        let mut cones = vec![];
        let mut outer_radius = 0f64;
        for c in &group {
            let w = &c.wall;
            for p in w.centers {
                lo = lo.min(t(p));
                hi = hi.max(t(p));
                residual = residual.max(offset(p, seed, axis));
            }
            if w.side == Side::Outer {
                outer_radius = outer_radius.max(w.radius);
            }
            for rim in c.rims.as_ref().unwrap() {
                supports.insert(rim.support);
            }
        }
        for &id in &supports {
            if let Some(pair) = cone(g, g.face(id), seed, axis) {
                lo = lo.min(t(pair[0].0));
                hi = hi.max(t(pair[1].0));
                cones.push((id, pair));
            }
        }
        if group.len() == 1
            && cones.is_empty()
            && (outer_radius == 0. || group[0].ends(g).is_ok_and(|[a, b]| a.outer != b.outer))
        {
            continue;
        }
        let origin = along(seed, axis, lo);
        let pos = |p| t(p) - lo;
        let range = |w: &Wall| {
            let [a, b] = w.centers.map(pos);
            [a.min(b), a.max(b)]
        };
        group.sort_by(|a, b| range(&a.wall)[0].total_cmp(&range(&b.wall)[0]));
        let mut shoulders = vec![];
        let shell = group
            .iter()
            .find(|c| c.wall.side == Side::Outer)
            .map(|c| range(&c.wall));
        let mut bore_overlap = false;
        let mut links = BTreeSet::new();
        let mut outer = vec![];
        let mut inner = vec![];
        let mut members = BTreeSet::new();
        let mut evidence = vec![];
        let mut outer_ids = vec![];
        let mut shoulder_sites = vec![];
        for c in &group {
            let w = &c.wall;
            let segment = *w.faces.first().unwrap();
            let mut faces = c.rims.as_ref().unwrap().each_ref().map(|r| r.support);
            if dot(w.axis, axis) < 0. {
                faces.reverse();
            }
            let mut data = json!({
                "range":range(w),"diameter":w.radius*2.,"length":w.length,"end_faces":faces,
            });
            if w.side == Side::Outer {
                outer.push(data);
                outer_ids.push(segment);
            } else {
                // An unrelated blind bore on the far side of a web does
                // not make a coaxial projecting boss hollow.
                if let Some([c, d]) = shell {
                    let [a, b] = range(w);
                    bore_overlap |=
                        outer_radius > w.radius + TOL.length && b.min(d) - a.max(c) > TOL.length;
                }
                if let Some(hole) = bores.get(&segment) {
                    data["hole"] = json!(hole.id);
                    data["termination"] = json!(hole.termination());
                }
                inner.push(data);
            }
            members.extend(w.faces.iter().copied());
            evidence.push(json!({"faces":w.faces,"boundaries":c.boundary,"side":w.side}));
        }
        for &id in &supports {
            if let Some(((a, i), (b, _))) = turned::annulus(g, &owners, g.face(id)) {
                let (a, b) = (&a.wall, &b.wall);
                let (u, v) = (*a.faces.first().unwrap(), *b.faces.first().unwrap());
                if !(members.contains(&u) && members.contains(&v)) {
                    continue;
                }
                if a.side == Side::Outer {
                    links.insert((u.min(v), u.max(v)));
                    shoulder_sites.push(json!({
                        "range":range(b),"diameter":2.*b.radius,"usable_length":b.length,"locating_face":id,
                    }));
                }
                let position = pos(a.centers[i]);
                shoulders.push((position, json!({
                    "position":position,"height":a.radius-b.radius,"side":a.side,"face":id,"normal":g.face(id).face.axis,
                })));
            }
        }
        shoulders.sort_by(|a, b| a.0.total_cmp(&b.0));
        let shoulders: Vec<_> = shoulders.into_iter().map(|(_, v)| v).collect();
        let stepped = outer.len() > 1
            && outer_ids
                .windows(2)
                .all(|p| links.contains(&(p[0].min(p[1]), p[0].max(p[1]))));
        let kind = if stepped {
            "stepped_shaft"
        } else if outer.is_empty() {
            "coaxial_bores"
        } else if outer.len() == 1 && bore_overlap {
            "hollow"
        } else if group.len() == 1 {
            "cylindrical"
        } else {
            "coaxial_walls"
        };
        let transitions: Vec<_> = cones
            .iter()
            .map(|(id, p)| {
                json!({
                    "face":id,"range":p.map(|x|pos(x.0)),"diameters":p.map(|x|2.*x.1)
                })
            })
            .collect();
        let datum = graph.datum(Frame::from_normal(origin, axis).unwrap(), "coaxial");
        let id = graph.add(
            Kind::Coaxial,
            json!({
                "kind":kind,"axis":axis,"origin":origin,"datum":datum,"length":hi-lo,
                "outer_segments":outer,"inner_segments":inner,"shoulders":shoulders,
                "transitions":transitions,"max_error_mm":residual,
            }),
            json!(members),
            json!({
                "walls":evidence,"basis":"both ends on common line; complete circular rims; shared annular shoulders",
                "tolerance_mm":TOL.length,
            }),
        );
        if let Some(h) = members.first().and_then(|key| bores.get(key))
            && h.recess.is_some()
            && members.len() == h.wall_faces.len()
            && members.iter().all(|f| h.wall_faces.contains(f))
        {
            graph.bore_axes.insert(h.id.clone(), (id.clone(), datum));
        }
        graph.candidate(
            if stepped {
                "journal_or_bearing_seat"
            } else if outer.is_empty() {
                "bore_fit"
            } else {
                "cylindrical_fit"
            },
            &id,
            if stepped {
                "complete external segments with axial locating shoulders"
            } else {
                "complete cylindrical surfaces"
            },
        );
        if stepped {
            graph.candidates.last_mut().unwrap()["sites"] = json!(shoulder_sites);
        }
        // Sufficient analytic proof for a solid of revolution with planar caps.
        let complete = members.len() + supports.len() == g.faces.len()
            && supports.iter().all(|&i| {
                let f = g.face(i);
                (f.face.kind == SurfaceKind::Plane
                    && TOL.parallel(dot(f.face.axis, axis))
                    && f.edge_ids().all(|e| {
                        g.edge(e)
                            .center
                            .is_some_and(|p| offset(p, origin, axis) <= TOL.position(norm(p)))
                    }))
                    || cones.iter().any(|(face, _)| *face == i)
            });
        if complete {
            graph.add(
                Kind::Symmetry,
                json!({"kind":"continuous_rotation","axis":axis,"origin":origin,"scope":"solid","solid_check":"verified","max_error_mm":residual}),
                json!([id]),
                json!({"basis":"all faces are full coaxial surfaces and planar ends bounded by coaxial rings","tolerance_mm":TOL.length}),
            );
        }
        axes.push(Axis {
            origin,
            direction: axis,
            radius: outer_radius,
            supports,
        });
    }
    Ok(axes)
}
