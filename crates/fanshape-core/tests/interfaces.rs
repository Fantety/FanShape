//! Definition-local interfaces must re-select on the candidate B-Rep and never
//! depend on world-space selectors or the topology IDs of a previous revision.
use fanshape_core::{Engine, session::Session};
use fanshape_kernel::geometry::{cross, dot, norm, sub};
use fanshape_occt::OcctKernel;
use serde_json::{Value as Json, json};

fn engine() -> Engine<OcctKernel> {
    Engine::new(OcctKernel::new().unwrap())
}
fn inspect(e: &Engine<OcctKernel>, q: Json) -> Json {
    e.inspect(None, false, Some(&q)).unwrap()
}
fn xyz(v: &Json) -> [f64; 3] {
    serde_json::from_value(v.clone()).unwrap()
}
fn near(a: [f64; 3], b: [f64; 3]) {
    assert!(norm(sub(a, b)) < 1e-6, "{a:?} != {b:?}");
}
const SAMPLE: &str = include_str!("../../../examples/bound_interfaces.iforge");
#[test]
fn interface_bindings_follow_geometry_and_solved_pose_without_world_leakage() {
    let mut s = Session::new(engine());
    let r = s.call("eval", json!({"code":SAMPLE}));
    assert_eq!(r["valid"], true, "{r}");
    assert!(r.get("datum_warnings").is_none(), "{r}");
    for (h, d) in [(20, 10), (30, 12), (12, 6)] {
        let edit = s.call("eval", json!({"set":{"height":h,"bore_d":d}}));
        assert_eq!(edit["valid"], true, "{edit}");
        let q = json!({"query":{"kind":"datums","instance":"installed"}});
        let data = s.call("inspect", q.clone());
        let m = &data["entries"]["mounting"];
        assert_eq!(m["owner"], "housing");
        assert_eq!(m["binding"]["basis"], "explicit_u");
        near(xyz(&m["frame"]["origin"]), [0., 0., h as f64 / 2.]);
        near(xyz(&m["world_frame"]["origin"]), [30., 15., 60.]);
        let axis = &data["entries"]["bore"];
        assert_eq!(axis["binding"]["evidence"]["radius"], d as f64 / 2.);
        let mut cold = Session::new(engine());
        cold.call("eval", json!({"code":SAMPLE,"set":{"height":h,"bore_d":d}}));
        assert_eq!(cold.call("inspect", q)["entries"], data["entries"]);
    }
}
#[test]
fn definition_candidates_are_executable_after_oblique_placement_and_mirror() {
    let mut e = engine();
    let src = "part plate=box(40,30,10)|hole(d=4,at=[(-6,0),(6,0)])|mirror(axis=x)|rotate(axis=y,angle=35);instance tilted=place(plate,at=(100,55,5),axis=(1,2,3),angle=25)";
    e.rebuild(src.into()).unwrap();
    let q = json!({"kind":"interfaces","definition":"plate"});
    let data = inspect(&e, q.clone());
    assert_eq!(data["total"], 8);
    assert_eq!(data["space"], "part");
    let mut combined = src.to_string();
    let mut refined = 0;
    for (i, item) in data["entries"].as_array().unwrap().iter().enumerate() {
        assert_eq!(item["space"], "part");
        for key in ["selector", "refined_selector"] {
            let rule = &item[key];
            assert_eq!(rule["owner"], "plate");
            assert_eq!(rule["space"], "part");
            assert!(e.inspect(Some("tilted"), false, Some(rule)).is_err());
        }
        let script = item["forge_script"].as_str().unwrap();
        if item["kind"] == "cylindrical_axis" {
            assert_eq!(item["resolution"]["count"], 2);
            assert!(script.contains("wires="));
            refined += 1;
        }
        combined += &format!(";let interface{i}={script}");
    }
    assert_eq!(refined, 2);
    e.rebuild(combined).unwrap();
    let named = inspect(&e, json!("datums"));
    for (i, item) in data["entries"].as_array().unwrap().iter().enumerate() {
        let compiled = &named["entries"][format!("interface{i}")];
        assert_eq!(
            compiled["binding"]["evidence"]["id"],
            item["evidence"]["face_id"]
        );
        near(
            xyz(&compiled["frame"]["origin"]),
            xyz(&item["datum"]["origin"]),
        );
        near(
            xyz(&compiled["frame"]["normal"]),
            xyz(&item["datum"]["normal"]),
        );
    }
    let page = inspect(
        &e,
        json!({"kind":"interfaces","definition":"plate","offset":2,"limit":1}),
    );
    assert_eq!(page["entries"][0], data["entries"][2]);
    assert!(e.inspect(Some("tilted"), false, Some(&q)).is_err());
    assert!(
        e.inspect(
            None,
            false,
            Some(&json!({"kind":"interfaces","definition":"tilted"}))
        )
        .is_err()
    );
}
#[test]
fn ambiguous_missing_invalid_and_cyclic_sources_do_not_commit() {
    let mut s = Session::new(engine());
    let src = "param d=4;part p=box(60,30,10)|hole(d=4,at=(-10,0))|hole(d=6,at=(10,0));let axis=datum_axis(p,faces(axis=z,radius=d/2,unique=false))";
    let r = s.call("eval", json!({"code":src}));
    assert_eq!(r["valid"], true, "{r}");
    let q = json!({"query":"datums"});
    let before = s.call("inspect", q.clone());
    for (request, count) in [
        (json!({"set":{"d":8}}), 0),
        (json!({"code":src.replace("hole(d=6","hole(d=4")}), 2),
    ] {
        let failed = s.call("eval", request);
        assert_eq!(failed["error"]["code"], "E_SELECTION", "{failed}");
        assert_eq!(failed["state_changed"], false);
        assert_eq!(failed["error"]["selection"]["candidate_count"], count);
        let hint = failed["error"]["suggestion"].as_str().unwrap();
        assert!(hint.contains("kind=interfaces"));
        assert!(hint.contains(if count == 0 {
            "radius (not diameter)"
        } else {
            "centroid"
        }));
        if count == 2 {
            assert!(
                failed["error"]["selection"]["candidates"][0]
                    .as_str()
                    .unwrap()
                    .contains("centroid")
            );
        }
        assert_eq!(s.call("inspect", q.clone()), before);
    }
    let c=s.call("eval",json!({"code":"let face=datum_plane(p,faces(normal=z));let cap=datum_relative(face,offset=(0,0,3));part p=loft([section(rect(3,4),frame=face),section(rect(3,4),frame=cap)])"}));
    assert_eq!(c["error"]["code"], "E_DEPENDENCY");
    assert!(c["error"]["reason"].as_str().unwrap().contains(" -> "));
    for (op, code) in [
        ("datum_plane(p,faces(normal=z),u=z)", "E_DATUM"),
        ("datum_axis(p,faces(type=plane))", "E_TYPE"),
        ("datum_axis(inst,faces(axis=z))", "E_DEPENDENCY"),
        ("datum_plane(box(2,2,2),faces(normal=z))", "E_DEPENDENCY"),
        ("datum_plane(p,edges(axis=x))", "E_TYPE"),
    ] {
        let r = s.call(
            "eval",
            json!({"code":format!("part p=box(2,3,4);instance inst=place(p);let a={op}")}),
        );
        assert_eq!(r["error"]["code"], code, "{r}");
    }
    assert_eq!(s.call("inspect", q), before);
}
#[test]
fn analytic_axis_sign_partial_wall_blind_bore_and_joint_endpoints() {
    let mut e = engine();
    e.rebuild("part p=cyl(5,10)|cut(box(10,20,20,at=(5,0,0)));let a=datum_axis(p,faces(axis=(0,0,-1)));part b=box(20,20,10)|hole(d=4,depth=3);let s=datum_axis(b,faces(type=cylinder,axis=z));instance i=place(p);instance j=place(b);mate fix=ground(i);mate rail=prismatic(i,j,fa=a,fb=s,travel=3)".into()).unwrap();
    let data = inspect(&e, json!({"kind":"datums","instance":"j"}));
    let a = &data["entries"]["a"];
    near(xyz(&a["frame"]["normal"]), [0., 0., -1.]);
    let origin = xyz(&a["frame"]["origin"]);
    let normal = xyz(&a["frame"]["normal"]);
    assert!(norm(cross(origin, normal)) < 1e-7);
    assert!(
        norm(cross(
            sub(xyz(&a["binding"]["evidence"]["centroid"]), origin),
            normal
        )) > 1.
    );
    let world = &data["entries"]["s"]["world_frame"];
    assert!((dot(sub(xyz(&world["origin"]), origin), normal) - 3.).abs() < 1e-6);
}
#[test]
fn forward_references_drive_sketch_draft_loft_and_cached_parts() {
    let src = "param h=10
part child=extrude(s,3)
let s=sketch([pt(o,0,0)],[scircle(c,o,2)],[fix(o,0,0),radius(c,2)],frame=face)
part lofted=loft([section(rect(3,4),frame=face),section(rect(3,4),frame=cap)])
let cap=datum_relative(face,offset=(0,0,4))
let face=datum_plane(base,faces(normal=z))
part base=box(12,14,h)";
    let mut s = Session::new(engine());
    let r = s.call("eval", json!({"code":src}));
    assert_eq!(r["valid"], true, "{r}");
    assert!(
        r["datum_warnings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|w| w["code"] == "W_DATUM_OWNER_MISMATCH")
    );
    assert_eq!(s.call("eval", json!({"set":{"h":10}}))["parts"], json!({}));
    let edit = s.call("eval", json!({"set":{"h":18}}));
    near(xyz(&edit["parts"]["child"]["size"]), [4., 4., 3.]);
    let summary = s.call("inspect", json!({}));
    near(xyz(&summary["parts"]["child"]["centroid"]), [0., 0., 10.5]);
    near(xyz(&summary["parts"]["lofted"]["centroid"]), [0., 0., 11.]);
    let draft = s.call("inspect", json!({"query":{"kind":"sketch","name":"s"}}));
    assert_eq!(draft["ready"], true, "{draft}");
    near(xyz(&draft["points"]["o"]["definition"]), [0., 0., 9.]);
}

#[test]
fn moving_and_reorienting_a_source_rebinds_aliases_and_reports_direct_edges() {
    let source = "param tilt=15
param shift=7
let selector=faces(type=cylinder,axis=(sin(tilt),0,cos(tilt)))
let end=datum_relative(alias,offset=(0,0,2))
let alias=shaft
let shaft=datum_axis(pin,selector)
part pin=cyl(2,10)|rotate(y,tilt)|move(shift,0,0)";
    let mut s = Session::new(engine());
    let result = s.call("eval", json!({"code":source}));
    assert_eq!(result["valid"], true, "{result}");
    let q = json!({"query":"datums"});
    for (tilt, shift) in [(15_f64, 7.), (-35., -15.), (100., 11.)] {
        let edit = s.call("eval", json!({"set":{"tilt":tilt,"shift":shift}}));
        assert_eq!(edit["valid"], true, "{edit}");
        let data = s.call("inspect", q.clone());
        let frame = &data["entries"]["shaft"]["frame"];
        let t = tilt.to_radians();
        let n = [t.sin(), 0., t.cos()];
        near(xyz(&frame["normal"]), n);
        near(
            cross(n, sub(xyz(&frame["origin"]), [shift, 0., 0.])),
            [0.; 3],
        );
        assert_eq!(data["entries"]["alias"]["frame"], *frame);
        assert_eq!(data["entries"]["end"]["owner"], "pin");
        assert_eq!(data["entries"]["alias"]["alias_of"], "shaft");
        assert_eq!(
            data["entries"]["shaft"]["binding"]["basis"],
            "generated_u_not_design_intent"
        );
    }
    let graph = s.call(
        "inspect",
        json!({"query":{"kind":"dependencies","name":"shaft"}}),
    );
    for (kind, target) in [
        ("depends_on", "pin"),
        ("depends_on", "selector"),
        ("owned_by", "pin"),
    ] {
        assert!(
            graph["edges"]
                .as_array()
                .unwrap()
                .iter()
                .any(|edge| edge["kind"] == kind && edge["to"] == target),
            "{graph}"
        );
    }
}

#[test]
fn compact_discovery_filters_before_paging_without_hiding_ambiguity() {
    let mut e = engine();
    let src = "part panel=box(60,40,10)|hole(d=6,at=[(-13,0),(13,0)]);instance turned=place(panel,at=(30,20,10),axis=y,angle=90)";
    e.rebuild(src.into()).unwrap();
    let full = inspect(&e, json!({"kind":"interfaces","definition":"panel"}));
    assert_eq!(full["mode"], "full");
    let query = json!({"kind":"interfaces","definition":"panel","type":"cylinder","axis":[0,0,-1],"radius":3,"mode":"compact"});
    let pair = inspect(&e, query.clone());
    assert_eq!(pair["total"], 2);
    assert!(pair.to_string().len() * 4 < full.to_string().len());
    let mut page = query.clone();
    page["limit"] = json!(1);
    let first = inspect(&e, page.clone());
    assert_eq!(first["count"], 1);
    assert_eq!(first["next_offset"], 1);
    page["offset"] = first["next_offset"].clone();
    let second = inspect(&e, page);
    assert_eq!(second["total"], 2);
    assert!(second["next_offset"].is_null());
    assert_eq!(second["entries"][0], pair["entries"][1]);
    let mut narrow = query;
    narrow["x"] = json!(13);
    let right = inspect(&e, narrow);
    assert_eq!(right["total"], 1);
    let axis = &right["entries"][0];
    assert_eq!(axis["resolution"]["count"], 2);
    assert_eq!(axis["resolution"]["status"], "ambiguous");
    assert!(axis["resolution"].get("candidates").is_none());
    assert!(axis.get("selector").is_none());
    assert!(axis["evidence"].get("face_id").is_none());
    assert_eq!(axis["owner"], "panel");
    assert_eq!(axis["space"], "part");
    assert_eq!(axis["evidence"]["radius_mm"], 3.0);
    let expr = axis["forge_script"].as_str().unwrap();
    e.rebuild(format!("{src};let seat={expr}")).unwrap();
    let bound = inspect(&e, json!({"kind":"datums","name":"seat"}));
    let origin = xyz(&bound["entries"]["seat"]["frame"]["origin"]);
    near(origin, xyz(&axis["datum"]["origin"]));
    assert!((origin[0] - 13.).abs() < 1e-6);
    let plane = inspect(
        &e,
        json!({"kind":"interfaces","definition":"panel","type":"plane","normal":"z","wires":3,"mode":"compact"}),
    );
    assert_eq!(plane["total"], 1);
    near(xyz(&plane["entries"][0]["datum"]["origin"]), [0., 0., 5.]);
    assert_eq!(
        inspect(
            &e,
            json!({"kind":"interfaces","definition":"panel","type":"cylinder","axis":"x"})
        )["total"],
        0
    );
    for patch in [
        json!({"type":"cone"}),
        json!({"type":"plane","radius":2}),
        json!({"type":"cylinder","normal":"x"}),
        json!({"normal":"z","axis":"y"}),
        json!({"wires":0}),
        json!({"radius":-1}),
        json!({"area":0}),
        json!({"axis":[0,0,0]}),
        json!({"mode":"typo"}),
        json!({"unknown":true}),
    ] {
        let mut q = json!({"kind":"interfaces","definition":"panel"});
        q.as_object_mut()
            .unwrap()
            .extend(patch.as_object().unwrap().clone());
        assert!(e.inspect(None, false, Some(&q)).is_err(), "{q}");
    }
}

#[test]
fn sketch_projection_does_not_infer_ownership_from_equal_points_or_upstream_geometry() {
    let mut e = engine();
    let profile = "sketch([pt(o,0,0)],[scircle(c,o,2)],[fix(o,0,0),radius(c,2)])";
    let src=format!("let s={profile};let identical={profile};part base=extrude(s,3);let plane=datum_plane(base,faces(normal=z),u=x);
    let raised=sketch([pt(o,0,0)],[scircle(c,o,1)],[fix(o,0,0),radius(c,1)],frame=plane);
    part body=extrude(raised,2);instance a=place(base);instance b=place(body,at=(30,20,10));mate f=ground(a);mate g=ground(b)");
    e.rebuild(src).unwrap();
    let project = |name: &str, instance: &str| {
        inspect(&e, json!({"kind":"sketch","name":name,"instance":instance}))
    };
    for (name, instance) in [("identical", "a"), ("s", "b"), ("raised", "a")] {
        let r = project(name, instance);
        assert_eq!(r["projection"]["status"], "owner_mismatch");
        assert!(r["points"]["o"].get("solved_world").is_none());
    }
    let r = project("raised", "b");
    near(xyz(&r["points"]["o"]["solved_world"]), [30., 20., 13.]);
}
