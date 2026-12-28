use super::*;
fn ok(m: &mut TestSession, op: &str, args: Json) -> Json {
    let r = m.call(op, args);
    assert!(r.get("error").is_none(), "{op}: {r}");
    r
}
fn cad(m: &mut TestSession, path: &str, source: &str) -> String {
    ok(m, "eval", json!({"code":source,"out":[path]}));
    let page = ok(
        m,
        "inspect",
        json!({"file":path,"query":{"kind":"reference","member":1}}),
    );
    assert!(page["members"][0]["forge_script"].is_string());
    page["asset"]["sha256"].as_str().unwrap().into()
}
fn reference(path: &str, digest: &str) -> String {
    format!(
        "external pin=asset({},member=1,sha256=\"{digest}\")\n",
        json!(path)
    )
}
#[test]
fn pinned_assembly_survives_refresh_relocation_undo_and_process_loss() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let mut m = TestSession::new(dir);
    let v1 = cad(&mut m, "零件 A.step", "part p=cyl(3,8)");
    let v2 = cad(&mut m, "v2.step", "part p=cyl(3,12)");
    let v3 = cad(&mut m, "bad.step", "part p=box(8,8,8)");
    let src = reference("零件 A.step", &v1)
        + r#"param separation=20
part bed=box(60,30,4)
let center=datum_axis(pin,faces(axis=z,radius=3),u=x)
let lower=datum_plane(pin,faces(normal=(0,0,-1)),u=x)
let top=datum_plane(bed,faces(normal=z),u=x)
instance base=place(bed)
instance a=place(pin)
instance b=place(pin,at=(separation,0,6))
mate anchor=ground(base)
mate sit=mate_plane(base,a,fa=top,fb=lower)
mate gap=mate_distance(a,b,separation)"#;
    fs::create_dir(dir.join("sub")).unwrap();
    let build = ok(
        &mut m,
        "eval",
        json!({"code":src,"out":["asm.iforge","sub/as.iforge","model.step","all.fscene","all.png"]}),
    );
    assert_eq!(build["parts"].as_object().unwrap().len(), 3);
    assert!((number(&build["parts"]["a"]["centroid"][2]) - 6.).abs() < 1e-6);
    assert_eq!(
        ok(
            &mut m,
            "inspect",
            json!({"file":"model.step","query":{"kind":"export","compare":{}}})
        )["verified"],
        true
    );
    ok(&mut m, "eval", json!({"file":"sub/as.iforge"}));
    ok(&mut m, "tx", json!({"action":"checkpoint","tag":"v1"}));
    assert_eq!(
        ok(
            &mut m,
            "inspect",
            json!({"query":{"kind":"interfaces","definition":"pin"}})
        )["total"],
        3
    );
    let bom = ok(&mut m, "inspect", json!({"query":{"kind":"bom"}}));
    assert_eq!(bom["quantity"], 3);
    assert_eq!(bom["items"].as_array().unwrap().len(), 2);
    let rev = bom["revision"].clone();
    let diff = ok(
        &mut m,
        "inspect",
        json!({"query":{"kind":"asset_diff","name":"pin","path":"../v2.step"}}),
    );
    assert_eq!(diff["buildable"], true, "{diff}");
    assert_eq!(diff["revision"], rev);
    assert_eq!(diff["changes"]["content"], true);
    assert!(
        diff["changes"]["geometry"]
            .as_array()
            .unwrap()
            .contains(&json!("volume"))
    );
    let bad = ok(
        &mut m,
        "inspect",
        json!({"query":{"kind":"asset_diff","name":"pin","path":"../bad.step"}}),
    );
    assert_eq!(bad["buildable"], false);
    assert_eq!(bad["candidate_reference"]["total"], 1);
    assert_eq!(
        m.call(
            "eval",
            json!({"asset_updates":{"pin":{"path":"../v2.step","sha256":v2}}})
        )["state_changed"],
        false
    );
    let failure = m.call(
        "eval",
        json!({"asset_updates":{"pin":{"path":"../bad.step","member":1,"sha256":v3}}}),
    );
    assert_eq!(failure["error"]["code"], "E_SELECTION", "{failure}");
    assert_eq!(failure["state_changed"], false);
    let upgraded = ok(
        &mut m,
        "eval",
        json!({"asset_updates":{"pin":{"path":"../v2.step","member":1,"sha256":v2}}}),
    );
    assert_eq!(upgraded["parts"]["a"]["size"][2], 12.);
    fs::rename(dir.join("零件 A.step"), dir.join("moved.step")).unwrap();
    ok(&mut m, "tx", json!({"action":"undo"}));
    let info = ok(&mut m, "inspect", json!({"query":{"kind":"assets"}}));
    assert_eq!(info["assets"]["pin"]["file_status"], "unavailable");
    let moved = ok(
        &mut m,
        "eval",
        json!({"asset_updates":{"pin":{"path":"../moved.step"}}}),
    );
    assert_eq!(moved["rebuilt"], json!([]));
    remove_fixture(dir.join("moved.step"));
    let edit = ok(&mut m, "eval", json!({"set":{"separation":25}}));
    assert_eq!(edit["rebuilt"], json!([]));
    m.stop.set(true);
    let lost = m.call("inspect", json!({}));
    assert_eq!(lost["error"]["code"], "E_KERNEL");
    let recovered = ok(&mut m, "inspect", json!({}));
    assert_eq!(recovered["parts"]["a"]["size"][2], 8.);
    ok(&mut m, "tx", json!({"action":"rollback","tag":"v1"}));
    ok(&mut m, "export", json!({"bundle":"portable"}));
    let restored = ok(&mut m, "eval", json!({"file":"portable/main.iforge"}));
    assert_eq!(restored["parts"], build["parts"]);
    assert_eq!(
        m.call("eval", json!({"file":"asm.iforge"}))["state_changed"],
        false
    );
}
#[test]
fn projected_design_and_cached_layout_are_not_geometry_substitutes() {
    let dir = tempfile::tempdir().unwrap();
    let mut m = TestSession::new(dir.path());
    let h = cad(&mut m, "pin.brep", "part p=cyl(3,8)");
    let code = reference("pin.brep", &h)
        + r#"param gap=5
let ring=sketch([pt(o,0,0)],[scircle(c,o,4)],[concentric(c,ref),equal_radius(c,ref)],references=[project_edge(ref,pin,edges(type=circle,z=4))])
part cap=extrude(ring,2)
let top=datum_plane(pin,faces(normal=z),u=x)
let mount=datum_relative(top,offset=(0,0,gap))
let local=datum((0,0,0),space=part,owner=cap)
instance shaft=place(pin)
instance end=place(cap)
mate fixed=ground(shaft)
mate fit=mate_frame(shaft,end,fa=mount,fb=local)"#;
    let r = ok(
        &mut m,
        "eval",
        json!({"code":code,"cache":"lod","out":["design.iforge"]}),
    );
    assert_eq!(r["assembly"]["dof"], 0);
    assert_eq!(r["cache"]["unique_geometry"], 2);
    assert!((number(&r["parts"]["end"]["volume"]) - 18. * std::f64::consts::PI).abs() < 1e-6);
    let rev = r["revision"].clone();
    remove_fixture(dir.path().join("pin.brep"));
    let draft = ok(
        &mut m,
        "inspect",
        json!({"query":{"kind":"sketch","name":"ring"}}),
    );
    assert_eq!(draft["ready"], true);
    let detail = ok(
        &mut m,
        "inspect",
        json!({"query":{"kind":"definition","name":"pin","detail":{"kind":"faces"}}}),
    );
    assert_eq!(detail["space"], "part");
    let layout = ok(
        &mut m,
        "eval",
        json!({"file":"design.iforge","set":{"gap":9},"cache":"lod","mode":"layout","out":["layout.png"]}),
    );
    assert_eq!(layout["verified"], false);
    assert_eq!(layout["mesh_quality"][0]["target_mm"], 0.5);
    assert_eq!(layout["mesh_quality"][0]["attempts"], 0);
    assert_eq!(layout["mesh_quality"][0]["fallback_corners"], 0);
    let before = fs::read(dir.path().join("layout.png")).unwrap();
    let protected = m.call("eval",json!({"file":"design.iforge","cache":"lod","mode":"layout","out":["layout.png"],"no_overwrite":true}));
    assert_eq!(protected["error"]["code"], "E_LAYOUT");
    assert_eq!(fs::read(dir.path().join("layout.png")).unwrap(), before);
    assert_eq!(layout["unavailable_sources"].as_array().unwrap().len(), 1);
    fs::write(dir.path().join("pin.brep"), "replacement").unwrap();
    assert_eq!(
        m.call(
            "eval",
            json!({"file":"design.iforge","cache":"lod","mode":"layout"})
        )["error"]["code"],
        "E_ASSET_CHANGED"
    );
    remove_fixture(dir.path().join("pin.brep"));
    let normal_path = dir.path().join("lod/0.normals.json");
    let normals = fs::read(&normal_path).unwrap();
    fs::write(&normal_path, "[]").unwrap();
    let bad = m.call(
        "eval",
        json!({"file":"design.iforge","cache":"lod","mode":"layout","out":["corrupt.png"]}),
    );
    assert_eq!(bad["error"]["code"], "E_LAYOUT");
    assert!(
        bad["error"]["reason"]
            .as_str()
            .unwrap()
            .contains("normal checksum")
    );
    fs::write(&normal_path, normals).unwrap();
    fs::write(dir.path().join("lod/0.preview.json"), "[]").unwrap();
    assert_eq!(
        m.call(
            "eval",
            json!({"file":"design.iforge","cache":"lod","mode":"layout","out":["corrupt.png"]})
        )["error"]["code"],
        "E_LAYOUT"
    );
    assert!(!dir.path().join("corrupt.png").exists());
    assert_eq!(layout["profile"]["cad_transfers"], 0);
    assert_eq!(layout["revision"], rev);
    assert!((number(&layout["objects"]["end"]["pose"]["origin"][2]) - 13.).abs() < 1e-6);
    assert_eq!(ok(&mut m, "inspect", json!({}))["parts"], r["parts"]);
    assert_eq!(
        m.call(
            "eval",
            json!({"code":code,"cache":"lod","mode":"layout","out":["invalid.step"]})
        )["error"]["code"],
        "E_CAPABILITY"
    );
    let fake = code.replace("extrude(ring,2)", "extrude(ring,3)");
    assert_eq!(
        m.call("eval", json!({"code":fake,"cache":"lod","mode":"layout"}))["error"]["code"],
        "E_LAYOUT"
    );
}
#[test]
fn external_motion_and_whole_cad_assembly_roundtrip() {
    let dir = tempfile::tempdir().unwrap();
    let mut m = TestSession::new(dir.path());
    let h = cad(&mut m, "guide.step", "part p=box(10,10,1)");
    let code = reference("guide.step", &h)
        + "part body=box(1,2,3);instance base=place(pin);instance slider=place(body);mate anchor=ground(base);mate joint=prismatic(base,slider,travel=3,travel_limit=[0,10])";
    ok(&mut m, "eval", json!({"code":code,"out":["drive.step"]}));
    let q = json!({"kind":"motion","steps":3,"duration":1,"drives":[{"joint":"joint","coordinate":"travel","from":3,"to":0}],"pairs":[["base","slider"]]});
    let motion = ok(&mut m, "inspect", json!({"query":q}));
    assert_eq!(motion["frames"].as_array().unwrap().len(), 3);
    let page = ok(
        &mut m,
        "inspect",
        json!({"file":"drive.step","query":{"kind":"reference"}}),
    );
    let assembly = format!(
        "external g=asset(\"drive.step\",assembly=true,sha256={});instance first=place(g);instance second=place(g,at=(50,0,0))",
        page["asset"]["sha256"]
    );
    let built = ok(
        &mut m,
        "eval",
        json!({"code":assembly,"out":["tree.step","tree.fscene"]}),
    );
    assert_eq!(built["parts"].as_object().unwrap().len(), 4);
    let report = ok(
        &mut m,
        "inspect",
        json!({"file":"tree.step","query":{"kind":"export","compare":{}}}),
    );
    assert_eq!(report["verified"], true, "{report}");
    let page = ok(
        &mut m,
        "inspect",
        json!({"file":"tree.step","query":{"kind":"reference"}}),
    );
    assert!(page["members"][0]["path"].as_array().unwrap().len() >= 2);
    let scene: Json =
        serde_json::from_slice(&fs::read(dir.path().join("tree.fscene")).unwrap()).unwrap();
    assert_eq!(scene["schema"], "fanshape.render_scene.v2");
    for object in scene["objects"].as_array().unwrap() {
        assert_eq!(
            object["normals"].as_array().unwrap().len(),
            object["triangles"].as_array().unwrap().len()
        );
    }
    assert_eq!(scene["groups_to_world"]["second"]["origin"][0], 50.);
    let subset = json!(["first", "first/member_1", "second/member_1"]);
    for kind in ["bom", "scene"] {
        let filtered = ok(
            &mut m,
            "inspect",
            json!({"selection":subset,"query":{"kind":kind}}),
        );
        if kind == "bom" {
            assert_eq!(filtered["quantity"], 3);
        } else {
            assert_eq!(filtered["objects"].as_object().unwrap().len(), 3);
        }
    }
    let collapsed = ok(
        &mut m,
        "inspect",
        json!({"query":{"kind":"assembly","expanded":false}}),
    );
    assert!(collapsed.get("leaves").is_none());
    assert_eq!(collapsed["instances"].as_object().unwrap().len(), 2);
    ok(
        &mut m,
        "export",
        json!({"paths":["subset.brep","explode.png"],"selection":["first","second/member_1"],"preview":{"explode":10,"ghost":["first"]}}),
    );
    let count = ok(&mut m, "inspect", json!({"file":"subset.brep"}));
    assert_eq!(count["asset"]["solids"], 3);
    let comparison = ok(
        &mut m,
        "inspect",
        json!({"file":"subset.brep","query":{"kind":"export","compare":{"selection":subset}}}),
    );
    assert_eq!(comparison["verified"], true);
}
fn number(v: &Json) -> f64 {
    v.as_f64().unwrap()
}
#[test]
fn project_parts_and_nested_rigid_groups_follow_parent_poses_and_package() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let mut m = TestSession::new(root);
    fs::create_dir(root.join("module")).unwrap();
    let h = cad(&mut m, "module/pin.brep", "part p=cyl(1,4)");
    let child = reference("pin.brep", &h)
        + "part stock=box(10,8,2);let face=datum_plane(stock,faces(normal=z),u=x);instance base=place(stock,at=(3,0,0));instance peg=place(pin,at=(3,0,3));mate f=ground(base);mate g=ground(peg)";
    fs::write(root.join("module/part.iforge"), &child).unwrap();
    let source = format!(
        r#"external drive=asset("module/part.iforge",assembly=true,sha256="{}")
external block=asset("module/part.iforge",part="stock",sha256="{}")
let mount=datum_child(drive,"base/face")
let axle=datum_axis(drive,faces(axis=z),child="peg")
let tip=datum_plane(drive,faces(normal=z),child="peg")
let seat=datum_plane(drive,faces(normal=z),child="base")
let top=datum_plane(block,faces(normal=z))
instance right=place(drive,axis=z,angle=90,at=(10,0,0))
instance left=place(drive,at=(-10,0,0))
instance center=place(block)
mate hold=ground(right)"#,
        "0".repeat(64),
        "0".repeat(64)
    );
    fs::write(root.join("top.iforge"), &source).unwrap();
    let info = ok(
        &mut m,
        "inspect",
        json!({"file":"top.iforge","query":{"kind":"assets"}}),
    );
    let sha = info["assets"]["drive"]["actual_sha256"].as_str().unwrap();
    let built = ok(
        &mut m,
        "eval",
        json!({"file":"top.iforge","asset_updates":{"drive":{"sha256":sha},"block":{"sha256":sha}},"out":["all.step"],"bundle":"packed"}),
    );
    assert_eq!(built["parts"].as_object().unwrap().len(), 5);
    let pose = ok(
        &mut m,
        "inspect",
        json!({"query":{"kind":"assembly","measurements":[
            {"id":"peg_offset","type":"projected_displacement","a":"right","b":"right/peg","da":[1,0,0]},
            {"id":"height","type":"point_distance","a":"right/base","b":"right/peg","range":[2.999,3.001]}
        ]}}),
    );
    assert!((number(&pose["measurements"][0]["value"]) - 3.).abs() < 1e-6);
    assert_eq!(pose["measurements"][1]["status"], "pass");
    let datums = ok(&mut m, "inspect", json!({"query":"datums"}));
    for (name, child, x, z) in [
        ("tip", "peg", 3., 5.),
        ("seat", "base", 3., 1.),
        ("top", "", 0., 1.),
    ] {
        let entry = &datums["entries"][name];
        assert_eq!(
            entry["binding"]["child"].as_str().unwrap_or_default(),
            child
        );
        let origin = &entry["frame"]["origin"];
        assert!(
            (number(&origin[0]) - x).abs() < 1e-6 && (number(&origin[2]) - z).abs() < 1e-6,
            "{entry}"
        );
    }
    // Never reuse a previous leaf binding after a selector changes or fails.
    for (selector, count) in [("faces(normal=x)", 0), ("faces(type=plane)", 2)] {
        let draft = source.replace(&"0".repeat(64), sha).replace(
            "tip=datum_plane(drive,faces(normal=z)",
            &format!("tip=datum_plane(drive,{selector}"),
        );
        let failed = m.call("eval", json!({"code":draft}));
        assert_eq!(failed["error"]["code"], "E_SELECTION", "{failed}");
        assert_eq!(failed["error"]["line"], 5);
        assert_eq!(
            failed["error"]["selection"]["object_path"],
            "definitions/drive/peg/datum_plane"
        );
        assert_eq!(failed["error"]["selection"]["candidate_count"], count);
        assert_eq!(failed["state_changed"], false);
        assert_eq!(ok(&mut m, "inspect", json!({"query":"datums"})), datums);
    }
    let deps = ok(&mut m, "inspect", json!({"query":{"kind":"assets"}}));
    assert_eq!(deps["assets"]["drive/pin"]["file_status"], "pinned");
    assert_eq!(deps["assets"]["block/pin"]["actual_sha256"], h);
    assert!((number(&built["parts"]["right/peg"]["centroid"][1]) - 3.).abs() < 1e-6);
    let bom = ok(&mut m, "inspect", json!({"query":{"kind":"bom"}}));
    assert_eq!(bom["quantity"], 5);
    assert_eq!(bom["items"].as_array().unwrap().len(), 2, "{bom}");
    let scene = ok(
        &mut m,
        "inspect",
        json!({"query":{"kind":"scene"},"part":"right"}),
    );
    assert_eq!(scene["objects"]["right/peg"]["parent"], "right");
    let checked = ok(
        &mut m,
        "inspect",
        json!({"file":"all.step","query":{"kind":"export","compare":{}}}),
    );
    assert_eq!(checked["verified"], true, "{checked}");
    fs::rename(root.join("module"), root.join("removed")).unwrap();
    fs::rename(root.join("packed"), root.join("offline")).unwrap();
    drop(m);
    let mut m = TestSession::new(root);
    let restored = ok(&mut m, "eval", json!({"file":"offline/main.iforge"}));
    assert_eq!(restored["parts"], built["parts"]);
}

