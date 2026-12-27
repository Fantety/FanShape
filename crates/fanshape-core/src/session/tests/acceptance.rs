//! Internal fixtures supply typed checks in place of a future source binding.
use super::*;
use crate::Engine;
use fanshape_occt::OcctKernel;
use sha2::{Digest, Sha256};

const FIT: &str = "param bore_d=20;param radial_gap=0.6;param shift=0
part housing=box(60,40,12)|hole(d=bore_d)
part pin=cyl(d=bore_d-2*radial_gap,h=16)
instance installed=place(housing)
instance moving=place(pin,at=(shift,0,0))";

fn gap(min: f64) -> Clearance {
    Clearance {
        name: "running_gap".into(),
        line: 6,
        a: "installed".into(),
        b: "moving".into(),
        min,
    }
}
fn session() -> Session<Engine<OcctKernel>> {
    Session::new(Engine::new(OcctKernel::new().unwrap()))
}

#[test]
fn inspection_rechecks_solved_poses_without_installing_commit_rules() {
    let mut s = session();
    let q = json!({"query":{"kind":"acceptance","checks":[{"id":"fit","type":"clearance","a":"installed","b":"moving","minimum":0.5}]}});
    assert!(s.call("inspect", q.clone())["error"].is_object());
    s.call("eval", json!({"code":FIT}));
    s.call("tx", json!({"action":"checkpoint","tag":"start"}));
    for (shift, expected) in [
        (0., "pass"),
        (0.1, "unresolved"),
        (0.42, "violation"),
        (0.7, "violation"),
    ] {
        let built = s.call("eval", json!({"set":{"shift":shift}}));
        assert_eq!(built["valid"], true);
        let history = s.history.len();
        let r = s.call("inspect", q.clone());
        assert_eq!(r["revision"], built["revision"]);
        assert_eq!(r["status"], expected, "{r}");
        assert_eq!(s.history.len(), history);
        if shift == 0.42 {
            assert!((r["results"][0]["shortfall"].as_f64().unwrap() - 0.32).abs() < 1e-6);
        }
    }
    s.call("tx", json!({"action":"rollback","tag":"start"}));
    assert_eq!(s.call("inspect", q)["status"], "pass");
}
fn design(args: Json, checks: Vec<Clearance>) -> eval::Eval {
    let mut args: eval::Eval = serde_json::from_value(args).unwrap();
    args.rules.checks = checks.into();
    args
}
fn distance(reply: &Json) -> f64 {
    reply["checks"][0]["facts"]["distance"]
        .as_f64()
        .unwrap_or_else(|| panic!("{reply}"))
}

