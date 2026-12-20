//! Straight-sided cuts. A matching outline alone is not sufficient: trace
//! each boundary use down its wall to the *same* terminal wire.
mod ledges;
use super::*;
use induforge_kernel::{Boundary, CurveKind, Joint, TopologyEdge, TopologyFace};
use std::f64::consts::PI;

fn midpoint(a: Point3, b: Point3) -> Point3 {
    along(a, sub(b, a), 0.5)
}
fn equal(a: f64, b: f64) -> bool {
    (a - b).abs() <= TOL.position(a.abs().max(b.abs()))
}
fn connects(e: &TopologyEdge, a: Point3, b: Point3) -> bool {
    (near(e.start, a) && near(e.end, b)) || (near(e.end, a) && near(e.start, b))
}
fn quad(g: &Topology, f: &TopologyFace) -> Option<[u32; 4]> {
    let [w] = f.loops.as_slice() else { return None };
    let ids: &[i32; 4] = w.edges.as_slice().try_into().ok()?;
    let edges = ids.map(i32::unsigned_abs);
    (w.outer && edges.iter().all(|&id| other(g, id, f.face.id).is_some())).then_some(edges)
}
struct Strip<'a> {
    top: &'a TopologyEdge,
    bottom: &'a TopologyEdge,
    wall: u32,
    a: Point3,
    b: Point3,
    depth: f64,
    // The two axial edges, in traversal order.
    joins: [u32; 2],
}
impl<'a> Strip<'a> {
    fn trace(g: &'a Topology, entry: u32, signed: i32, axis: Vector3) -> Option<Self> {
        let top = g.edge(signed.unsigned_abs());
        if top.relation != Joint::Convex || top.length <= TOL.length {
            return None;
        }
        let wall = other(g, top.id, entry)?;
        let side = g.face(wall);
        let (a, b) = if signed > 0 {
            (top.start, top.end)
        } else {
            (top.end, top.start)
        };
        match (top.kind, side.face.kind) {
            (CurveKind::Line, SurfaceKind::Plane)
                if dot(axis, side.face.axis).abs() <= TOL.direction => {}
            (CurveKind::Circle, SurfaceKind::Cylinder)
                if side.side == Some(Side::Inner)
                    && TOL.parallel(dot(axis, side.face.axis))
                    && equal(top.radius?, side.face.radius)
                    && TOL.parallel(dot(axis, top.axis?)) => {}
            _ => return None,
        }
        let edges = quad(g, side)?;
        let i = edges.iter().position(|&id| id == top.id)?;
        let bottom = g.edge(edges[(i + 2) % 4]);
        let depth = dot(sub(bottom.start, a), axis);
        let shift = |p| along(p, axis, depth);
        if depth <= TOL.length
            || !equal(dot(sub(b, a), axis), 0.)
            || bottom.kind != top.kind
            || !equal(top.length, bottom.length)
            || !connects(bottom, shift(a), shift(b))
            || !area_matches(side.face.area, top.length * depth)
        {
            return None;
        }
        if top.kind == CurveKind::Circle
            && (!near(shift(top.center?), bottom.center?)
                || !equal(top.radius?, bottom.radius?)
                || !TOL.parallel(dot(axis, bottom.axis?)))
        {
            return None;
        }
        let mut joins = [edges[(i + 1) % 4], edges[(i + 3) % 4]];
        if !connects(g.edge(joins[0]), a, shift(a)) {
            joins.swap(0, 1);
        }
        for (id, p) in joins.into_iter().zip([a, b]) {
            let j = g.edge(id);
            if j.kind != CurveKind::Line || !connects(j, p, shift(p)) {
                return None;
            }
        }
        Some(Self {
            top,
            bottom,
            wall,
            a,
            b,
            depth,
            joins,
        })
    }
    fn profile(&self) -> Json {
        let mut p =
            json!({"edge":self.top.id,"end_edge":self.bottom.id,"start":self.a,"end":self.b});
        if let (Some(center), Some(r)) = (self.top.center, self.top.radius) {
            p["center"] = json!(center);
            p["radius"] = json!(r);
            p["sweep_deg"] = json!((self.top.length / r).to_degrees());
        }
        p
    }
}