#[test]
fn shared_identity_budgets_and_conflicting_refreshes() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut m = TestSession::new(root);
    let h = cad(&mut m, "pin.stp", "part p=box(2,2,3)");
    let h2 = cad(&mut m, "next.step", "part p=box(2,2,4)");
    let src = reference("pin.stp", &h);
    fs::write(root.join("draft.iforge"), src.clone() + "part x=unknown(4)").unwrap();
    let deps = ok(
        &mut m,
        "inspect",
        json!({"file":"draft.iforge","query":{"kind":"assets"}}),
    );
    assert_eq!(deps["assets"]["pin"]["file_status"], "pinned");
    assert_eq!(deps["assets"]["pin"]["users_known"], false);
    fs::copy(root.join("pin.stp"), root.join("other.step")).unwrap();
    let mut source = src.clone()
        + &src.replace(" pin=", " same=")
        + &src
            .replace(" pin=", " second=")
            .replace("pin.stp", "other.step")
        + "param shift=0;";
    for i in 0..100 {
        let def = ["pin", "same", "second"][i % 3];
        source += &format!("instance p{i}=place({def},at=(shift+{},0,0));", i * 3);
    }
    let r = ok(&mut m, "eval", json!({"code":source,"profile":true}));
    for key in ["catalogs", "members", "definitions"] {
        assert_eq!(r["profile"]["assets"][key], 1);
    }
    assert_eq!(r["profile"]["pinned_files"], 1);
    let bom = ok(&mut m, "inspect", json!({"query":{"kind":"bom"}}));
    assert_eq!(bom["items"][0]["quantity"], 100);
    fs::copy(root.join("next.step"), root.join("pin.stp")).unwrap();
    for name in ["pin", "same"] {
        let e = m.call(
            "eval",
            json!({"asset_updates":{(name):{"sha256":h2,"member":1}}}),
        );
        assert_eq!(e["error"]["code"], "E_ASSET_CHANGED", "{e}");
        assert_eq!(e["state_changed"], false);
    }
    let r = ok(&mut m, "eval", json!({"set":{"shift":2},"profile":true}));
    assert_eq!(r["rebuilt"], json!([]));
    assert_eq!(r["profile"]["assets"]["catalogs"], 0);
    let r = ok(
        &mut m,
        "eval",
        json!({"asset_updates":{"pin":{"sha256":h2,"member":1},"same":{"sha256":h2,"member":1}}}),
    );
    assert_eq!(r["parts"]["p0"]["size"][2], 4.);
    assert!(m.call("export", json!({"paths":["pin.stp"]}))["error"].is_object());
}
#[test]
fn paired_static_frames_constrain_independent_coordinates() {
    let dir = tempfile::tempdir().unwrap();
    let mut m = TestSession::new(dir.path());
    let prefix = "part body=box(1,2,3);instance a=place(body);instance b=place(body,at=(3,0,4),axis=z,angle=48);let f=datum((0,0,0));mate g=ground(a);mate test=";
    for (op, extra, dof) in [
        ("point", "", 3),
        ("plane", "", 3),
        ("axis", "", 2),
        ("parallel", "", 4),
        ("angle", ",value=28", 5),
        ("offset", ",value=-4", 5),
        ("frame", "", 0),
        ("distance", ",value=0", 3),
        ("distance", ",value=9", 5),
    ] {
        let code = format!("{prefix}mate_{op}(a,b,fa=f,fb=f{extra})");
        let r = ok(&mut m, "eval", json!({"code":code}));
        assert_eq!(r["assembly"]["dof"], dof, "{op}");
        let p = r["parts"]["b"]["centroid"].as_array().unwrap();
        if op == "distance" && dof == 5 {
            assert!((p.iter().map(|x| number(x).powi(2)).sum::<f64>().sqrt() - 9.).abs() < 0.001);
        }
        if op == "offset" {
            assert!((number(&p[2]) + 4.).abs() < 0.001);
        }
        if op == "frame" {
            assert!((number(&r["parts"]["b"]["size"][0]) - 1.).abs() < 0.001);
        }
    }
    for op in [
        "mate_plane(a,b,fa=f)",
        "mate_point(a,b,pa=(0,0,0),fa=f,fb=f)",
        "mate_distance(a,b,-1)",
    ] {
        assert_eq!(
            m.call("eval", json!({"code":format!("{prefix}{op}")}))["state_changed"],
            false
        );
    }
}

