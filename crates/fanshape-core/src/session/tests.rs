//! Protocol faults must not publish a candidate, pop undo, or clear checkpoints.
mod acceptance;
mod dimensions;
mod patch;
use super::*;
use crate::acceptance::Clearance;
use fanshape_kernel::{MeasurementReport, ShapeSummary, ValidationReport};
use fanshape_lang::RadiusBinding;

#[derive(Default)]
struct Scripted(VecDeque<Response>);
impl Backend for Scripted {
    fn request(&mut self, _: Request) -> Result<Response> {
        Ok(self.0.pop_front().expect("unexpected backend call"))
    }
}
fn receipt(t: f64) -> BuildReport {
    let shape = ShapeSummary {
        solids: 1,
        volume: t,
        area: 2. + 4. * t,
        bbox: [[0.; 3], [1., 1., t]],
        size: [1., 1., t],
        centroid: [0.5, 0.5, t / 2.],
        faces: 6,
        edges: 12,
    };
    let validation = ValidationReport {
        warning_sources: vec![],
        fits: vec![],
        lighten: vec![],
        measurement: MeasurementReport {
            volume_error: 0.,
            area_error: 0.,
            refinement_order: 0,
        },
        self_intersection_checked: true,
        feature_count: 1,
        warnings: vec![],
    };
    BuildReport {
        placements: Default::default(),
        checks: vec![],
        readings: BTreeMap::new(),
        assets: Default::default(),
        profile: None,
        datum_warnings: vec![],
        valid: true,
        assembly: None,
        params: BTreeMap::from([("t".into(), t)]),
        parts: BTreeMap::from([("p".into(), shape)]),
        rebuilt: vec!["p".into()],
        validation: BTreeMap::from([("p".into(), validation)]),
        reused_features: BTreeMap::from([("p".into(), 0)]),
        sketch_solve: BTreeMap::new(),
    }
}
fn build_request(profile: bool) -> Request {
    let input = BuildInput::new(String::new(), &assets::Pins::default(), Rules::default());
    Request::Build(input.request(BuildMode::Commit { placements: false }, profile))
}

fn build_mode(trial: bool) -> BuildMode {
    if trial {
        BuildMode::Trial(TrialEvidence::AssetDiff)
    } else {
        BuildMode::Commit { placements: false }
    }
}

#[test]
fn invalid_arguments_never_reach_worker() {
    let mut session = Session::new(Scripted::default());
    for (name, args) in [
        ("eval", json!({"code":"part p=box(1,1,1)","paths":[]})),
        ("eval", json!({"code":"part p=box(1,1,1)","checks":[]})),
        ("eval", json!({"code":"part p=box(1,1,1)","radii":[]})),
        ("export", json!({"paths":["x.step"],"out":[]})),
        (
            "inspect",
            json!({"file":"not-read.step","query":{"kind":"section","offest":3}}),
        ),
        (
            "inspect",
            json!({"query":{"kind":"sketch","name":"s","code":"","file":"s.iforge"}}),
        ),
        ("tx", json!({"action":"reset","tag":"ignored"})),
        ("tx", json!({"action":"rollback"})),
        ("inspect", json!([])),
    ] {
        let r = session.call(name, args);
        assert_eq!(r["error"]["code"], "E_TYPE", "{r}");
        assert_eq!(r["revision"], 0);
        assert_eq!(r["state_changed"], false);
    }
}
#[test]
fn wrong_receipts_preserve_diff_and_undo_sources() {
    let mut incomplete = receipt(2.);
    incomplete.validation.clear();
    let mut session = Session::new(Scripted(VecDeque::from([
        Response::Built(receipt(1.)),
        Response::Built(incomplete),
        Response::Built(receipt(3.)),
        Response::Cleared,
        Response::Built(receipt(1.)),
        Response::Report(json!({})),
        Response::Built(receipt(1.)),
    ])));
    let first = session.call("eval", json!({"code":"param t=1;part p=box(1,1,t)"}));
    assert_eq!(first["revision"], 1);
    session.call("tx", json!({"action":"checkpoint","tag":"base"}));
    let invalid = session.call("eval", json!({"set":{"t":2}}));
    assert_eq!(invalid["error"]["code"], "E_KERNEL");
    assert_eq!(invalid["state_changed"], false);
    let edit = session.call("eval", json!({"set":{"t":3}}));
    assert_eq!(edit["changed"]["t"], json!([1., 3.]));
    assert_eq!(edit["parts"]["p"]["previous_volume"], 1.);
    let undo = json!({"action":"undo"});
    let failed = session.call("tx", undo.clone());
    assert_eq!(failed["error"]["code"], "E_KERNEL");
    assert_eq!(failed["revision"], 2);
    assert_eq!(session.history.len(), 2);
    let ok = session.call("tx", undo);
    assert_eq!(ok["revision"], 3);
    assert_eq!(session.current.as_ref().unwrap().report.params["t"], 1.);
    assert_eq!(
        session.call("tx", json!({"action":"reset"}))["state_changed"],
        false
    );
    assert_eq!(
        session.call("tx", json!({"action":"rollback","tag":"base"}))["revision"],
        4
    );
}
#[test]
fn worker_does_not_accept_a_different_response_kind() {
    assert!(
        build_request(false)
            .check_response(Response::Cleared)
            .is_err()
    );
    assert!(
        Request::Clear
            .check_response(Response::Built(receipt(1.)))
            .is_err()
    );
    assert!(
        Request::Probe
            .check_response(Response::Report(Json::Null))
            .is_err()
    );
    let request = build_request(false);
    let data = serde_json::to_vec(&Response::Built(receipt(1.))).unwrap();
    assert!(
        request
            .check_response(serde_json::from_slice(&data).unwrap())
            .is_ok()
    );
}

