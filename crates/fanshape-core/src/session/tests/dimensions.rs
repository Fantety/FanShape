//! Private typed declarations exercise the real candidate and replay paths.
use super::*;
use crate::Engine;
use fanshape_occt::OcctKernel;
use sha2::{Digest, Sha256};
use std::rc::Rc;

fn session() -> Session<Engine<OcctKernel>> {
    Session::new(Engine::new(OcctKernel::new().unwrap()))
}
fn radius(name: &str, part: &str) -> RadiusBinding {
    RadiusBinding {
        name: name.into(),
        part: part.into(),
        selector: "wall".into(),
        line: 4,
    }
}
fn design(args: Json, radii: Vec<RadiusBinding>) -> eval::Eval {
    let mut args: eval::Eval = serde_json::from_value(args).unwrap();
    args.rules.radii = radii.into();
    args
}
fn near(n: &Json, target: f64) {
    assert!(
        n.as_f64().is_some_and(|x| (x - target).abs() < 1e-5),
        "{n} != {target}"
    );
}
const FIT: &str = "param bore=20;param gap=0.6;param shift=0
let wall=faces(type=cylinder,axis=z,unique=false)
let seat=datum_axis(housing,wall)
let fit_r=inner-gap
part pin=cyl(fit_r,16)
part jig=box(60,40,6)|hole(d=inner*2)|move(2,0,0)
part housing=box(60,40,12)|hole(d=bore)
instance installed=place(housing)
instance moving=place(pin,at=(shift,0,0))
instance spare=place(jig,at=(100,0,0))";
fn fit() -> eval::Eval {
    let mut args = design(json!({"code":FIT}), vec![radius("inner", "housing")]);
    args.rules.checks = vec![Clearance {
        name: "clear".into(),
        a: "installed".into(),
        b: "moving".into(),
        line: 11,
        min: 0.5,
    }]
    .into();
    args
}

#[test]
fn parameter_trials_reselect_measured_dimensions_and_keep_existing_rules() {
    let mut s = session();
    s.eval(fit()).unwrap();
    let pin = s.backend.definitions["pin"].clone();
    let r = s.call(
        "inspect",
        json!({"query":{"kind":"trial","candidates":[
        {"id":"rejected","set":{"shift":0.35}},
        {"id":"larger","set":{"bore":24}}
    ],"checks":[{"id":"margin","type":"clearance","a":"moving","b":"installed","minimum":0.1}]}}),
    );
    let rows = &r["candidates"];
    assert_eq!(rows[0]["status"], "build_failed", "{r}");
    assert_eq!(rows[0]["error"]["code"], "E_CLEARANCE");
    assert_eq!(rows[1]["status"], "pass");
    near(&rows[1]["geometry"]["samples"]["moving"]["size"][0], 22.8);
    near(&rows[1]["results"][0]["measured"], 0.6);
    assert!(Rc::ptr_eq(&pin, &s.backend.definitions["pin"]));
    assert_eq!(s.current.unwrap().report.readings["inner"].face.radius, 10.);
}

