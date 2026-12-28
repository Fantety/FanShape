use super::*;
use std::f64::consts::PI;

const ROUTE: &str = include_str!("../../../../examples/clearance-route.iforge");
fn near(value: &Json, expected: f64) {
    assert!(
        (value.as_f64().unwrap() - expected).abs() < 1e-6,
        "{value} != {expected}"
    );
}
fn crossing(steps: usize, clearance: f64) -> Json {
    json!({"query":{"kind":"reach","objects":[{"id":"a","part":"traveler"},{"id":"b","part":"stop"}],
        "moving":["a"],"trajectory":{"type":"translate","delta":[0,24,0],"steps":steps},"clearance":clearance}})
}

#[test]
fn end_poses_miss_midstroke_and_marginal_gaps_are_not_passes() {
    let dir = tempfile::tempdir().unwrap();
    let mut m = TestSession::new(dir.path());
    let built = m.call("eval", json!({"code":ROUTE}));
    assert_eq!(built["valid"], true, "{built}");
    let before = m.call("inspect", json!({}));
    let coarse = m.call("inspect", crossing(2, 1.));
    assert_eq!(coarse["continuous_verified"], false, "{coarse}");
    assert_eq!(coarse["failed"], 0);
    assert!(coarse["first_issue"].is_null());
    near(&coarse["min_measured_clearance"], 9.);
    let fine = m.call("inspect", crossing(7, 1.));
    assert_eq!(fine["sampling"], "discrete");
    assert_eq!(fine["first_issue"]["index"], 2, "{fine}");
    assert_eq!(fine["unresolved_ranges"], json!([[2, 2], [4, 4]]));
    assert_eq!(fine["unresolved"], 2);
    assert_eq!(fine["unchecked"], 0);
    assert_eq!(fine["failed_ranges"], json!([[3, 3]]));
    assert_eq!(fine["minimum"]["pair"]["state"], "penetrating");
    assert_eq!(fine["minimum"]["index"], 3);
    let wide = m.call("inspect", crossing(7, 2.));
    assert_eq!(wide["failed_ranges"], json!([[2, 4]]));
    assert_eq!(wide["first_issue"]["pair"]["state"], "separated");
    assert_eq!(
        wide["first_issue"]["transform"]["origin"],
        json!([0., 8., 0.])
    );
    assert_eq!(m.call("inspect", json!({})), before);
    let changed = m.call("eval", json!({"set":{"lift":8}}));
    let fixed = m.call("inspect", crossing(7, 1.));
    assert_eq!(fixed["revision"], changed["revision"]);
    assert_eq!(fixed["failed"], 0);
    assert_eq!(fixed["unresolved"], 0);
    near(&fixed["min_measured_clearance"], 2.);
    m.call("tx", json!({"action":"undo"}));
    assert_eq!(m.call("inspect", crossing(7, 1.))["failed"], 1);
}

#[test]
fn common_rotation_about_offset_axis_matches_absolute_pose_list() {
    let dir = tempfile::tempdir().unwrap();
    let mut m = TestSession::new(dir.path());
    let built = m.call("eval", json!({"code":"part block=box(2,2,2)"}));
    let objects = json!([
        {"id":"a","part":"block","from":{"origin":[1,0,0]},"to":{"origin":[16,2,0]}},
        {"id":"b","part":"block","to":{"origin":[20,2,0]}},
        {"id":"c","part":"block","to":{"origin":[10,7,0]}},
        {"id":"d","part":"block","to":{"origin":[10,12,0]}}
    ]);
    let mut query = json!({"kind":"reach","objects":objects,"moving":["b","a"],
        "trajectory":{"type":"rotate","axis":[0,0,3],"origin":[10,2,0],"angle":180,"steps":3}});
    let turn = m.call("inspect", json!({"query":query}));
    assert_eq!(turn["revision"], built["revision"]);
    assert_eq!(turn["failed"], 2, "{turn}");
    assert_eq!(turn["frames"][1]["pairs"].as_array().unwrap().len(), 4);
    assert_eq!(turn["failed_ranges"], json!([[1, 1]]));
    assert_eq!(turn["first_issue"]["pair"]["a"], "a");
    assert_eq!(turn["first_issue"]["pair"]["b"], "c");
    query["trajectory"] = json!({"type":"poses","poses":[{"origin":[0,0,0]},
        {"origin":[12,-8,0],"u":[0,1,0],"v":[-1,0,0]},
        {"origin":[20,4,0],"u":[-1,0,0],"v":[0,-1,0]}]});
    let poses = m.call("inspect", json!({"query":query}));
    for i in 0..3 {
        for j in 0..4 {
            let a = &turn["frames"][i]["pairs"][j];
            let b = &poses["frames"][i]["pairs"][j];
            assert_eq!(a["state"], b["state"], "{poses}");
            near(&a["distance"], b["distance"].as_f64().unwrap());
        }
    }
    query["trajectory"] = json!({"type":"translate","delta":[1,2,3],"steps":33});
    assert_eq!(
        m.call("inspect", json!({"query":query}))["error"]["code"],
        "E_BUDGET"
    );
}