// Translate to a local origin before summing signed triangle areas. On the
// inner wire the walk is positive about the inward axis. Only inner arcs
// with tangent joins are accepted; crossing bores are not rounded pockets.
fn check_ring(g: &Topology, s: &[Strip], axis: Vector3) -> Option<f64> {
    let mut area = 0.;
    let origin = s[0].a;
    for (a, b) in s.iter().zip(s.iter().cycle().skip(1)) {
        if !near(a.b, b.a)
            || !equal(a.depth, s[0].depth)
            || a.joins[1] != b.joins[0]
            || other(g, a.joins[1], a.wall) != Some(b.wall)
        {
            return None;
        }
        area += dot(cross(sub(a.a, origin), sub(a.b, origin)), axis) * 0.5;
        let joint = g.edge(a.joins[1]).relation;
        if joint == Joint::Unknown
            || ((a.top.radius.is_some() || b.top.radius.is_some()) && joint != Joint::Tangent)
        {
            return None;
        }
        if let Some(r) = a.top.radius {
            let angle = a.top.length / r;
            if angle > PI + TOL.direction {
                return None;
            }
            area += 0.5 * r * r * (angle - angle.sin());
        }
    }
    (area > TOL.area).then_some(area)
}

fn slot(s: &[Strip], area: f64) -> Option<(Point3, Json)> {
    if s.iter().any(|w| w.top.kind == CurveKind::Circle) {
        return obround(s, area);
    }
    let [a, b, c, d] = s else { return None };
    if !equal(a.top.length, c.top.length)
        || !equal(b.top.length, d.top.length)
        || !near(midpoint(a.a, c.a), midpoint(b.a, d.a))
    {
        return None;
    }
    let center = midpoint(a.a, c.a);
    let u = canonical(unit(sub(a.b, a.a))?);
    let v = canonical(unit(sub(b.b, b.a))?);
    let (x, y) = (a.top.length, b.top.length);
    if dot(u, v).abs() > TOL.direction || !area_matches(area, x * y) {
        return None;
    }
    let direction = if equal(x, y) {
        if u > v { u } else { v }
    } else if x > y {
        u
    } else {
        v
    };
    Some((
        center,
        json!({"kind":"rectangular","length":x.max(y),"width":x.min(y),"direction":direction}),
    ))
}

fn obround(s: &[Strip], area: f64) -> Option<(Point3, Json)> {
    let mut lines = s
        .iter()
        .enumerate()
        .filter(|(_, w)| w.top.kind == CurveKind::Line);
    let (i, a) = lines.next()?;
    let (j, b) = lines.next()?;
    if lines.next().is_some() || !equal(a.top.length, b.top.length) {
        return None;
    }
    // The arc chain from each line to the other must cover exactly a
    // semicircle, even if the exporter divided it into several uses.
    let cap = |from: usize, to: usize| {
        let center = midpoint(s[from].b, s[to % s.len()].a);
        let r = norm(sub(s[from].b, center));
        let mut length = 0.;
        for k in from + 1..to {
            let edge = s[k % s.len()].top;
            if !near(edge.center?, center) || !equal(edge.radius?, r) {
                return None;
            }
            length += edge.length;
        }
        (r > TOL.length && equal(length, PI * r)).then_some((center, r))
    };
    let (x, r) = cap(i, j)?;
    let (y, r2) = cap(j, i + s.len())?;
    let span = norm(sub(y, x));
    let direction = canonical(unit(sub(y, x))?);
    if !equal(r, r2)
        || !equal(span, a.top.length)
        || !TOL.parallel(dot(direction, unit(sub(a.b, a.a))?))
        || !TOL.parallel(dot(direction, unit(sub(b.b, b.a))?))
        || !area_matches(area, 2. * r * span + PI * r * r)
    {
        return None;
    }
    let centers = if dot(sub(y, x), direction) > 0. {
        [x, y]
    } else {
        [y, x]
    };
    Some((
        midpoint(x, y),
        json!({"kind":"obround","length":span+2.*r,"width":2.*r,"direction":direction,"centers":centers}),
    ))
}

