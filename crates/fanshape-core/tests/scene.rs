use fanshape_core::{Engine, session::Session};
use fanshape_kernel::geometry::{cross, norm, sub};
use fanshape_occt::OcctKernel;
use serde_json::{Value as Json, json};

fn engine() -> Engine<OcctKernel> {
    Engine::new(OcctKernel::new().unwrap())
}
fn scene(e: &Engine<OcctKernel>, part: Option<&str>) -> Json {
    e.inspect(part, false, Some(&json!({"kind":"scene"})))
        .unwrap()
}
fn xyz(value: &Json) -> [f64; 3] {
    serde_json::from_value(value.clone()).unwrap()
}
fn verify_selectors(e: &Engine<OcctKernel>, name: &str, object: &Json) {
    for anchor in object["semantic_anchors"].as_array().unwrap() {
        let response = e
            .inspect(Some(name), false, Some(&anchor["selector"]))
            .unwrap();
        assert_eq!(response["count"], anchor["resolution"]["count"]);
        assert_eq!(anchor["intent_verified"], false);
        assert_eq!(anchor["confidence"], "candidate");
        assert!(
            response["faces"]
                .as_array()
                .unwrap()
                .iter()
                .any(|f| f["id"] == anchor["evidence"]["face_id"])
        );
        if let Some(selector) = anchor.get("refined_selector") {
            let selected = e.inspect(Some(name), false, Some(selector)).unwrap();
            assert_eq!(selected["count"], 1);
            assert_eq!(selected["faces"][0]["id"], anchor["evidence"]["face_id"]);
        }
    }
}

#[test]
fn oblique_candidates_round_trip_through_real_face_queries() {
    let mut e = engine();
    e.rebuild("part stock=box(30,20,10)|hole(d=4,at=[(-7,0),(7,0)]); instance p=place(stock,at=(13,24,35),axis=(1,2,3),angle=37)".into()).unwrap();
    let result = scene(&e, Some("p"));
    let p = &result["objects"]["p"];
    assert_eq!(p["frame"]["origin"], json!([13., 24., 35.]));
    assert_eq!(p["definition"], "stock");
    assert_eq!(p["frame_mapping"], "object_to_world");
    assert_eq!(
        p["semantic_anchors"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|a| a["kind"] == "mounting_face")
            .count(),
        6
    );
    verify_selectors(&e, "p", p);
    let cylinders: Vec<_> = p["semantic_anchors"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|a| a["kind"] == "cylindrical_axis")
        .collect();
    assert_eq!(cylinders.len(), 2);
    for a in cylinders {
        assert_eq!(a["resolution"]["status"], "ambiguous");
        assert_eq!(a["resolution"]["count"], 2);
        assert!(a["refined_selector"].is_object());
        let mut ambiguous = a["selector"].clone();
        ambiguous["unique"] = json!(true);
        let err = e.inspect(Some("p"), false, Some(&ambiguous)).unwrap_err();
        assert_eq!(err.code, "E_SELECTION");
    }
    assert!(
        e.inspect(Some("stock"), false, Some(&json!({"kind":"scene"})))
            .is_err()
    );
    assert!(
        e.inspect(None, true, Some(&json!({"kind":"scene"})))
            .is_err()
    );
}

#[test]
fn partial_cylinder_uses_analytic_axis_not_surface_centroid() {
    let mut e = engine();
    e.rebuild("part p=cyl(5,10)|cut(box(10,20,20,at=(5,0,0)))".into())
        .unwrap();
    let result = scene(&e, None);
    let p = &result["objects"]["p"];
    verify_selectors(&e, "p", p);
    let a = p["semantic_anchors"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["kind"] == "cylindrical_axis")
        .unwrap();
    let origin = xyz(&a["datum"]["origin"]);
    let axis = xyz(&a["datum"]["normal"]);
    let centroid = xyz(&a["evidence"]["centroid"]);
    assert!(norm(cross(origin, axis)) < 1e-7, "{a}");
    assert!(norm(cross(sub(centroid, origin), axis)) > 1., "{a}");
    assert_eq!(a["evidence"]["axis_point"], a["datum"]["origin"]);
}

