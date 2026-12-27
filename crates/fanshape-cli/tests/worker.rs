//! Exercise the private worker protocol without adding a CLI or MCP input.
#[allow(dead_code)] // This test drives the supervisor; the CLI executable runs the worker.
#[path = "../src/isolation.rs"]
mod isolation;
use fanshape_core::session::{Backend, BuildMode, Request, TrialEvidence};

fn mode(trial: bool) -> BuildMode {
    if trial {
        BuildMode::Trial(TrialEvidence::Validation)
    } else {
        BuildMode::Commit { placements: false }
    }
}
use serde_json::json;
use std::path::Path;

fn build(x: f64, trial: bool) -> Request {
    let source = format!(
        "part block=box(10,8,6);instance base=place(block);instance slider=place(block,({x},0,0))"
    );
    serde_json::from_value(json!({"Build":{
        "input":{"source":source,"files":{},"rules":{"checks":[
            {"name":"travel_gap","line":4,"a":"base","b":"slider","min":0.5}
        ]}},"profile":!trial,"mode":mode(trial)
    }}))
    .unwrap()
}

#[test]
fn restart_replays_the_checked_input_not_the_last_attempt_or_trial() {
    let exe = Path::new(env!("CARGO_BIN_EXE_fanshape"));
    let mut worker = isolation::Isolated::default();
    worker.restart(exe).unwrap();
    let initial = json!(worker.request(build(11., false)).unwrap());
    let checks = &initial["Built"]["checks"];
    assert!((checks[0]["facts"]["distance"].as_f64().unwrap() - 1.).abs() < 1e-6);
    for (x, code) in [(10.5, "E_CLEARANCE_UNRESOLVED"), (10.2, "E_CLEARANCE")] {
        assert_eq!(worker.request(build(x, false)).unwrap_err().code, code);
    }
    worker.request(build(15., true)).unwrap();
    let mut measured = json!(build(17., true));
    measured["Build"]["mode"] = json!(BuildMode::Trial(TrialEvidence::Pairs(std::sync::Arc::new(
        [["base".into(), "slider".into()],]
    ))));
    let measured = json!(
        worker
            .request(serde_json::from_value(measured).unwrap())
            .unwrap()
    );
    assert_eq!(
        measured["Measured"]["pairs"][0][1]["Complete"][0]["distance"],
        7.
    );
    let replay = json!(worker.restart(exe).unwrap().unwrap());
    assert_eq!(&replay["Built"]["checks"], checks);
    assert!(replay["Built"].get("profile").is_none());
    let scene = worker
        .request(Request::Inspect {
            part: None,
            selection: vec![],
            lint: false,
            query: None,
        })
        .unwrap()
        .report()
        .unwrap();
    assert!((scene["parts"]["slider"]["centroid"][0].as_f64().unwrap() - 11.).abs() < 1e-6);
}

#[test]
fn restart_reselects_definition_measurements_without_replaying_a_trial_or_failure() {
    let build = |shape: &str, trial: bool| -> Request {
        let source = format!("part gauge=box(2*r,8,1);let wall=faces(axis=z);part stock={shape}");
        serde_json::from_value(json!({"Build":{
            "input":{"source":source,"files":{},"rules":{"radii":[
                {"name":"r","line":1,"part":"stock","selector":"wall"}
            ]}},"profile":!trial,"mode":mode(trial)
        }}))
        .unwrap()
    };
    let exe = Path::new(env!("CARGO_BIN_EXE_fanshape"));
    let mut worker = isolation::Isolated::default();
    worker.restart(exe).unwrap();
    let first = json!(worker.request(build("cyl(10,5)", false)).unwrap());
    assert_eq!(first["Built"]["readings"]["r"]["face"]["radius"], 10.);
    let trial = json!(worker.request(build("cyl(12,5)", true)).unwrap());
    assert_eq!(
        trial["Trial"]["build"]["readings"]["r"]["face"]["radius"],
        12.
    );
    assert_eq!(
        worker
            .request(build("pipe(12,10,5)", false))
            .unwrap_err()
            .code,
        "E_SELECTION"
    );
    let replay = json!(worker.restart(exe).unwrap().unwrap());
    assert_eq!(replay["Built"]["readings"], first["Built"]["readings"]);
    assert_eq!(replay["Built"]["parts"], first["Built"]["parts"]);
    let update = json!(worker.request(build("cyl(12,5)", false)).unwrap());
    assert!(
        (update["Built"]["parts"]["gauge"]["size"][0]
            .as_f64()
            .unwrap()
            - 24.)
            .abs()
            < 1e-5
    );
}

#[test]
fn patch_recovery_replays_only_the_committed_source() {
    struct RestartOnInspect(isolation::Isolated);
    impl Backend for RestartOnInspect {
        fn request(
            &mut self,
            request: Request,
        ) -> fanshape_lang::Result<fanshape_core::session::Response> {
            if matches!(request, Request::Inspect { .. }) {
                self.0.restart(Path::new(env!("CARGO_BIN_EXE_fanshape")))?;
            }
            self.0.request(request)
        }
    }
    let mut worker = isolation::Isolated::default();
    worker
        .restart(Path::new(env!("CARGO_BIN_EXE_fanshape")))
        .unwrap();
    let mut s = fanshape_core::session::Session::new(RestartOnInspect(worker));
    s.call("eval", json!({"code":"param w=20\npart p=box(w,12,8)"}));
    let a = s.call(
        "eval",
        json!({"patch":"extend p | move(4,0,0)","base_revision":1}),
    );
    assert_eq!(a["revision"], 2, "{a}");
    let fail = s.call(
        "eval",
        json!({"patch":"extend p | hole(d=100)","base_revision":2}),
    );
    assert_eq!(fail["state_changed"], false, "{fail}");
    for (rev, x) in [(2, 4.), (3, 6.)] {
        let d = s.call("inspect", json!({}));
        assert_eq!(d["revision"], rev, "{d}");
        assert!((d["parts"]["p"]["centroid"][0].as_f64().unwrap() - x).abs() < 1e-6);
        if rev == 2 {
            s.call(
                "eval",
                json!({"patch":"extend p | move(2,0,0)","base_revision":2}),
            );
        }
    }
}