#[test]
fn pose_only_failure_keeps_active_geometry_history_and_exports() {
    let mut s = session();
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("accepted.iforge");
    let first = s
        .eval(design(json!({"code": FIT}), vec![gap(0.5)]))
        .unwrap();
    assert!((distance(&first) - 0.6).abs() < 1e-6);
    s.call("tx", json!({"action":"checkpoint","tag":"initial"}));
    let resize = s.call(
        "eval",
        json!({"set":{"bore_d":24}, "profile":true,"out":[source]}),
    );
    assert!((distance(&resize) - 0.6).abs() < 1e-6);
    assert_eq!(resize["revision"], 2);
    let saved = fs::read_to_string(&source).unwrap();
    let previous = s.backend.definitions["pin"].clone();
    for (shift, code, detail) in [
        (0.1, "E_CLEARANCE_UNRESOLVED", "within"),
        (0.42, "E_CLEARANCE", "shortfall"),
        (0.7, "E_CLEARANCE", "penetrating"),
    ] {
        let failure = s.call(
            "eval",
            json!({"set":{"shift":shift}, "profile":true, "out":[source]}),
        );
        assert_eq!(failure["error"]["code"], code, "{failure}");
        assert_eq!(failure["error"]["feature"], "running_gap");
        assert_eq!(failure["error"]["line"], 6);
        let reason = failure["error"]["reason"].as_str().unwrap();
        for part in ["installed", "moving", "minimum 0.5 mm", "measured", detail] {
            assert!(reason.contains(part), "{reason}");
        }
        if shift == 0.42 {
            assert!(
                reason.contains("measured 0.18 mm") && reason.contains("shortfall 0.32 mm"),
                "{reason}"
            );
        }
        assert_eq!(failure["state_changed"], false);
        assert_eq!(failure["revision"], 2);
        assert!(failure.get("stale").is_none());
        assert_eq!(s.history.len(), 2);
        assert_eq!(fs::read_to_string(&source).unwrap(), saved);
    }
    let rejected = s.call("eval", json!({"set":{"bore_d":35,"radial_gap":0.25}}));
    assert_eq!(rejected["error"]["code"], "E_CLEARANCE");
    assert!(std::rc::Rc::ptr_eq(
        &previous,
        &s.backend.definitions["pin"]
    ));
    let current = s.call("inspect", json!({}));
    assert_eq!(current["params"]["bore_d"], 24.);
    assert!(
        current["parts"]["moving"]["centroid"][0]
            .as_f64()
            .unwrap()
            .abs()
            < 1e-6
    );
    let copy = root.path().join("copy.iforge");
    let brep = root.path().join("pin.brep");
    let export = s.call("export", json!({"paths":[copy,brep],"part":"moving"}));
    assert!(export.get("error").is_none(), "{export}");
    assert_eq!(fs::read_to_string(copy).unwrap(), saved);
    let external = s.call("inspect", json!({"file":brep}));
    let pin = &external["members"][0]["summary"];
    assert!((pin["size"][0].as_f64().unwrap() - 22.8).abs() < 1e-5);
    assert!(pin["centroid"][0].as_f64().unwrap().abs() < 1e-6);
    let edit = s.call(
        "eval",
        json!({"set":{"shift":0.05}, "out":[root.path().join("absent/model.step")]}),
    );
    assert_eq!(edit["error"]["code"], "E_EXPORT", "{edit}");
    assert_eq!(edit["state_changed"], true);
    assert_eq!(edit["revision"], 3);
    assert_eq!(edit["rebuilt"], json!([]));
    assert!((distance(&edit) - 0.55).abs() < 1e-6);
    for (tx, rev, d) in [
        (json!({"action":"undo"}), 4, 24.),
        (json!({"action":"rollback","tag":"initial"}), 5, 20.),
    ] {
        assert_eq!(s.call("tx", tx)["revision"], rev);
        let active = s.current.as_ref().unwrap();
        assert_eq!(active.report.params["bore_d"], d);
        assert_eq!(active.report.params["shift"], 0.);
        assert_eq!(active.report.checks.len(), 1);
        let denied = s.call("eval", json!({"set":{"shift":0.42}}));
        assert_eq!(denied["error"]["code"], "E_CLEARANCE");
        assert_eq!(denied["revision"], rev);
    }
}

#[test]
fn require_distinct_single_instances_in_the_solved_world() {
    let mut s = session();
    let boxes = "part stock=box(10,10,10);instance installed=place(stock);instance moving=place(stock,(10,0,0))";
    let contact = s
        .eval(design(json!({"code":boxes}), vec![gap(0.)]))
        .unwrap();
    assert_eq!(contact["checks"][0]["facts"]["state"], "contact");
    let positive = s
        .eval(design(json!({"code":boxes}), vec![gap(0.01)]))
        .unwrap_err();
    assert_eq!(positive.code, "E_CLEARANCE");
    assert!(positive.reason.contains("contact"));
    let contained = "part shell=box(10,10,10);part pin=cyl(1,2);instance installed=place(shell);instance moving=place(pin)";
    let penetration = s
        .eval(design(json!({"code":contained}), vec![gap(0.)]))
        .unwrap_err();
    assert_eq!(penetration.code, "E_CLEARANCE");
    assert!(penetration.reason.contains("penetrating"));
    let solved = format!(
        "{boxes};mate g=ground(installed);mate separation=mate_offset(installed,moving,x,13)"
    );
    let after = s
        .eval(design(json!({"code":solved}), vec![gap(2.)]))
        .unwrap();
    assert!((distance(&after) - 3.).abs() < 1e-5);
    let plain = "part installed=box(1,1,1);part moving=box(1,1,1,at=(20,0,0))";
    for (source, name) in [(plain, "moving"), (boxes, "stock"), (boxes, "unknown")] {
        let req = Clearance {
            b: name.into(),
            ..gap(0.)
        };
        let e = s
            .eval(design(json!({"code":source}), vec![req]))
            .unwrap_err();
        assert_eq!(e.code, "E_SELECTION");
    }
    assert_eq!(s.revision, 2);
}

