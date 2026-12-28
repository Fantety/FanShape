use super::*;

const FIXTURE: &str = include_str!("../../../../examples/fixture.iforge");
fn load(root: &Path, name: &str) -> Json {
    serde_json::from_slice(&fs::read(root.join(name)).unwrap()).unwrap()
}

#[test]
fn preview_overrides_never_change_exchange_scene_or_model() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut m = TestSession::new(root);
    let built = m.call(
        "eval",
        json!({"code":FIXTURE,"size":192,"out":["start.png","start.fscene","start.stl"]}),
    );
    let preview = json!({"direction":[1,-2,1.2],"up":[0,0,1],"center":[0,0,3],"span":106,"isolate":["base","pin_b"],"ghost":["base"],"colors":{"pin_b":[228,110,30]},"offsets":{"pin_b":[0,0,14]},"clip":{"normal":[0,-2,0],"offset":2},"markers":[[24,0,14]]});
    let r=m.call("export",json!({"paths":["custom.png","raw.fscene","raw.step","raw.stl"],"preview":preview,"size":192,"profile":true}));
    assert_eq!(r["exports"].as_array().unwrap().len(), 4, "{r}");
    let quality = r["mesh_quality"].as_array().unwrap();
    assert_eq!(quality.len(), 3);
    for (row, output) in quality.iter().zip([0, 1, 3]) {
        assert_eq!(row["path"], r["exports"][output]);
        assert_eq!(row["target_mm"], 0.05);
        assert_eq!(row["met_target"], true);
        assert_eq!(row["fallback_corners"], 0);
        assert_eq!(row["warnings"], json!([]));
    }
    assert_eq!(quality[1]["triangles"], quality[2]["triangles"]);
    assert!(quality[0]["triangles"].as_u64().unwrap() < quality[1]["triangles"].as_u64().unwrap());
    assert_eq!(r["revision"], built["revision"]);
    assert!(
        r["profile"]["outputs"][1]["triangulation_ms"]
            .as_f64()
            .unwrap()
            > 0.
    );
    let read = |name: &str| fs::read(root.join(name)).unwrap();
    assert_ne!(read("custom.png"), read("start.png"));
    assert_eq!(read("raw.stl"), read("start.stl"));
    assert_eq!(read("raw.fscene"), read("start.fscene"));
    let exact = m.call(
        "inspect",
        json!({"file":"raw.step","query":{"kind":"export","compare":{}}}),
    );
    assert_eq!(exact["verified"], true);
    let scene = load(root, "raw.fscene");
    assert_eq!(scene["schema"], "fanshape.render_scene.v1");
    assert_eq!(scene["geometry_space"], "world");
    assert_eq!(scene["objects"].as_array().unwrap().len(), 3);
    assert_eq!(scene["relationships"].as_array().unwrap().len(), 5);
    let pin = &scene["objects"][2];
    assert_eq!(pin["name"], "pin_b");
    assert_eq!(pin["definition"], "dowel");
    assert_eq!(pin["object_to_world"]["origin"][0], 24.);
    assert_eq!(pin["summary"], built["parts"]["pin_b"]);
    let normals: Vec<[[f64; 3]; 3]> = serde_json::from_value(pin["normals"].clone()).unwrap();
    assert_eq!(normals.len(), pin["triangles"].as_array().unwrap().len());
    assert!(
        normals
            .iter()
            .flatten()
            .all(|n| (fanshape_kernel::geometry::norm(*n) - 1.).abs() < 1e-5)
    );
    assert!(normals.iter().any(|[a, b, c]| a != b || b != c));
    for tri in pin["triangles"].as_array().unwrap() {
        for p in tri.as_array().unwrap() {
            let x = p[0].as_f64().unwrap();
            assert!((17. - 1e-6..=31. + 1e-6).contains(&x));
            assert!(p[2].as_f64().unwrap() <= 12. + 1e-6);
        }
    }
    let focus = m.call(
        "export",
        json!({"part":"pin_b","size":192,"paths":["focus.png","focus.fscene"]}),
    );
    assert_eq!(focus["revision"], built["revision"]);
    let single = load(root, "focus.fscene");
    assert_eq!(&single["objects"][0], pin);
    assert_eq!(single["relationships"], json!([]));
    m.call(
        "export",
        json!({"size":192,"preview":{"hide":["base","pin_a"]},"paths":["hide.png"]}),
    );
    assert_eq!(read("hide.png"), read("focus.png"));
    assert_eq!(m.call("inspect", json!({}))["parts"], built["parts"]);
}

