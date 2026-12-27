//! Structural evidence belongs to one immutable, validated, world-space solid.
mod holes;
mod layout;
mod repeats;
mod symmetry;
mod wall;
use super::*;
use crate::{AnalysisMode, RelationType as Kind};
use fanshape_kernel::{CurveKind, Isometry, ShapeSummary};
pub(super) use wall::Samples;

// Budget applies to candidates before geometric verification, including failed ones.
pub(super) struct Budget(usize);
impl Default for Budget {
    fn default() -> Self {
        Self(2_000_000)
    }
}
impl Budget {
    pub(super) fn spend(&mut self, n: usize) -> Result<()> {
        self.0 = self
            .0
            .checked_sub(n)
            .ok_or_else(|| Error::new("E_BUDGET", "structure candidate comparison limit"))?;
        Ok(())
    }
}
#[derive(Clone)]
pub(super) struct Site {
    label: &'static str,
    point: Point3,
    axis: Vector3,
    depth: f64,
    dimensions: Vec<f64>,
    faces: Vec<u32>,
}
impl Site {
    pub(super) fn new(
        label: &'static str,
        point: Point3,
        axis: Vector3,
        depth: f64,
        dimensions: Vec<f64>,
        faces: Vec<u32>,
    ) -> Self {
        Self {
            label,
            point,
            axis,
            depth,
            dimensions,
            faces,
        }
    }
}
// A ring can have as many mirror planes as members. Keep one shared ID
// table and compact permutations; only materialize the requested JSON page.
struct Permutation {
    ids: std::sync::Arc<[String]>,
    targets: Vec<u32>,
}
struct Relation {
    permutation: Option<Permutation>,
    id: String,
    kind: Kind,
    compact: Json,
    members: Json,
    evidence: Json,
    check: Option<usize>,
}
impl Relation {
    fn render(&self, detail: bool, summary: bool, checks: &BTreeMap<usize, &Check>) -> Json {
        let mut v = self.compact.clone();
        if !summary {
            v["members"] = match &self.permutation {
                Some(p) => json!(p.ids.as_ref()),
                None => self.members.clone(),
            };
        }
        if detail {
            v["evidence"] = self.evidence.clone();
            if let Some(p) = &self.permutation {
                v["evidence"]["mapping"] = Json::Array(
                    p.ids
                        .iter()
                        .zip(&p.targets)
                        .map(|(id, &j)| json!([id, p.ids[j as usize]]))
                        .collect(),
                );
            }
        }
        if let Some(i) = self.check {
            let c = checks.get(&i);
            v["solid_check"] = json!(c.map_or("unchecked", |r| r.status));
            if let Some(reason) = c.and_then(|r| r.reason.as_ref()) {
                v["solid_reason"] = json!(reason);
            }
        }
        v
    }
}
struct Check {
    status: &'static str,
    reason: Option<String>,
}
#[derive(Default)]
pub(super) struct Graph {
    rows: Vec<Relation>,
    datums: Vec<Json>,
    pub(super) candidates: Vec<Json>,
    pub(super) limitations: Vec<Json>,
    // A compound hole may already encode a complete coaxial profile. Fold
    // such axes only in summaries, never in the paged physical evidence.
    pub(super) bore_axes: BTreeMap<String, (String, String)>,
    folded: BTreeSet<String>,
    counts: BTreeMap<Kind, usize>,
    transforms: Vec<Isometry>,
    body_seeds: Vec<(usize, Json)>,
    bbox: [Point3; 2],
    checks: Vec<OnceCell<Check>>,
    symmetry_budget: Budget,
    incomplete: bool,
}
impl Graph {
    pub(super) fn add(
        &mut self,
        kind: Kind,
        mut compact: Json,
        members: Json,
        evidence: Json,
    ) -> String {
        let n = self.counts.entry(kind).or_default();
        *n += 1;
        let id = format!("{}/{}", json!(kind).as_str().unwrap(), n);
        compact["id"] = json!(id);
        compact["type"] = json!(kind);
        if compact.get("status").is_none() {
            compact["status"] = json!("verified");
        }
        self.rows.push(Relation {
            permutation: None,
            id: id.clone(),
            kind,
            compact,
            members,
            evidence,
            check: None,
        });
        id
    }
    pub(super) fn datum(&mut self, frame: Frame, source: &str) -> String {
        let id = format!("datum/{}", self.datums.len() + 1);
        let mut item = json!(frame);
        item["id"] = json!(id);
        item["source"] = json!(source);
        self.datums.push(item);
        id
    }
    pub(super) fn candidate(&mut self, kind: &str, relation: &str, basis: &str) {
        self.candidates.push(json!({
            "kind":kind, "status":"candidate", "relation":relation,
            "basis":basis, "confirm":"purpose, fit and clearance",
        }));
    }
    fn build<K: Kernel>(
        k: &K,
        solid: &ValidatedSolid<K::Shape>,
        g: &Topology,
        f: &FeatureFacts,
        scope: Option<Kind>,
    ) -> Result<Self> {
        let mut graph = Self {
            bbox: solid.summary().bbox,
            ..Self::default()
        };
        // Preserve primary support frames even on otherwise featureless parts.
        let mut planes: Vec<_> = g
            .faces
            .iter()
            .map(|f| &f.face)
            .filter(|f| f.kind == SurfaceKind::Plane)
            .collect();
        planes.sort_by(|a, b| b.area.total_cmp(&a.area));
        for face in planes.into_iter().take(2) {
            if let Some(frame) = Frame::from_normal(face.centroid, face.axis) {
                graph.datum(frame, "planar_area_centroid");
                let datum = graph.datums.last_mut().unwrap();
                datum["face"] = json!(face.id);
                datum["area"] = json!(face.area);
            }
        }
        let axes = cylinders::axes::analyze(&mut graph, g, f)?;
        if scope != Some(Kind::Coaxial) {
            holes::analyze(&mut graph, g, f, &axes)?;
        }
        if !matches!(scope, Some(Kind::HoleSystem | Kind::Coaxial)) {
            let _timer = crate::performance::span("repetition_analysis_ms");
            repeats::analyze(&mut graph, g, f, k, solid.shape())?;
            symmetry::solid_seeds(&mut graph, g, solid.summary(), &axes)?;
        }
        graph
            .checks
            .resize_with(graph.transforms.len(), OnceCell::new);
        Ok(graph)
    }
    fn checks<K: Kernel>(
        &self,
        k: &K,
        s: &K::Shape,
        full: bool,
        id: Option<&str>,
    ) -> BTreeMap<usize, &Check> {
        if !full {
            return BTreeMap::new();
        }
        let selected = id.and_then(|id| {
            self.rows
                .iter()
                .find(|r| r.id == id)
                .and_then(|r| r.check)
                .or_else(|| {
                    self.body_seeds
                        .iter()
                        .find(|(i, _)| id == format!("symmetry/solid/{}", i + 1))
                        .map(|(i, _)| *i)
                })
        });
        // Targeted queries should not have to repeat the first 32 checks or
        // stay unchecked forever when their transform falls outside that set.
        let targets = (0..self.transforms.len())
            .filter(|i| id.is_none() || Some(*i) == selected)
            .take(32)
            .collect::<Vec<_>>();
        let missing = targets
            .iter()
            .copied()
            .filter(|&i| self.checks[i].get().is_none())
            .collect::<Vec<_>>();
        let transforms = missing
            .iter()
            .map(|&i| self.transforms[i])
            .collect::<Vec<_>>();
        for (i, result) in missing.into_iter().zip(k.symmetry_checks(s, &transforms)) {
            self.checks[i].get_or_init(|| match result {
                Ok(true) => Check {
                    status: "verified",
                    reason: None,
                },
                Ok(false) => Check {
                    status: "rejected",
                    reason: Some("residual material in directed differences".into()),
                },
                Err(e) => Check {
                    status: "uncertain",
                    reason: Some(e.to_string()),
                },
            });
        }
        targets
            .into_iter()
            .map(|i| (i, self.checks[i].get().unwrap()))
            .collect()
    }
}