#[test]
fn asset_diff_and_refresh_both_recheck_without_leaking_into_children() {
    let mut s = session();
    let root = tempfile::tempdir().unwrap();
    let base = root.path();
    let stock = |file: &str, width: f64| {
        let text = format!("part stock=box({width},10,10);instance child=place(stock)");
        fs::write(base.join(file), &text).unwrap();
        format!("{:x}", Sha256::digest(text.as_bytes()))
    };
    let original = stock("v1.iforge", 10.);
    let code = format!(
        r#"external block=asset("v1.iforge",part="stock",sha256="{original}")
part plate=box(10,10,10)
instance installed=place(plate)
instance moving=place(block,at=(11,0,0))"#
    );
    let first = s
        .eval(design(json!({"code":code,"base_dir":base}), vec![gap(0.5)]))
        .unwrap();
    assert!((distance(&first) - 1.).abs() < 1e-6);
    for (width, expected) in [
        (11.5, "E_CLEARANCE"),
        (11., "E_CLEARANCE_UNRESOLVED"),
        (9., ""),
    ] {
        stock("v2.iforge", width);
        let trial = s.call(
            "inspect",
            json!({"query":{"kind":"asset_diff","name":"block","path":"v2.iforge"}}),
        );
        assert_eq!(trial["buildable"], expected.is_empty(), "{trial}");
        assert_eq!(trial["revision"], 1);
        assert!((distance(&trial["before"]["build"]) - 1.).abs() < 1e-6);
        let updated = s.call(
            "eval",
            json!({"asset_updates":trial["proposed_updates"],"profile":true}),
        );
        if expected.is_empty() {
            assert!((distance(&trial["after"]["build"]) - 1.5).abs() < 1e-6);
            assert!((distance(&updated) - 1.5).abs() < 1e-6);
            assert_eq!(updated["revision"], 2);
        } else {
            assert_eq!(trial["diagnostic"]["code"], expected);
            assert_eq!(updated["error"]["code"], expected, "{updated}");
            assert_eq!(updated["state_changed"], false);
            assert_eq!(updated["revision"], 1);
            assert_eq!(
                s.current.as_ref().unwrap().snapshot.input.source.as_str(),
                code
            );
        }
    }
    let group = code.replace("part=\"stock\"", "assembly=true");
    for b in ["moving", "moving/child"] {
        let check = Clearance {
            b: b.into(),
            ..gap(0.)
        };
        let e = s
            .eval(design(json!({"code":group,"base_dir":base}), vec![check]))
            .unwrap_err();
        assert_eq!(e.code, "E_SELECTION");
    }
    assert_eq!(s.revision, 2);
}

