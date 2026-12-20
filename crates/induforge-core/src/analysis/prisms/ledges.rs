//! A free ledge has a single re-entrant edge. A channel has two opposite
//! re-entrant edges on the same floor, not two unrelated steps.
use super::*;

struct Patch<'a> {
    far: &'a TopologyEdge,
    distance: f64,
    caps: BTreeSet<u32>,
}
fn patch<'a>(
    g: &'a Topology,
    f: &TopologyFace,
    base: &TopologyEdge,
    dir: Vector3,
) -> Option<Patch<'a>> {
    if f.face.kind != SurfaceKind::Plane || dot(dir, f.face.axis).abs() > TOL.direction {
        return None;
    }
    let q = quad(g, f)?;
    let i = q.iter().position(|&e| e == base.id)?;
    let far = g.edge(q[(i + 2) % 4]);
    let distance = dot(sub(far.start, base.start), dir);
    let shift = |p| along(p, dir, distance);
    if base.kind != CurveKind::Line
        || far.kind != CurveKind::Line
        || distance <= TOL.length
        || !connects(far, shift(base.start), shift(base.end))
        || !area_matches(f.face.area, base.length * distance)
    {
        return None;
    }
    let mut caps = BTreeSet::new();
    for id in [q[(i + 1) % 4], q[(i + 3) % 4]] {
        let edge = g.edge(id);
        let cap = other(g, id, f.face.id)?;
        if edge.kind != CurveKind::Line
            || edge.relation != Joint::Convex
            || g.face(cap).face.kind != SurfaceKind::Plane
            || ![base.start, base.end]
                .iter()
                .any(|&p| connects(edge, p, shift(p)))
        {
            return None;
        }
        caps.insert(cap);
    }
    (caps.len() == 2).then_some(Patch {
        far,
        distance,
        caps,
    })
}
fn support(g: &Topology, wall: u32, edge: &TopologyEdge, normal: Vector3) -> Option<u32> {
    let id = other(g, edge.id, wall)?;
    let p = g.face(id);
    (edge.relation == Joint::Convex
        && p.face.kind == SurfaceKind::Plane
        && norm(sub(p.face.axis, normal)) <= TOL.direction
        && p.loops
            .iter()
            .any(|w| w.outer && w.edges.iter().any(|e| e.unsigned_abs() == edge.id)))
    .then_some(id)
}

pub(super) fn analyze(g: &Topology, deck: &TopologyFace) -> Option<Feature> {
    let f = &deck.face;
    let base = quad(g, deck)?
        .into_iter()
        .map(|id| g.edge(id))
        .find(|e| e.relation == Joint::Concave)?;
    let wall = g.face(other(g, base.id, f.id)?);
    let w = &wall.face;
    let floor = patch(g, deck, base, w.axis)?;
    let riser = patch(g, wall, base, f.axis)?;
    if riser.caps != floor.caps {
        return None;
    }
    let high = support(g, w.id, riser.far, f.axis)?;
    let height = riser.distance;
    let length = base.length;
    let width = floor.distance;
    let direction = canonical(unit(sub(base.end, base.start))?);
    match floor.far.relation {
        Joint::Convex => {
            let side = support(g, f.id, floor.far, w.axis)?;
            // An L section permits two equivalent views. Report it once,
            // naming the shorter leg height; preserve both normals/lengths.
            let reverse = if equal(height, width) {
                f.axis < w.axis
            } else {
                height > width
            };
            if reverse {
                return None;
            }
            let start = midpoint(base.start, base.end);
            let data = json!({"kind":"linear","face":w.id,"lower_face":f.id,"upper_face":high,
                "start":start,"end":along(start,f.axis,height),"axis":f.axis,"direction":direction,
                "height":height,"length":length,"run":width,"run_direction":w.axis});
            Some(Feature::new(
                FeatureType::Step,
                data,
                json!({"corner_edge":base.id,"upper_edge":riser.far.id,
                "side_face":side,"end_faces":floor.caps,"basis":"two perpendicular ledges with common ends; shorter leg is height"}),
            ).at(Site::new("step", start, f.axis, height, vec![length,width],vec![f.id,w.id])))
        }
        Joint::Concave => {
            let back = g.face(other(g, floor.far.id, f.id)?);
            if norm(sub(back.face.axis, opposite(w.axis))) > TOL.direction {
                return None;
            }
            let second = patch(g, back, floor.far, f.axis)?;
            if !equal(height, second.distance) || second.caps != floor.caps {
                return None;
            }
            let high2 = support(g, back.face.id, second.far, f.axis)?;
            let data = json!({"kind":"rectangular","open_ends":2,"termination":"blind","axis":opposite(f.axis),
                "direction":direction,"length":length,"width":width,"depth":height,"area":length*width,"volume":f.area*height,
                "entry_faces":[high,high2],"bottom_face":f.id,"faces":[w.id,back.face.id],
                "start":along(f.centroid,f.axis,height),"end":f.centroid});
            Some(Feature::new(
                FeatureType::Slot,
                data,
                json!({"floor_edges":[base.id,floor.far.id],"end_faces":floor.caps,
                "basis":"two facing equal-height walls, complete rectangular floor and common open ends"}),
            ).at(Site::new("channel",along(f.centroid,f.axis,height),opposite(f.axis),height,vec![length,width],vec![f.id,w.id,back.face.id])))
        }
        _ => None,
    }
}
