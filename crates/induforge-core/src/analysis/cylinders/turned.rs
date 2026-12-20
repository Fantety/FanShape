//! Compound bores and shoulders are identified from a shared transition,
//! not by matching unrelated radii on the same axis.
use super::*;
use induforge_kernel::{Boundary, Joint};
use std::f64::consts::PI;

type WallEnd<'a> = (&'a Checked, usize);
type Owners<'a> = BTreeMap<u32, &'a Checked>;

pub(super) fn recess_floor(g: &Topology, plane: &TopologyFace) -> bool {
    plane.loops.iter().filter(|w| w.outer).any(|w| {
        w.edges.iter().all(|e| {
            let id = e.unsigned_abs();
            g.edge(id).kind == CurveKind::Circle
                && other(g, id, plane.face.id).is_some_and(|f| {
                    g.face(f).side == Some(Side::Inner)
                        || (g.face(f).face.kind == SurfaceKind::Cone
                            && g.edge(id).relation == Joint::Concave)
                })
        })
    })
}
fn matches_rim(w: &Boundary, edges: &BTreeSet<u32>) -> bool {
    w.edges.len() == edges.len() && w.edges.iter().all(|id| edges.contains(&id.unsigned_abs()))
}
fn wall_at<'a>(g: &Topology, owners: &Owners<'a>, support: u32, edge: u32) -> Option<WallEnd<'a>> {
    let w = *owners.get(&other(g, edge, support)?)?;
    let i = w
        .rims
        .as_ref()
        .ok()?
        .iter()
        .position(|r| r.support == support && r.edges.contains(&edge))?;
    Some((w, i))
}
struct Mouth {
    entry: u32,
    center: Point3,
    recess: Recess,
    transition: u32,
    faces: BTreeSet<u32>,
    edges: BTreeSet<u32>,
}
impl Mouth {
    fn finish(
        mut self,
        g: &Topology,
        bore: &Checked,
        i: usize,
        n: usize,
    ) -> Option<(Hole, Feature)> {
        let end = bore.end(g, 1 - i)?;
        let w = &bore.wall;
        if end.nested || end.outer && !end.full_disk || w.side != Side::Inner {
            return None;
        }
        let axis = opposite(g.face(self.entry).face.axis);
        let depth = w.length + self.recess.depth;
        if !near(w.centers[i], along(self.center, axis, self.recess.depth))
            || !near(w.centers[1 - i], along(self.center, axis, depth))
        {
            return None;
        }
        let h = Hole {
            wall_faces: self.faces.union(&w.faces).copied().collect(),
            entry: self.entry,
            terminal: end.face,
            id: format!("hole/{n}"),
            diameter: 2. * w.radius,
            axis,
            start: self.center,
            depth,
            through: !end.outer,
            recess: Some(self.recess),
        };
        self.edges.extend(&bore.boundary);
        self.faces.extend(&w.faces);
        self.faces.insert(self.transition);
        let mut data = json!({"id":h.id,"diameter":h.diameter,"axis":axis,"start":h.start,"end":w.centers[1-i],"depth":depth,"entry_face":self.entry,"transition_face":self.transition,"transition_center":w.centers[i],"faces":self.faces});
        h.describe(&mut data, "kind");
        data[if h.through {
            "exit_face"
        } else {
            "bottom_face"
        }] = json!(end.face);
        let evidence = json!({"support_faces":[self.entry,end.face],"boundary_edges":self.edges,"bore_faces":w.faces,
            "basis":"complete coaxial rims, verified recess area, continuous straight bore and planar termination"});
        Some((h, Feature::new(FeatureType::Hole, data, evidence)))
    }
}

