//! A cylindrical surface is a fact, a hole or boss requires two proven ends.
pub(super) mod axes;
mod turned;
use super::*;
use induforge_kernel::{CurveKind, TopologyFace};
use std::f64::consts::TAU;

fn coaxial(a: &TopologyFace, b: &TopologyFace) -> bool {
    if b.side != a.side
        || (a.face.radius - b.face.radius).abs() > TOL.length
        || !TOL.parallel(dot(a.face.axis, b.face.axis))
    {
        return false;
    }
    // Even a tiny angular discrepancy can offset a long cylinder appreciably.
    let origin = a.axis_point.unwrap();
    b.axial_range.unwrap().into_iter().all(|v| {
        let p = along(b.axis_point.unwrap(), b.face.axis, v);
        norm(cross(sub(p, origin), a.face.axis)) <= TOL.position(norm(p))
    })
}

// Only join adjacent, coaxial pieces with equal material side. Compare to the
// initial surface throughout the flood to prevent transitive tolerance drift.
fn group(g: &Topology, base: &TopologyFace, seen: &mut BTreeSet<u32>) -> BTreeSet<u32> {
    let mut ids = BTreeSet::from([base.face.id]);
    let mut stack = vec![base.face.id];
    while let Some(id) = stack.pop() {
        for edge in g.face(id).edge_ids().map(|e| g.edge(e)) {
            if edge.seam || edge.degenerate {
                continue;
            }
            for &other in &edge.faces {
                if !seen.contains(&other) && coaxial(base, g.face(other)) {
                    seen.insert(other);
                    ids.insert(other);
                    stack.push(other);
                }
            }
        }
    }
    ids
}

