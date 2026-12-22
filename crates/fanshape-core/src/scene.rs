//! Read-only, revision-scoped spatial evidence. Never infer functional intent
//! from a normal direction or use a trimmed surface centroid as an axis point.
use crate::{Engine, Kernel, Query, diagnostic::query_error};
use fanshape_kernel::{Face, SurfaceKind, TopologyFace, geometry::Frame};
use fanshape_lang::{Error, Result};
use serde_json::{Value as Json, json};
use std::collections::BTreeMap;

// Candidate matching is quadratic. Bound the entire selected scene rather than
// silently truncating evidence or reporting an uninspected object as empty.
const MAX_FACES: u64 = 1024;

fn matches<'a>(selector: &Json, faces: &'a [Face]) -> Result<Vec<&'a Face>> {
    let Query::Faces(query) = Query::parse(selector.clone())? else {
        unreachable!("scene only generates face selectors")
    };
    query.matching(faces, "scene/semantic_anchors")
}

fn candidate(face: &TopologyFace, faces: &[Face]) -> Result<Option<Json>> {
    let f = &face.face;
    let (kind, mut selector, limitation) = match f.kind {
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
    let matched = matches(&selector, faces)?;
    let evidence: Vec<_> = matched
        .iter()
        .map(|f| {
            json!({"face_id":f.id,"area_mm2":f.area,"centroid":f.centroid,
            "radius_mm":f.radius,"wires":f.wires})
        })
        .collect();
    let mut refined = selector.clone();
    for (key, value) in [
        ("x", json!(f.centroid[0])),
        ("y", json!(f.centroid[1])),
        ("z", json!(f.centroid[2])),
        ("area", json!(f.area)),
        ("wires", json!(f.wires)),
    ] {
        refined[key] = value;
    }
    // Only advertise unique=true after checking the actual common matcher.
    let refined_matches = matches(&refined, faces)?;
    let unique = matched.len() == 1;
    selector["unique"] = json!(false);
    let mut out = json!({
        "kind":kind,"space":"world","selector":selector,
        "orientation_semantics":if f.kind == SurfaceKind::Plane {"directed_outward_normal"} else {"unoriented_axis"},
        "confidence":"candidate","intent_verified":false,
        "resolution": {
            "status":if unique {"unique"} else {"ambiguous"},
            "count":matched.len(),"candidates":evidence,
            "next_action":if unique {"re-query with unique=true before use"}
                else {"refine centroid x/y/z, area or wires; do not choose by face number"}
        },
        "evidence":{"face_id":f.id,"area_mm2":f.area,"centroid":f.centroid,
            "normal_or_axis":f.axis,"radius_mm":f.radius,"wires":f.wires},
        "limitations":[limitation,"selectors are current geometric criteria, not persistent feature names; re-resolve after edits"],
        "topology_scope":"current_revision"
    });
    if refined_matches.len() == 1 && refined_matches[0].id == f.id {
        refined["unique"] = json!(true);
        out["refined_selector"] = refined;
    }
    let origin = if f.kind == SurfaceKind::Plane {
        Some(f.centroid)
    } else {
        face.axis_point
    };
    if let Some(origin) = origin {
        out["datum"] = json!(Frame::from_normal(origin, f.axis));
        out["datum_basis"] =
            json!("normal_or_axis_with_generated_u_v; in-plane orientation is not design intent");
        if f.kind == SurfaceKind::Cylinder {
            out["evidence"]["axis_point"] = json!(origin);
        }
    }
    Ok(Some(out))
}

impl<K: Kernel> Engine<K> {
    pub(super) fn scene_inspect(&self, part: Option<&str>) -> Result<Json> {
        let face_count: u64 = self
            .parts
            .iter()
            .filter(|(name, _)| part.is_none_or(|p| p == *name))
            .map(|(_, p)| u64::from(p.solid.summary().faces))
            .sum();
        if face_count > MAX_FACES {
            return Err(Error::new("E_BUDGET", "scene candidate budget: 1024 faces")
                .with_suggestion("focus one instance or part using part; inspect features/adjacency in pages for larger solids"));
        }
        let identity = Frame::new([0.; 3], [1., 0., 0.], [0., 1., 0.]).expect("identity frame");
        let mut objects = BTreeMap::new();
        for (name, p) in &self.parts {
            if part.is_some_and(|selected| selected != name) {
                continue;
            }
            let s = p.solid.summary();
            let [min, max] = s.bbox;
            let center: [f64; 3] = std::array::from_fn(|i| (min[i] + max[i]) * 0.5);
            let instance = self
                .assembly
                .as_ref()
                .and_then(|scene| scene.instances.get(name));
            let frame = instance.map_or(identity, |i| i.pose);
            let topology = self.kernel.topology(p.solid.shape()).map_err(query_error)?;
            let faces: Vec<_> = topology.faces.iter().map(|f| f.face.clone()).collect();
            let mut semantic_anchors = Vec::new();
            for face in &topology.faces {
                if let Some(anchor) = candidate(face, &faces)? {
                    semantic_anchors.push(anchor);
                }
            }
            objects.insert(name.clone(), json!({
                "kind":if instance.is_some() {"instance"} else {"part"},
                "parent":"world", "definition":instance.map_or(name.as_str(), |i| i.definition.as_str()),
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
            "world":{"frame":identity,"anchors":{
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
            "limitations":["source-named parts and instances only; nested subassemblies are not supported",
                "anchors are read-only geometric evidence, not ForgeScript persistent references",
                "axis-aligned bounding boxes are not principal axes",
                "check each space/owner; use datums with instance for solved world projection",
                "datum_align gives a placement seed, not a dynamic assembly constraint"]
        });
        if let Some(scene) = &self.assembly {
            result["assembly"] = scene.inspect(part);
            result["relationships"] = scene.relationships(part);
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
        let anchor = candidate(&patch, &[face, other]).unwrap().unwrap();
        assert_eq!(anchor["resolution"]["status"], "ambiguous");
        assert_eq!(anchor["resolution"]["count"], 2);
        assert!(anchor.get("refined_selector").is_none());
    }
}