// The larger cylinder ends at the outer wire and the smaller one begins
// at the sole inner wire. The material side distinguishes a shaft from a cut.
pub(super) fn annulus<'a>(
    g: &Topology,
    owners: &Owners<'a>,
    p: &TopologyFace,
) -> Option<(WallEnd<'a>, WallEnd<'a>)> {
    if p.loops.len() != 2 {
        return None;
    }
    let lookup = |outer| {
        let wire = p.loops.iter().find(|w| w.outer == outer)?;
        let (w, i) = wall_at(g, owners, p.face.id, wire.edges.first()?.unsigned_abs())?;
        let end = w.end(g, i)?;
        (end.outer == outer).then_some((w, i))
    };
    let (a, i) = lookup(true)?;
    let (b, j) = lookup(false)?;
    let (large, small) = (&a.wall, &b.wall);
    let delta = large.radius - small.radius;
    if large.side != small.side
        || delta <= TOL.length
        || !near(large.centers[i], small.centers[j])
        || !TOL.parallel(dot(large.axis, small.axis))
        || !area_matches(p.face.area, PI * delta * (large.radius + small.radius))
    {
        return None;
    }
    Some(((a, i), (b, j)))
}
fn cone<'a>(
    g: &Topology,
    owners: &Owners<'a>,
    c: &TopologyFace,
) -> Option<(Mouth, &'a Checked, usize)> {
    let mut entry = None;
    let mut bore = None;
    let mut big = BTreeSet::new();
    let mut small = BTreeSet::new();
    for e in c.edge_ids().map(|id| g.edge(id)) {
        if e.seam {
            continue;
        }
        if e.kind != CurveKind::Circle
            || e.relation != Joint::Convex
            || !TOL.parallel(dot(e.axis?, c.face.axis))
        {
            return None;
        }
        let adj = other(g, e.id, c.face.id)?;
        match g.face(adj).face.kind {
            SurfaceKind::Plane => {
                if entry.replace(adj).is_some_and(|old| old != adj) {
                    return None;
                }
                big.insert(e.id);
            }
            SurfaceKind::Cylinder => {
                bore = Some(wall_at(g, owners, c.face.id, e.id)?);
                small.insert(e.id);
            }
            _ => return None,
        }
    }
    let (b, i) = bore?;
    let entry = g.face(entry?);
    if b.rims.as_ref().ok()?[i].edges != small
        || !entry.loops.iter().any(|w| !w.outer && matches_rim(w, &big))
        || recess_floor(g, entry)
    {
        return None;
    }
    let first = g.edge(*big.first()?);
    let (center, r) = (first.center?, first.radius?);
    let mut length = 0.;
    for &id in &big {
        let e = g.edge(id);
        if !near(e.center?, center) || (e.radius? - r).abs() > TOL.length {
            return None;
        }
        length += e.length;
    }
    let d = r - b.wall.radius;
    let axis = opposite(entry.face.axis);
    let depth = dot(sub(b.wall.centers[i], center), axis);
    if d <= TOL.length
        || depth <= TOL.length
        || !TOL.parallel(dot(axis, c.face.axis))
        || !TOL.parallel(dot(axis, b.wall.axis))
        || norm(cross(sub(center, c.axis_point?), axis)) > TOL.position(norm(center))
        || (length - TAU * r).abs() > TOL.position(length)
        || !area_matches(c.face.area, PI * (r + b.wall.radius) * depth.hypot(d))
    {
        return None;
    }
    let recess = Recess {
        kind: "countersink",
        diameter: 2. * r,
        depth,
        angle: Some(2. * d.atan2(depth).to_degrees()),
    };
    Some((
        Mouth {
            entry: entry.face.id,
            center,
            recess,
            transition: c.face.id,
            faces: BTreeSet::new(),
            edges: big,
        },
        b,
        i,
    ))
}
fn shoulder(p: &TopologyFace, a: &Wall, b: &Wall, center: Point3) -> Feature {
    let data = json!({"kind":"shoulder","face":p.face.id,"center":center,"axis":p.face.axis,
        "large_diameter":2.*a.radius,"small_diameter":2.*b.radius,"height":a.radius-b.radius,
        "large_length":a.length,"small_length":b.length});
    Feature::new(
        FeatureType::Step,
        data,
        json!({"large_faces":a.faces,"small_faces":b.faces,"loops":p.loops,
        "basis":"annular plane between complete coaxial external walls; axis points to smaller diameter"}),
    )
}
pub(super) fn analyze(
    g: &Topology,
    walls: &[Checked],
    out: &mut Vec<Feature>,
    holes: &mut Vec<Hole>,
    covered: &mut BTreeMap<u32, &'static str>,
) {
    let owners: Owners = walls
        .iter()
        .flat_map(|w| w.wall.faces.iter().map(move |&id| (id, w)))
        .collect();
    for p in &g.faces {
        let (mouth, b, j) = match p.face.kind {
            SurfaceKind::Plane => {
                let Some(((a, i), (b, j))) = annulus(g, &owners, p) else {
                    continue;
                };
                let w = &a.wall;
                if w.side == Side::Outer {
                    out.push(shoulder(p, w, &b.wall, w.centers[i]));
                    continue;
                }
                let Some(End {
                    face,
                    outer: false,
                    nested: false,
                    ..
                }) = a.end(g, 1 - i)
                else {
                    continue;
                };
                let recess = Recess {
                    kind: "counterbore",
                    diameter: w.radius * 2.,
                    depth: w.length,
                    angle: None,
                };
                (
                    Mouth {
                        entry: face,
                        center: w.centers[1 - i],
                        transition: p.face.id,
                        faces: w.faces.clone(),
                        edges: a.boundary.clone(),
                        recess,
                    },
                    b,
                    j,
                )
            }
            SurfaceKind::Cone => {
                let Some(found) = cone(g, &owners, p) else {
                    continue;
                };
                found
            }
            _ => continue,
        };
        let kind = mouth.recess.kind;
        let participating = mouth.faces.clone();
        if let Some((h, f)) = mouth.finish(g, b, j, holes.len() + 1) {
            covered.extend(
                participating
                    .iter()
                    .chain(&b.wall.faces)
                    .map(|&id| (id, kind)),
            );
            holes.push(h);
            out.push(f);
        }
    }
}
