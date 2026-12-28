//! End-to-end contracts for interface-driven designs. The gate applies to
//! the solved design, not just the subset being exported or the fit groups.
use super::{Json, agent::run, fs, json};
use std::f64::consts::PI;

const DRIVE: &str = "param gap=0;param span=72
let pads=[(0,0,12),(span,0,23)]
part belt=extrude(wrap(pads,offset=gap,wall=3),14)
part pinion=cyl(12,14,z0=0)
part wheel=cyl(23,14,z0=0)|move(span,0,0)";
const CHECKS: &str = r#"{"kind":"acceptance","checks":[{"id":"drive","type":"contact_chain","parts":["pinion","belt","wheel"]}]}"#;

#[test]
fn wrap_retains_analytic_unequal_arcs_in_a_single_edit_and_export() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::write(root.join("drive.iforge"), DRIVE).unwrap();
    fs::write(root.join("配合 尺寸.json"), format!("\u{feff}{CHECKS}")).unwrap();
    let r = run(
        root,
        &[
            "eval",
            "drive.iforge",
            "--checks",
            "@配合 尺寸.json",
            "--require-pass",
            "--fit",
            "0.5",
            "--out",
            "drive.step",
            "--out",
            "drive.brep",
        ],
        0,
    );
    let p = 2. * (72_f64.powi(2) - 121.).sqrt() + 35. * PI + 22. * (11_f64 / 72.).asin();
    let v = r["parts"]["belt"]["volume"].as_f64().unwrap();
    assert!((v - 14. * (p * 3. + 9. * PI)).abs() < 1e-6, "{v}");
    assert_eq!(r["gate_passed"], true);
    assert_eq!(r["acceptance"]["revision"], r["revision"]);
    assert_eq!(r["acceptance"]["passed"], 2);
    assert_eq!(r["acceptance"]["results"][0]["id"], "drive:1");
    assert_eq!(r["acceptance"]["results"][1]["id"], "drive:2");
    assert_eq!(r["fit"]["pair_counts"]["contact"], 2);
    for row in r["exchange_checks"].as_array().unwrap() {
        assert_eq!(row["verified"], true);
        assert_eq!(row["solids"], 3);
    }
    let edit = run(
        root,
        &[
            "eval",
            "drive.iforge",
            "--patch",
            "extend wheel | move(0,0,3)",
            "--checks",
            CHECKS,
            "--require-pass",
            "--part",
            "belt",
            "--out",
            "edited.step",
            "--issues-only",
        ],
        0,
    );
    assert_eq!(edit["exchange_checks"][0]["solids"], 1);
    assert_eq!(edit["acceptance"]["omitted"]["results"], 2);
    assert_eq!(edit["acceptance"]["revision"], 2);
    let lost = run(
        root,
        &[
            "eval",
            "drive.iforge",
            "--patch",
            "extend wheel | move(0,0,30)",
            "--checks",
            CHECKS,
            "--require-pass",
            "--part",
            "belt",
            "--out",
            "disconnected.step",
            "--issues-only",
        ],
        6,
    );
    assert_eq!(lost["acceptance"]["results"][0]["id"], "drive:2");
    assert!(!root.join("disconnected.step").exists());
}

