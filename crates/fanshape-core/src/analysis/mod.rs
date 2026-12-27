//! Read-only geometry facts. A cache lives exactly as long as an immutable part;
//! neither the graph nor its IDs participate in rebuilds, snapshots or replay.
mod cylinders;
mod patterns;
mod prisms;
mod structure;
use crate::{FeatureType, Query, ValidatedSolid, diagnostic::query_error};
use fanshape_kernel::{Kernel, Point3, Side, SurfaceKind, TOL, Topology, Vector3, geometry::*};
use fanshape_lang::{Error, Result, invalid};
use serde_json::{Value as Json, json};
use std::{
    cell::OnceCell,
    collections::{BTreeMap, BTreeSet},
};
use structure::Site;

#[derive(Default)]
pub(crate) struct Cache {
    graph: OnceCell<Topology>,
    features: OnceCell<FeatureFacts>,
    structure: OnceCell<structure::Graph>,
    axes: OnceCell<structure::Graph>,
    holes: OnceCell<structure::Graph>,
    samples: OnceCell<structure::Samples>,
}
impl Cache {
    pub(crate) fn topology<K: Kernel>(
        &self,
        k: &K,
        solid: &ValidatedSolid<K::Shape>,
    ) -> Result<&Topology> {
        if self.graph.get().is_none() {
            let _timer = crate::performance::span("topology_ms");
            crate::performance::add("topology_queries", 1.);
            let graph = k.topology(solid.shape()).map_err(query_error)?;
            let _ = self.graph.set(graph);
        }
        Ok(self.graph.get().unwrap())
    }
    pub fn query<K: Kernel>(
        &self,
        k: &K,
        solid: &ValidatedSolid<K::Shape>,
        q: Query,
        path: &str,
    ) -> Result<Json> {
        let summary = solid.summary();
        if summary.faces > 16384 || summary.edges > 32768 {
            return Err(Error::new(
                "E_BUDGET",
                "inspection limit: 16384 faces or 32768 edges",
            ));
        }
        let graph = self.topology(k, solid)?;
        if !matches!(q, Query::Adjacency { .. })
            && !structure::wall_only(&q)
            && self.features.get().is_none()
        {
            let _timer = crate::performance::span("recognition_ms");
            crate::performance::add("recognitions", 1.);
            let _ = self.features.set(recognize(graph)?);
        }
        let mut report = match q {
            Query::Adjacency {
                face,
                offset,
                limit,
            } => adjacency(graph, path, face, offset, limit)?,
            Query::Features {
                filter,
                subtype,
                detail,
                unique,
                offset,
                limit,
            } => features(
                &self.features.get().unwrap().items,
                path,
                (filter, subtype.as_deref()),
                detail,
                unique,
                offset,
                limit,
            )?,
            _ => structure::query(self, k, solid, graph, q, path)?,
        };
        report["size"] = json!(summary.size);
        Ok(report)
    }
}

fn page(total: usize, offset: usize, limit: usize) -> Json {
    let end = offset.saturating_add(limit).min(total);
    json!({"total":total,"offset":offset,"count":end.saturating_sub(offset),"next_offset":(end<total).then_some(end)})
}
fn adjacency(
    g: &Topology,
    path: &str,
    face: Option<u32>,
    offset: usize,
    limit: usize,
) -> Result<Json> {
    let all = match face {
        Some(id) if id == 0 || id as usize > g.faces.len() => {
            return Err(Error::selection(
                &format!("{path}/face/{id}"),
                0,
                std::iter::empty(),
                "inspect faces in the same part or member and revision",
            ));
        }
        Some(id) => std::slice::from_ref(g.face(id)),
        None => &g.faces[..],
    };
    let mut out = page(all.len(), offset, limit);
    let mut rows = vec![];
    let mut edges = BTreeSet::new();
    for f in all.iter().skip(offset).take(limit) {
        let mut neighbors: BTreeMap<u32, Vec<Json>> = BTreeMap::new();
        for id in f.edge_ids() {
            edges.insert(id);
            let e = g.edge(id);
            if e.seam || e.degenerate {
                continue;
            }
            for &other in &e.faces {
                if other != f.face.id {
                    neighbors
                        .entry(other)
                        .or_default()
                        .push(json!({"id":id,"relation":e.relation}));
                }
            }
        }
        let mut row = json!(f);
        let direct = neighbors.into_iter().map(
            |(other, shared)| json!({"face":other,"kind":g.face(other).face.kind,"edges":shared}),
        );
        row["neighbors"] = Json::Array(direct.collect());
        rows.push(row);
    }
    out["adjacency"] = Json::Array(rows);
    out["edges"] = Json::Array(edges.into_iter().map(|id| json!(g.edge(id))).collect());
    Ok(out)
}