pub(super) fn wall_only(q: &Query) -> bool {
    match q {
        Query::Thickness { .. }
        | Query::Relations {
            filter: Some(Kind::Thickness),
            ..
        } => true,
        Query::Relations {
            filter: None,
            id: Some(id),
            ..
        } => id.starts_with("thickness/"),
        _ => false,
    }
}

pub(super) fn query<K: Kernel>(
    cache: &Cache,
    k: &K,
    solid: &ValidatedSolid<K::Shape>,
    g: &Topology,
    q: Query,
    path: &str,
) -> Result<Json> {
    let (mode, filter, by_id) = match &q {
        Query::Thickness {
            face,
            point,
            samples,
        } => return wall::direct(cache, k, solid, g, path, (*face, *point, *samples)),
        Query::Structure { mode } => (*mode, None, None),
        Query::Relations {
            mode, filter, id, ..
        } => (*mode, *filter, id.as_deref()),
        _ => return Err(invalid("expected structure, relations or thickness")),
    };
    let full = mode == AnalysisMode::Full;
    let only_wall = wall_only(&q);
    let want_wall = only_wall || (full && filter.is_none() && by_id.is_none());
    let samples = if want_wall {
        Some(wall::defaults(cache, k, solid, g)?)
    } else {
        None
    };
    let empty = Graph::default();
    let graph = if only_wall {
        &empty
    } else {
        let slot = match filter {
            Some(Kind::Coaxial) => &cache.axes,
            Some(Kind::HoleSystem) => &cache.holes,
            _ => &cache.structure,
        };
        if slot.get().is_none() {
            let _ = slot.set(Graph::build(
                k,
                solid,
                g,
                cache.features.get().unwrap(),
                filter,
            )?);
        }
        slot.get().unwrap()
    };
    let checks = graph.checks(
        k,
        solid.shape(),
        full && filter.is_none_or(|f| f == Kind::Symmetry)
            && by_id.is_none_or(|id| id.starts_with("symmetry/")),
        by_id,
    );
    let mut limitations = graph.limitations.clone();
    let mut partial = graph.incomplete;
    if by_id.is_none() && !checks.is_empty() && checks.len() < graph.transforms.len() {
        partial = true;
        limitations.push(json!({"reason":"solid symmetry budget","unchecked":graph.transforms.len()-checks.len()}));
    }
    for (i, c) in checks.iter().filter(|(_, c)| c.status == "uncertain") {
        partial = true;
        limitations.push(json!({"transform":i+1,"reason":c.reason}));
    }
    let mut body = vec![];
    for (i, v) in &graph.body_seeds {
        if checks.get(i).is_some_and(|c| c.status == "verified") {
            let mut v = v.clone();
            let id = format!("symmetry/solid/{}", i + 1);
            v["id"] = json!(id);
            v["scope"] = json!("solid");
            v["status"] = json!("verified");
            v["type"] = json!("symmetry");
            body.push(Relation {
                permutation: None,
                id,
                kind: Kind::Symmetry,
                compact: v,
                members: json!([]),
                check: Some(*i),
                evidence:json!({"basis":"empty B-Rep differences in both directions","transform":graph.transforms[*i]}),
            });
        }
    }
    if let Some(s) = samples
        && (s.failed > 0 || s.uncovered > 0)
    {
        partial = true;
        limitations.push(json!({"reason":"incomplete wall sampling","failed":s.failed,"unmeasured_faces":s.uncovered}));
    }
    let rows = graph.rows.iter().chain(&body);
    let mut out = if let Query::Relations {
        detail,
        unique,
        offset,
        limit,
        ..
    } = q
    {
        let rows: Vec<_> = rows
            .chain(samples.into_iter().flat_map(|s| &s.rows))
            .filter(|r| filter.is_none_or(|f| f == r.kind) && by_id.is_none_or(|id| r.id == id))
            .collect();
        if unique && rows.len() != 1 {
            return Err(Error::selection(
                &format!("{path}/relations"),
                rows.len(),
                rows.iter().map(|r| r.id.clone()),
                "inspect relations without unique; filter by type or id",
            ));
        }
        let mut v = page(rows.len(), offset, limit);
        if let Some(s) = samples {
            v["thickness_summary"] = s.summary.clone();
        }
        if rows
            .iter()
            .any(|r| matches!(r.kind, Kind::HoleSystem | Kind::Coaxial))
        {
            let datums = rows
                .iter()
                .skip(offset)
                .take(limit)
                .filter_map(|r| r.compact.get("datum"))
                .collect::<Vec<_>>();
            v["datums"] = json!(
                graph
                    .datums
                    .iter()
                    .filter(|d| datums.contains(&&d["id"]))
                    .collect::<Vec<_>>()
            );
        }
        v["relations"] = Json::Array(
            rows.iter()
                .skip(offset)
                .take(limit)
                .map(|r| r.render(detail, false, &checks))
                .collect(),
        );
        v
    } else {
        let list = |kind| {
            rows.clone()
                .filter(|r| r.kind == kind && !graph.folded.contains(&r.id))
                .map(|r| r.render(false, true, &checks))
                .collect::<Vec<_>>()
        };
        if !full {
            limitations.push(
                json!({"unchecked":["solid_symmetry","thickness"],"suggestion":"use mode=full"}),
            );
        }
        let visible = |id: &Json| !id.as_str().is_some_and(|s| graph.folded.contains(s));
        json!({
            "datums":graph.datums.iter().filter(|d|visible(&d["id"])).collect::<Vec<_>>(),
            "coaxial":list(Kind::Coaxial),
            "coaxial_count":graph.counts.get(&Kind::Coaxial).copied().unwrap_or_default(),
            "hole_systems":list(Kind::HoleSystem), "hole_count":cache.features.get().unwrap().holes.len(),
            "symmetries":list(Kind::Symmetry), "repetitions":list(Kind::Repetition),
            "candidates":graph.candidates.iter().filter(|c|visible(&c["relation"])).collect::<Vec<_>>(),
            "thickness":samples.map_or_else(||json!({"status":"unchecked"}),|s|s.summary.clone()),
        })
    };
    out["mode"] = json!(mode);
    out["partial"] = json!(partial);
    out["units"] = json!("mm");
    out["limitations"] = json!(limitations);
    Ok(out)
}