#[test]
fn same_axis_new_radius_invalidates_definitions_and_only_changed_feature_suffixes() {
    let mut s = session();
    let initial = s.eval(fit()).unwrap();
    near(&initial["parts"]["moving"]["size"][0], 18.8);
    near(&initial["readings"]["inner"]["face"]["radius"], 10.);
    assert!(initial["params"].get("inner").is_none());
    let frame = s.backend.datums["seat"].resolved.frame;
    s.call("tx", json!({"action":"checkpoint","tag":"old"}));
    let changed = s.call("eval", json!({"set":{"bore":24},"profile":true}));
    assert_eq!(
        changed["rebuilt"],
        json!(["housing", "jig", "pin"]),
        "{changed}"
    );
    assert_eq!(changed["changed"], json!({"bore":[20.,24.]}));
    assert_eq!(changed["reused_features"]["jig"], 1);
    assert_eq!(changed["reused_features"]["pin"], 0);
    assert_eq!(
        changed["profile"]["definitions"]["pin"]["reason"],
        "expression_changed"
    );
    near(&changed["readings"]["inner"]["face"]["radius"], 12.);
    near(
        &changed["parts"]["spare"]["volume"],
        (60. * 40. - std::f64::consts::PI * 144.) * 6.,
    );
    near(&changed["parts"]["moving"]["size"][0], 22.8);
    near(&changed["checks"][0]["facts"]["distance"], 0.6);
    assert_eq!(s.backend.datums["seat"].resolved.frame, frame);
    let active = s.current.as_ref().unwrap();
    assert_eq!(
        &*active.snapshot.input.source,
        FIT.replace("bore=20", "bore=24")
    );
    let mut cold = session();
    let req = Request::replay(&active.snapshot.input);
    let response = cold
        .backend
        .request(serde_json::from_value(json!(req)).unwrap())
        .unwrap();
    let cold = json!(req.check_response(response).unwrap());
    assert_eq!(cold["Built"]["parts"], json!(active.report.parts));
    assert_eq!(cold["Built"]["readings"], changed["readings"]);
    let prior = s.backend.definitions["pin"].clone();
    for (set, code) in [
        (json!({"gap":12}), "E_TYPE"),
        (json!({"shift":0.35}), "E_CLEARANCE"),
        (json!({"bore":0}), "E_TYPE"),
    ] {
        let bad = s.call("eval", json!({"set":set}));
        assert_eq!(bad["error"]["code"], code, "{bad}");
        assert_eq!(bad["revision"], 2);
        assert_eq!(bad["state_changed"], false);
        assert!(Rc::ptr_eq(&prior, &s.backend.definitions["pin"]));
    }
    let next = s.call("eval", json!({"set":{"gap":0.8}}));
    assert_eq!(next["rebuilt"], json!(["pin"]), "{next}");
    near(&next["parts"]["moving"]["size"][0], 22.4);
    for (tx, r) in [
        (json!({"action":"undo"}), 12.),
        (json!({"action":"rollback","tag":"old"}), 10.),
    ] {
        let reply = s.call("tx", tx);
        assert_eq!(reply["active"], true, "{reply}");
        let report = &s.current.as_ref().unwrap().report;
        assert_eq!(report.readings["inner"].face.radius, r);
        near(&json!(report.parts["moving"].size[0]), 2. * (r - 0.6));
    }
}

#[test]
fn shared_aliases_chained_measurements_and_equal_value_source_changes() {
    let mut s = session();
    let src = "part gauge=box(2*second,6,8,at=(second,0,0))
let wall=faces(axis=z);let base=cyl(6,10)
part stock=base;part zz_alias=base;part other=cyl(6,12,at=(25,0,0))
part turned=cyl(r=max(first-1,1),h=8)
let frame=datum_axis(turned,wall)";
    let build = |part| {
        design(
            json!({"code":src}),
            vec![radius("second", "turned"), radius("first", part)],
        )
    };
    let a = s.eval(build("stock")).unwrap();
    near(&a["parts"]["gauge"]["size"][0], 10.);
    near(&a["parts"]["gauge"]["centroid"][0], 5.);
    assert_eq!(a["parts"]["zz_alias"], a["parts"]["stock"]);
    let prior = s.backend.definitions["turned"].clone();
    let b = s.eval(build("other")).unwrap();
    assert_eq!(b["rebuilt"], json!([]));
    assert!(Rc::ptr_eq(&prior, &s.backend.definitions["turned"]));
    assert_eq!(b["readings"]["first"]["binding"]["part"], "other");
    near(&b["readings"]["first"]["face"]["centroid"][0], 25.);
    let from = |name| {
        s.backend
            .sources
            .edges
            .iter()
            .any(|e| e.from == "first" && e.to == name && e.kind == "depends_on")
    };
    assert!(from("other") && !from("stock"));
}

#[test]
fn missing_ambiguous_and_invalid_candidates_never_fall_back_to_a_previous_reading() {
    let mut s = session();
    let code = "part stock=cyl(5,8);let wall=faces(axis=z,unique=false);part gauge=box(2*r,5,1)";
    let build = |text: String| design(json!({"code":text}), vec![radius("r", "stock")]);
    s.eval(build(code.into())).unwrap();
    let prior = s.backend.definitions["gauge"].clone();
    for (source, n) in [("box(20,20,5)", 0), ("sphere(6)", 0), ("pipe(6,3,10)", 2)] {
        let err = s.eval(build(code.replace("cyl(5,8)", source))).unwrap_err();
        assert_eq!(err.code, "E_SELECTION", "{err:?}");
        assert_eq!(err.feature, "r");
        let evidence = err.selection.unwrap();
        assert_eq!(evidence.object_path, "definitions/stock/radius/r");
        assert_eq!(evidence.candidate_count, n);
        assert_eq!(evidence.candidates.len(), n);
    }
    for (source, expected) in [
        (code.replace("axis=z", "type=plane"), "E_TYPE"),
        (code.replace("2*r", "1/(r-5)"), "E_TYPE"),
        (code.replace("cyl(5,8)", "cyl(r,8)"), "E_DEPENDENCY"),
    ] {
        let e = s.eval(build(source)).unwrap_err();
        assert_eq!(e.code, expected, "{e:?}");
    }
    assert_eq!(s.revision, 1);
    assert_eq!(s.history.len(), 1);
    assert!(Rc::ptr_eq(&prior, &s.backend.definitions["gauge"]));
    let after = s.eval(build(code.replace("cyl(5,8)", "cyl(7,8)"))).unwrap();
    near(&after["parts"]["gauge"]["size"][0], 14.);
}