#[test]
fn explicit_member_remapping_survives_reorder_and_invalidates_local_interface() {
    let tmp = tempfile::tempdir().unwrap();
    let mut m = TestSession::new(tmp.path());
    let old = cad(&mut m, "old.step", "part a=cyl(3,7);part b=box(2,3,4)");
    let new = cad(&mut m, "new.step", "part a=box(2,3,4);part b=cyl(3,8)");
    let src = reference("old.step", &old)
        + "let axis=datum_axis(pin,faces(axis=z,radius=3));part adapter=box(3,4,1)";
    let built = ok(&mut m, "eval", json!({"code":src}));
    assert_eq!(built["parts"].as_object().unwrap().len(), 1);
    let wrong = ok(
        &mut m,
        "inspect",
        json!({"query":{"kind":"asset_diff","name":"pin","path":"new.step"}}),
    );
    assert_eq!(wrong["buildable"], false);
    assert_eq!(wrong["member_confirmation_required"], true);
    let change = json!({"pin":{"member":2,"path":"new.step","sha256":new}});
    let updated = ok(&mut m, "eval", json!({"asset_updates":change}));
    assert_eq!(updated["assets"]["pin"]["summary"]["size"][2], 8.);
    let q = ok(
        &mut m,
        "inspect",
        json!({"query":{"kind":"definition","name":"pin","detail":{"kind":"edges"}}}),
    );
    assert_eq!(q["space"], "part");
    let cycle = format!(
        r#"external p=asset("loop.iforge",assembly=true,sha256="{old}");instance one=place(p)"#
    );
    fs::write(tmp.path().join("loop.iforge"), cycle).unwrap();
    assert_eq!(
        m.call("eval", json!({"file":"loop.iforge"}))["error"]["code"],
        "E_DEPENDENCY"
    );
}