struct Rim {
    edges: BTreeSet<u32>,
    support: u32,
}
pub(super) struct Checked {
    wall: Wall,
    boundary: BTreeSet<u32>,
    rims: std::result::Result<[Rim; 2], &'static str>,
}
struct Wall {
    faces: BTreeSet<u32>,
    radius: f64,
    axis: Vector3,
    side: Side,
    centers: [Point3; 2],
    length: f64,
    area: f64,
}
impl Wall {
    fn new(g: &Topology, base: &TopologyFace, faces: BTreeSet<u32>) -> Self {
        let axis = canonical(base.face.axis);
        let origin = base.axis_point.unwrap();
        let mut low = f64::INFINITY;
        let mut high = f64::NEG_INFINITY;
        let mut area = 0.;
        for &id in &faces {
            let f = g.face(id);
            area += f.face.area;
            for v in f.axial_range.unwrap() {
                let p = along(f.axis_point.unwrap(), f.face.axis, v);
                let t = dot(sub(p, origin), axis);
                low = low.min(t);
                high = high.max(t);
            }
        }
        Self {
            faces,
            axis,
            radius: base.face.radius,
            side: base.side.unwrap(),
            centers: [low, high].map(|v| along(origin, axis, v)),
            length: high - low,
            area,
        }
    }
    fn boundary(&self, g: &Topology) -> BTreeSet<u32> {
        self.faces
            .iter()
            .flat_map(|&id| g.face(id).edge_ids())
            .filter(|&id| {
                let e = g.edge(id);
                !e.seam && !e.degenerate && e.faces.iter().any(|f| !self.faces.contains(f))
            })
            .collect()
    }
    fn end(&self, g: &Topology, i: usize, rim: &BTreeSet<u32>, support: u32) -> Option<End> {
        let plane = g.face(support);
        if plane.face.kind != SurfaceKind::Plane {
            return None;
        }
        let wire = plane
            .loops
            .iter()
            .find(|w| w.edges.iter().any(|e| rim.contains(&e.unsigned_abs())))?;
        if wire.edges.len() != rim.len()
            || !wire.edges.iter().all(|e| rim.contains(&e.unsigned_abs()))
        {
            return None;
        }
        // A bore on the floor of another cylindrical cut must not be
        // counted as an independent straight hole, even if eccentric.
        let nested = !wire.outer && self.side == Side::Inner && turned::recess_floor(g, plane);
        let dot_out = dot(plane.face.axis, self.axis) * (if i == 0 { -1. } else { 1. });
        if !TOL.parallel(dot_out) || (dot_out > 0.) != (wire.outer == (self.side == Side::Outer)) {
            return None;
        }
        Some(End {
            face: support,
            nested,
            outer: wire.outer,
            full_disk: wire.outer
                && plane.loops.len() == 1
                && (plane.face.area - TAU * 0.5 * self.radius.powi(2)).abs()
                    <= TOL.area + plane.face.area * TOL.relative,
        })
    }
    fn rims(
        &self,
        g: &Topology,
        boundary: &BTreeSet<u32>,
    ) -> std::result::Result<[Rim; 2], &'static str> {
        let expected = TAU * self.radius * self.length;
        if self.length <= 2. * TOL.length
            || (self.area - expected).abs() > TOL.area + TOL.relative * expected
        {
            return Err("incomplete or interrupted cylindrical wall");
        }
        let mut rims = [BTreeSet::new(), BTreeSet::new()];
        let mut supports = [0, 0];
        for &id in boundary {
            let edge = g.edge(id);
            if edge.kind != CurveKind::Circle
                || !TOL.parallel(dot(edge.axis.unwrap(), self.axis))
                || (edge.radius.unwrap() - self.radius).abs() > TOL.length
            {
                return Err("non-circular or intersecting boundary");
            }
            let pos = edge.center.unwrap();
            let i = self
                .centers
                .iter()
                .position(|&p| norm(sub(p, pos)) <= TOL.position(norm(pos)))
                .ok_or("additional or off-axis boundary")?;
            let support = *edge
                .faces
                .iter()
                .find(|id| !self.faces.contains(id))
                .ok_or("missing support")?;
            if supports[i] != 0 && supports[i] != support {
                return Err("split or competing end supports");
            }
            supports[i] = support;
            rims[i].insert(id);
        }
        if supports.contains(&0) || supports[0] == supports[1] {
            return Err("missing distinct end supports");
        }
        for rim in &rims {
            let length: f64 = rim.iter().map(|&id| g.edge(id).length).sum();
            if (length - TAU * self.radius).abs() > TOL.position(length) {
                return Err("incomplete circular rim");
            }
        }
        let [a, b] = rims;
        Ok([
            Rim {
                edges: a,
                support: supports[0],
            },
            Rim {
                edges: b,
                support: supports[1],
            },
        ])
    }
}
impl Checked {
    fn end(&self, g: &Topology, i: usize) -> Option<End> {
        let r = &self.rims.as_ref().ok()?[i];
        self.wall.end(g, i, &r.edges, r.support)
    }
    fn ends(&self, g: &Topology) -> std::result::Result<[End; 2], &'static str> {
        self.rims.as_ref().map_err(|reason| *reason)?;
        let check = |i| {
            self.end(g, i)
                .ok_or("end is not a complete planar circular rim")
        };
        let ends = [check(0)?, check(1)?];
        if ends.iter().any(|e| e.nested) {
            return Err("cylindrical recess without a verified transition");
        }
        // Perforated end faces are fine on the OD of a disc or pipe. Never
        // use an annular shoulder as a blind bottom or as a solid boss cap.
        let outside_rim = self.wall.side == Side::Outer && ends.iter().all(|e| e.outer);
        if !outside_rim && ends.iter().any(|e| e.outer && !e.full_disk) {
            return Err("end cap is not a complete disk");
        }
        Ok(ends)
    }
}
#[derive(Clone, Copy)]
struct End {
    face: u32,
    outer: bool,
    full_disk: bool,
    nested: bool,
}

