//! Independent B-Rep facts, not the operation names used to produce them.
use induforge_core::{Engine, session::Session};
use induforge_kernel::geometry::{cross, dot, norm, sub};
use induforge_occt::OcctKernel;
use serde_json::{Value, json};

type Model = Engine<OcctKernel>;
fn model(code: &str) -> Model {
    let mut e = Engine::new(OcctKernel::new().unwrap());
    e.rebuild(code.into()).unwrap();
    e
}
fn query(e: &Model, q: Value) -> Value {
    e.inspect(None, false, Some(&q)).unwrap()
}
fn array(v: &Value) -> &[Value] {
    v.as_array().unwrap()
}
fn vec3(v: &Value) -> [f64; 3] {
    serde_json::from_value(v.clone()).unwrap()
}
fn close(n: &Value, expected: f64) {
    assert!(
        (n.as_f64().unwrap() - expected).abs() < 1e-6,
        "{n} vs {expected}"
    );
}

#[test]
fn oriented_wire_walk_and_symmetric_adjacency() {
    for transform in ["", "|mirror(y)|rotate(x,48)|move(2,9,-5)"] {
        let e = model(&format!("part p=box(10,20,30){transform}"));
        let all = query(&e, json!("adjacency"));
        let edges = array(&all["edges"]);
        let rows = array(&all["adjacency"]);
        assert_eq!((rows.len(), edges.len()), (6, 12));
        for row in rows {
            assert_eq!(array(&row["neighbors"]).len(), 4);
            let wire = &row["loops"][0];
            assert_eq!(wire["outer"], true);
            let uses = array(&wire["edges"]);
            for (a, b) in uses.iter().zip(uses.iter().cycle().skip(1)) {
                let vertex = |edge: &Value, end: bool| {
                    let id = edge.as_i64().unwrap();
                    let e = &edges[id.unsigned_abs() as usize - 1];
                    assert_eq!(e["relation"], "convex");
                    vec3(&e[if end == (id > 0) { "end" } else { "start" }])
                };
                assert!(norm(sub(vertex(a, true), vertex(b, false))) < 1e-6);
            }
            for adjacent in array(&row["neighbors"]) {
                let other = &rows[adjacent["face"].as_u64().unwrap() as usize - 1];
                assert!(
                    array(&other["neighbors"])
                        .iter()
                        .any(|r| r["face"] == row["id"] && r["edges"] == adjacent["edges"])
                );
            }
        }
        let page = query(&e, json!({"kind":"adjacency","face":2}));
        assert_eq!(page["adjacency"][0], rows[1]);
        assert_eq!(array(&page["edges"]).len(), 4);
        let paged = query(&e, json!({"kind":"adjacency","offset":1,"limit":2}));
        assert_eq!(paged["next_offset"], 3);
        assert_eq!(array(&paged["adjacency"]), &rows[1..3]);
        let faces = query(&e, json!({"kind":"faces","type":"plane"}));
        for f in array(&faces["faces"]) {
            let d = &f["datum"];
            assert_eq!(d["origin"], f["centroid"]);
            let n = cross(vec3(&d["u"]), vec3(&d["v"]));
            assert!((dot(n, vec3(&f["axis"])) - 1.).abs() < 1e-10);
        }
    }
}

#[test]
fn analytic_seams_degeneracies_and_material_transitions() {
    for (src, faces) in [("torus(10,3)", 1), ("sphere(8)", 1), ("cyl(3,9)", 3)] {
        let e = model(&format!("part p={src}"));
        let a = query(&e, json!("adjacency"));
        assert_eq!(a["total"], faces);
        assert!(array(&a["edges"]).iter().any(|e| e["seam"] == true));
        if src.starts_with("sphere") {
            assert!(array(&a["edges"]).iter().any(|e| e["degenerate"] == true));
        }
        for f in array(&a["adjacency"]) {
            assert!(array(&f["neighbors"]).iter().all(|n| n["face"] != f["id"]));
        }
        let r = query(&e, json!("features"));
        assert_eq!(r["counts"]["boss"], 0);
        assert_eq!(r["counts"]["hole"], 0);
    }
    let e = model("part a=box(30,30,10)|fillet(vertical,2)|hole(d=8,depth=6)");
    let a = query(&e, json!("adjacency"));
    for relation in ["tangent", "convex", "concave"] {
        assert!(array(&a["edges"]).iter().any(|e| e["relation"] == relation));
    }
    let hole = query(
        &e,
        json!({"kind":"features","type":"hole","unique":true,"detail":true}),
    );
    let hole = &hole["features"][0];
    let entrance = query(&e, json!({"kind":"adjacency","face":hole["entry_face"]}));
    assert_eq!(
        array(&entrance["adjacency"][0]["loops"])
            .iter()
            .filter(|w| w["outer"] == false)
            .count(),
        1
    );
    let wall = query(&e, json!({"kind":"adjacency","face":hole["faces"][0]}));
    assert_eq!(wall["adjacency"][0]["side"], "inner");
    assert_eq!(array(&wall["adjacency"][0]["neighbors"]).len(), 2);
    assert_eq!(array(&hole["evidence"]["boundary_edges"]).len(), 2);
}

