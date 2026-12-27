//! Read-only, revision-scoped spatial evidence. Never infer functional intent
//! from a normal direction or use a trimmed surface centroid as an axis point.
use crate::{AnalysisMode, Engine, InterfaceQuery, Kernel, Query};
use fanshape_kernel::{Face, SurfaceKind, TopologyFace, geometry::Frame};
use fanshape_lang::Result;
use serde_json::{Value as Json, json};
use std::collections::BTreeMap;

// Sort the narrowest scalar candidates first, but always run the same exact
// filters and keep source face order for evidence and ambiguity diagnostics.
struct AnchorIndex<'a> {
    faces: &'a [Face],
    cylinders: Vec<usize>,
    planes: Vec<usize>,
    axis: usize,
    plane_guard: f64,
}
impl<'a> AnchorIndex<'a> {
    fn new(faces: &'a [Face]) -> Self {
        let mut planes = Vec::new();
        let mut cylinders = Vec::new();
        let mut lo = [1f64; 3];
        let mut hi = [-1f64; 3];
        let mut excess = 0f64;
        for (i, f) in faces.iter().enumerate() {
            match f.kind {
                SurfaceKind::Plane => {
                    planes.push(i);
                    for j in 0..3 {
                        lo[j] = lo[j].min(f.axis[j]);
                        hi[j] = hi[j].max(f.axis[j]);
                    }
                    excess = excess.max(fanshape_kernel::geometry::dot(f.axis, f.axis) - 1.);
                }
                SurfaceKind::Cylinder => cylinders.push(i),
                _ => (),
            }
        }
        let axis = (0..3)
            .max_by(|&i, &j| (hi[i] - lo[i]).total_cmp(&(hi[j] - lo[j])))
            .unwrap();
        planes.sort_unstable_by(|&a, &b| faces[a].axis[axis].total_cmp(&faces[b].axis[axis]));
        cylinders.sort_unstable_by(|&a, &b| faces[a].radius.total_cmp(&faces[b].radius));
        let plane_guard =
            (excess + fanshape_kernel::TOL.direction.powi(2) + 64. * f64::EPSILON).sqrt();
        Self {
            faces,
            cylinders,
            planes,
            axis,
            plane_guard,
        }
    }
    fn candidates(&self, f: &Face) -> Vec<&'a Face> {
        let (indices, value, margin) = if f.kind == SurfaceKind::Plane {
            let normal = fanshape_kernel::geometry::unit(f.axis).unwrap_or(f.axis);
            (&self.planes, normal[self.axis], self.plane_guard)
        } else {
            (
                &self.cylinders,
                f.radius,
                2. * fanshape_kernel::TOL.position(f.radius),
            )
        };
        let coordinate = |&i: &usize| {
            if f.kind == SurfaceKind::Plane {
                self.faces[i].axis[self.axis]
            } else {
                self.faces[i].radius
            }
        };
        let start = indices.partition_point(|i| coordinate(i) < value - margin);
        let end = indices.partition_point(|i| coordinate(i) <= value + margin);
        let mut subset = indices[start..end].to_vec();
        subset.sort_unstable();
        subset.into_iter().map(|i| &self.faces[i]).collect()
    }
}
fn matches<'a>(selector: &Json, faces: &[&'a Face]) -> Result<Vec<&'a Face>> {
    let Query::Faces(query) = Query::parse(selector.clone())? else {
        unreachable!("scene only generates face selectors")
    };
    query.match_iter(faces.iter().copied(), "scene/semantic_anchors")
}
fn candidate(face: &TopologyFace, index: &AnchorIndex<'_>, compact: bool) -> Result<Option<Json>> {
    let f = &face.face;
    let (kind, selector, limitation) = match f.kind {
        SurfaceKind::Plane => (
            "mounting_face",
            json!({"kind":"faces","type":"plane","normal":f.axis,"unique":false}),
            "planarity does not establish mounting intent; centroid may lie outside the trimmed face",
        ),
        SurfaceKind::Cylinder => (
            "cylindrical_axis",
            json!({"kind":"faces","type":"cylinder","axis":f.axis,"radius":f.radius,"unique":false}),
            "a cylinder may be a bore, boss, journal or partial wall; no fit or bearing-seat intent is inferred",
        ),
        _ => return Ok(None),
    };
    let matched = matches(&selector, &index.candidates(f))?;
    let origin = if f.kind == SurfaceKind::Plane {
        Some(f.centroid)
    } else {
        face.axis_point
    };
    let mut refined = selector.clone();
    let unique = matched.len() == 1;
    let mut discriminates = false;
    if !compact || !unique {
        for (key, value) in [
            ("x", json!(f.centroid[0])),
            ("y", json!(f.centroid[1])),
            ("z", json!(f.centroid[2])),
            ("area", json!(f.area)),
            ("wires", json!(f.wires)),
        ] {
            refined[key] = value;
        }
        // Always check the complete definition, never just this page or filter.
        let refined_matches = matches(&refined, &matched)?;
        discriminates = refined_matches.len() == 1 && refined_matches[0].id == f.id;
    }
    let mut out = json!({
        "kind":kind,"selector":selector,
        "resolution":{"status":if unique {"unique"} else {"ambiguous"},"count":matched.len()},
        "evidence":{"area_mm2":f.area,"centroid":f.centroid,"radius_mm":f.radius,"wires":f.wires},
    });
    if discriminates {
        refined["unique"] = json!(true);
        out["refined_selector"] = refined;
    }
    if let Some(origin) = origin {
        out["datum"] = json!(Frame::from_normal(origin, f.axis));
    }
    if compact {
        return Ok(Some(out));
    }
    let evidence: Vec<_> = matched
        .iter()
        .take(16)
        .map(|f| {
            json!({"face_id":f.id,"area_mm2":f.area,"centroid":f.centroid,
            "radius_mm":f.radius,"wires":f.wires})
        })
        .collect();
    out["space"] = json!("world");
    out["orientation_semantics"] = json!(if f.kind == SurfaceKind::Plane {
        "directed_outward_normal"
    } else {
        "unoriented_axis"
    });
    out["confidence"] = json!("candidate");
    out["intent_verified"] = json!(false);
    out["resolution"]["candidates"] = json!(evidence);
    out["resolution"]["candidates_truncated"] = json!(matched.len() > 16);
    out["resolution"]["next_action"] = json!(if unique {
        "re-query with unique=true before use"
    } else {
        "refine centroid x/y/z, area or wires; do not choose by face number"
    });
    out["evidence"]["face_id"] = json!(f.id);
    out["evidence"]["normal_or_axis"] = json!(f.axis);
    out["limitations"] = json!([
        limitation,
        "selectors are current geometric criteria, not persistent feature names; re-resolve after edits"
    ]);
    out["topology_scope"] = json!("current_revision");
    if let Some(origin) = origin {
        out["datum_basis"] =
            json!("normal_or_axis_with_generated_u_v; in-plane orientation is not design intent");
        if f.kind == SurfaceKind::Cylinder {
            out["evidence"]["axis_point"] = json!(origin);
        }
    }
    Ok(Some(out))
}