#[test]
fn bad_preview_inputs_are_explicit_and_do_not_replace_existing_files() {
    let dir = tempfile::tempdir().unwrap();
    let mut m = TestSession::new(dir.path());
    for preview in [
        json!({"direction":[0,0,0]}),
        json!({"up":[0,1,0]}),
        json!({"direction":[0,0,1],"up":[0,0,-2]}),
        json!({"span":10}),
        json!({"hide":["base"],"isolate":["pin_a"]}),
        json!({"clip":{"normal":[0,0,0],"offset":0}}),
        json!({"colors":{"base":[300,0,0]}}),
        json!({"markers":vec![[0.;3];65]}),
        json!({"typo":true}),
    ] {
        let r = m.call(
            "eval",
            json!({"code":FIXTURE,"out":["test.png"],"preview":preview}),
        );
        assert_eq!(r["error"]["code"], "E_TYPE", "{r}");
        assert_eq!(r["revision"], 0);
    }
    let r = m.call(
        "eval",
        json!({"code":FIXTURE,"out":["test.step"],"preview":{"hide":["base"]}}),
    );
    assert_eq!(r["error"]["code"], "E_TYPE");
    m.call("eval", json!({"code":FIXTURE}));
    let path = dir.path().join("test.png");
    fs::write(&path, b"prior").unwrap();
    for preview in [
        json!({"ghost":["missing"]}),
        json!({"hide":["base","pin_a","pin_b"]}),
        json!({"clip":{"normal":[0,0,1],"offset":-100}}),
    ] {
        let r = m.call(
            "export",
            json!({"paths":["test.png","copy.fscene"],"size":128,"preview":preview}),
        );
        assert_eq!(r["error"]["code"], "E_EXPORT", "{r}");
        assert_eq!(r["exports"], json!([dir.path().join("copy.fscene")]));
        assert_eq!(r["mesh_quality"].as_array().unwrap().len(), 1);
        assert_eq!(r["mesh_quality"][0]["path"], r["exports"][0]);
        assert_eq!(r["revision"], 1);
        assert_eq!(fs::read(&path).unwrap(), b"prior");
    }
}

#[test]
fn cli_and_session_match_for_fixed_camera_keyframes() {
    let dir = tempfile::tempdir().unwrap();
    let mut m = TestSession::new(dir.path());
    let preview =
        json!({"direction":[1,-1,1],"center":[0,0,5],"span":100,"colors":{"pin_b":[230,80,80]}});
    let a = m.call(
        "eval",
        json!({"code":FIXTURE,"out":["a.png","a.iforge"],"size":240,"preview":preview}),
    );
    assert_eq!(a["revision"], 1);
    let b = m.call(
        "eval",
        json!({"set":{"lift":6},"out":["b.png"],"size":240,"preview":preview}),
    );
    assert_eq!(b["assembly"]["changed_instances"], json!(["pin_b"]));
    let output = cli_command()
        .current_dir(dir.path())
        .args([
            "export",
            "a.iforge",
            "--preview",
            &preview.to_string(),
            "--size",
            "240",
            "--out",
            "cli.png",
            "--json",
        ])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let read = |name: &str| fs::read(dir.path().join(name)).unwrap();
    assert_eq!(read("a.png"), read("cli.png"));
    assert_ne!(read("a.png"), read("b.png"));
}

#[test]
fn obj_rejects_late_errors_without_publishing_partial_files() {
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join("parts.fscene");
    let dest = root.path().join("converted");
    let run = || {
        cli_command()
            .arg("obj")
            .arg(&file)
            .arg(&dest)
            .arg("--json")
            .output()
            .unwrap()
    };
    let item = json!({"name":"one","color_rgb":[0,1,255],"triangles":[[[0,0,0],[1,0,0],[0,1,0]]]});
    let mut scene = json!({"schema":"fanshape.render_scene.v2","up":"z","units":"mm","handedness":"right","geometry_space":"world","objects":[item,item]});
    scene["objects"][1]["normals"] = json!([[[0, 0, 1], [0, 0, 1], [0, 0, 0]]]);
    fs::write(&file, scene.to_string()).unwrap();
    assert!(!run().status.success() && !dest.exists());
    scene["objects"][1]["normals"][0][2][2] = json!(1);
    fs::write(&file, scene.to_string()).unwrap();
    assert!(run().status.success());
    let obj = fs::read_to_string(dest.join("scene.obj")).unwrap();
    assert!(obj.contains("f -3 -2 -1\n") && obj.contains("f -3//-3 -2//-2 -1//-1"));
    assert!(!run().status.success());
    assert_eq!(obj, fs::read_to_string(dest.join("scene.obj")).unwrap());
}