#[test]
fn blind_bores_and_bosses_are_directed_in_world_space() {
    for t in [
        "",
        "|mirror(x)|rotate(y,46)|rotate(z,31)|move(12,34,56)",
        "|rotate(y,90)|mirror(x)",
    ] {
        let e = model(&format!(
            "part p=box(60,50,14)|add(cyl(4,6,z0=6)|move(12,0,0))|cut(cyl(2.5,8,z0=1)){t}"
        ));
        let r = query(&e, json!("features"));
        let get = |kind: &str| {
            array(&r["features"])
                .iter()
                .find(|v| v["type"] == kind)
                .unwrap()
        };
        let h = get("hole");
        let b = get("boss");
        assert_eq!(h["kind"], "blind");
        close(&h["depth"], 6.);
        close(&h["diameter"], 5.);
        close(&b["height"], 5.);
        close(&b["diameter"], 8.);
        let axis = vec3(&h["axis"]);
        assert!(dot(axis, vec3(&b["axis"])) < -0.999999);
        assert!((dot(sub(vec3(&h["end"]), vec3(&h["start"])), axis) - 6.).abs() < 1e-6);
        assert!(b["support_face"].is_number() && h["bottom_face"].is_number());
    }
}

#[test]
fn perforated_outer_caps_are_not_blind_bottoms_or_bosses() {
    for (src, holes) in [
        ("pipe(20,8,10)", 1),
        ("cyl(24,10)|hole(d=4,depth=6,at=radial(5,r=16))", 5),
    ] {
        let e = model(&format!("part p={src}|rotate(y,31)|mirror(z)"));
        let r = query(&e, json!({"kind":"features","type":"cylinder"}));
        assert_eq!(r["counts"]["boss"], 0);
        assert_eq!(r["counts"]["hole"], holes);
        let outer = array(&r["features"])
            .iter()
            .find(|f| f["side"] == "outer")
            .unwrap();
        assert_eq!(outer["classification"], "cylinder");
    }
}

#[test]
fn split_walls_merge_but_ambiguous_profiles_are_not_bores() {
    let e = model(
        "part p=box(40,40,10)|cut(extrude(profile([(3,0),arc((0,3),(-3,0)),arc((0,-3),(3,0))]),16,z0=-8))",
    );
    let r = query(
        &e,
        json!({"kind":"features","type":"hole","unique":true,"detail":true}),
    );
    let h = &r["features"][0];
    assert_eq!(h["kind"], "through");
    assert_eq!(array(&h["faces"]).len(), 2);
    close(&h["diameter"], 6.);
    close(&h["depth"], 10.);
    for src in [
        "part p=box(40,40,20)|hole(d=8)|cut(cyl(4,50)|rotate(y,90))",
        "part p=box(40,40,20)|hole(d=5,cbore=10,cbdepth=4)",
        "part p=box(40,40,20)|hole(d=5,csink=10)",
        "part p=box(40,40,20)|cut(cyl(5,30,at=(20,0,0)))",
        include_str!("../../../examples/sketch-slot.iforge"),
    ] {
        let e = model(src);
        let r = query(
            &e,
            json!({"kind":"features","type":"cylinder","detail":true}),
        );
        assert_eq!(r["counts"]["hole"], 0, "{src}: {r}");
        assert_eq!(r["counts"]["boss"], 0);
        assert!(
            array(&r["features"])
                .iter()
                .any(|f| f["evidence"]["uncertain_reason"].is_string())
        );
    }
}

#[test]
fn pattern_validation_covers_every_center_after_rotation() {
    for (at, kind, n) in [
        ("linear(4,step=(9,0))", "linear", 4),
        ("grid(3,4,28,39)", "rectangular", 12),
        ("radial(7,r=21,angle=17)", "circular", 7),
    ] {
        let e = model(&format!(
            "part p=box(80,70,9)|hole(d=4,at={at})|rotate(x,37)|mirror(y)|rotate(z,-13)"
        ));
        let r = query(
            &e,
            json!({"kind":"features","type":"pattern","unique":true,"detail":true}),
        );
        let p = &r["features"][0];
        assert_eq!(p["kind"], kind);
        assert_eq!(array(&p["members"]).len(), n);
        assert_eq!(array(&p["centers"]).len(), n);
        close(&p["diameter"], 4.);
        if kind == "circular" {
            close(&p["pcd"], 42.);
            close(&p["step_deg"], 360. / 7.);
        }
        if kind == "linear" {
            close(&p["pitch"], 9.);
        }
        assert!(p["evidence"]["max_error_mm"].as_f64().unwrap() <= 1e-6);
    }
    let e = model("part p=box(50,50,8)|hole(d=2,at=[(0,0),(5,0),(10,0),(15.02,0)])");
    assert_eq!(query(&e, json!("features"))["counts"]["pattern"], 0);
}