#[test]
fn two_levels_of_rotated_projects_preserve_leaf_pose_in_step_and_motion() {
    let dir = tempfile::tempdir().unwrap();
    let mut m = TestSession::new(dir.path());
    let root = dir.path();
    let mut import = |file: &str, content: &str| {
        fs::write(root.join(file), content).unwrap();
        let raw = format!(
            r#"external sub=asset("{file}",assembly=true,sha256="{}");instance module=place(sub,at=(8,0,0),axis=z,angle=90)"#,
            "0".repeat(64)
        );
        fs::write(root.join("check.iforge"), &raw).unwrap();
        let report = ok(
            &mut m,
            "inspect",
            json!({"file":"check.iforge","query":{"kind":"assets"}}),
        );
        raw.replace(
            &"0".repeat(64),
            report["assets"]["sub"]["actual_sha256"].as_str().unwrap(),
        )
    };
    let inner = import(
        "a.iforge",
        "part p=box(1,2,3);instance pad=place(p,at=(4,0,0))",
    );
    let outer = import("b.iforge", &inner);
    let code = outer
        + ";part p=box(2,2,2);instance bed=place(p);mate fixed=ground(bed);mate slide=prismatic(bed,module,fa=datum((8,0,0),u=y,v=(-1,0,0)),travel=0)";
    let built = ok(
        &mut m,
        "eval",
        json!({"code":code,"out":["nested.step","nested.fscene"],"bundle":"complete"}),
    );
    let c = &built["parts"]["module/module/pad"]["centroid"];
    assert!((number(&c[0]) - 4.).abs() < 0.001 && (number(&c[1]) - 8.).abs() < 0.001);
    let r = ok(
        &mut m,
        "inspect",
        json!({"file":"nested.step","query":{"kind":"export","compare":{}}}),
    );
    assert_eq!(r["verified"], true, "{r}");
    let tree = ok(
        &mut m,
        "inspect",
        json!({"file":"nested.step","query":{"kind":"tree"}}),
    );
    let leaf = tree["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .max_by_key(|row| row["path"].as_array().unwrap().len())
        .unwrap();
    assert!(leaf["path"].as_array().unwrap().len() >= 3, "{tree}");
    let node = ok(
        &mut m,
        "inspect",
        json!({"file":"nested.step","query":{"kind":"node","path":leaf["path"],"reference":{"member":1}}}),
    );
    let world = &node["members"][0]["summary"]["centroid"];
    for axis in 0..3 {
        assert!(
            (number(&world[axis]) - number(&c[axis])).abs() < 1e-6,
            "{node}"
        );
    }
    let q = json!({"kind":"motion","steps":2,"duration":1,"drives":[{"joint":"slide","coordinate":"travel","from":0,"to":5}],"pairs":[["bed","module/module/pad"]]});
    let r = ok(&mut m, "inspect", json!({"query":q}));
    assert!(
        (number(&r["frames"][1]["poses"]["module/module/pad"]["origin"][2]) - 5.).abs() < 0.001
    );
    remove_fixture(root.join("a.iforge"));
    remove_fixture(root.join("b.iforge"));
    let after = ok(&mut m, "eval", json!({"file":"complete/main.iforge"}));
    assert_eq!(after["parts"], built["parts"]);
}

#[test]
fn layout_chooses_one_cached_lod_per_definition_from_the_camera_scale() {
    let dir = tempfile::tempdir().unwrap();
    let mut m = TestSession::new(dir.path());
    let code = "part ball=sphere(11);instance balls=place_array(ball,linear(2,(30,0)),fixed=true)";
    ok(
        &mut m,
        "eval",
        json!({"code":code,"cache":"lod","out":["design.iforge"]}),
    );
    for (span, expected) in [(2000, 0), (40, 1)] {
        let zoom = ok(
            &mut m,
            "eval",
            json!({"file":"design.iforge","cache":"lod","mode":"layout","summary":true,"preview":{"center":[0,0,0],"span":span},"out":[format!("zoom{span}.png")]}),
        );
        assert_eq!(zoom["part_count"], 2);
        assert!(zoom.get("objects").is_none());
        assert_eq!(zoom["profile"]["fine_meshes_loaded"], expected);
        assert_eq!(zoom["profile"]["meshes_loaded"], 1);
        assert_eq!(zoom["verified"], false);
    }
}