#[test]
fn a_connected_fit_group_can_hide_a_broken_drive_and_must_not_publish() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::write(root.join("prior.step"), b"original").unwrap();
    let base = [
        "eval",
        "--code",
        DRIVE,
        "--set",
        "gap=0.2",
        "--checks",
        CHECKS,
        "--fit",
        "0.5",
        "--issues-only",
    ];
    let failed = run(
        root,
        &[
            &base[..],
            &[
                "--require-pass",
                "--out",
                "prior.step",
                "--save",
                "edit.iforge",
                "--out",
                "hero.png",
                "--bundle",
                "bundle",
                "--cache",
                "layout",
                "--receipt",
                "report.json",
            ],
        ]
        .concat(),
        6,
    );
    assert_eq!(failed["fit"]["group_count"], 1);
    assert_eq!(failed["fit"]["resolved"], true);
    assert_eq!(failed["acceptance"]["violations"], 2);
    assert_eq!(failed["gate_passed"], false);
    assert_eq!(failed["delivery_blocked"], true);
    assert_eq!(failed["exports"], json!([]));
    for row in failed["acceptance"]["results"].as_array().unwrap() {
        assert_eq!(row["evidence"]["state"], "separated");
        assert!((row["measured"].as_f64().unwrap() - 0.2).abs() < 1e-6);
    }
    assert_eq!(fs::read(root.join("prior.step")).unwrap(), b"original");
    for name in ["edit.iforge", "hero.png", "bundle", "layout"] {
        assert!(!root.join(name).exists());
    }
    let full: Json = serde_json::from_slice(&fs::read(root.join("report.json")).unwrap()).unwrap();
    assert_eq!(full["gate_passed"], false);
    assert_eq!(full["fit"]["pairs"].as_array().unwrap().len(), 2);
    // Without the explicit opt-in the check is diagnostic, just like inspect.
    let draft = run(root, &[&base[..], &["--out", "draft.png"]].concat(), 0);
    assert!(root.join("draft.png").is_file());
    assert_eq!(draft["acceptance"]["violations"], 2);
    let partial = run(
        root,
        &[
            "eval",
            "--code",
            DRIVE,
            "--checks",
            CHECKS,
            "--require-pass",
            "--out",
            "missing/bad.step",
            "--out",
            "ok.brep",
        ],
        5,
    );
    assert_eq!(partial["acceptance"]["status"], "pass");
    assert_eq!(partial["error"]["code"], "E_EXPORT");
    assert_eq!(partial["gate_passed"], false);
    assert!(root.join("ok.brep").is_file());
}

#[test]
fn secondary_fit_error_does_not_override_failed_delivery_gate() {
    let dir = tempfile::tempdir().unwrap();
    let failed = run(
        dir.path(),
        &[
            "eval",
            "--code",
            DRIVE,
            "--set",
            "gap=0.2",
            "--checks",
            CHECKS,
            "--require-pass",
            "--fit",
            "0.5",
            "--part",
            "missing",
            "--issues-only",
            "--out",
            "blocked.step",
        ],
        6,
    );
    assert_eq!(failed["acceptance"]["violations"], 2);
    assert_eq!(failed["delivery_blocked"], true);
    assert_eq!(failed["fit"]["error"]["code"], "E_TYPE");
    assert!(failed.get("error").is_none());
    assert!(!dir.path().join("blocked.step").exists());
}

#[test]
fn small_real_gaps_and_missing_members_remain_unresolved() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let q = r#"{"kind":"acceptance","checks":[{"id":"link","type":"contact_chain","parts":["a","b","absent"]}]}"#;
    for body in ["pipe(8,5.0000005,12)", "cyl(5,12,at=(0,0,12.0000005))"] {
        let code = format!("part a=cyl(5,12);part b={body}");
        let report = run(
            root,
            &[
                "eval",
                "--code",
                &code,
                "--checks",
                q,
                "--fit",
                "1",
                "--require-pass",
                "--out",
                "blocked.step",
                "--issues-only",
            ],
            6,
        );
        assert_eq!(report["acceptance"]["unresolved"], 2, "{report}");
        assert_eq!(report["acceptance"]["unchecked"], 1);
        assert_eq!(report["fit"]["pairs"][0]["state"], "uncertain");
        assert!(
            report["acceptance"]["results"][0]["measured"]
                .as_f64()
                .unwrap()
                > 0.
        );
        assert!(!root.join("blocked.step").exists());
    }
}

#[test]
fn wrap_supports_cyclic_order_negative_offsets_and_multiple_consumers() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let code="let pads=[(0,0,2),(30,0,2),(0,40,2)]
part flat=extrude(wrap(pads),4)
part flipped=extrude(wrap([(0,0,3),(0,40,3),(30,0,3)],offset=-1),4)
part test=loft([section(wrap(pads,wall=2)),section(wrap(pads,offset=1,wall=2),origin=(0,0,10))],ruled=true)
part duct=sweep(wrap(pads,wall=1),path([(0,0,0),(0,0,15)]))
part rail=box(100,100,10)|pocket(wrap(pads),depth=3)";
    let r = run(root, &["eval", "--code", code], 0);
    let area = 600. + 120. * 2. + PI * 4.;
    for name in ["flat", "flipped"] {
        assert!((r["parts"][name]["volume"].as_f64().unwrap() - area * 4.).abs() < 1e-6);
    }
    assert!((r["parts"]["rail"]["volume"].as_f64().unwrap() - (100000. - area * 3.)).abs() < 1e-5);
    assert!((r["parts"]["duct"]["volume"].as_f64().unwrap() - (120. + 5. * PI) * 15.).abs() < 1e-5);
}