#[test]
fn assembly_receipts_separate_rebuilt_definitions_and_changed_instances() {
    let mut report = receipt(1.);
    report.rebuilt = vec!["stock".into()];
    report.reused_features = BTreeMap::from([("stock".into(), 0)]);
    report.assembly = Some(Box::new(crate::assembly::Summary {
        definitions: vec!["stock".into()],
        instances: 1,
        changed_instances: vec!["p".into()],
        dof: 6,
        drift_dof: 6,
        redundant: vec![],
    }));
    let request = build_request(false);
    let check = |r: &BuildReport| {
        let copy = serde_json::from_value(json!(r)).unwrap();
        request.check_response(Response::Built(copy)).is_ok()
    };
    assert!(check(&report));
    // An edit receipt must cover exactly the changed world occurrences.
    assert!(!report.placements_match(true));
    report.placements.insert(
        "p".into(),
        crate::build::world::Placement {
            definition: "stock".into(),
            origin: [0.; 3],
            u: [1., 0., 0.],
            v: [0., 1., 0.],
        },
    );
    assert!(report.placements_match(true));
    assert!(!check(&report)); // a full build did not request poses
    report.placements.get_mut("p").unwrap().v = [1., 0., 0.];
    assert!(!report.placements_match(true));
    report.placements.clear();
    report.assembly.as_mut().unwrap().instances = 2;
    assert!(!check(&report));
    report.assembly.as_mut().unwrap().instances = 1;
    report.assembly.as_mut().unwrap().changed_instances = vec!["stock".into()];
    assert!(!check(&report));
    report.assembly.as_mut().unwrap().changed_instances.clear();
    report.assembly.as_mut().unwrap().definitions = vec!["other".into()];
    assert!(!check(&report));
}

#[test]
fn worker_must_echo_the_profile_mode_before_publishing_a_build() {
    let timed = build_request(true);
    let normal = build_request(false);
    assert!(timed.check_response(Response::Built(receipt(1.))).is_err());
    let mut r = receipt(1.);
    r.profile = Some(json!(false));
    assert!(timed.check_response(Response::Built(r)).is_err());
    let mut r = receipt(1.);
    r.profile = Some(json!({"build_ms":1.}));
    assert!(normal.check_response(Response::Built(r)).is_err());
}