#[test]
fn oblique_rotation_keeps_distance_when_overlap_is_unresolved() {
    let dir = tempfile::tempdir().unwrap();
    let mut m = TestSession::new(dir.path());
    m.call("eval", json!({"code":"part body=sphere(0.4)"}));
    // At 120 degrees the cyclic permutation of axes moves the first center
    // exactly onto the second. Coincident curved faces can defeat the volume
    // boolean on some kernels; that must neither certify clearance nor lose d.
    for sign in [-1, 1] {
        let axis = [sign; 3];
        let angle = 240 * sign;
        let r = m.call(
            "inspect",
            json!({"query":{"kind":"reach","moving":["a"],"objects":[
            {"id":"a","part":"body","to":{"origin":[3,4,1]}},
            {"id":"b","part":"body","to":{"origin":[1,6,1]}}],
            "trajectory":{"type":"rotate","origin":[1,4,1],"axis":axis,"angle":angle,"steps":3}}}),
        );
        assert_eq!(r["first_issue"]["index"], 1, "{r}");
        assert_eq!(r["minimum"]["index"], 1, "{r}");
        near(&r["min_measured_clearance"], 0.);
        let pair = &r["minimum"]["pair"];
        assert_eq!(pair["closest"].as_array().unwrap().len(), 2);
        if pair["state"] == "unchecked" {
            assert_eq!(pair["distance_only"], true);
            assert!(pair["meets_clearance"].is_null());
            assert!(pair["error"].is_object());
            assert_eq!(r["unchecked"], 1);
            assert_eq!(r["unresolved_ranges"], json!([[1, 1]]));
        } else {
            assert_eq!(pair["state"], "penetrating", "{pair}");
            assert_eq!(pair["meets_clearance"], false);
        }
    }
}