#[test]
fn wrap_never_silently_omits_a_contact_or_repairs_the_order() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    for input in [
        "[(0,0,2)]",
        "[(0,0,2),(5,0)]",
        "[(0,0,5),(1,1,2)]",
        "[(0,0,2),(5,0,0)]",
        "[(0,0,2),(5,0,3)],offset=-2",
        "[(0,0,2),(5,0,3)],wall=0",
        "[(0,0,2),(5,0,2),(10,0,2)]",
        "[(0,0,2),(8,8,2),(0,8,2),(8,0,2)]",
        "[(0,0,2),(8,8,2),(0,8,2),(0,0,2)]",
    ] {
        let r = run(
            root,
            &[
                "eval",
                "--code",
                &format!("part link=extrude(\n wrap({input}),5)"),
            ],
            2,
        );
        assert_eq!(r["error"]["line"], 2, "{r}");
        assert!(r["error"]["reason"].as_str().unwrap().contains("wrap"));
    }
}

#[test]
fn chain_expansion_respects_budgets_validation_and_trials() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let query = |parts: Json| {
        json!({"kind":"acceptance","checks":[{"type":"contact_chain","id":"a","parts":parts}]})
            .to_string()
    };
    let bad_id=json!({"kind":"acceptance","checks":[{"type":"contact_chain","id":"a","parts":["a","b"]},{"type":"contact","id":"a:1","a":"a","b":"b"}]}).to_string();
    for bad in [
        "null".to_string(),
        query(json!(["a"])),
        query(json!(["a", "a"])),
        bad_id,
        CHECKS.replace("\"parts\":", "\"extra\":1,\"parts\":"),
        CHECKS.replace("acceptance", "fit"),
    ] {
        let r = run(
            root,
            &[
                "eval", "--code", DRIVE, "--checks", &bad, "--out", "no.step",
            ],
            2,
        );
        assert_eq!(r["revision"], 0, "{r}");
    }
    for (n, repeated) in [(130, true), (66, false)] {
        let names = (0..n)
            .map(|i| format!("p{}", if repeated { i % 2 } else { i }))
            .collect::<Vec<_>>();
        let r = run(
            root,
            &[
                "eval",
                "--code",
                DRIVE,
                "--checks",
                &query(json!(names)),
                "--out",
                "no.step",
            ],
            3,
        );
        assert_eq!(r["error"]["code"], "E_BUDGET");
    }
    run(
        root,
        &[
            "eval",
            "--code",
            DRIVE,
            "--require-pass",
            "--out",
            "no.step",
        ],
        2,
    );
    run(
        root,
        &[
            "eval", "--mode", "layout", "--code", DRIVE, "--checks", CHECKS,
        ],
        2,
    );
    assert!(!root.join("no.step").exists());
    fs::write(root.join("model.iforge"), DRIVE).unwrap();
    for (kind, key) in [("study", "cases"), ("trial", "candidates")] {
        let mut q: Json = serde_json::from_str(CHECKS).unwrap();
        q["kind"] = json!(kind);
        q[key] = json!([{"id":"tight","set":{"gap":0}},{"id":"loose","set":{"gap":0.2}}]);
        let r = run(
            root,
            &[
                "inspect",
                "model.iforge",
                "--query",
                &q.to_string(),
                "--require-pass",
            ],
            6,
        );
        assert_eq!(r[key][0]["passed"], 2, "{r}");
        assert_eq!(r[key][1]["violations"], 2, "{r}");
    }
}

#[test]
fn thin_panel_errors_expose_the_selected_axis_and_preserve_the_kernel_failure() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    for (op, code) in [
        ("fillet", "E_FILLET_FAILED"),
        ("chamfer", "E_CHAMFER_FAILED"),
    ] {
        let model = format!("part panel=box(92,3,26) | {op}(vertical,5)");
        let r = run(root, &["eval", "--code", &model], 3);
        let e = &r["error"];
        assert_eq!(e["code"], code);
        assert_eq!(e["selection"]["candidate_count"], 4);
        assert!(e["reason"].as_str().unwrap().contains("failed"));
        assert!(e["suggestion"].as_str().unwrap().contains("1.5 mm"));
        assert!(e["suggestion"].as_str().unwrap().contains("axis=y"));
        run(
            root,
            &[
                "eval",
                "--code",
                &model.replace("vertical", "edges(type=line,axis=y)"),
            ],
            0,
        );
    }
}