#[test]
fn all_build_modes_bind_the_whole_receipt_to_the_originating_request() {
    let mut s = session();
    let reverse = Clearance {
        name: "margin".into(),
        a: "moving".into(),
        b: "installed".into(),
        ..gap(0.3)
    };
    s.eval(design(json!({"code": FIT}), vec![gap(0.5), reverse]))
        .unwrap();
    let snapshot = &s.current.as_ref().unwrap().snapshot;
    for (profile, trial) in [(false, false), (true, false), (false, true)] {
        let request = Request::Build(snapshot.input.request(build_mode(trial), profile));
        let wire = serde_json::to_vec(&request).unwrap();
        let response = s
            .backend
            .request(serde_json::from_slice(&wire).unwrap())
            .unwrap();
        let wire = json!(&response);
        request.check_response(response).unwrap();
        let path = if trial {
            "/Trial/build/checks"
        } else {
            "/Built/checks"
        };
        let passes = wire.pointer(path).unwrap();
        let (a, b) = (&passes[0], &passes[1]);
        let accepts = |replacement: Json| {
            let mut bad = wire.clone();
            *bad.pointer_mut(path).unwrap() = replacement;
            serde_json::from_value(bad).is_ok_and(|r| request.check_response(r).is_ok())
        };
        assert!(accepts(json!([b, a])));
        for bad in [
            json!([]),
            json!([a]),
            json!([a, a]),
            json!([a, b, a]),
            Json::Null,
        ] {
            assert!(!accepts(bad));
        }
        for (field, value) in [
            ("/requirement/name", json!("extra")),
            ("/requirement/line", json!(7)),
            ("/requirement/b", json!("other")),
            ("/requirement/min", json!(0.01)),
            ("/facts/state", json!("uncertain")),
            ("/facts/state", json!("unchecked")),
            ("/facts/distance", json!(0.5)),
            ("/facts/distance", json!(0.18)),
            ("/facts/distance", json!(1.)),
            ("/facts/common_volume", json!(1.)),
            ("/facts/volume_error", Json::Null),
        ] {
            let mut changed = a.clone();
            *changed.pointer_mut(field).unwrap() = value;
            assert!(!accepts(json!([changed, b])), "{field}");
        }
        let mut absent = wire.clone();
        let root = if trial {
            &mut absent["Trial"]["build"]
        } else {
            &mut absent["Built"]
        };
        root.as_object_mut().unwrap().remove("checks");
        let absent: Response = serde_json::from_value(absent).unwrap();
        assert_eq!(request.check_response(absent).unwrap_err().code, "E_KERNEL");
        let mut plain = snapshot.input.clone();
        Arc::make_mut(&mut plain).rules.checks = Arc::default();
        assert!(
            Request::Build(plain.request(build_mode(trial), profile))
                .check_response(serde_json::from_value(wire).unwrap())
                .is_err()
        );
    }
}

#[test]
fn a_backend_cannot_drop_the_plan_on_set_undo_or_rollback() {
    let mut engine = session();
    let args = || design(json!({"code":FIT}), vec![gap(0.5)]);
    engine.eval(args()).unwrap();
    let snapshot = &engine.current.as_ref().unwrap().snapshot;
    let good = engine
        .backend
        .request(Request::replay(&snapshot.input))
        .unwrap();
    let mut bad = json!(good);
    bad["Built"]["checks"] = json!([]);
    let missing = || serde_json::from_value(bad.clone()).unwrap();
    let mut s = Session::new(Scripted(VecDeque::from([
        good,
        missing(),
        missing(),
        missing(),
    ])));
    s.eval(args()).unwrap();
    s.call("tx", json!({"action":"checkpoint","tag":"safe"}));
    s.remember();
    for (name, args) in [
        ("eval", json!({"set":{"shift":0.42}})),
        ("tx", json!({"action":"undo"})),
        ("tx", json!({"action":"rollback","tag":"safe"})),
    ] {
        let r = s.call(name, args);
        assert_eq!(r["error"]["code"], "E_KERNEL", "{r}");
        assert_eq!(r["revision"], 1);
        assert_eq!(s.history.len(), 2);
        assert_eq!(s.current.as_ref().unwrap().report.checks.len(), 1);
    }
}

#[test]
fn layout_is_not_an_acceptance_receipt() {
    let mut s = session();
    let root = tempfile::tempdir().unwrap();
    let cache = root.path().join("cache");
    let first = s
        .eval(design(json!({"code":FIT,"cache":cache}), vec![gap(0.5)]))
        .unwrap();
    assert!(first.get("error").is_none(), "{first}");
    let layout = s.call(
        "eval",
        json!({"mode":"layout","cache":cache,"set":{"shift":0.7}}),
    );
    assert_eq!(layout["verified"], false, "{layout}");
    assert_eq!(layout["read_only"], true);
    assert!(layout.get("checks").is_none());
    assert_eq!(layout["revision"], 1);
    let exact = s.call("eval", json!({"set":{"shift":0.7}}));
    assert_eq!(exact["error"]["code"], "E_CLEARANCE");
    assert_eq!(exact["revision"], 1);
}

mod trial;
