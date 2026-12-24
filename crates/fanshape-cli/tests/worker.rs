//! Exercise the private worker protocol without adding a CLI or MCP input.
#[allow(dead_code)] // This test drives the supervisor; the CLI executable runs the worker.
#[path = "../src/isolation.rs"]
mod isolation;
use fanshape_core::session::{Backend, Request};
use serde_json::json;
use std::path::Path;

fn build(x: f64, trial: bool) -> Request {
    let source = format!(
        "part block=box(10,8,6);instance base=place(block);instance slider=place(block,({x},0,0))"
    );
    serde_json::from_value(json!({"Build":{
        "input":{"source":source,"files":{},"checks":[
            {"name":"travel_gap","line":4,"a":"base","b":"slider","min":0.5}
        ]},"profile":!trial,"trial":trial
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