#[test]
fn cached_queries_are_scoped_to_committed_geometry() {
    let mut s = Session::new(Engine::new(OcctKernel::new().unwrap()));
    let src = "param d=3;part a=box(50,60,12)|hole(d=d,at=grid(4,3,36,42));part b=cyl(4,8)";
    let first = s.call("eval", json!({"code":src}));
    assert_eq!(first["revision"], 1);
    s.call("tx", json!({"action":"checkpoint","tag":"initial"}));
    for q in [json!("features"), json!("adjacency")] {
        let bad = s.call("inspect", json!({"query":q}));
        assert_eq!(bad["error"]["selection"]["candidates"], json!(["a", "b"]));
    }
    let read = json!({"part":"a","query":{"kind":"features","type":"hole","limit":3}});
    let p = s.call("inspect", read.clone());
    assert_eq!(p["total"], 12);
    assert_eq!(p["count"], 3);
    assert_eq!(p["next_offset"], 3);
    assert!(p["features"][0].get("evidence").is_none());
    let last = s.call(
        "inspect",
        json!({"part":"a","query":{"kind":"features","type":"hole","offset":10,"limit":3}}),
    );
    assert_eq!(last["count"], 2);
    assert!(last["next_offset"].is_null());
    let bad = s.call(
        "inspect",
        json!({"part":"a","query":{"kind":"features","type":"hole","unique":true,"limit":1}}),
    );
    assert_eq!(bad["error"]["selection"]["candidate_count"], 12);
    assert_eq!(array(&bad["error"]["selection"]["candidates"]).len(), 8);
    assert_eq!(bad["state_changed"], false);
    let edit = s.call("eval", json!({"set":{"d":4}}));
    assert!(edit["parts"].get("b").is_none());
    close(
        &s.call("inspect", read.clone())["features"][0]["diameter"],
        4.,
    );
    assert_eq!(
        s.call("eval", json!({"set":{"d":-1}}))["state_changed"],
        false
    );
    close(
        &s.call("inspect", read.clone())["features"][0]["diameter"],
        4.,
    );
    s.call("tx", json!({"action":"rollback","tag":"initial"}));
    assert_eq!(s.call("inspect", read)["features"], p["features"]);
}

#[test]
fn measured_shaft_journal_drives_independent_support_bore() {
    let temp = tempfile::tempdir().unwrap();
    let file = temp.path().join("shaft.step");
    let mut s = Session::new(Engine::new(OcctKernel::new().unwrap()));
    let src = include_str!("../../../examples/shaft.iforge");
    let built = s.call("eval", json!({"code":src,"out":[file]}));
    assert!(built.get("error").is_none(), "{built}");
    let external = s.call(
        "inspect",
        json!({"file":file,"query":{"kind":"features","type":"cylinder"}}),
    );
    let walls = array(&external["features"]);
    assert_eq!(walls.len(), 4);
    for f in walls {
        let p = vec3(&f["axis_point"]);
        assert!(p[1].hypot(p[2]) < 1e-6);
        assert!((vec3(&f["axis"])[0] - 1.).abs() < 1e-6);
    }
    let journal = walls
        .iter()
        .find(|f| f["side"] == "outer" && f["axis_point"][0].as_f64().unwrap() > 0.)
        .unwrap();
    close(&journal["axial_range"][1], 35.);
    close(&journal["radius"], 10.);
    let pos = journal["axis_point"][0].as_f64().unwrap()
        + journal["axial_range"][1].as_f64().unwrap() / 2.;
    let design = format!(
        "{src}\nparam clearance=0.25;part support=box(12,36,36)|hole(d=2*({}+clearance),face=right)|move({pos},0,0)",
        journal["radius"]
    );
    let built = s.call("eval", json!({"code":design}));
    assert!(built.get("error").is_none(), "{built}");
    let r = s.call(
        "inspect",
        json!({"query":{"kind":"interference","a":"shaft","b":"support"}}),
    );
    assert_eq!(r["state"], "separated", "{r}");
    close(&r["distance"], 0.25);
}
