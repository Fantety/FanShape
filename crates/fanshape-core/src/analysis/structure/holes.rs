use super::*;
use cylinders::axes::Axis;

fn oriented(h: &Hole, flip: bool) -> Hole {
    let mut a = h.clone();
    if flip {
        a.start = along(a.start, a.axis, a.depth);
        a.axis = opposite(a.axis);
        std::mem::swap(&mut a.entry, &mut a.terminal);
    }
    a
}
fn reversible(h: &Hole) -> bool {
    h.through && h.recess.is_none()
}
fn plane(a: &Hole, b: &Hole) -> bool {
    norm(sub(a.axis, b.axis)) <= TOL.direction
        && dot(a.axis, sub(b.start, a.start)).abs() <= TOL.length
}
// Choose the opening with the most co-planar neighbours. A plain through hole
// may join either plane but appears exactly once, even in a two-sided part.
fn systems(holes: &[Hole], budget: &mut Budget) -> Result<Vec<Vec<Hole>>> {
    let mut planes: Vec<Vec<(usize, Hole)>> = vec![];
    for (i, h) in holes.iter().enumerate() {
        for flip in [false, true] {
            if flip && !reversible(h) {
                continue;
            }
            let a = oriented(h, flip);
            let mut found = None;
            for (j, p) in planes.iter().enumerate() {
                budget.spend(1)?;
                if plane(&p[0].1, &a) {
                    found = Some(j);
                    break;
                }
            }
            if let Some(j) = found {
                planes[j].push((i, a));
            } else {
                planes.push(vec![(i, a)]);
            }
        }
    }
    planes.sort_by_key(|p| {
        std::cmp::Reverse((p.len(), p.iter().filter(|(_, h)| !reversible(h)).count()))
    });
    let mut used = BTreeSet::new();
    let mut out = vec![];
    for p in planes {
        let rows: Vec<_> = p
            .into_iter()
            .filter(|(i, _)| used.insert(*i))
            .map(|(_, h)| h)
            .collect();
        if !rows.is_empty() {
            out.push(rows);
        }
    }
    Ok(out)
}
fn offsets(g: &Topology, h: &Hole, b: &mut Budget) -> Result<Vec<Json>> {
    let mut result = vec![];
    for w in g.face(h.entry).loops.iter().filter(|w| w.outer) {
        for &id in &w.edges {
            b.spend(1)?;
            let e = g.edge(id.unsigned_abs());
            if e.kind != CurveKind::Line {
                continue;
            }
            let Some(d) = unit(sub(e.end, e.start)) else {
                continue;
            };
            let x = dot(sub(h.start, e.start), d);
            if (0. ..=e.length).contains(&x) {
                let foot = along(e.start, d, x);
                result.push(json!({"edge":e.id,"distance":norm(sub(h.start,foot)),"foot":foot}));
            }
        }
    }
    Ok(result)
}
fn symmetries(graph: &mut Graph, hs: &[&Hole]) -> Result<()> {
    if hs.len() < 2 {
        return Ok(());
    }
    let h = hs[0];
    let points: Vec<_> = hs
        .iter()
        .map(|h| along(h.start, h.axis, h.depth / 2.))
        .collect();
    let ids: Vec<_> = hs.iter().map(|h| h.id.clone()).collect();
    symmetry::local(graph, &points, &ids, h.axis, |i, j, t| {
        let (a, b) = (hs[i], hs[j]);
        let p = symmetry::apply(t, a.start);
        let q = symmetry::apply(t, along(a.start, a.axis, a.depth));
        let end = along(b.start, b.axis, b.depth);
        patterns::compatible(a, b)
            && ((near(p, b.start) && near(q, end))
                || (reversible(a) && near(p, end) && near(q, b.start)))
    })
}
pub(super) fn analyze(
    graph: &mut Graph,
    g: &Topology,
    f: &FeatureFacts,
    axes: &[Axis],
) -> Result<()> {
    let mut b = Budget::default();
    for system in systems(&f.holes, &mut b)? {
        let first = &system[0];
        let axis = first.axis;
        let mut families: Vec<Vec<&Hole>> = vec![];
        for h in &system {
            b.spend(families.len())?;
            if let Some(f) = families.iter_mut().find(|f| patterns::compatible(f[0], h)) {
                f.push(h);
            } else {
                families.push(vec![h]);
            }
        }
        let support: BTreeSet<_> = system.iter().map(|h| h.entry).collect();
        let main = axes
            .iter()
            .filter(|a| {
                a.radius > 0.
                    && TOL.parallel(dot(a.direction, axis))
                    && !a.supports.is_disjoint(&support)
            })
            .max_by(|a, b| a.radius.total_cmp(&b.radius));
        let mut layouts = vec![];
        let centers = system.iter().map(|h| h.start).collect::<Vec<_>>();
        let center = layout::mean(&centers);
        let index = layout::Index::new(&centers);
        let centered = system.len() >= 2
            && system.iter().all(|h| {
                index
                    .lookup(along(center, sub(center, h.start), 1.))
                    .is_some_and(|i| patterns::compatible(h, &system[i]))
            });
        let mut err = 0f64;
        let mut origin = None;
        let mut largest = 0;
        let mut ambiguous = false;
        let mut independent = vec![];
        let mut pattern_members = Vec::new();
        for family in families {
            let h = family[0];
            let points: Vec<_> = family.iter().map(|h| h.start).collect();
            let (patterns, conflict) = layout::find(&points, axis, &mut b)?;
            ambiguous |= conflict;
            let mut spec = json!({"diameter":h.diameter,"depth":h.depth});
            h.describe(&mut spec, "hole_kind");
            let mut used = BTreeSet::new();
            let mut arrays = vec![];
            for p in patterns {
                let hs: Vec<_> = p.indices.iter().map(|&i| family[i]).collect();
                pattern_members.push(json!({"family":layouts.len(),"pattern":arrays.len(),"members":hs.iter().map(|h|&h.id).collect::<Vec<_>>() }));
                symmetries(graph, &hs)?;
                if p.indices.len() > largest {
                    largest = p.indices.len();
                    origin = Some(layout::mean(
                        &hs.iter().map(|h| h.start).collect::<Vec<_>>(),
                    ));
                }
                err = err.max(p.error);
                used.extend(p.indices);
                arrays.push(p.data);
            }
            if arrays.is_empty() {
                symmetries(graph, &family)?;
            }
            let singles: Vec<_> = family
                .iter()
                .enumerate()
                .filter(|(i, _)| !used.contains(i))
                .map(|(_, h)| {
                    independent.push(&h.id);
                    h.start
                })
                .collect();
            if h.recess.is_some() && !arrays.is_empty() {
                let mut refs = vec![];
                for bore in &family {
                    if let Some((relation, datum)) = graph.bore_axes.get(&bore.id) {
                        graph.folded.insert(relation.clone());
                        graph.folded.insert(datum.clone());
                        refs.push(relation);
                    }
                }
                if !refs.is_empty() {
                    spec["coaxial_refs"] = json!(refs);
                }
            }
            spec["patterns"] = json!(arrays);
            spec["independent_centers"] = json!(singles);
            spec["count"] = json!(family.len());
            layouts.push(spec);
        }
        let (o, source) = if let Some(a) = main {
            (
                along(
                    a.origin,
                    a.direction,
                    dot(sub(first.start, a.origin), axis) / dot(a.direction, axis),
                ),
                "axis_plane_intersection",
            )
        } else if centered {
            (center, "symmetric_opening_center")
        } else if let Some(o) = origin {
            (o, "layout_center")
        } else {
            (g.face(first.entry).face.centroid, "support_centroid")
        };
        let frame = Frame::from_normal(o, axis).unwrap();
        let datum = graph.datum(frame, source);
        let mut members = vec![];
        let mut distances = vec![];
        // Sparse real spacings for irregular and mixed systems rather than a
        // quadratic output matrix. Tied nearest neighbours are all retained.
        b.spend(system.len() * system.len())?;
        let mut pairs = BTreeSet::new();
        for (i, &p) in centers.iter().enumerate() {
            let nearest = centers
                .iter()
                .enumerate()
                .filter(|(j, _)| *j != i)
                .map(|(_, q)| norm(sub(p, *q)))
                .fold(f64::INFINITY, f64::min);
            for (j, &q) in centers.iter().enumerate() {
                let distance = norm(sub(p, q));
                if i != j && distance <= nearest + TOL.length && pairs.insert((i.min(j), i.max(j)))
                {
                    distances.push(json!({"holes":[system[i].id,system[j].id],"spacing":distance}));
                }
            }
        }
        let mut evidence = vec![];
        for h in &system {
            let [x, y, z] = frame.local(h.start);
            err = err.max(z.abs());
            let mut data = json!({"id":h.id,"center":h.start,"uv":[x,y],"entry_face":h.entry,"terminal_face":h.terminal,"diameter":h.diameter,"depth":h.depth});
            h.describe(&mut data, "hole_kind");
            if let Some((relation, _)) = graph.bore_axes.get(&h.id) {
                data["coaxial"] = json!(relation);
            }
            members.push(data);
            evidence.push(
                json!({"id":h.id,"wall_faces":h.wall_faces,"edge_offsets":offsets(g,h,&mut b)?}),
            );
        }
        if ambiguous {
            graph.limitations.push(
                json!({"datum":datum,"reason":"conflicting subarrays; use measured centers"}),
            );
        }
        let id = graph.add(
            Kind::HoleSystem,
            json!({
                "kind":"coplanar","datum":datum,"axis":axis,"count":system.len(),"support_faces":support,
                "families":layouts,"max_error_mm":err,"ambiguous_layout":ambiguous,
            }),
            json!(members),
            json!({
                "basis":"actual openings on common plane, compatible bore specifications and distinct occupied slots",
                "tolerance_mm":TOL.length,"independent":independent,"patterns":pattern_members,
                "offsets":evidence,"nearest_spacings":distances,
            }),
        );
        if system.len() > 1 {
            graph.candidate(
                "mounting_holes",
                &id,
                "multiple coplanar openings on parallel axes",
            );
        }
    }
    Ok(())
}