#[test]
fn the_operating_volume_is_checked_against_unselected_parts_and_never_exported() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let src = "param shift=0
part sleeve=pipe(12,9,45)|rotate(axis=y,angle=90)
part stop=box(4,10,10,at=(8,shift,0))
part stand=box(10,10,10,at=(0,20,0))";
    fs::write(root.join("seat.iforge"), src).unwrap();
    let q=json!({"kind":"acceptance","keepouts":[
        {"id":"stock","center":[0,0,0],"shape":{"cylinder":{"axis":"x","radius":6,"height":30}},"minimum":1},
        {"id":"service","center":[30,0,0],"shape":{"box":[4,6,10]},"minimum":2}]}).to_string();
    let blocked = run(
        root,
        &[
            "eval",
            "seat.iforge",
            "--checks",
            &q,
            "--require-pass",
            "--selection",
            "stand",
            "--out",
            "part.brep",
            "--receipt",
            "full.json",
            "--issues-only",
        ],
        6,
    );
    let a = &blocked["acceptance"];
    assert_eq!(a["keepout_count"], 2);
    assert_eq!(a["keepout_pairs"], 2);
    assert_eq!(a["passed"], 1);
    assert_eq!(a["violations"], 1);
    let evidence = &a["results"][0]["evidence"];
    assert_eq!(evidence["omitted"]["pairs"], 1);
    assert_eq!(evidence["pairs"][0]["b"], "stop");
    assert_eq!(evidence["pairs"][0]["state"], "penetrating");
    assert_eq!(evidence["excluded_by_bounds"], 1);
    assert!(!root.join("part.brep").exists());
    let inspect = run(
        root,
        &["inspect", "seat.iforge", "--query", &q, "--require-pass"],
        6,
    );
    assert_eq!(
        inspect["results"][0]["evidence"]["pairs"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    let pass = run(
        root,
        &[
            "eval",
            "seat.iforge",
            "--set",
            "shift=-25",
            "--checks",
            &q,
            "--require-pass",
            "--out",
            "seat.step",
            "--save",
            "seat2.iforge",
        ],
        0,
    );
    assert_eq!(pass["acceptance"]["passed"], 2);
    assert_eq!(pass["exchange_checks"][0]["solids"], 3);
    assert!(
        !fs::read_to_string(root.join("seat2.iforge"))
            .unwrap()
            .contains("stock")
    );
}

#[test]
fn keepout_budget_invalid_frames_and_thresholds_fail_closed() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let query = |shape: Json| {
        json!({"kind":"acceptance","keepouts":[{"id":"area","center":[0,0,0],"shape":shape,"minimum":1}]}).to_string()
    };
    for shape in [
        json!({"box":[1,0,2]}),
        json!({"cylinder":{"radius":5,"height":2}}),
        json!({"cylinder":{"axis":"z","height":1,"radius":-1}}),
        json!({"box":[1,1,1],"skip":"part"}),
    ] {
        run(
            root,
            &[
                "eval",
                "--code",
                DRIVE,
                "--checks",
                &query(shape),
                "--out",
                "bad.step",
            ],
            2,
        );
    }
    let q = query(json!({"box":[4,4,4]}));
    let mut dup: Json = serde_json::from_str(&q).unwrap();
    dup["checks"] = json!([{"id":"area","type":"contact","a":"belt","b":"wheel"}]);
    run(
        root,
        &[
            "eval",
            "--code",
            DRIVE,
            "--checks",
            &dup.to_string(),
            "--out",
            "bad.step",
        ],
        2,
    );
    let enough = run(
        root,
        &[
            "eval",
            "--code",
            "part item=box(4,4,4,at=(5,0,0))",
            "--checks",
            &q,
            "--require-pass",
            "--out",
            "bad.step",
        ],
        6,
    );
    assert_eq!(enough["acceptance"]["unresolved"], 1);
    let src = "part pin=cyl(1,2); instance pins=place_array(pin,linear(65,(4,0,0)),fixed=true)";
    let over = run(
        root,
        &[
            "eval",
            "--code",
            src,
            "--checks",
            &query(json!({"box":[600,10,10]})),
            "--require-pass",
            "--out",
            "bad.step",
        ],
        3,
    );
    assert_eq!(over["error"]["code"], "E_BUDGET");
    assert_eq!(over["delivery_blocked"], true);
    assert!(!root.join("bad.step").exists());
}