#[test]
fn selectors_expand_solved_arrays_not_prefixes_and_match_layout() {
    let dir = tempfile::tempdir().unwrap();
    let mut m = TestSession::new(dir.path());
    let design = "part washer=box(8,8,4)|hole(d=3);instance row=place_array(washer,grid(2,1,14,0),fixed=true);instance row_other=place(washer,at=(19,0,0))";
    let built = m.call(
        "eval",
        json!({"code":design,"out":["row.iforge"],"cache":"lod"}),
    );
    assert_eq!(built["valid"], true, "{built}");
    let grouped = json!({"colors":{"def:washer":[85,95,110],"row":[220,85,10],"row_1_1":[2,85,105]},"offsets":{"washer":[0,2,0],"row":[0,4,0],"row_1_1":[0,8,0]},"ghost":["row"],"clip":{"objects":["row"],"normal":[0,0,1],"offset":0,"cap":true,"hatch":true}});
    let leaves = json!({"colors":{"row_other":[85,95,110],"row_2_1":[220,85,10],"row_1_1":[2,85,105]},"offsets":{"row_other":[0,2,0],"row_2_1":[0,4,0],"row_1_1":[0,8,0]},"ghost":["row_1_1","row_2_1"],"clip":{"objects":["row_1_1","row_2_1"],"normal":[0,0,1],"offset":0,"cap":true,"hatch":true}});
    let read = |name: &str| fs::read(dir.path().join(name)).unwrap();
    for mode in ["exact", "layout"] {
        for (name, style) in [("auto.png", &grouped), ("expanded.png", &leaves)] {
            let r = if mode == "exact" {
                m.call("export", json!({"paths":[name],"size":240,"preview":style}))
            } else {
                m.call("eval",json!({"file":"row.iforge","mode":mode,"cache":"lod","size":240,"out":[name],"preview":style}))
            };
            assert!(r.get("error").is_none(), "{r}");
        }
        assert_eq!(read("auto.png"), read("expanded.png"));
    }
    let hide=m.call("export",json!({"paths":["rest.png"],"size":200,"preview":{"hide":["row"],"ignore_unknown":true,"ghost":["deleted"]}}));
    assert!(
        hide["mesh_quality"][0]["warnings"][0]
            .as_str()
            .unwrap()
            .contains("deleted")
    );
    let isolate = m.call(
        "export",
        json!({"paths":["single.png"],"size":200,"preview":{"isolate":["row_other"]}}),
    );
    assert_eq!(isolate["mesh_quality"][0]["unique_meshes"], 1);
    assert_eq!(read("rest.png"), read("single.png"));
    let missing = m.call(
        "export",
        json!({"paths":["empty.png"],"preview":{"isolate":["deleted"],"ignore_unknown":true}}),
    );
    assert_eq!(missing["error"]["code"], "E_EXPORT");
}

#[test]
fn capped_fixture_is_only_a_png_and_keeps_internal_pins_whole() {
    let dir = tempfile::tempdir().unwrap();
    let mut m = TestSession::new(dir.path());
    let mut style: Json = serde_json::from_str(include_str!(
        "../../../../skills/fanshape/assets/studies/fixture-cutaway.json"
    ))
    .unwrap();
    let before = m.call(
        "eval",
        json!({"code":FIXTURE,"out":["before.stl","before.fscene"]}),
    );
    let result=m.call("export",json!({"paths":["partial.png","full.stl","full.fscene","full.stp"],"preview":style,"size":256}));
    assert_eq!(result["exports"].as_array().unwrap().len(), 4, "{result}");
    assert_eq!(result["exchange_checks"][0]["verified"], true);
    assert_eq!(m.call("inspect", json!({}))["parts"], before["parts"]);
    let bytes = |file: &str| fs::read(dir.path().join(file)).unwrap();
    assert_eq!(bytes("before.stl"), bytes("full.stl"));
    assert_eq!(bytes("before.fscene"), bytes("full.fscene"));
    style["clip"].as_object_mut().unwrap().remove("objects");
    let r = m.call(
        "export",
        json!({"paths":["all.png"],"preview":style,"size":256}),
    );
    assert!(r.get("error").is_none(), "{r}");
    assert_ne!(bytes("partial.png"), bytes("all.png"));
    style["clip"]["hatch"] = json!(false);
    m.call(
        "export",
        json!({"paths":["plain.png"],"preview":style,"size":256}),
    );
    assert_ne!(bytes("plain.png"), bytes("all.png"));
}
