use fanshape_core::Engine;
use fanshape_lang::{Params, set};
use fanshape_occt::OcctKernel;
const PLATE: &str = include_str!("../../../examples/plate.iforge");
#[test]
fn designs() {
    let mut e = Engine::new(OcctKernel::new().unwrap());
    for s in [
        PLATE,
        include_str!("../../../examples/flange.iforge"),
        include_str!("../../../examples/bracket.iforge"),
        include_str!("../../../examples/shaft.iforge"),
        include_str!("../../../examples/enclosure.iforge"),
        "part a=box(50,40,10)| hole(d=5,cbore=8,cbdepth=3,at=(-10,0)) | hole(d=6,csink=10,at=(10,0))",
        "part a=extrude(profile([(0,0),line((10,0)),arc((15,5),(10,10)),(0,10)]),5) | rotate(z,45) | mirror(x)",
        "part a=box(80,60,10) | pocket(rect(15,15),4) | hole(d=5,at=(-20,0),tag=drill) | chamfer(edges(from=drill,rim=top_inner),0.5)",
        "part a=box(50,30,25) | fillet(edges(axis=z,length>20),2) | hole(d=4,at=linear(2,(10,0)))",
        "part a=extrude(circle(5),10) | add(box(6,6,6,at=(0,0,10))) | intersect(box(12,12,8))",
    ] {
        e.rebuild(s.into())
            .unwrap_or_else(|err| panic!("{s}: {err:?}"));
        e.inspect(None, true, None).unwrap();
    }
}
#[test]
fn updates() {
    let mut e = Engine::new(OcctKernel::new().unwrap());
    let s = format!("{PLATE}\npart other=pipe(10,5,5)");
    let a = e.rebuild(s.clone()).unwrap();
    let b = e
        .rebuild(set(&s, &Params::from([("width".into(), 160.)])).unwrap())
        .unwrap();
    assert_ne!(a["parts"]["plate"], b["parts"]["plate"]);
    assert_eq!(b["rebuilt"], serde_json::json!(["plate"]));
    for bad in [
        "box(-1,3,4)",
        "cyl(12,5)|hole(d=4,at=(8,8))",
        "box(30,30,5)|hole(d=5)|slot(10,3,at=(4,0))",
        "box(30,30,5)|hole(d=5,angle=90)",
        "box(30,30,5)|fillet(edges(axis>z),1)",
        "box(10,10,4)|hole(d=2,at=(20,0))",
        "box(4,4,4)|fillet(vertical,9)",
        "box(4,4,4)|cut(sphere(2,at=(10,10,10)))",
        "box(4,4,4)|fillet(edges(axis=z,unique=true),1)",
        "extrude(polygon([(0,0),(2,2),(0,2),(2,0)]),2)",
    ] {
        assert!(e.rebuild(format!("part a={bad}")).is_err(), "{bad}");
        assert_eq!(e.inspect(None, false, None).unwrap()["parts"], b["parts"]);
    }
}
#[test]
fn exact_workplanes_and_patterns() {
    use std::f64::consts::PI;
    let mut e = Engine::new(OcctKernel::new().unwrap());
    for face in ["top", "bottom", "front", "back", "left", "right"] {
        let source = format!(
            "part block=box(40,40,40)|hole(d=4,depth=9,face={face},cbore=8,cbdepth=2,at=[(-8,0),(8,0)])"
        );
        let result = e.rebuild(source).unwrap();
        let measured = result["parts"]["block"]["volume"].as_f64().unwrap();
        assert!((measured - (64000. - 2. * PI * (4. * 7. + 16. * 2.))).abs() < 1e-6);
    }
    for (source, expected) in [
        (
            "cyl(30,5)|hole(d=8,at=radial(8,20))",
            5. * (900. - 8. * 16.) * PI,
        ),
        (
            "box(30,30,6)|slot(12,4,depth=2)",
            5400. - 2. * (8. * 4. + 4. * PI),
        ),
        ("box(30,30,6)|pocket(rect(12,4),depth=2)", 5400. - 96.),
        (
            "box(30,30,6)|cut(cyl(2,8),at=grid(3,3,20,20))",
            5400. - 9. * 4. * 6. * PI,
        ),
        ("box(8,6,4)|add(box(8,6,4,at=(8,0,0)))", 384.),
        ("box(8,6,4)|intersect(box(8,6,4,at=(4,0,0)))", 96.),
        (
            "revolve(polygon([(2,0),(5,0),(5,8),(2,8)]),axis=y)",
            168. * PI,
        ),
        (
            "extrude(profile([(0,0),(6,0),arc((9,3),(6,6)),(0,6)]),3)",
            3. * (36. + 4.5 * PI),
        ),
    ] {
        let result = e.rebuild(format!("part s={source}")).unwrap();
        let actual = result["parts"]["s"]["volume"].as_f64().unwrap();
        assert!(
            (actual / expected - 1.).abs() < 1e-6,
            "{source}: {actual} vs {expected}"
        );
    }
}
#[test]
fn queries_and_selection_are_revision_local() {
    use serde_json::json;
    let mut e = Engine::new(OcctKernel::new().unwrap());
    let source = "part left_block=box(10,6,4)\npart right_block=box(6,6,6)|align(x,min,15)";
    let a = e.rebuild(source.into()).unwrap();
    let r = e.rebuild(source.into()).unwrap();
    assert_eq!(a["parts"], r["parts"]);
    assert_eq!(r["rebuilt"], json!([]));
    let dist = json!({"kind":"distance","a":"left_block","b":"right_block"});
    let d = e.inspect(None, false, Some(&dist)).unwrap()["distance"]
        .as_f64()
        .unwrap();
    assert!((d - 10.).abs() < 1e-6);
    for (axis, length) in [("x", 20.), ("y", 28.), ("z", 32.)] {
        let q = json!({"kind":"section","axis":axis,"offset":0.1});
        let section = e.inspect(Some("left_block"), false, Some(&q)).unwrap();
        assert_eq!(section["edges"], 4);
        assert!((section["length"].as_f64().unwrap() - length).abs() < 1e-6);
    }
    let bad = json!({"kind":"section","offset":"not a length"});
    assert!(e.inspect(None, false, Some(&bad)).is_err());
    for normal in ["x", "y"] {
        let source = format!("part p=box(10,6,4)|fillet(edges(axis=z,normal={normal}),1)");
        let r = e.rebuild(source).unwrap();
        let expected = 240. - (4. - std::f64::consts::PI) * 4.;
        assert!((r["parts"]["p"]["volume"].as_f64().unwrap() - expected).abs() < 1e-6);
    }
}