/// Only definition-space evidence can produce source expressions. Prefer a
/// general rule when already unique, to avoid unnecessarily pinning dimensions.
fn expression(name: &str, item: &Json) -> Option<String> {
    let selector = if item["resolution"]["count"] == 1 {
        &item["selector"]
    } else {
        item.get("refined_selector")?
    };
    let op = if selector["type"] == "plane" {
        "datum_plane"
    } else {
        "datum_axis"
    };
    let mut fields = vec![format!("type={}", selector["type"].as_str()?)];
    for key in ["normal", "axis", "radius", "x", "y", "z", "area", "wires"] {
        if let Some(value) = selector.get(key) {
            fields.push(format!("{key}={value}"));
        }
    }
    Some(format!("{op}({name},faces({}))", fields.join(",")))
}

impl<K: Kernel> Engine<K> {
    pub(super) fn interface_inspect(&self, request: InterfaceQuery) -> Result<Json> {
        let (offset, limit) = (request.offset, request.limit);
        let mode = request.mode.unwrap_or(AnalysisMode::Full);
        let compact = mode == AnalysisMode::Compact;
        let definition = request.definition.clone();
        let child = request.child.clone();
        let filter = request.filter()?;
        let part = self.definition_part(&definition, child.as_deref())?;
        let topology = part.analysis.topology(self.kernel.as_ref(), &part.solid)?;
        let faces: Vec<_> = topology.faces.iter().map(|f| f.face.clone()).collect();
        let selected: std::collections::BTreeSet<_> = filter
            .matching(&faces, "interfaces")?
            .into_iter()
            .filter(|f| matches!(f.kind, SurfaceKind::Plane | SurfaceKind::Cylinder))
            .map(|f| f.id)
            .collect();
        let total = selected.len();
        let candidates = topology
            .faces
            .iter()
            .filter(|f| selected.contains(&f.face.id));
        let mut entries = vec![];
        let index = AnchorIndex::new(&faces);
        for face in candidates.skip(offset).take(limit) {
            let Some(mut entry) = candidate(face, &index, compact)? else {
                continue;
            };
            entry["space"] = json!("part");
            entry["owner"] = json!(definition);
            if let Some(mut expr) = expression(&definition, &entry)
                && entry["datum"].is_object()
            {
                if let Some(child) = &child {
                    expr.pop();
                    expr.push_str(&format!(",child={})", json!(child)));
                    entry["child"] = json!(child);
                }
                entry["forge_script"] = json!(expr);
            }
            if compact {
                let fields = entry.as_object_mut().expect("candidate object");
                fields.remove("selector");
                fields.remove("refined_selector");
                entries.push(entry);
                continue;
            }
            // The world-space faces API deliberately rejects these scoped
            // records. Copying a selector alone cannot drop its provenance.
            for key in ["selector", "refined_selector"] {
                if let Some(rule) = entry.get_mut(key) {
                    rule["space"] = json!("part");
                    rule["owner"] = json!(definition);
                }
            }
            entry["resolution"]["next_action"] = if entry["forge_script"].is_string() {
                json!(
                    "verify intent and use forge_script as a let expression; re-selects on rebuild"
                )
            } else {
                json!("no unique executable rule; refine the definition or criteria")
            };
            entries.push(entry);
        }
        let end = offset + entries.len();
        Ok(json!({
            "schema":"fanshape.interfaces.v1", "mode":mode, "space":"part", "definition":definition,
            "count":entries.len(), "entries":entries, "total":total, "offset":offset, "limit":limit,
            "next_offset":(end<total).then_some(end),
            "limitations":[
                "definition coordinates, not world-space inspect selectors",
                "unique geometry is not persistent topology identity",
                "candidate only; generated u/v are not design intent; cylinder axes are unsigned",
                "resolution counts the broad rule before refinement across the entire definition"
            ]
        }))
    }

