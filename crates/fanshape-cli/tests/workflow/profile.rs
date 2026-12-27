use super::*;

const CODE: &str = "param d=4;part p=box(20,16,6)|hole(d=d);part q=cyl(3,8,at=(40,0,0))";

fn ms(row: &Json, field: &str) -> f64 {
    let time = row[field]
        .as_f64()
        .unwrap_or_else(|| panic!("missing {field}: {row}"));
    assert!(time >= 0. && time.is_finite());
    time
}

#[test]
fn timings_are_opt_in_and_never_become_history_or_replay_state() {
    let dir = tempfile::tempdir().unwrap();
    let mut m = TestSession::new(dir.path());
    let plain = TestSession::new(dir.path()).call("eval", json!({"code":CODE}));
    let mut cold = m.call("eval", json!({"code":CODE,"profile":true}));
    let p = cold.as_object_mut().unwrap().remove("profile").unwrap();
    assert_eq!(plain, cold);
    for field in [
        "compile_ms",
        "geometry_ms",
        "validation_ms",
        "assembly_solve_ms",
        "placement_ms",
        "sketch_solve_ms",
    ] {
        assert!(ms(&p, field) <= ms(&p, "build_ms"));
    }
    let def = &p["definitions"]["p"];
    assert_eq!(def["reason"], "new_definition");
    assert_eq!(def["feature_count"], 2);
    let rows = def["features"]["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[1]["op"], "hole");
    assert_eq!(rows[1]["subtree"], 2);
    let self_sum: f64 = rows.iter().map(|r| ms(r, "self_ms")).sum();
    assert!((self_sum - ms(&rows[1], "inclusive_ms")).abs() < 1e-6);
    m.call("tx", json!({"action":"checkpoint","tag":"start"}));
    let edit = m.call("eval", json!({"set":{"d":5},"profile":true}));
    assert_eq!(edit["changed"]["d"], json!([4., 5.]));
    let defs = &edit["profile"]["definitions"];
    assert_eq!(defs["p"]["reason"], "expression_changed");
    assert_eq!(defs["p"]["reused_features"], 1);
    assert_eq!(defs["p"]["features"]["rows"][0]["reused"], true);
    assert_eq!(defs["q"]["reason"], "unchanged");
    assert_eq!(defs["q"]["reused_features"], 1);
    assert_eq!(defs["q"]["features"]["rows"], json!([]));
    let bad = m.call("eval", json!({"set":{"d":-1},"profile":true}));
    assert_eq!(bad["state_changed"], false);
    assert_eq!(bad["revision"], 2);
    m.stop.set(true);
    assert_eq!(m.call("inspect", json!({}))["error"]["code"], "E_KERNEL");
    let restored = m.call("inspect", json!({}));
    assert_eq!(restored["params"]["d"], 5.);
    assert!(restored.get("profile").is_none());
    let undo = m.call("tx", json!({"action":"undo"}));
    assert!(undo.get("profile").is_none());
    assert_eq!(m.call("inspect", json!({}))["parts"], plain["parts"]);
    let next = m.call("eval", json!({"set":{"d":6}}));
    assert!(next.get("profile").is_none());
    assert_eq!(next["changed"]["d"], json!([4., 6.]));
    m.call("tx", json!({"action":"rollback","tag":"start"}));
    assert_eq!(m.call("inspect", json!({}))["parts"], plain["parts"]);
}

#[test]
fn solver_and_placement_are_distinct_from_definition_builds() {
    let dir = tempfile::tempdir().unwrap();
    let mut m = TestSession::new(dir.path());
    let cover = include_str!("../../../../examples/projected-cover.iforge");
    let r = m.call("eval", json!({"code":cover,"profile":true}));
    assert!(ms(&r["profile"], "sketch_solve_ms") > 0.);
    assert!(ms(&r["profile"]["definitions"]["cover"], "sketch_solve_ms") > 0.);
    let fixture = include_str!("../../../../examples/fixture.iforge");
    m.call("eval", json!({"code":fixture}));
    let r = m.call("eval", json!({"set":{"lift":4},"profile":true}));
    assert_eq!(r["rebuilt"], json!([]));
    assert_eq!(r["assembly"]["changed_instances"], json!(["pin_b"]));
    let p = &r["profile"];
    assert_eq!(ms(p, "geometry_ms"), 0.);
    assert!(ms(p, "assembly_solve_ms") > 0.);
    assert!(ms(p, "placement_ms") > 0.);
    assert!(ms(p, "validation_ms") > 0.);
    assert!(
        p["definitions"]
            .as_object()
            .unwrap()
            .values()
            .all(|d| d["reason"] == "unchanged")
    );
}

#[test]
fn output_timings_follow_per_file_write_results_not_commit_status() {
    let dir = tempfile::tempdir().unwrap();
    let mut m = TestSession::new(dir.path());
    let r=m.call("eval",json!({"code":CODE,"profile":true,"size":128,"out":["p.step","p.stl","p.png","p.iforge","missing/p.step"]}));
    assert_eq!(r["error"]["code"], "E_EXPORT");
    assert_eq!(r["revision"], 1);
    assert_eq!(r["exports"].as_array().unwrap().len(), 4);
    let rows = r["profile"]["outputs"].as_array().unwrap();
    assert_eq!(rows.len(), 5);
    for (i, row) in rows.iter().enumerate() {
        let total = ms(row, "elapsed_ms");
        assert_eq!(row["written"], i < 4);
        if i < 4 {
            let mesh = ms(row, "triangulation_ms");
            assert_eq!(mesh > 0., matches!(i, 1 | 2));
            assert!((total - mesh - ms(row, "export_ms")).abs() < 1e-6);
        } else {
            assert!(row["export_ms"].is_null() && row["triangulation_ms"].is_null());
        }
    }
    let retry = m.call("export", json!({"paths":["p.brep"],"profile":true}));
    assert_eq!(retry["revision"], 1);
    assert_eq!(retry["profile"]["outputs"][0]["written"], true);
    assert!(retry["profile"].get("build_ms").is_none());
    assert!(
        m.call("export", json!({"paths":["p2.brep"]}))
            .get("profile")
            .is_none()
    );
    for cmd in ["eval", "export"] {
        let run = |args: &[&str]| {
            Command::new(EXE)
                .current_dir(dir.path())
                .args([cmd, "p.iforge", "--out", "cli.stl", "--profile"])
                .args(args)
                .output()
                .unwrap()
        };
        assert!(!run(&[]).status.success());
        let out = run(&["--json"]);
        assert!(out.status.success());
        let json: Json = serde_json::from_slice(&out.stdout).unwrap();
        assert!(ms(&json["profile"], "build_ms") > 0.);
        assert_eq!(json["profile"]["outputs"][0]["written"], true);
    }
}

#[test]
fn disjoint_batch_cut_matches_analytic_volume_cold_and_after_edits() {
    let dir = tempfile::tempdir().unwrap();
    let mut m = TestSession::new(dir.path());
    let code = "param radius=2;param span=100;part p=box(120,100,10)|cut(cyl(radius,12),at=grid(7,5,span,80))";
    let first = m.call("eval", json!({"code":code,"profile":true}));
    let changed = m.call("eval", json!({"set":{"radius":3},"profile":true}));
    for (r, radius) in [(&first, 2.), (&changed, 3.)] {
        let expected = 120000. - 35. * std::f64::consts::PI * radius * radius * 10.;
        let actual = r["parts"]["p"]["volume"].as_f64().unwrap();
        assert!((actual / expected - 1.).abs() < 1e-6);
    }
    let cold = TestSession::new(dir.path()).call("eval", json!({"code":code,"set":{"radius":3}}));
    let failed = m.call("eval", json!({"set":{"span":140}}));
    assert_eq!(failed["error"]["code"], "E_BOOLEAN_FAILED", "{failed}");
    assert_eq!(failed["revision"], 2);
    let active = m.call("inspect", json!({"lint":true}));
    assert_eq!(active["parts"], cold["parts"]);
    assert_eq!(active["lint"], true);
}

#[test]
fn file_budget_overrides_fields_and_summary_keeps_checks_and_profile() {
    let root = tempfile::tempdir().unwrap();
    let run = |policy: &str, src: &str| {
        fs::write(root.path().join("policy.json"), policy).unwrap();
        let result = Command::new(EXE)
            .current_dir(root.path())
            .env("FANSHAPE_TIMEOUT_MS", "60000")
            .env("FANSHAPE_MEMORY_MB", "128")
            .args([
                "eval",
                "--code",
                src,
                "--summary",
                "--profile",
                "--budget",
                "policy.json",
                "--json",
            ])
            .output()
            .unwrap();
        (
            result.status.code().unwrap(),
            serde_json::from_slice::<Json>(&result.stdout).unwrap(),
        )
    };
    let src = "part p=box(3,4,5);instance row=place_array(p,linear(1500,(5,0)),fixed=true)";
    let (exit, r) = run(r#"{"memory_mb":1024}"#, src);
    assert_eq!(exit, 0, "{r}");
    assert_eq!(r["part_count"], 1500);
    assert_eq!(
        r["profile"]["budget"],
        json!({"memory_mb":1024,"timeout_ms":60000})
    );
    assert_eq!(r["profile"]["unique_geometry"], 1);
    assert_eq!(r["assembly"]["dof"], 0);
    assert!(r.get("parts").is_none() && r.get("validation").is_none());
    for policy in [
        "[]",
        r#"{"memory_mb":127}"#,
        r#"{"typo":42}"#,
        r#"{"memory_mb":256,"memory_mb":1024}"#,
    ] {
        assert_eq!(run(policy, src).0, 2);
    }
    let (exit, r) = run("{}", &src.replace("1500", "5000000"));
    assert_ne!(exit, 0);
    assert_eq!(r["error"]["code"], "E_BUDGET");
    assert_eq!(r["error"]["usage"]["stage"], "place_array");
    assert_eq!(r["error"]["usage"]["budget_bytes"], 64 << 20);
    assert_eq!(r["state_changed"], false);
}