#[test]
fn missing_or_mismatched_asset_receipts_cannot_replace_the_replay_source() {
    let sha = "a".repeat(64);
    let input = Arc::new(BuildInput {
        rules: Rules::default(),
        source: format!(
            r#"external pin=asset("a.step",member=1,sha256="{sha}");part p=box(1,1,1)"#
        ),
        files: BTreeMap::from([(sha.clone(), "unused.step".into())]),
    });
    let request = Request::replay(&input);
    assert!(
        request
            .check_response(Response::Built(receipt(1.)))
            .is_err()
    );
    let id = format!("step:{sha}:1");
    for (row, ok) in [
        (
            json!({"identity":format!("step:{sha}:2"),"status":"verified"}),
            false,
        ),
        (json!({"identity":id,"status":"unchecked"}), false),
        (json!({"identity":id}), false),
        (json!([id, "verified"]), false),
        (
            json!({"identity":id,"status":"verified","reused":true}),
            true,
        ),
    ] {
        let mut r = receipt(1.);
        r.assets = Arc::new(BTreeMap::from([("pin".into(), row)]));
        let wire = serde_json::to_vec(&Response::Built(r)).unwrap();
        let from_wire = || serde_json::from_slice(&wire).unwrap();
        assert_eq!(request.check_response(from_wire()).is_ok(), ok);
        let mut backend = Scripted(VecDeque::from([from_wire()]));
        assert_eq!(input.commit(&mut backend, false, false).is_ok(), ok);
    }
}

#[test]
fn asset_diff_requires_one_feature_result_per_single_definition_not_per_group() {
    let sha = "b".repeat(64);
    let input = Arc::new(BuildInput {
        source: format!(
            r#"external pin=asset("a.step",member=1,sha256="{sha}");
            external group=asset("a.step",assembly=true,sha256="{sha}");part p=box(1,1,1)"#
        ),
        files: BTreeMap::from([(sha.clone(), "unused.step".into())]),
        rules: Rules::default(),
    });
    let request = Request::Build(input.request(BuildMode::Trial(TrialEvidence::AssetDiff), false));
    for (features, ok) in [
        (json!({}), false),
        (json!({"other":{}}), false),
        (json!({"pin":null}), false),
        (json!({"pin":{}}), false),
        (
            json!({"pin":{"features":[]}, "group":{"features":[]}}),
            false,
        ),
        (json!({"pin":{"features":[]}}), true),
        (json!({"pin":{"error":{"code":"E_CAPABILITY"}}}), true),
    ] {
        let mut build = receipt(1.);
        build.assets = Arc::new(BTreeMap::from([
            (
                "pin".into(),
                json!({"identity":format!("step:{sha}:1"),"status":"verified"}),
            ),
            (
                "group".into(),
                json!({"identity":format!("step:{sha}:*"),"status":"verified"}),
            ),
        ]));
        let details = Some(AssetDetails {
            interfaces: json!({}),
            features: serde_json::from_value(features).unwrap(),
        });
        assert_eq!(
            request
                .check_response(Response::Trial { build, details })
                .is_ok(),
            ok
        );
    }
}

#[test]
fn trial_evidence_is_requested_explicitly_and_never_becomes_replay_state() {
    let mut engine = crate::Engine::new(fanshape_occt::OcctKernel::new().unwrap());
    let pins = assets::Pins::default();
    let active = BuildInput::new("part active=box(5,6,7)".into(), &pins, Rules::default());
    active.commit(&mut engine, false, false).unwrap();
    let trial = BuildInput::new("part candidate=box(10,6,7)".into(), &pins, Rules::default());
    let (report, details) = trial.trial(&mut engine, TrialEvidence::Validation).unwrap();
    assert!(report.parts.contains_key("candidate"));
    assert!(details.is_none());
    let diff = Request::Build(trial.request(BuildMode::Trial(TrialEvidence::AssetDiff), false));
    assert!(
        diff.check_response(Response::Trial {
            build: report,
            details
        })
        .is_err()
    );
    let (report, details) = trial.trial(&mut engine, TrialEvidence::AssetDiff).unwrap();
    assert!(details.is_some());
    let plain = Request::Build(trial.request(BuildMode::Trial(TrialEvidence::Validation), false));
    assert!(
        plain
            .check_response(Response::Trial {
                build: report,
                details
            })
            .is_err()
    );
    for req in [plain, diff] {
        assert!(Arc::ptr_eq(
            &req.replay_after_success(&Some(active.clone())).unwrap(),
            &active
        ));
    }
    assert!(engine.parts.contains_key("active"));
    assert!(!engine.parts.contains_key("candidate"));
}

