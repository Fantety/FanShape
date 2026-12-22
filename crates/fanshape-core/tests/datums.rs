use fanshape_core::{Engine, session::Session};
use fanshape_kernel::geometry::{Frame, norm, sub};
use fanshape_occt::OcctKernel;
use serde_json::{Value as Json, json};

fn engine() -> Engine<OcctKernel> {
    Engine::new(OcctKernel::new().unwrap())
}
fn scene(e: &Engine<OcctKernel>) -> Json {
    e.inspect(None, false, Some(&json!({"kind":"scene"})))
        .unwrap()
}
fn xyz(value: &Json) -> [f64; 3] {
    serde_json::from_value(value.clone()).unwrap()
}
fn frame(value: &Json) -> Frame {
    Frame::new(xyz(&value["origin"]), xyz(&value["u"]), xyz(&value["v"])).unwrap()
}
fn near(a: [f64; 3], b: [f64; 3]) {
    assert!(norm(sub(a, b)) < 1e-7, "{a:?} != {b:?}");
}
fn same_frame(a: Frame, b: Frame) {
    near(a.origin(), b.origin());
    near(a.u(), b.u());
    near(a.v(), b.v());
    near(a.normal(), b.normal());
}

#[test]
fn offsets_use_parent_axes_and_rotations_do_not_orbit_the_parent_origin() {
    let mut e = engine();
    e.rebuild(
        "part block=box(4,2,6);
let carrier=datum((10,20,30),(0,1,0),(-1,0,0));
let seat=datum_relative(carrier,offset=(5,2,3),axis=x,angle=90);
let tip=datum_relative(seat,offset=(0,0,4));
let identity_offset=datum_relative(carrier);
instance placed=place(block,frame=tip)"
            .into(),
    )
    .unwrap();
    let data = scene(&e);
    let named = &data["source_datums"];
    assert_eq!(named["space"], "consumer_defined");
    assert_eq!(named["frame_mapping"], "datum_to_consumer");
    let seat = frame(&named["entries"]["seat"]["frame"]);
    near(seat.origin(), [8., 25., 33.]);
    near(seat.u(), [0., 1., 0.]);
    near(seat.v(), [0., 0., 1.]);
    near(seat.normal(), [1., 0., 0.]);
    let tip = frame(&named["entries"]["tip"]["frame"]);
    near(tip.origin(), [12., 25., 33.]);
    same_frame(tip, frame(&data["objects"]["placed"]["frame"]));
    same_frame(
        frame(&named["entries"]["identity_offset"]["frame"]),
        frame(&named["entries"]["carrier"]["frame"]),
    );
    assert_eq!(named["entries"]["seat"]["source_line"], 3);
    assert_eq!(named["entries"]["seat"]["operation"], "datum_relative");
}