#[test]
fn real_cad_replacements_require_a_new_unique_match_even_on_warm_rebuilds() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    for ext in ["step", "brep"] {
        let write = |name: &str, expr: &str| {
            let path = base.join(format!("{name}.{ext}"));
            let res = session().call(
                "eval",
                json!({"code":format!("part body={expr}"),"out":[path]}),
            );
            assert!(res.get("error").is_none(), "{res}");
            format!("{:x}", Sha256::digest(fs::read(path).unwrap()))
        };
        let first = write("v1", "box(60,40,12)|hole(d=20)");
        let second = write("v2", "box(60,40,12)|hole(d=24)");
        let third = write("v3", "cyl(12,10,at=(8,0,0))");
        write("empty", "box(60,40,12)");
        write("ambiguous", "pipe(12,8,10)");
        let code = format!(
            r#"external stock=asset("v1.{ext}",member=1,sha256="{first}")
param gap=0.6;let wall=faces(axis=z);let seat=datum_axis(stock,wall)
part pin=cyl(size-gap,16)"#
        );
        let mut s = session();
        let a = s
            .eval(design(
                json!({"code":code,"base_dir":base}),
                vec![radius("size", "stock")],
            ))
            .unwrap();
        near(&a["parts"]["pin"]["size"][0], 18.8);
        let users = s.call("inspect", json!({"query":{"kind":"assets"}}));
        assert_eq!(users["assets"]["stock"]["users_known"], true, "{users}");
        assert_eq!(
            users["assets"]["stock"]["users"],
            json!(["pin", "seat", "size"])
        );
        let frame = s.backend.datums["seat"].resolved.frame;
        let trial = |s: &mut Session<Engine<OcctKernel>>, file: &str| {
            s.call("inspect",json!({"query":{"kind":"asset_diff","name":"stock","path":format!("{file}.{ext}")}}))
        };
        for (name, count) in [("empty", 0), ("ambiguous", 2)] {
            let t = trial(&mut s, name);
            assert_eq!(t["buildable"], false, "{t}");
            assert_eq!(t["diagnostic"]["selection"]["candidate_count"], count);
            let fail = s.call("eval", json!({"asset_updates":t["proposed_updates"]}));
            assert_eq!(fail["error"]["code"], "E_SELECTION", "{fail}");
            assert_eq!(fail["state_changed"], false);
            assert_eq!(
                s.current.as_ref().unwrap().snapshot.input.source.as_str(),
                code
            );
        }
        let t = trial(&mut s, "v2");
        assert_eq!(t["buildable"], true, "{t}");
        assert_eq!(t["revision"], 1);
        near(
            &t["before"]["build"]["readings"]["size"]["face"]["radius"],
            10.,
        );
        near(&t["after"]["build"]["parts"]["pin"]["size"][0], 22.8);
        near(
            &json!(s.current.as_ref().unwrap().report.parts["pin"].size[0]),
            18.8,
        );
        let changed = s.call(
            "eval",
            json!({"asset_updates":t["proposed_updates"],"profile":true}),
        );
        near(&changed["parts"]["pin"]["size"][0], 22.8);
        assert_eq!(
            changed["readings"]["size"]["asset"],
            format!("{ext}:{second}:1")
        );
        assert_eq!(s.backend.datums["seat"].resolved.frame, frame);
        let t = trial(&mut s, "v3");
        let prior = s.backend.definitions["pin"].clone();
        let equal = s.call("eval", json!({"asset_updates":t["proposed_updates"]}));
        assert_eq!(
            equal["readings"]["size"]["asset"],
            format!("{ext}:{third}:1")
        );
        assert!(Rc::ptr_eq(&prior, &s.backend.definitions["pin"]));
        near(&equal["readings"]["size"]["face"]["centroid"][0], 8.);
        // Undo reads the immutable byte snapshots, not the now changed disk files.
        fs::write(base.join(format!("v2.{ext}")), b"changed").unwrap();
        fs::write(base.join(format!("v1.{ext}")), b"changed").unwrap();
        for diameter in [22.8, 18.8] {
            let undo = s.call("tx", json!({"action":"undo"}));
            assert_eq!(undo["active"], true, "{undo}");
            near(
                &json!(s.current.as_ref().unwrap().report.parts["pin"].size[0]),
                diameter,
            );
        }
    }
}