    pub(super) fn scoped_relationships(&self, part: Option<&str>) -> Vec<Json> {
        self.relationships()
            .into_iter()
            .filter(|r| {
                part.is_none_or(|p| {
                    r["endpoints"].as_array().unwrap().iter().any(|n| {
                        n.as_str().is_some_and(|s| {
                            crate::assets::matches(s, p) || crate::assets::matches(p, s)
                        })
                    })
                })
            })
            .collect()
    }
    pub(super) fn scene_inspect(&self, part: Option<&str>, names: &[String]) -> Result<Json> {
        // Match against faces of this definition, not the Cartesian product of the scene.
        let b = fanshape_lang::ResourceBudget::current();
        let work = names.iter().fold(0usize, |sum, n| {
            let faces = self.parts[n].solid.summary().faces as usize;
            sum.saturating_add(faces.saturating_mul(4096 + faces.saturating_mul(8)))
        });
        b.check("scene", "anchor evidence", work, b.bytes() / 4)?;
        let mut objects = BTreeMap::new();
        for name in names {
            let p = &self.parts[name];
            let s = p.solid.summary();
            let [min, max] = s.bbox;
            let center: [f64; 3] = std::array::from_fn(|i| (min[i] + max[i]) * 0.5);
            let instance = self
                .assembly
                .as_ref()
                .and_then(|scene| scene.instances.get(name));
            let leaf = &self.leaves[name];
            let frame = leaf.pose;
            let topology = leaf
                .local
                .analysis
                .topology(self.kernel.as_ref(), &leaf.local.solid)?;
            let faces = topology
                .faces
                .iter()
                .map(|f| {
                    let mut face = f.face.clone();
                    face.centroid = frame.transform(face.centroid);
                    face.axis = frame.direction(face.axis);
                    face
                })
                .collect::<Vec<_>>();
            let mut semantic_anchors = vec![];
            let index = AnchorIndex::new(&faces);
            for (f, face) in topology.faces.iter().zip(&faces) {
                // The selector only uses the face, its axis point and the full list
                // of face summaries. Do not clone boundary edge lists per copy.
                let world = TopologyFace {
                    face: face.clone(),
                    axis_point: f.axis_point.map(|p| frame.transform(p)),
                    side: f.side,
                    axial_range: f.axial_range,
                    loops: vec![],
                };
                if let Some(anchor) = candidate(&world, &index, false)? {
                    semantic_anchors.push(anchor);
                }
            }
            objects.insert(name.clone(), json!({
                "kind":if instance.is_some() || name.contains('/') {"instance"} else {"part"},
                "parent":name.rsplit_once('/').map_or("world",|(p,_)|p),"definition":leaf.definition,"source":leaf.source,
                "frame":frame,"frame_mapping":"object_to_world",
                "anchors":{
                    "origin":{"space":"world","point":frame.origin()},
                    "centroid":{"space":"world","point":s.centroid},
                    "bbox_center":{"space":"world","point":center},
                    "bbox_min":{"space":"world","point":min},
                    "bbox_max":{"space":"world","point":max},
                    "axis_x":{"space":"world","direction":frame.u()},
                    "axis_y":{"space":"world","direction":frame.v()},
                    "axis_z":{"space":"world","direction":frame.normal()}
                },
                "bbox_space":"world","summary":s,"semantic_anchors":semantic_anchors,
                "semantic":{"solid_count":s.solids,"face_count":s.faces,"edge_count":s.edges,
                    "volume_mm3":s.volume,"area_mm2":s.area}
            }));
        }
        let mut result = json!({
            "schema":"fanshape.scene.v1",
            "coordinate_system":{"units":"mm","angles":"deg","handedness":"right","up":"z"},
            "world":{"frame":crate::assets::identity(),"anchors":{
                "origin":{"space":"world","point":[0.,0.,0.]},
                "axis_x":{"space":"world","direction":[1.,0.,0.]},
                "axis_y":{"space":"world","direction":[0.,1.,0.]},
                "axis_z":{"space":"world","direction":[0.,0.,1.]}
            }},
            "objects":objects,"relationships":[],
            "source_datums":{
                "space":if self.datums.values().all(|d|d.resolved.target==crate::datum::Space::ConsumerDefined){"consumer_defined"}else{"per_entry"},
                "frame_mapping":"datum_to_consumer",
                "entries":self.datums
            },
            "source_graph":{"declarations":self.sources.nodes.len(),"edges":self.sources.edges.len(),"query":"dependencies"},
            "datum_warnings":self.datum_warnings,
            "limitations":["rigid group poses are composed into leaf world coordinates",
                "anchors are read-only geometric evidence, not ForgeScript persistent references",
                "axis-aligned bounding boxes are not principal axes",
                "check each space/owner; use datums with instance for solved world projection",
                "datum_align gives a placement seed, not a dynamic assembly constraint"]
        });
        if let Some(scene) = &self.assembly {
            let roots = crate::assets::selected_paths(names.iter().map(String::as_str));
            result["assembly"] = scene.inspect_subset(|n| roots.contains(n));
            result["relationships"] = json!(
                self.scoped_relationships(part.filter(|n| !scene.arrays.contains_key(*n)))
                    .into_iter()
                    .filter(|r| r["endpoints"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|p| roots.contains(p.as_str().unwrap())))
                    .collect::<Vec<_>>()
            );
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indistinguishable_patches_never_advertise_unique_refinement() {
        let face = Face {
            id: 1,
            kind: SurfaceKind::Plane,
            area: 10.,
            centroid: [0.; 3],
            axis: [0., 0., 1.],
            radius: 0.,
            wires: 1,
        };
        let mut other = face.clone();
        other.id = 2;
        let patch = TopologyFace {
            face: face.clone(),
            axis_point: None,
            side: None,
            axial_range: None,
            loops: vec![],
        };
        let faces = [face, other];
        for compact in [false, true] {
            let anchor = candidate(&patch, &AnchorIndex::new(&faces), compact)
                .unwrap()
                .unwrap();
            assert_eq!(anchor["resolution"]["status"], "ambiguous");
            assert_eq!(anchor["resolution"]["count"], 2);
            assert!(anchor.get("refined_selector").is_none());
            assert!(expression("plate", &anchor).is_none());
        }
    }
}