#[test]
fn named_relationships_include_endpoints_residuals_and_focus_boundary() {
    let mut e = engine();
    e.rebuild("part block=box(8,6,4);instance base=place(block);instance arm=place(block);instance spare=place(block,at=(40,0,0));mate anchor=ground(base);mate hinge=revolute(base,arm,angle=20)".into()).unwrap();
    let full = scene(&e, None);
    let focused = scene(&e, Some("arm"));
    assert_eq!(focused["objects"].as_object().unwrap().len(), 1);
    assert_eq!(focused["relationships"].as_array().unwrap().len(), 1);
    let hinge = &focused["relationships"][0];
    assert_eq!(hinge["id"], "hinge");
    assert_eq!(hinge["kind"], "revolute");
    assert_eq!(hinge["endpoints"], json!(["base", "arm"]));
    assert!(hinge["evidence"]["residual_mm"].is_number());
    assert!(hinge["evidence"]["residual_rad"].is_number());
    assert!(hinge["evidence"]["joint"].is_object());
    for relationship in full["relationships"].as_array().unwrap() {
        for endpoint in relationship["endpoints"].as_array().unwrap() {
            assert!(full["objects"].get(endpoint.as_str().unwrap()).is_some());
        }
    }
}

#[test]
fn scene_rebuild_failure_and_rollback_preserve_revision_evidence() {
    let mut s = Session::new(engine());
    let code = "param r=2;part p=box(30,20,10)|hole(d=2*r,at=[(-7,0),(7,0)])|mirror(x)";
    assert!(s.call("eval", json!({"code":code})).get("error").is_none());
    let original = s.call("inspect", json!({"query":{"kind":"scene"}}));
    s.call("tx", json!({"action":"checkpoint","tag":"original"}));
    let edited = s.call("eval", json!({"set":{"r":3}}));
    assert!(edited.get("error").is_none(), "{edited}");
    let changed = s.call("inspect", json!({"query":{"kind":"scene"}}));
    assert_ne!(changed["objects"], original["objects"]);
    let failure = s.call("eval", json!({"set":{"r":-1}}));
    assert!(failure.get("error").is_some());
    assert_eq!(failure["state_changed"], false);
    assert_eq!(
        s.call("inspect", json!({"query":{"kind":"scene"}})),
        changed
    );
    s.call("tx", json!({"action":"rollback","tag":"original"}));
    let restored = s.call("inspect", json!({"query":{"kind":"scene"}}));
    assert_eq!(restored["objects"], original["objects"]);
    assert_eq!(restored["relationships"], original["relationships"]);
}

#[test]
fn scene_paging_and_full_scene_cross_former_face_budget() {
    let mut e = engine();
    let mut code = String::from("part block=box(40,20,10)|hole(d=3,at=[(-10,0),(0,0),(10,0)]);\n");
    for i in 0..114 {
        code.push_str(&format!(
            "instance p{i}=place(block,at=({},0,0));\n",
            i * 50
        ));
    }
    code.push_str("let top_face=datum_plane(block,faces(normal=z))");
    e.rebuild(code).unwrap();
    let page = e
        .inspect(
            None,
            false,
            Some(&json!({"kind":"scene","limit":2,"offset":1})),
        )
        .unwrap();
    assert_eq!(page["total"], 114);
    assert_eq!(page["objects"].as_object().unwrap().len(), 2);
    let full = scene(&e, None);
    assert_eq!(full["objects"].as_object().unwrap().len(), 114);
    let direct = e
        .inspect(None, false, Some(&json!({"kind":"datums"})))
        .unwrap();
    assert_eq!(direct["entries"]["top_face"]["owner"], "block");
    let edges = e
        .inspect(
            None,
            false,
            Some(&json!({"kind":"dependencies","name":"top_face"})),
        )
        .unwrap();
    assert!(edges["total"].as_u64().unwrap() >= 114);
    assert_eq!(edges["edges"].as_array().unwrap().len(), 32);
    let focused = scene(&e, Some("p0"));
    assert_eq!(focused["objects"].as_object().unwrap().len(), 1);
    verify_selectors(&e, "p0", &focused["objects"]["p0"]);
}
