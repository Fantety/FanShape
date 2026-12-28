use super::*;
pub(super) fn run(root: &Path, args: &[&str], exit: i32) -> Json {
    let r = cli_command()
        .current_dir(root)
        .args(args)
        .arg("--json")
        .output()
        .unwrap();
    let data: Json = serde_json::from_slice(&r.stdout).unwrap_or_else(|_| panic!("{r:?}"));
    assert_eq!(r.status.code(), Some(exit), "{args:?}: {data}");
    data
}
#[test]
fn pinned_exchange_and_file_arguments_work_across_processes() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    fs::write(root.join("fixture.iforge"), format!("\u{feff}{}", SOURCE)).unwrap();
    fs::write(
        root.join("view 中文.json"),
        "\u{feff}{\"colors\":{\"a\":[1,2,3]}}",
    )
    .unwrap();
    let eval = run(
        root,
        &[
            "eval",
            "fixture.iforge",
            "--set",
            "t=7",
            "--selection",
            "a",
            "--out",
            "one.stp",
            "--out",
            "one.brep",
            "--out",
            "one.png",
            "--save",
            "new.iforge",
            "--preview",
            "@view 中文.json",
            "--issues-only",
        ],
        0,
    );
    for r in eval["exchange_checks"].as_array().unwrap() {
        assert_eq!(r["checks"]["summary_match"], true);
        assert_eq!(r["solids"], 1);
        assert_eq!(r["published"], true);
    }
    assert_eq!(eval["exchange_checks"].as_array().unwrap().len(), 2);
    let edited = run(
        root,
        &[
            "eval",
            "new.iforge",
            "--patch",
            "\u{feff}extend a | move(0,0,2)",
            "--out",
            "changed.step",
        ],
        0,
    );
    assert_eq!(edited["exchange_checks"][0]["verified"], true);
    let d = run(
        root,
        &["export", "new.iforge", "--out", "dev.step", "--skip-verify"],
        0,
    );
    assert_eq!(d["exchange_checks"][0]["status"], "skipped");
    assert_eq!(d["exchange_checks"][0]["verified"], false);
    let check = run(
        root,
        &[
            "inspect",
            "one.stp",
            "--against",
            "new.iforge",
            "--part",
            "a",
            "--issues-only",
        ],
        0,
    );
    assert_eq!(check["verified"], true);
    assert_eq!(check["omitted"]["members"], 1);
    let bad = run(
        root,
        &[
            "inspect",
            "one.stp",
            "--against",
            "new.iforge",
            "--issues-only",
        ],
        0,
    );
    assert_eq!(bad["status"], "failed");
    assert_eq!(bad["comparison"]["unmatched"][0]["part"], "b");
    for text in ["{", r#"{"a":{"x":1,"x":2}}"#] {
        fs::write(root.join("bad.json"), text).unwrap();
        let e = run(root, &["inspect", "new.iforge", "--query", "@bad.json"], 2);
        let reason = e["error"]["reason"].as_str().unwrap();
        assert!(
            reason.contains("bad.json") && reason.contains("column"),
            "{e}"
        );
    }
    assert_eq!(
        run(root, &["lint", "new.iforge", "--issues-only"], 0)["omitted"]["parts"],
        2
    );
}
#[test]
fn projection_never_hides_an_unresolved_check_or_failed_trial() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    fs::write(root.join("x.iforge"), SOURCE).unwrap();
    let mut checks: Vec<_> = (1..=128)
        .map(|i| json!({"id":i.to_string(),"type":"clearance","a":"a","b":"b","minimum":1}))
        .collect();
    let write = |q: Json| fs::write(root.join("checks.json"), format!("\u{feff}{q}")).unwrap();
    write(json!({"kind":"acceptance","checks":checks}));
    let args = [
        "inspect",
        "x.iforge",
        "--query",
        "@checks.json",
        "--issues-only",
    ];
    let full = run(root, &args[..4], 0);
    let small = run(root, &args, 0);
    assert_eq!(small["passed"], 128);
    assert_eq!(small["omitted"]["results"], 128);
    assert!(small.to_string().len() * 10 < full.to_string().len());
    checks[1]["minimum"] = json!(100);
    checks[2]["a"] = json!("missing");
    write(
        json!({"kind":"trial","checks":&checks[..3],"candidates":[{"id":"ok","set":{"t":3}},{"id":"bad","set":{"t":-2}}]}),
    );
    let r = run(root, &args, 0);
    let rows = &r["candidates"];
    assert_eq!(rows[0]["omitted"]["results"], 1);
    assert_eq!(rows[0]["results"][0]["status"], "violation");
    assert_eq!(rows[0]["results"][1]["status"], "unresolved");
    assert_eq!(rows[1]["status"], "build_failed");
    assert!(rows[1]["error"].is_object());
}

#[test]
fn periodic_profile_source_and_both_exchanges_retain_valid_integrals() {
    let t = tempfile::tempdir().unwrap();
    for axis in ["x", "z"] {
        for lobes in [3, 5] {
            let code = format!(
                "let r(t)=6+0.8*cos({lobes}*t);let p(t)=(r(t)*cos(t),r(t)*sin(t));part cam=extrude(profile(p,t=(0,360)),3,axis={axis})"
            );
            let built = run(
                t.path(),
                &[
                    "eval", "--code", &code, "--out", "cam.step", "--out", "cam.brep",
                ],
                0,
            );
            let v = built["parts"]["cam"]["volume"].as_f64().unwrap();
            assert!(built["validation"]["cam"]["measurement"]["volume_error"].is_number());
            assert_eq!(built["exchange_checks"].as_array().unwrap().len(), 2);
            for row in built["exchange_checks"].as_array().unwrap() {
                assert_eq!(row["verified"], true, "{code}: {row}");
                assert!((row["summary"]["summed_volume"].as_f64().unwrap() - v).abs() < 1e-6 * v);
                let read = run(
                    t.path(),
                    &[
                        "inspect",
                        row["path"].as_str().unwrap(),
                        "--query",
                        r#"{"kind":"export"}"#,
                    ],
                    0,
                );
                assert!(
                    read["members"][0]["validation"]["measurement"]["volume_error"].is_number(),
                    "{read}"
                );
            }
        }
    }
}

#[test]
fn compact_travel_keeps_both_unresolved_frames_and_midstroke_failure() {
    let t = tempfile::tempdir().unwrap();
    fs::write(
        t.path().join("travel.iforge"),
        include_str!("../../../../examples/clearance-route.iforge"),
    )
    .unwrap();
    let q = json!({"kind":"reach","objects":[{"id":"a","part":"traveler"},{"id":"b","part":"stop"}],"moving":["a"],"trajectory":{"type":"translate","delta":[0,24,0],"steps":7},"clearance":1});
    let r = run(
        t.path(),
        &[
            "inspect",
            "travel.iforge",
            "--issues-only",
            "--query",
            &q.to_string(),
        ],
        0,
    );
    assert_eq!(r["check_count"], 7);
    assert_eq!(r["passed"], 4);
    assert_eq!(r["omitted"]["frames"], 4);
    assert_eq!(r["frames"][0]["index"], 2);
    assert_eq!(r["frames"][1]["pairs"][0]["state"], "penetrating");
    assert_eq!(r["frames"][2]["state"], "unresolved");
    assert_eq!(r["continuous_verified"], false);
}