#[test]
fn external_project_measurement_uses_definition_not_child_or_parent_instance_space() {
    let dir = tempfile::tempdir().unwrap();
    let child = "part boss=cyl(9,8);instance i=place(boss,(30,0,0),axis=y,angle=90)";
    fs::write(dir.path().join("child.iforge"), child).unwrap();
    let hash = format!("{:x}", Sha256::digest(child.as_bytes()));
    let code = format!(
        r#"external mounted=asset("child.iforge",part="boss",sha256="{hash}")
let wall=faces(axis=z);part gauge=extrude(circle(r+1),3)
instance ref=place(mounted,(80,0,0),axis=x,angle=90);instance tool=place(gauge)"#
    );
    let build = |src: &str| {
        design(
            json!({"code":src,"base_dir":dir.path()}),
            vec![radius("r", "mounted")],
        )
    };
    let mut s = session();
    let out = s.eval(build(&code)).unwrap();
    near(&out["readings"]["r"]["face"]["radius"], 9.);
    near(&out["readings"]["r"]["face"]["centroid"][0], 0.);
    near(&out["parts"]["tool"]["size"][0], 20.);
    let group = code.replace("part=\"boss\"", "assembly=true");
    assert_eq!(s.eval(build(&group)).unwrap_err().code, "E_DEPENDENCY");
    assert_eq!(s.revision, 1);
}

#[test]
fn incomplete_or_mismatched_measurement_evidence_cannot_become_replay_state() {
    let mut s = session();
    s.eval(fit()).unwrap();
    let snapshot = &s.current.as_ref().unwrap().snapshot;
    for (profile, trial) in [(false, false), (true, false), (false, true)] {
        let req = Request::Build(snapshot.input.request(build_mode(trial), profile));
        let input = serde_json::to_vec(&req).unwrap();
        let response = s
            .backend
            .request(serde_json::from_slice(&input).unwrap())
            .unwrap();
        let wire = json!(&response);
        req.check_response(response).unwrap();
        let key = if trial {
            "/Trial/build/readings"
        } else {
            "/Built/readings"
        };
        for (field, value) in [
            ("", json!({})),
            ("/inner/binding/part", json!("pin")),
            ("/inner/face/kind", json!("sphere")),
            ("/inner/face/radius", json!(-1.)),
            ("/inner/rule/unique", json!(false)),
            ("/inner/asset", json!("stale")),
        ] {
            let mut bad = wire.clone();
            *bad.pointer_mut(&format!("{key}{field}")).unwrap() = value;
            let response = serde_json::from_value(bad).unwrap();
            assert_eq!(
                req.check_response(response).unwrap_err().code,
                "E_KERNEL",
                "{field}"
            );
        }
    }
}

#[test]
fn proxy_and_source_only_paths_cannot_claim_measured_designs() {
    let mut s = session();
    s.eval(fit()).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("lost.iforge");
    for (name, args) in [
        ("eval", json!({"mode":"layout","cache":dir.path()})),
        ("eval", json!({"set":{"gap":0.8},"out":[file]})),
        ("inspect", json!({"query":{"kind":"sketch","name":"draft"}})),
        ("export", json!({"bundle":dir.path().join("bundle")})),
    ] {
        let reply = s.call(name, args);
        assert_eq!(reply["error"]["code"], "E_CAPABILITY", "{reply}");
        assert_eq!(reply["state_changed"], false);
    }
    let export = s.call("export", json!({"paths":[file]}));
    assert_eq!(export["failures"][0]["error"]["code"], "E_CAPABILITY");
    assert!(!file.exists());
    let exact = s.call(
        "export",
        json!({"part":"moving","paths":[dir.path().join("pin.brep")]}),
    );
    assert!(exact.get("error").is_none(), "{exact}");
    assert_eq!(s.revision, 1);
}

#[test]
fn patch_keeps_internal_bindings_and_rechecks_clearance() {
    let mut s = session();
    s.eval(fit()).unwrap();
    let fail = s.call(
        "eval",
        json!({"base_revision":1,"patch":"extend pin | move(0.4,0,0)"}),
    );
    assert_eq!(fail["error"]["code"], "E_CLEARANCE", "{fail}");
    let ok = s.call(
        "eval",
        json!({"base_revision":1,"patch":"extend pin | move(0,0,1)"}),
    );
    assert_eq!(ok["revision"], 2, "{ok}");
    let state = s.current.as_ref().unwrap();
    assert_eq!(state.report.readings.len(), 1);
    assert_eq!(state.report.checks.len(), 1);
    let err = s.call(
        "eval",
        json!({"base_revision":2,"patch":"let n=1","out":["never.iforge"]}),
    );
    assert_eq!(err["error"]["code"], "E_CAPABILITY");
    assert_eq!(err["state_changed"], false);
}