#[test]
fn pinned_file_motion_needs_no_model_and_never_imports_geometry() {
    let dir = tempfile::tempdir().unwrap();
    let k = OcctKernel::new().unwrap();
    let shape = k.make(&fanshape_kernel::Op::Box([2.; 3]), &[], 0).unwrap();
    let mut m = TestSession::new(dir.path());
    let mut objects = vec![];
    for (file, format, x) in [
        ("input.step", Format::Step, -5),
        ("other.brep", Format::Brep, 0),
    ] {
        k.write(&shape, &dir.path().join(file), format).unwrap();
        let r = m.call("inspect", json!({"file":file,"query":{"kind":"reference"}}));
        objects.push(json!({"id":file,"file":file,"sha256":r["asset"]["sha256"],"member":1,"to":{"origin":[x,0,0]}}));
    }
    let mut q = json!({"kind":"reach","objects":objects,"moving":["input.step"],
        "trajectory":{"type":"translate","delta":[10,0,0],"steps":3}});
    let r = m.call("inspect", json!({"query":q}));
    assert_eq!(r["revision"], 0, "{r}");
    assert_eq!(r["first_issue"]["index"], 1, "{r}");
    let out = cli_command()
        .current_dir(dir.path())
        .args(["inspect", "--query", &q.to_string(), "--json"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let cli: Json = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(cli["failed_ranges"], r["failed_ranges"]);
    q["objects"][0]["sha256"] = json!("0".repeat(64));
    assert_eq!(
        m.call("inspect", json!({"query":q}))["error"]["code"],
        "E_ASSET_CHANGED"
    );
    assert!(m.call("inspect", json!({}))["error"].is_object());
}

#[test]
fn analytic_spans_are_not_chords_or_bbox_clearance_and_replay_after_edit() {
    let dir = tempfile::tempdir().unwrap();
    let mut m = TestSession::new(dir.path());
    let built = m.call("eval", json!({"code":ROUTE}));
    let source = json!({"query":{"kind":"path","name":"route","min_radius":10,"samples":2}});
    let raw = m.call("inspect", source.clone());
    assert_eq!(raw["revision"], built["revision"]);
    assert_eq!(raw["unresolved_segments"], json!([1]), "{raw}");
    assert_eq!(raw["envelope"]["kind"], "centerline_bbox");
    near(&raw["envelope"]["bbox"][1][0], 20.);
    assert_eq!(raw["frames"].as_array().unwrap().len(), 4);
    let req = json!({"part":"track","query":{"kind":"path","samples":3,"min_radius":12,"neighbors":["stop"],"clearance":3}});
    let sweep = m.call("inspect", req.clone());
    near(&sweep["length"], 20. + 5. * PI);
    assert_eq!(sweep["failed_segments"], json!([1]));
    near(&sweep["segments"][1]["curvature"], 0.1);
    near(&sweep["segments"][1]["s"][1], 10. + 5. * PI);
    assert_eq!(sweep["frames"][0]["frame"]["u"], json!([0., 0., 1.]));
    near(&sweep["frames"][2]["frame"]["normal"][1], 0.5f64.sqrt());
    assert_eq!(sweep["failed_pairs"], 1);
    assert_eq!(sweep["envelope"]["kind"], "solid_bbox");
    near(&sweep["pairs"][0]["distance"], 2.);
    assert_eq!(sweep["pairs"][0]["closest"].as_array().unwrap().len(), 2);
    m.call("eval", json!({"set":{"bend":14,"lift":8}}));
    let updated = m.call("inspect", req);
    near(&updated["min_radius"], 14.);
    near(&updated["pairs"][0]["distance"], 6.);
    assert_eq!(updated["failed_pairs"], 0);
    assert_eq!(updated["failed_segments"], json!([]));
    assert!(m.call("eval", json!({"set":{"bend":0}}))["error"].is_object());
    near(&m.call("inspect", source.clone())["length"], 20. + 7. * PI);
    m.call("tx", json!({"action":"undo"}));
    assert_eq!(m.call("inspect", source.clone())["length"], raw["length"]);
    m.call("eval", json!({"code":"part a=box(1,2,3)"}));
    assert!(m.call("inspect", source)["error"].is_object());
}

#[test]
fn rigid_pipeline_uses_real_support_shifts_even_on_feature_reuse() {
    let dir = tempfile::tempdir().unwrap();
    let mut m = TestSession::new(dir.path());
    let code = "param shift=2\nlet route=path([(0,0,2),(10,0,2)])\npart rod=sweep(circle(1),route,z0=5)|rotate(z,90)|align(y,min,3)|move(shift,0,0)";
    let built = m.call("eval", json!({"code":code}));
    assert_eq!(built["valid"], true, "{built}");
    let q = json!({"part":"rod","query":{"kind":"path","samples":2,"min_radius":20}});
    for shift in [2., 7.] {
        if shift == 7. {
            let edit = m.call("eval", json!({"set":{"shift":shift}}));
            assert_eq!(edit["reused_features"]["rod"], 3, "{edit}");
        }
        let r = m.call("inspect", q.clone());
        assert_eq!(r["segments"][0]["meets_min_radius"], true, "{r}");
        assert!(r["min_radius"].is_null());
        near(&r["segments"][0]["start"][0], shift);
        near(&r["frames"][0]["frame"]["origin"][1], 3.);
        near(&r["frames"][1]["frame"]["origin"][1], 13.);
        near(&r["frames"][1]["frame"]["origin"][2], 6.);
    }
}

#[test]
fn guide_twist_and_station_frames_follow_solved_instances_and_closed_seams() {
    let dir = tempfile::tempdir().unwrap();
    let mut m = TestSession::new(dir.path());
    let code = include_str!("../../../../examples/guided-rotor.iforge");
    let built = m.call("eval", json!({"code":code}));
    let r = m.call(
        "inspect",
        json!({"part":"vane_b","query":{"kind":"path","samples":2}}),
    );
    assert_eq!(r["frame_source"], "guide_projection", "{built} {r}");
    near(&r["length"], 8. + 10. * PI);
    near(&r["guide_length"], 8. + 10. * PI);
    near(&r["frames"][0]["frame"]["origin"][0], 7.);
    near(&r["frames"][0]["frame"]["normal"][1], 3f64.sqrt() / 2.);
    near(&r["frames"][0]["frame"]["u"][2], 1.);
    near(&r["frames"][2]["t"], 0.4);
    near(&r["frames"][2]["twist_deg"], 12.8);
    near(&r["frames"][3]["roll_deg"], 122.);
    let ring = m.call(
        "inspect",
        json!({"part":"seal","query":{"kind":"path","samples":2}}),
    );
    assert_eq!(ring["closed"], true, "{ring}");
    near(&ring["length"], 16. * PI);
    near(&ring["min_radius"], 8.);
    assert_eq!(ring["revision"], built["revision"]);
}

#[test]
fn bad_requests_fail_before_reporting_false_confidence() {
    let dir = tempfile::tempdir().unwrap();
    let mut m = TestSession::new(dir.path());
    let built = m.call("eval", json!({"code":ROUTE}));
    for args in [
        crossing(1, 0.),
        crossing(129, 0.),
        crossing(2, -1.),
        json!({"query":{"kind":"path","name":"route","neighbors":["stop"]}}),
        json!({"part":"track","query":{"kind":"path","samples":129}}),
        json!({"part":"track","query":{"kind":"path","name":"route"}}),
        json!({"part":"track","query":{"kind":"path","clearance":1}}),
        json!({"part":"track","query":{"kind":"path","neighbors":["track"]}}),
        json!({"part":"stop","query":{"kind":"path"}}),
    ] {
        let result = m.call("inspect", args);
        assert!(result["error"].is_object(), "{result}");
        assert_eq!(result["revision"], built["revision"]);
    }
    let mut bad = crossing(3, 0.);
    for moving in [
        json!([]),
        json!(["a", "b"]),
        json!(["a", "a"]),
        json!(["missing"]),
    ] {
        bad["query"]["moving"] = moving;
        assert!(m.call("inspect", bad.clone())["error"].is_object());
    }
    bad["query"]["moving"] = json!(["a"]);
    for trajectory in [
        json!({"type":"rotate","axis":[0,0,0],"origin":[0,0,0],"angle":30,"steps":3}),
        json!({"type":"poses","poses":[{"origin":[0,0,0]},{"origin":[1,2,3],"u":[1,0,0],"v":[1,0,0]}]}),
    ] {
        bad["query"]["trajectory"] = trajectory;
        assert!(m.call("inspect", bad.clone())["error"].is_object());
    }
}

#[test]
fn patch_obstacle_and_adjust_bend_preserves_path_and_motion_evidence() {
    let dir = tempfile::tempdir().unwrap();
    let mut hot = TestSession::new(dir.path());
    hot.call("eval", json!({"code":ROUTE}));
    let r = hot.call(
        "eval",
        json!({"base_revision":1,"patch":"extend stop | move(0,0,4)","out":["route.iforge"]}),
    );
    assert_eq!(r["rebuilt"], json!(["stop"]), "{r}");
    let mut cold = TestSession::new(dir.path());
    cold.call("eval", json!({"file":"route.iforge"}));
    let path = json!({"part":"track","query":{"kind":"path","samples":3,"min_radius":12,"neighbors":["stop"],"clearance":1}});
    for session in [&mut hot, &mut cold] {
        assert_eq!(
            session.call("eval", json!({"set":{"bend":14}}))["valid"],
            true
        );
    }
    for q in [path, crossing(7, 1.)] {
        let mut a = hot.call("inspect", q.clone());
        let b = cold.call("inspect", q);
        assert!(a.get("error").is_none(), "{a}");
        assert_eq!(
            a.as_object_mut().unwrap().remove("stale"),
            Some(json!([dir.path().join("route.iforge")]))
        );
        a["revision"] = b["revision"].clone();
        assert_eq!(a, b);
    }
}

#[test]
fn tilted_sections_and_branch_booleans_distinguish_endpoint_projections_from_path_errors() {
    let dir = tempfile::tempdir().unwrap();
    let mut m = TestSession::new(dir.path());
    for route in ["path([(0,0,0),(10,0,10)])", "path(f,t=(0,10))"] {
        let code = format!("let f(t)=(t,0,t);part arm=sweep(circle(2),{route})");
        let built = m.call("eval", json!({"code":code}));
        assert_eq!(built["valid"], true, "{built}");
        let path = m.call(
            "inspect",
            json!({"part":"arm","query":{"kind":"path","samples":2}}),
        );
        let ends = &path["endpoints"];
        near(
            &ends["start"]["whole_solid_projection"]["along_normal"][0],
            0.,
        );
        near(
            &ends["end"]["whole_solid_projection"]["along_normal"][1],
            0.,
        );
        near(
            &ends["start"]["whole_solid_projection"]["world_relative_to_origin"][0][0],
            -2f64.sqrt(),
        );
    }
    let arms = "let leg=sweep(circle(1),path([(0,0,0),(8,0,5)]));part tripod=leg|add(leg|rotate(z,120))|add(leg|rotate(z,240))";
    let result = m.call("eval", json!({"code":arms}));
    assert_eq!(result["valid"], true, "{result}");
    let bad = m.call(
        "eval",
        json!({"code":"part test=box(5,5,5)|cut(box(2,2,2,at=(10,0,0)))"}),
    );
    let reason = bad["error"]["reason"].as_str().unwrap();
    assert!(
        reason.contains("stock_bbox") && reason.contains("tool_bbox"),
        "{bad}"
    );
}