#[test]
fn agent_scene_query_exposes_stable_frames_and_semantic_anchors() {
    use serde_json::json;
    let mut e = Engine::new(OcctKernel::new().unwrap());
    e.rebuild("part bracket=box(20,10,4)|hole(d=3,at=(5,0))".into())
        .unwrap();
    let scene = e
        .inspect(None, false, Some(&json!({"kind":"scene"})))
        .unwrap();
    assert_eq!(scene["schema"], "fanshape.scene.v1");
    assert_eq!(scene["coordinate_system"]["units"], "mm");
    assert_eq!(scene["coordinate_system"]["up"], "z");
    assert_eq!(scene["objects"]["bracket"]["kind"], "part");
    assert_eq!(
        scene["objects"]["bracket"]["anchors"]["axis_z"]["direction"],
        json!([0., 0., 1.])
    );
    assert!(scene["objects"]["bracket"]["anchors"]["bbox_center"]["point"].is_array());
    assert!(
        scene["objects"]["bracket"]["semantic_anchors"]
            .as_array()
            .is_some_and(|a| { a.iter().any(|item| item["kind"] == "mounting_face") })
    );
    assert!(scene["relationships"].is_array());
}

#[test]
fn agent_scene_query_uses_instance_world_frames() {
    use serde_json::json;
    let mut e = Engine::new(OcctKernel::new().unwrap());
    e.rebuild(include_str!("../../../examples/indexing-lever.iforge").into())
        .unwrap();
    let scene = e
        .inspect(None, false, Some(&json!({"kind":"scene"})))
        .unwrap();
    assert_eq!(scene["objects"]["stop"]["kind"], "instance");
    assert_eq!(
        scene["objects"]["stop"]["frame"]["origin"],
        json!([0., 40., 0.])
    );
    assert_eq!(scene["relationships"][0]["source"], "assembly");
    assert!(scene["assembly"]["mates"].is_object());
}

#[test]
fn table_fusion_preserves_order_even_with_a_warm_ordinary_add_cache() {
    let mut e = Engine::new(OcctKernel::new().unwrap());
    let manual =
        "part p=box(4,2,2,at=(0,0,0))|add(box(4,2,2,at=(6,0,0)))|add(box(4,2,2,at=(3,0,0)))";
    let ok = e.rebuild(manual.into()).unwrap();
    let table = "template pad(x)=box(4,2,2,at=(x,0,0))\npart p=fuse_rows(pad,[[0],[6],[3]])";
    // Ordinary add may join through a later bridge; rows require connectivity after each join.
    for engine in [&mut e, &mut Engine::new(OcctKernel::new().unwrap())] {
        let err = engine.rebuild(table.into()).unwrap_err();
        assert_eq!(err.code, "E_TOPOLOGY");
        assert!(
            err.reason.contains("template pad called at line 2, row 2"),
            "{err:?}"
        );
    }
    assert_eq!(e.inspect(None, false, None).unwrap()["parts"], ok["parts"]);
    let invalid_first = "template pair(x)=box(2,2,2)|add(box(2,2,2,at=(x,0,0)))\npart p=box(24,10,1)|cut(fuse_rows(pair,[[6]]))";
    let err = e.rebuild(invalid_first.into()).unwrap_err();
    assert_eq!(err.code, "E_TOPOLOGY");
    assert!(err.reason.contains("row 1"), "{err:?}");
    let good = e.rebuild(table.replace("[6],[3]", "[3],[6]")).unwrap();
    assert!((good["parts"]["p"]["volume"].as_f64().unwrap() - 40.).abs() < 1e-6);
    let varying = "param web=4;template rib(x,h,a)=box(8,web,h)|rotate(axis=z,angle=a)|move(x,0,0);let stations=[(0,10,0),(5,14,8),(10,12,-5)];part p=fuse_rows(rib,stations)";
    let first = e.rebuild(varying.into()).unwrap();
    let changed = e.rebuild(varying.replace("web=4", "web=5")).unwrap();
    assert!(
        changed["parts"]["p"]["volume"].as_f64().unwrap()
            > first["parts"]["p"]["volume"].as_f64().unwrap()
    );
}