#[test]
fn alignment_maps_an_arbitrary_local_interface_to_the_complete_target_frame() {
    let mut e = engine();
    e.rebuild("part block=box(4,2,6);
let local=datum_relative(datum((3,-2,4)),axis=(1,2,3),angle=37);
let target=datum_relative(datum((40,50,60)),axis=(2,-3,1),angle=-28);
let placement=datum_align(local,target);
let alias=placement;
instance a=place(block,frame=placement);instance spare=place(block,at=(90,0,0));mate fixed=ground(a)".into()).unwrap();
    let data = scene(&e);
    let entries = &data["source_datums"]["entries"];
    let pose = frame(&data["objects"]["a"]["frame"]);
    let local = frame(&entries["local"]["frame"]);
    let target = frame(&entries["target"]["frame"]);
    same_frame(pose.compose(local), target);
    same_frame(pose, frame(&entries["placement"]["frame"]));
    same_frame(pose, frame(&entries["alias"]["frame"]));
    for p in [
        [0.; 3],
        [1., 0., 0.],
        [0., 1., 0.],
        [0., 0., 1.],
        [4., -3., 2.],
    ] {
        near(pose.transform(local.transform(p)), target.transform(p));
    }
    let focused = e
        .inspect(Some("a"), false, Some(&json!({"kind":"scene"})))
        .unwrap();
    assert_eq!(focused["source_datums"], data["source_datums"]);
    assert_eq!(focused["objects"].as_object().unwrap().len(), 1);
}

#[test]
fn the_same_datum_expressions_work_for_sketches_sections_and_joint_frames() {
    let mut e = engine();
    let code="let carrier=datum((10,20,30),(0,1,0),(-1,0,0));
let section_frame=datum_relative(carrier,offset=(2,0,0),axis=y,angle=90);
let s=sketch([pt(a,-2,-1),pt(b,2,-1),pt(c,2,1),pt(d,-2,1)],
[segment(ab,a,b),segment(bc,b,c),segment(cd,c,d),segment(da,d,a)],
[fix(a,-2,-1),fix(b,2,-1),fix(c,2,1),fix(d,-2,1)],frame=section_frame);
part prism=extrude(s,6);
part blended=loft([section(rect(4,2),frame=section_frame),section(rect(4,2),frame=datum_relative(section_frame,offset=(0,0,6)))],ruled=true)";
    e.rebuild(code.into()).unwrap();
    let data = scene(&e);
    let expected =
        frame(&data["source_datums"]["entries"]["section_frame"]["frame"]).transform([0., 0., 3.]);
    for name in ["prism", "blended"] {
        near(
            xyz(&data["objects"][name]["anchors"]["centroid"]["point"]),
            expected,
        );
        assert!((data["objects"][name]["summary"]["volume"].as_f64().unwrap() - 48.).abs() < 1e-7);
    }
    e.rebuild(
        "part block=box(4,2,6);
let along_x=datum_relative(datum((0,0,0)),axis=y,angle=90);
let joint_frame=datum_align(datum((0,0,0)),along_x);
instance base=place(block);instance slide=place(block);mate fixed=ground(base);
mate guide=prismatic(base,slide,fa=along_x,fb=joint_frame,travel=5)"
            .into(),
    )
    .unwrap();
    let data = scene(&e);
    near(
        xyz(&data["objects"]["slide"]["frame"]["origin"]),
        [5., 0., 0.],
    );
    assert_eq!(
        data["source_datums"]["entries"].as_object().unwrap().len(),
        2
    );
}

#[test]
fn parameter_rebuild_failure_rollback_and_reset_publish_datums_atomically() {
    let mut s = Session::new(engine());
    let code = "param offset=12;param size=4;part block=box(size,2,6);let base=datum((0,0,0),(0,1,0),(-1,0,0));let target=datum_relative(base,offset=(offset,0,0));let tip=datum((0,0,3));let pose=datum_align(tip,target);instance pin=place(block,frame=pose);mate fixed=ground(pin)";
    let built = s.call("eval", json!({"code":code}));
    assert!(built.get("error").is_none(), "{built}");
    let original = s.call("inspect", json!({"query":{"kind":"scene"}}));
    s.call("tx", json!({"action":"checkpoint","tag":"before"}));
    let changed = s.call("eval", json!({"set":{"offset":19}}));
    assert!(changed.get("error").is_none(), "{changed}");
    assert_eq!(changed["rebuilt"], json!([]));
    let updated = s.call("inspect", json!({"query":{"kind":"scene"}}));
    near(
        xyz(&updated["source_datums"]["entries"]["target"]["frame"]["origin"]),
        [0., 19., 0.],
    );
    near(
        xyz(&updated["objects"]["pin"]["frame"]["origin"]),
        [0., 19., -3.],
    );
    for changes in [json!({"offset":1e10}), json!({"offset":21,"size":-1})] {
        let fail = s.call("eval", json!({"set":changes}));
        assert!(fail.get("error").is_some(), "{fail}");
        assert_eq!(fail["state_changed"], false);
        assert_eq!(
            s.call("inspect", json!({"query":{"kind":"scene"}})),
            updated
        );
    }
    let rollback = s.call("tx", json!({"action":"rollback","tag":"before"}));
    assert!(rollback.get("error").is_none(), "{rollback}");
    let restored = s.call("inspect", json!({"query":{"kind":"scene"}}));
    assert_eq!(restored["source_datums"], original["source_datums"]);
    assert_eq!(restored["objects"], original["objects"]);
    s.call("tx", json!({"action":"reset"}));
    let built = s.call("eval", json!({"code":"part p=box(1,2,3)"}));
    assert!(built.get("error").is_none());
    assert_eq!(
        s.call("inspect", json!({"query":{"kind":"scene"}}))["source_datums"]["entries"],
        json!({})
    );
}

#[test]
fn invalid_or_out_of_range_datums_never_replace_a_committed_scene() {
    let mut e = engine();
    e.rebuild("part block=box(4,2,6);let valid=datum((1,2,3))".into())
        .unwrap();
    let original = scene(&e);
    for (expression, code, evidence) in [
        (
            "datum_relative(datum((0,0,0)),axis=(0,0,0))",
            "E_DATUM",
            "axis",
        ),
        (
            "datum_relative(datum((0,0,0)),offset=(1,2))",
            "E_TYPE",
            "coordinates",
        ),
        (
            "datum_relative(datum((9e8,0,0)),offset=(9e8,0,0))",
            "E_DATUM",
            "origin",
        ),
        (
            "datum_align(datum((9e8,0,0)),datum((-9e8,0,0)))",
            "E_DATUM",
            "origin",
        ),
        (
            "datum_align(datum((0,0,0),(1,0,0),(1,1,0)),datum((0,0,0)))",
            "E_DATUM",
            "perpendicular",
        ),
    ] {
        // The unused name is still validated, and errors retain datum expression evidence.
        let err = e
            .rebuild(format!("part block=box(4,2,6);\nlet invalid={expression}"))
            .unwrap_err();
        assert_eq!(err.line, 2, "{err:?}");
        assert_eq!(err.code, code, "{err:?}");
        assert!(err.reason.contains(evidence), "{err:?}");
        assert!(!err.feature.is_empty());
        assert_eq!(scene(&e), original);
    }
}

#[test]
fn shared_datum_dependencies_are_memoized_and_deep_consumers_fail_with_a_budget() {
    let mut e = engine();
    let mut code = "part block=box(4,2,6);let d000=datum((1,2,3));".to_string();
    for i in 1..30 {
        code.push_str(&format!(
            "let d{i:03}=datum_align(d{:03},d{:03});",
            i - 1,
            i - 1
        ));
    }
    code.push_str("instance p=place(block,frame=d029)");
    e.rebuild(code).unwrap();
    let original = scene(&e);
    near(xyz(&original["objects"]["p"]["frame"]["origin"]), [0.; 3]);
    let mut code = "part block=box(4,2,6);let d000=datum((0,0,0));".to_string();
    for i in 1..140 {
        code.push_str(&format!(
            "let d{i:03}=datum_relative(d{:03},offset=(1,0,0));",
            i - 1
        ));
    }
    code.push_str("instance p=place(block,frame=d139)");
    let err = e.rebuild(code).unwrap_err();
    assert_eq!(err.code, "E_BUDGET");
    assert!(err.reason.contains("128"));
    assert_eq!(scene(&e), original);
}

fn codes(r: &Json) -> Vec<&str> {
    r["datum_warnings"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|w| w["code"].as_str().unwrap())
        .collect()
}
#[test]
fn metadata_is_advisory_and_alias_sites_are_not_lost() {
    let mut e = engine();
    let src = "let local=datum((0,0,3),space=part,owner=pin)
let alias=local
let wrong=datum((0,0,3),space=instance,owner=a)
part pin=cyl(1,5)
part body=box(3,4,5)
instance a=place(body,frame=alias)
instance b=place(pin)
mate fix=ground(a)
mate drive=prismatic(a,b,fa=local,fb=wrong,travel=2)";
    let report = e.rebuild(src.into()).unwrap();
    assert_eq!(report["valid"], true);
    assert_eq!(
        codes(&report),
        [
            "W_DATUM_SPACE_MISMATCH",
            "W_DATUM_OWNER_MISMATCH",
            "W_DATUM_OWNER_MISMATCH"
        ]
    );
    let w = &report["datum_warnings"][0];
    assert_eq!(w["datum"], "alias");
    assert_eq!(w["declaration_line"], 2);
    assert_eq!(w["consumer_line"], 6);
    assert_eq!(w["path"], "place.frame");
    assert_eq!(w["actual"]["owner"], "pin");
    assert_eq!(w["expected"]["space"], "world");
    let actual = scene(&e);
    assert_eq!(
        actual["source_datums"]["entries"]["alias"]["alias_of"],
        "local"
    );
    let untyped = src
        .replace(",space=part,owner=pin", "")
        .replace(",space=instance,owner=a", "");
    let legacy = e.rebuild(untyped).unwrap();
    assert!(codes(&legacy).contains(&"W_DATUM_MIXED_USAGE"));
    assert_eq!(
        codes(&legacy)
            .iter()
            .filter(|c| **c == "W_DATUM_SPACE_UNSPECIFIED")
            .count(),
        1
    );
    assert_eq!(scene(&e)["objects"], actual["objects"]);
}
#[test]
fn ownership_is_not_a_build_dependency_and_mappings_preserve_both_spaces() {
    let mut e = engine();
    let src = "let base=datum((0,0,0),space=part,owner=p)
let cap=datum_relative(base,offset=(0,0,4))
let target=datum((2,3,4),space=world)
let pose=datum_align(cap,target)
part p=loft([section(rect(2,2),frame=base),section(rect(2,2),frame=cap)])
instance a=place(p,frame=pose);instance b=place(p)
mate fix=ground(a);mate rail=prismatic(a,b,fa=base,fb=cap,travel=2)";
    let report = e.rebuild(src.into()).unwrap();
    assert!(codes(&report).is_empty(), "{report}");
    let data = scene(&e);
    let named = &data["source_datums"]["entries"];
    assert_eq!(named["cap"]["owner"], "p");
    assert_eq!(named["pose"]["space"], "world");
    assert_eq!(
        named["pose"]["mapping_from"],
        json!({"space":"part","owner":"p"})
    );
    let r = e.rebuild(src.replace("mate fix=ground(a);", "")).unwrap();
    assert!(codes(&r).contains(&"W_DATUM_SEED_ONLY"));
    for (replacement, code) in [
        ("space=part,owner=a", "E_DEPENDENCY"),
        ("space=instance,owner=bad", "E_DEPENDENCY"),
        ("space=world,owner=p", "E_TYPE"),
        ("space=part", "E_TYPE"),
    ] {
        let err = e
            .rebuild(src.replace("space=part,owner=p", replacement))
            .unwrap_err();
        assert_eq!(err.code, code);
    }
}

#[test]
fn projection_requires_compatible_occurrence_and_uses_solved_not_seed_pose() {
    let mut s = Session::new(engine());
    let code = "param stroke=6
part p=box(2,3,4)
let tip=datum((1,0,2),space=part,owner=p)
let local=datum_relative(tip,offset=(stroke/2,0,0),angle=32)
let only=datum((1,2,3),space=instance,owner=b)
let other=datum((3,4,5))
instance a=place(p,at=(4,5,6),axis=(1,2,3),angle=42)
instance b=place(p,at=(99,0,0))
mate fix=ground(a)
mate guide=prismatic(a,b,travel=stroke)";
    let result = s.call("eval", json!({"code":code}));
    assert_eq!(result["valid"], true, "{result}");
    let query = json!({"query":{"kind":"datums","instance":"b"}});
    let data = s.call("inspect", query.clone());
    let entries = &data["entries"];
    let scene = s.call("inspect", json!({"query":"scene"}));
    let pose = frame(&scene["objects"]["b"]["frame"]);
    assert_ne!(pose.origin(), [99., 0., 0.]);
    same_frame(
        frame(&entries["local"]["world_frame"]),
        pose.compose(frame(&entries["local"]["frame"])),
    );
    assert!(entries["other"].get("world_frame").is_none());
    assert!(entries["only"]["world_frame"].is_object());
    let a = s.call(
        "inspect",
        json!({"query":{"kind":"datums","instance":"a","name":"only"}}),
    );
    assert!(a["entries"]["only"].get("world_frame").is_none());
    assert_eq!(
        a["entries"]["only"]["projection"]["status"],
        "owner_mismatch"
    );
    let graph = s.call(
        "inspect",
        json!({"query":{"kind":"dependencies","name":"tip"}}),
    );
    let edges = graph["edges"].as_array().unwrap();
    assert_eq!(
        edges
            .iter()
            .filter(|e| e["kind"] == "projects_through")
            .count(),
        2
    );
    assert!(
        edges
            .iter()
            .any(|e| e["kind"] == "owned_by" && e["to"] == "p")
    );
    assert!(
        edges
            .iter()
            .any(|e| e["kind"] == "consumed_by" && e["to"] == "local")
    );
    let one = s.call(
        "inspect",
        json!({"query":{"kind":"dependencies","name":"tip","direction":"upstream","limit":1}}),
    );
    assert_eq!(one["total"], 1);
    assert_eq!(one["edges"][0]["kind"], "owned_by");
    let page = s.call(
        "inspect",
        json!({"query":{"kind":"datums","offset":1,"limit":1}}),
    );
    assert_eq!(page["total"], 4);
    assert_eq!(page["entries"].as_object().unwrap().len(), 1);
    assert_eq!(s.call("inspect", query.clone()), data);
    let edit = s.call("eval", json!({"set":{"stroke":11}}));
    assert_eq!(edit["rebuilt"], json!([]));
    assert_ne!(
        s.call("inspect", query.clone())["entries"]["local"]["world_frame"],
        entries["local"]["world_frame"]
    );
    s.call("tx", json!({"action":"undo"}));
    assert_eq!(s.call("inspect", query)["entries"], *entries);
}

#[test]
fn inline_mapping_reports_named_endpoints_and_tracks_shared_origins() {
    let mut e = engine();
    let src = "let raw=datum((0,0,0))
let local=datum((1,2,3),space=part,owner=other)
part p=box(2,3,4)
part other=box(1,1,1)
instance a=place(p,frame=datum_relative(datum_align(datum_relative(local),datum_relative(raw))))
instance b=place(p)
mate fix=ground(a)
mate j=prismatic(a,b,fa=raw,travel=2)";
    let report = e.rebuild(src.into()).unwrap();
    let warnings = report["datum_warnings"].as_array().unwrap();
    assert!(
        warnings
            .iter()
            .any(|w| w["code"] == "W_DATUM_OWNER_MISMATCH"
                && w["datum"] == "local"
                && w["declaration_line"] == 2
                && w["role"] == "local"
                && w["consumer_line"] == 5)
    );
    assert!(warnings.iter().any(|w| w["code"] == "W_DATUM_MIXED_USAGE"
        && w["datum"] == "raw"
        && w["also_used_in"]["space"] == "world"));
}

#[test]
fn named_directions_match_vectors_without_acquiring_parameter_dependencies() {
    let mut e = engine();
    let src = "param y=10;param z=8;let mount=datum((y,2,0),u=y,v=z,space=world);
    let s=sketch([pt(o,0,0)],[scircle(c,o,2)],[fix(o,0,0),radius(c,2)],origin=(10,2,0),u=y,v=z);
    part p=extrude(s,6);part l=loft([s,section(circle(2),origin=(16,2,0),u=y,v=z)],ruled=true);
    part rail=sweep(rect(4,2),path([(1,2,3),(1,12,3)]),xdir=z)";
    let built = e.rebuild(src.into()).unwrap();
    let q = json!({"kind":"datums","name":"mount"});
    let data = e.inspect(None, false, Some(&q)).unwrap();
    let mount = &data["entries"]["mount"];
    near(xyz(&mount["frame"]["normal"]), [1., 0., 0.]);
    assert_eq!(mount["depends_on"].as_array().unwrap().len(), 1);
    assert_eq!(mount["depends_on"][0]["to"], "y");
    let explicit = src
        .replace("u=y,v=z", "u=(0,1,0),v=(0,0,1)")
        .replace("xdir=z", "xdir=(0,0,1)");
    let vectors = e.rebuild(explicit).unwrap();
    for name in ["p", "l", "rail"] {
        for field in ["size", "centroid"] {
            near(
                xyz(&built["parts"][name][field]),
                xyz(&vectors["parts"][name][field]),
            );
        }
    }
    e.rebuild("part rail=sweep(rect(4,2),path([(0,0,0),(0,0,12)]),xdir=(1,0))".into())
        .unwrap();
    for basis in ["u=x,v=x", "u=(0,0,0),v=y"] {
        assert_eq!(
            e.rebuild(format!("let f=datum((0,0,0),{basis});part p=box(1,1,1)"))
                .unwrap_err()
                .code,
            "E_DATUM"
        );
    }
}

#[test]
fn sketch_projection_uses_current_source_ownership_and_the_solved_pose() {
    let mut s = Session::new(engine());
    let src = "param travel=14
let s=sketch([pt(o,3,2)],[scircle(c,o,2)],[fix(o,3,2),radius(c,2)],origin=(5,-2,1),u=y,v=(-1,0,0))
let alias=s
let selected=region(alias,c)
part disk=extrude(selected,3)
part other=box(2,2,2)
instance first=place(disk,at=(11,-4,6),axis=(1,2,3),angle=41)
instance arm=place(disk,at=(90,40,1))
instance spare=place(other)
mate anchor=ground(first)
mate fix=ground(spare)
mate guide=prismatic(first,arm,travel=travel)";
    let built = s.call("eval", json!({"code":src}));
    assert_eq!(built["valid"], true, "{built}");
    let q = |name: &str, inst: &str| json!({"query":{"kind":"sketch","name":name,"instance":inst}});
    let assembly = s.call("inspect", json!({"query":"assembly"}));
    for name in ["s", "alias", "selected"] {
        for inst in ["first", "arm"] {
            let r = s.call("inspect", q(name, inst));
            let p = &r["points"]["o"];
            assert_eq!(r["revision"], 1);
            assert_eq!(r["projection"]["status"], "solved_pose_times_local", "{r}");
            assert_eq!(r["projection"]["definition"], "disk");
            near(xyz(&p["definition"]), [3., 1., 1.]);
            assert_eq!(p["world"], p["definition"]);
            let pose = frame(&assembly["instances"][inst]["pose"]);
            near(xyz(&p["solved_world"]), pose.transform([3., 1., 1.]));
        }
    }
    let mismatch = s.call("inspect", q("s", "spare"));
    assert_eq!(mismatch["projection"]["status"], "owner_mismatch");
    assert!(mismatch["points"]["o"].get("solved_world").is_none());
    assert_eq!(
        s.call("inspect", q("s", "missing"))["error"]["code"],
        "E_DEPENDENCY"
    );
    for field in ["code", "file"] {
        let mut draft = q("s", "arm");
        draft["query"][field] = json!("draft.iforge");
        assert_eq!(s.call("inspect", draft)["error"]["code"], "E_TYPE");
    }
    let init = s.call("inspect", q("s", "arm"));
    s.call("tx", json!({"action":"checkpoint","tag":"start"}));
    let edit = s.call("eval", json!({"set":{"travel":20}}));
    assert_eq!(edit["rebuilt"], json!([]));
    let moved = s.call("inspect", q("s", "arm"));
    assert_ne!(
        moved["points"]["o"]["solved_world"],
        init["points"]["o"]["solved_world"]
    );
    s.call("eval", json!({"code":"part broken=box(-1,2,3)"}));
    assert_eq!(s.call("inspect", q("s", "arm")), moved);
    s.call("tx", json!({"action":"rollback","tag":"start"}));
    assert_eq!(s.call("inspect", q("s", "arm"))["points"], init["points"]);
    let renamed = src
        .replace("alias=s", "renamed=s")
        .replace("region(alias,c)", "region(renamed,c)");
    let cached = s.call("eval", json!({"code":renamed}));
    assert_eq!(cached["rebuilt"], json!([]));
    assert_eq!(
        s.call("inspect", q("renamed", "arm"))["points"],
        init["points"]
    );
    assert_eq!(
        s.call("inspect", q("alias", "arm"))["error"]["code"],
        "E_DEPENDENCY"
    );
    s.call("tx", json!({"action":"reset"}));
    assert!(s.call("inspect", q("s", "arm")).get("error").is_some());
}