#[test]
fn invalid_staged_exchange_never_replaces_a_file_or_rolls_back_an_edit() {
    use crate::Engine;
    use fanshape_occt::OcctKernel;
    struct Damage(Engine<OcctKernel>);
    impl Backend for Damage {
        fn request(&mut self, request: Request) -> Result<Response> {
            if let Request::Export { path, .. } = &request
                && ext(path) == "step"
            {
                fs::write(path, b"truncated").unwrap();
                return Ok(Response::Exported(ExportReport {
                    mesh_ms: None,
                    quality: None,
                }));
            }
            self.0.request(request)
        }
    }
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let mut s = Session::new(Damage(Engine::new(OcctKernel::new().unwrap())));
    let old = root.join("old.step");
    let saved = root.join("new.iforge");
    let good = root.join("ok.brep");
    fs::write(&old, "original").unwrap();
    let r = s.call(
        "eval",
        json!({"code":"part p=box(4,5,6)","out":[old,saved,good]}),
    );
    assert_eq!(r["error"]["code"], "E_EXPORT");
    assert_eq!(r["revision"], 1);
    assert_eq!(r["state_changed"], true);
    assert_eq!(fs::read_to_string(old).unwrap(), "original");
    assert_eq!(r["exports"], json!([saved, good]));
    assert_eq!(r["exchange_checks"][0]["published"], false);
    assert_eq!(r["exchange_checks"][0]["status"], "failed");
    assert_eq!(r["exchange_checks"][1]["verified"], true);
    assert_eq!(fs::read_dir(root).unwrap().count(), 3);
}

#[test]
fn mismatched_invalid_and_over_budget_readbacks_all_fail_closed() {
    use crate::Engine;
    use fanshape_kernel::{Format, Kernel, Op};
    use fanshape_occt::OcctKernel;
    struct Substitute(Engine<OcctKernel>, String);
    impl Backend for Substitute {
        fn request(&mut self, r: Request) -> Result<Response> {
            if let Request::Export { path, .. } = &r {
                fs::write(path, &self.1).unwrap();
                return Ok(Response::Exported(ExportReport {
                    mesh_ms: None,
                    quality: None,
                }));
            }
            self.0.request(r)
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("previous.brep");
    let k = OcctKernel::new().unwrap();
    let shape = k.make(&Op::Box([5., 5., 5.]), &[], 0).unwrap();
    k.write(&shape, &path, Format::Brep).unwrap();
    let body = fs::read_to_string(&path).unwrap();
    fs::write(&path, b"old").unwrap();
    for (replacement, status, code) in [
        (body.clone(), "failed", None),
        (
            body.replace("+1 0", "-1 0"),
            "failed",
            Some("E_MEASUREMENT"),
        ),
        (
            body.replace("+2 0 *", &format!("{}*", "+2 0 ".repeat(1050))),
            "unchecked",
            Some("E_BUDGET"),
        ),
    ] {
        let mut s = Session::new(Substitute(
            Engine::new(OcctKernel::new().unwrap()),
            replacement,
        ));
        let r = s.call("eval", json!({"code":"part p=box(1,2,3)","out":[path]}));
        assert_eq!(r["error"]["code"], "E_EXPORT", "{r}");
        let row = &r["exchange_checks"][0];
        assert_eq!(row["published"], false);
        assert_eq!(row["status"], status, "{row}");
        if let Some(code) = code {
            assert_eq!(row["failures"][0]["member"], 1, "{row}");
            assert_eq!(row["failures"][0]["error"]["code"], code, "{row}");
        } else {
            assert_eq!(row["checks"]["summary_match"], false);
        }
        assert_eq!(fs::read(&path).unwrap(), b"old");
    }
}