fn closed(
    g: &Topology,
    entry: &TopologyFace,
    wire: &Boundary,
    covered: &mut BTreeMap<u32, &'static str>,
) -> Option<Feature> {
    if !(3..=64).contains(&wire.edges.len())
        || !wire
            .edges
            .iter()
            .any(|e| g.edge(e.unsigned_abs()).kind == CurveKind::Line)
    {
        return None;
    }
    let axis = opposite(entry.face.axis);
    let s = wire
        .edges
        .iter()
        .map(|&e| Strip::trace(g, entry.face.id, e, axis))
        .collect::<Option<Vec<_>>>()?;
    let area = check_ring(g, &s, axis)?;
    let depth = s[0].depth;
    let end = g.face(other(g, s[0].bottom.id, s[0].wall)?);
    if end.face.kind != SurfaceKind::Plane
        || end.face.id == entry.face.id
        || !TOL.parallel(dot(axis, end.face.axis))
    {
        return None;
    }
    let through = dot(axis, end.face.axis) > 0.;
    // A through cut can be traced from either side; use the unoriented axis.
    if through && canonical(axis) != axis {
        return None;
    }
    let relation = if through {
        Joint::Convex
    } else {
        Joint::Concave
    };
    if s.iter().any(|w| {
        w.bottom.relation != relation || other(g, w.bottom.id, w.wall) != Some(end.face.id)
    }) {
        return None;
    }
    let ids: BTreeSet<_> = s.iter().map(|w| w.bottom.id).collect();
    if ids.len() != s.len()
        || !end.loops.iter().any(|w| {
            w.outer != through
                && w.edges.len() == ids.len()
                && w.edges.iter().all(|e| ids.contains(&e.unsigned_abs()))
        })
    {
        return None;
    }
    if !through && (end.loops.len() != 1 || !area_matches(end.face.area, area)) {
        return None;
    }
    let (family, start, mut data) = if let Some((start, data)) = slot(&s, area) {
        (FeatureType::Slot, start, data)
    } else {
        if through {
            return None;
        }
        let kind = if s.iter().all(|w| w.top.kind == CurveKind::Line) {
            "polygonal"
        } else {
            "profile"
        };
        let start = along(end.face.centroid, axis, -depth);
        (
            FeatureType::Pocket,
            start,
            json!({"kind":kind,"datum":Frame::from_normal(start,entry.face.axis)?}),
        )
    };
    let walls: Vec<_> = s.iter().map(|w| w.wall).collect();
    let label = if family == FeatureType::Slot {
        "slot"
    } else {
        "pocket"
    };
    for &id in &walls {
        if g.face(id).side.is_some() {
            covered.insert(id, label);
        }
    }
    data["termination"] = json!(if through { "through" } else { "blind" });
    data["start"] = json!(start);
    data["end"] = json!(along(start, axis, depth));
    data["axis"] = json!(axis);
    data["depth"] = json!(depth);
    data["area"] = json!(area);
    data["volume"] = json!(area * depth);
    data["entry_face"] = json!(entry.face.id);
    data[if through { "exit_face" } else { "bottom_face" }] = json!(end.face.id);
    data["faces"] = json!(walls);
    Some(Feature::new(
        family,
        data,
        json!({"contour":s.iter().map(Strip::profile).collect::<Vec<_>>(),
        "basis":"ordered entry loop, paired translated edges, full straight walls and one complete terminal wire"}),
    ).at(Site::new(label, start, axis, depth, vec![if through {1.} else {0.},area.sqrt(),s.iter().map(|strip|strip.top.length).sum()], walls)))
}

pub(super) fn analyze(
    g: &Topology,
    out: &mut Vec<Feature>,
    covered: &mut BTreeMap<u32, &'static str>,
) {
    for f in g.faces.iter().filter(|f| f.face.kind == SurfaceKind::Plane) {
        for w in f.loops.iter().filter(|w| !w.outer) {
            if let Some(feature) = closed(g, f, w, covered) {
                out.push(feature);
            }
        }
        if let Some(feature) = ledges::analyze(g, f) {
            out.push(feature);
        }
    }
}
