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
        // Eccentric, two-sided, multilevel and interrupted recesses.
        "part p=box(40,40,20)|hole(d=4)|cut(cyl(6,6,at=(1,0,8)))",
        "part p=box(40,40,20)|hole(d=3)|cut(cone(4,8,8,z0=4))",
        "part p=box(50,40,20)|hole(d=4,cbore=8,cbdepth=4)|cut(cyl(4,5,z0=-11))",
        "part p=box(40,40,20)|hole(d=4,cbore=9,cbdepth=6)|cut(cyl(6,6,z0=7))",
        "part p=box(40,40,20)|hole(d=5,csink=10)|cut(cyl(4,50)|rotate(y,90))",
        "part p=box(40,40,20)|cut(cyl(5,30,at=(20,0,0)))",
        "part p=box(50,30,10)|slot(24,8,depth=4)|cut(cyl(2,20,at=(8,4,0)))",
    ] {
        let e = model(src);
        let r = query(
            &e,
            json!({"kind":"features","type":"cylinder","detail":true}),
        );
        assert_eq!(r["counts"]["hole"], 0, "{src}: {r}");
        assert_eq!(r["counts"]["slot"], 0, "{src}: {r}");
        assert_eq!(r["counts"]["pocket"], 0, "{src}: {r}");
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

fn one(e: &Model, family: &str, subtype: &str) -> Value {
    let page = query(
        e,
        json!({"kind":"features","type":family,"subtype":subtype,"detail":true}),
    );
    assert_eq!(page["total"], 1, "{family} {subtype}: {page}");
    page["features"][0].clone()
}

#[test]
fn compound_bores_measure_the_full_stack_once() {
    for (kind, tool, diameter, head, depth, angle) in [
        ("counterbore", "d=5,cbore=10,cbdepth=4", 5., 10., 4., 0.),
        ("countersink", "d=5,csink=10", 5., 10., 2.5, 90.),
        (
            "countersink",
            "d=4,csink=12,angle=82",
            4.,
            12.,
            4. / 41f64.to_radians().tan(),
            82.,
        ),
    ] {
        for (extra, termination, total) in [("", "through", 20.), (",depth=12", "blind", 12.)] {
            for t in ["", "|mirror(z)|rotate(x,31)|rotate(y,74)|move(3,5,13)"] {
                let e = model(&format!("part p=box(40,40,20)|hole({tool}{extra}){t}"));
                let h = one(&e, "hole", kind);
                let page = query(&e, json!("features"));
                assert_eq!(page["counts"]["hole"], 1);
                assert_eq!(h["termination"], termination);
                close(&h["diameter"], diameter);
                close(&h["depth"], total);
                close(&h["recess_diameter"], head);
                close(&h["recess_depth"], depth);
                close(&h["straight_depth"], total - depth);
                if angle != 0. {
                    close(&h["angle_deg"], angle);
                } else {
                    assert!(h.get("angle_deg").is_none());
                }
                let point = |key: &str| vec3(&h[key]);
                for (key, d) in [("transition_center", depth), ("end", total)] {
                    let delta = sub(point(key), point("start"));
                    assert!(
                        (dot(delta, point("axis")) - d).abs() < 1e-6
                            && norm(cross(delta, point("axis"))) < 1e-6
                    );
                }
                assert!(
                    h[if termination == "blind" {
                        "bottom_face"
                    } else {
                        "exit_face"
                    }]
                    .is_number()
                );
                assert_eq!(
                    array(&h["evidence"]["boundary_edges"]).len(),
                    if angle == 0. { 4 } else { 3 }
                );
                for c in array(&page["features"])
                    .iter()
                    .filter(|f| f["type"] == "cylinder")
                {
                    assert_eq!(c["classification"], kind);
                }
            }
        }
    }
}

#[test]
fn translated_profiles_require_complete_walls_and_one_floor() {
    let sketch = model(include_str!("../../../examples/sketch-slot.iforge"));
    let slot = one(&sketch, "slot", "obround");
    close(&slot["length"], 18.);
    close(&slot["width"], 6.);
    assert_eq!(query(&sketch, json!("features"))["counts"]["hole"], 0);
    for (cut, family, kind, termination, depth, area, n) in [
        (
            "slot(24,8,depth=4)",
            "slot",
            "obround",
            "blind",
            4.,
            128. + 16. * std::f64::consts::PI,
            4,
        ),
        (
            "slot(24,8)",
            "slot",
            "obround",
            "through",
            10.,
            128. + 16. * std::f64::consts::PI,
            4,
        ),
        (
            "pocket(rect(8,24),6)",
            "slot",
            "rectangular",
            "blind",
            6.,
            192.,
            4,
        ),
        (
            "cut(extrude(rect(24,8),22,z0=-11))",
            "slot",
            "rectangular",
            "through",
            10.,
            192.,
            4,
        ),
        (
            "pocket(polygon([(-8,-4),(8,-4),(0,6)]),3)",
            "pocket",
            "polygonal",
            "blind",
            3.,
            80.,
            3,
        ),
        (
            "cut(box(16,16,10,z0=0)|fillet(vertical,3))",
            "pocket",
            "profile",
            "blind",
            5.,
            256. - 9. * (4. - std::f64::consts::PI),
            8,
        ),
    ] {
        let e = model(&format!(
            "part p=box(50,40,10)|{cut}|mirror(y)|rotate(z,30)|rotate(y,67)|move(20,30,6)"
        ));
        let f = one(&e, family, kind);
        close(&f["area"], area);
        close(&f["depth"], depth);
        close(&f["volume"], area * depth);
        assert_eq!(f["termination"], termination);
        let axis = vec3(&f["axis"]);
        assert!((dot(sub(vec3(&f["end"]), vec3(&f["start"])), axis) - depth).abs() < 1e-6);
        let edges = array(&f["evidence"]["contour"]);
        assert_eq!(edges.len(), n);
        for (a, b) in edges.iter().zip(edges.iter().cycle().skip(1)) {
            assert!(norm(sub(vec3(&a["end"]), vec3(&b["start"]))) < 1e-6);
            assert_ne!(a["edge"], a["end_edge"]);
        }
        if family == "slot" {
            close(&f["length"], 24.);
            close(&f["width"], 8.);
            assert!(dot(axis, vec3(&f["direction"])).abs() < 1e-6);
        } else {
            assert_eq!(f["datum"]["origin"], f["start"]);
        }
    }
    for cut in [
        "pocket(rect(24,8),4)|cut(cyl(2,20))",
        "cut(box(26,10,12,at=(16,0,7)))",
        "cut(box(14,50,10,z0=0))|cut(box(25,28,6,at=(12,0,5)))",
    ] {
        let r = query(
            &model(&format!("part p=box(50,40,10)|{cut}")),
            json!("features"),
        );
        for k in ["slot", "pocket", "step"] {
            assert_eq!(r["counts"][k], 0, "{cut}: {r}");
        }
    }
}

#[test]
fn distinguish_channels_linear_ledges_and_shaft_shoulders() {
    for t in ["", "|mirror(z)|rotate(y,55)|rotate(z,-25)"] {
        let block = model(&format!(
            "part p=box(52,32,18)|cut(box(26,40,12,at=(14,0,9))){t}"
        ));
        let ledge = one(&block, "step", "linear");
        close(&ledge["height"], 6.);
        close(&ledge["run"], 25.);
        close(&ledge["length"], 32.);
        let channel = model(&format!("part p=box(40,40,10)|cut(box(10,42,10,z0=0)){t}"));
        let slot = one(&channel, "slot", "rectangular");
        close(&slot["depth"], 5.);
        close(&slot["width"], 10.);
        close(&slot["length"], 40.);
        assert_eq!(slot["open_ends"], 2);
        assert_eq!(query(&channel, json!("features"))["counts"]["step"], 0);
    }
    let m = model(include_str!("../../../examples/shaft.iforge"));
    let r = query(
        &m,
        json!({"kind":"features","type":"step","subtype":"shoulder"}),
    );
    assert_eq!(r["total"], 2);
    assert_eq!(r["counts"]["hole"], 1);
    for f in array(&r["features"]) {
        close(&f["height"], 5.);
        close(&f["large_diameter"], 30.);
        close(&f["small_diameter"], 20.);
        close(&f["large_length"], 35.);
        assert!(dot(vec3(&f["center"]), vec3(&f["axis"])) > 0.);
    }
}

#[test]
fn subtype_filter_patterns_and_instance_cache_follow_the_current_geometry() {
    let mut s = Session::new(Engine::new(OcctKernel::new().unwrap()));
    let code = format!(
        "{}\nparam tilt=0;instance mounted=place(insert,at=(0,0,30),axis=y,angle=tilt)",
        include_str!("../../../examples/machined-insert.iforge")
    );
    let built = s.call("eval", json!({"code":code}));
    assert_eq!(built["revision"], 1, "{built}");
    let filter = json!({"part":"mounted","query":{"kind":"features","type":"hole","subtype":"counterbore","offset":1,"limit":1}});
    let r = s.call("inspect", filter.clone());
    assert_eq!(r["counts"]["hole"], 6, "{r}");
    assert_eq!(r["total"], 3);
    assert_eq!(r["next_offset"], 2);
    close(&r["features"][0]["start"][2], 37.);
    let mut unique = filter.clone();
    unique["query"]["unique"] = json!(true);
    let bad = s.call("inspect", unique);
    assert_eq!(bad["error"]["selection"]["candidate_count"], 3);
    assert_eq!(bad["state_changed"], false);
    let q =
        json!({"part":"mounted","query":{"kind":"features","type":"pattern","subtype":"linear"}});
    let page = s.call("inspect", q.clone());
    assert_eq!(page["total"], 2);
    for p in array(&page["features"]) {
        assert_eq!(p["count"], 3);
        close(&p["pitch"], 32.);
        close(&p["recess_diameter"], 10.);
        assert_eq!(p["termination"], "through");
        if p["hole_kind"] == "counterbore" {
            close(&p["recess_depth"], 4.)
        } else {
            close(&p["angle_deg"], 82.)
        }
    }
    let moved = s.call("eval", json!({"set":{"tilt":90}}));
    assert!(array(&moved["rebuilt"]).is_empty());
    let rotated = s.call("inspect", filter.clone());
    close(&rotated["features"][0]["axis"][0], -1.);
    assert_eq!(
        s.call("eval", json!({"set":{"recess":15}}))["state_changed"],
        false
    );
    assert_eq!(s.call("inspect", filter.clone()), rotated);
    s.call("eval", json!({"set":{"recess":6,"pitch":36}}));
    close(
        &s.call("inspect", filter)["features"][0]["recess_depth"],
        6.,
    );
    close(&s.call("inspect", q)["features"][0]["pitch"], 36.);
}

#[test]
fn split_caps_and_split_recesses_are_joined_by_geometry_not_edge_count() {
    let e = model(
        "part p=box(45,25,10)|cut(extrude(profile([(-10,-5),(10,-5),arc((13,-4),(15,0)),arc((13,4),(10,5)),(-10,5),arc((-15,0),(-10,-5))]),18,z0=-9))",
    );
    let slot = one(&e, "slot", "obround");
    assert_eq!(array(&slot["evidence"]["contour"]).len(), 5);
    close(&slot["length"], 30.);
    close(&slot["width"], 10.);
    let e = model(
        "part p=box(40,40,20)|hole(d=4)|cut(extrude(profile([(5,0),arc((0,5),(-5,0)),arc((0,-5),(5,0))]),8,z0=6))",
    );
    let h = one(&e, "hole", "counterbore");
    close(&h["recess_depth"], 4.);
    assert_eq!(array(&h["faces"]).len(), 4);
    for tool in [
        "cbore=10,cbdepth=5",
        "cbore=9,cbdepth=4",
        "csink=10",
        "depth=through",
    ] {
        let e = model(&format!(
            "part p=box(60,30,20)|hole(d=4,cbore=10,cbdepth=4,at=[(-18,0),(0,0)])|hole(d=4,{tool},at=(18,0))"
        ));
        let r = query(&e, json!("features"));
        assert_eq!(r["counts"]["hole"], 3);
        assert_eq!(r["counts"]["pattern"], 0, "{tool}");
    }
}