pub(super) fn analyze(
    g: &Topology,
    basic: &mut Vec<Feature>,
    mechanical: &mut Vec<Feature>,
    holes: &mut Vec<Hole>,
    covered: &mut BTreeMap<u32, &'static str>,
) -> Vec<Checked> {
    let mut walls = vec![];
    let mut seen = BTreeSet::new();
    for base in &g.faces {
        if base.side.is_none() || !seen.insert(base.face.id) {
            continue;
        }
        let w = Wall::new(g, base, group(g, base, &mut seen));
        let boundary = w.boundary(g);
        let rims = w.rims(g, &boundary);
        walls.push(Checked {
            wall: w,
            boundary,
            rims,
        });
    }
    turned::analyze(g, &walls, mechanical, holes, covered);
    for checked in &walls {
        let w = &checked.wall;
        let boundary = &checked.boundary;
        let mut evidence = json!({"faces":w.faces,"boundary_edges":boundary,"area":w.area});
        let mut cylinder = json!({
            "faces":w.faces, "radius":w.radius, "side":w.side, "axis":w.axis,
            "axis_point":w.centers[0], "axial_range":[0.,w.length], "centers":w.centers
        });
        if let Some(&kind) = w.faces.first().and_then(|f| covered.get(f))
            && w.faces.iter().all(|f| covered.get(f) == Some(&kind))
        {
            cylinder["classification"] = json!(kind);
            evidence["basis"] = json!("wall of a verified compound feature");
            basic.push(Feature::new(FeatureType::Cylinder, cylinder, evidence));
            continue;
        }
        match checked.ends(g) {
            Err(reason) => {
                evidence["uncertain_reason"] = json!(reason);
                cylinder["classification"] = json!("uncertain");
            }
            Ok(ends) => {
                let through = !ends[0].outer && !ends[1].outer;
                let one_cap = ends[0].outer != ends[1].outer;
                let hole = w.side == Side::Inner && (through || one_cap);
                let boss = w.side == Side::Outer && one_cap;
                evidence["support_faces"] = json!(ends.map(|e| e.face));
                evidence["outer_rims"] = json!(ends.map(|e| e.outer));
                if hole || boss {
                    // Direct a blind hole into the body and a boss away from it.
                    // Through holes have no intrinsic entry, so use a canonical axis.
                    let start = usize::from(ends[0].outer);
                    let end = 1 - start;
                    let axis = if start == 0 {
                        w.axis
                    } else {
                        w.axis.map(|x| -x)
                    };
                    let diameter = w.radius * 2.;
                    let mut data = json!({
                        "diameter":diameter, "axis":axis, "start":w.centers[start],
                        "end":w.centers[end], "faces":w.faces
                    });
                    evidence["basis"] = json!(
                        "complete coaxial wall, circular rims, planar loop roles and outward normals"
                    );
                    let kind = if hole {
                        let id = format!("hole/{}", holes.len() + 1);
                        data["id"] = json!(id);
                        data["kind"] = json!(if through { "through" } else { "blind" });
                        data["depth"] = json!(w.length);
                        data["entry_face"] = json!(ends[start].face);
                        data[if through { "exit_face" } else { "bottom_face" }] =
                            json!(ends[end].face);
                        holes.push(Hole {
                            wall_faces: w.faces.clone(),
                            entry: ends[start].face,
                            terminal: ends[end].face,
                            id,
                            diameter,
                            axis,
                            start: w.centers[start],
                            depth: w.length,
                            through,
                            recess: None,
                        });
                        FeatureType::Hole
                    } else {
                        data["height"] = json!(w.length);
                        data["support_face"] = json!(ends[start].face);
                        data["top_face"] = json!(ends[end].face);
                        FeatureType::Boss
                    };
                    cylinder["classification"] = json!(kind);
                    let mut feature = Feature::new(kind, data, evidence.clone());
                    if boss {
                        feature = feature.at(Site::new(
                            "boss",
                            w.centers[start],
                            axis,
                            w.length,
                            vec![diameter],
                            w.faces.iter().copied().collect(),
                        ));
                    }
                    mechanical.push(feature);
                } else {
                    cylinder["classification"] = json!("cylinder");
                }
            }
        }
        basic.push(Feature::new(FeatureType::Cylinder, cylinder, evidence));
    }
    walls
}
