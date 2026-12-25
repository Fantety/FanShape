//! Protocol faults must not publish a candidate, pop undo, or clear checkpoints.
mod acceptance;
mod dimensions;
mod patch;
use super::*;
use fanshape_kernel::{MeasurementReport, ShapeSummary, ValidationReport};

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
        fits: vec![],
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
    Request::Build {
        input: Arc::new(BuildInput {
            source: String::new(),
            files: BTreeMap::new(),
            checks: Arc::default(),
            radii: Arc::default(),
        }),
        profile,
        delta: false,
        trial: false,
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
    let request = Request::Build {
        input: Arc::new(BuildInput {
            checks: Arc::default(),
            radii: Arc::default(),
            source: format!(
                r#"external pin=asset("a.step",member=1,sha256="{sha}");part p=box(1,1,1)"#
            ),
            files: BTreeMap::from([(sha.clone(), "unused.step".into())]),
        }),
        profile: false,
        delta: false,
        trial: false,
    };
    assert!(
        request
            .check_response(Response::Built(receipt(1.)))
            .is_err()
    );
    for (key, status, ok) in [
        (format!("step:{sha}:2"), "verified", false),
        (format!("step:{sha}:1"), "unchecked", false),
        (format!("step:{sha}:1"), "verified", true),
    ] {
        let mut r = receipt(1.);
        r.assets = Arc::new(BTreeMap::from([(
            "pin".into(),
            json!({"status":status,"identity":key}),
        )]));
        assert_eq!(request.check_response(Response::Built(r)).is_ok(), ok);
    }
}