struct FeatureFacts {
    items: Vec<Feature>,
    holes: Vec<Hole>,
    walls: Vec<cylinders::Checked>,
}
struct Feature {
    site: Option<Site>,
    kind: FeatureType,
    data: Json,
    evidence: Json,
}
impl Feature {
    fn at(mut self, site: Site) -> Self {
        self.site = Some(site);
        self
    }
    fn new(kind: FeatureType, mut data: Json, evidence: Json) -> Self {
        data["type"] = json!(kind);
        Self {
            site: None,
            kind,
            data,
            evidence,
        }
    }
}
#[derive(Clone, Copy)]
struct Recess {
    kind: &'static str,
    diameter: f64,
    depth: f64,
    angle: Option<f64>,
}
impl Recess {
    fn describe(self, data: &mut Json) {
        data["recess_diameter"] = json!(self.diameter);
        data["recess_depth"] = json!(self.depth);
        if let Some(angle) = self.angle {
            data["angle_deg"] = json!(angle);
        }
    }
}
#[derive(Clone)]
struct Hole {
    wall_faces: BTreeSet<u32>,
    entry: u32,
    terminal: u32,
    id: String,
    diameter: f64,
    axis: Vector3,
    start: Point3,
    depth: f64,
    through: bool,
    recess: Option<Recess>,
}
impl Hole {
    fn termination(&self) -> &'static str {
        if self.through { "through" } else { "blind" }
    }
    fn describe(&self, data: &mut Json, key: &str) {
        data[key] = json!(self.recess.map_or(self.termination(), |r| r.kind));
        if let Some(r) = self.recess {
            data["termination"] = json!(self.termination());
            data["straight_depth"] = json!(self.depth - r.depth);
            r.describe(data);
        }
    }
}
fn near(a: Point3, b: Point3) -> bool {
    norm(sub(a, b)) <= TOL.position(norm(a).max(norm(b)))
}
fn area_matches(measured: f64, expected: f64) -> bool {
    expected > TOL.area && (measured - expected).abs() <= TOL.area + TOL.relative * expected
}
fn opposite(axis: Vector3) -> Vector3 {
    axis.map(|v| -v)
}
fn other(g: &Topology, edge: u32, face: u32) -> Option<u32> {
    let e = g.edge(edge);
    if e.seam || e.degenerate {
        return None;
    }
    match e.faces.as_slice() {
        [a, b] if *a == face => Some(*b),
        [a, b] if *b == face => Some(*a),
        _ => None,
    }
}

fn recognize(g: &Topology) -> Result<FeatureFacts> {
    let mut basic = vec![];
    let mut mechanical = vec![];
    let mut holes = vec![];
    for f in &g.faces {
        if f.face.kind == SurfaceKind::Plane {
            let p = &f.face;
            let datum = Frame::from_normal(p.centroid, p.axis)
                .ok_or_else(|| Error::new("E_MEASUREMENT", "invalid planar datum"))?;
            basic.push(Feature::new(
                FeatureType::Plane,
                json!({"face":p.id,"area":p.area,"datum":datum,"wires":p.wires}),
                json!({"loops":f.loops,"basis":"area centroid and outward normal"}),
            ));
        }
    }
    let mut covered = BTreeMap::new();
    prisms::analyze(g, &mut mechanical, &mut covered);
    let walls = cylinders::analyze(g, &mut basic, &mut mechanical, &mut holes, &mut covered);
    // The most useful information must be available on page one even for a
    // large pattern; raw planar and cylindrical surfaces follow it.
    let mut result = patterns::find(&holes)?;
    result.extend(mechanical);
    result.extend(basic);
    for (i, item) in result.iter_mut().enumerate() {
        if item.data.get("id").is_none() {
            item.data["id"] = json!(format!("feature/{}", i + 1));
        }
    }
    Ok(FeatureFacts {
        items: result,
        holes,
        walls,
    })
}
fn features(
    items: &[Feature],
    path: &str,
    (filter, subtype): (Option<FeatureType>, Option<&str>),
    detail: bool,
    unique: bool,
    offset: usize,
    limit: usize,
) -> Result<Json> {
    let mut counts =
        json!({"hole":0,"boss":0,"pattern":0,"slot":0,"pocket":0,"step":0,"plane":0,"cylinder":0});
    let mut selected = vec![];
    for f in items {
        let key = f.data["type"].as_str().unwrap();
        counts[key] = json!(counts[key].as_u64().unwrap() + 1);
        if filter.is_none_or(|kind| kind == f.kind) && subtype.is_none_or(|s| f.data["kind"] == s) {
            selected.push(f);
        }
    }
    if unique && selected.len() != 1 {
        return Err(Error::selection(
            &format!("{path}/features"),
            selected.len(),
            selected
                .iter()
                .map(|f| f.data["id"].as_str().unwrap().into()),
            "inspect features without unique; filter by type and subtype, use detail or adjacency to disambiguate",
        ));
    }
    let mut out = page(selected.len(), offset, limit);
    out["counts"] = counts;
    out["features"] = Json::Array(
        selected
            .into_iter()
            .skip(offset)
            .take(limit)
            .map(|f| {
                let mut data = f.data.clone();
                if detail {
                    data["evidence"] = f.evidence.clone();
                }
                data
            })
            .collect(),
    );
    Ok(out)
}
