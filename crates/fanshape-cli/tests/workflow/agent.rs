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

#[test]
fn compact_scene_distinguishes_page_scope_fixed_snapshots_and_actual_pair_evidence() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    fs::write(root.join("fixed.iforge"),"part pin=cyl(2,4);instance pins=place_array(pin,positions=[(0,0),(3,0),(0,4),(3,4),(25,5)],fixed=true)").unwrap();
    let args = [
        "inspect",
        "fixed.iforge",
        "--query",
        "@scene.json",
        "--issues-only",
    ];
    let write = |query: Json| fs::write(root.join("scene.json"), query.to_string()).unwrap();
    write(json!({"kind":"scene","interference":true}));
    let full = run(root, &args[..4], 0);
    let small = run(root, &args, 0);
    let rows = &small["interference"];
    assert_eq!(
        rows["pair_counts"],
        json!({"contact":2,"penetrating":2,"separated":2})
    );
    let issues: Vec<_> = full["interference"]["pairs"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|v| v["state"] != "separated")
        .collect();
    assert_eq!(rows["pairs"], json!(issues));
    assert!((rows["closest_separated"]["distance"].as_f64().unwrap() - 1.).abs() < 1e-6);
    assert_eq!(small["assembly"]["all_reported_grounded"], true);
    assert_eq!(small["assembly"]["grounded_instances"], 5);
    assert_eq!(small["omitted"]["objects"], 5);
    assert!(small.to_string().len() * 4 < full.to_string().len());
    write(json!({"kind":"scene","limit":2,"interference":true}));
    let page = run(root, &args, 0);
    assert_eq!(page["assembly"]["reported_instances"], 2);
    assert_eq!(page["omitted"]["objects"], 2);
    assert_eq!(page["next_offset"], 2);
    assert_eq!(page["check_count"], 6);
    assert_eq!(page["passed"], 2);
    assert_eq!(page["interference"]["pairs"], rows["pairs"]);
    write(json!({"kind":"scene"}));
    assert_eq!(run(root, &args, 0)["interference_checked"], false);
    write(json!({"kind":"assembly","limit":2,"offset":2}));
    let a = run(root, &args, 0);
    assert_eq!(a["grounded_instances"], 2);
    assert_eq!(a["total"], 5);
    assert_eq!(a["next_offset"], 4);
}
#[test]
fn compact_motion_keeps_contact_violations_unchecked_and_failed_samples_separate() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    fs::write(root.join("stage.iforge"),"part p=box(3,3,4);instance base=place(p);instance slide=place(p);mate lock=ground(base);mate guide=prismatic(base,slide,travel=6,travel_limit=[0,6])").unwrap();
    let args = [
        "inspect",
        "stage.iforge",
        "--query",
        "@motion.json",
        "--issues-only",
    ];
    let mut q = json!({"kind":"motion","duration":2,"steps":5,"drives":[{"joint":"guide","coordinate":"travel","from":7,"to":3}],"pairs":[["base","slide"]],"measurements":[{"id":"gap","type":"point_distance","a":"base","b":"slide","range":[5.5,6.5]}]});
    let write = |query: &Json| fs::write(root.join("motion.json"), query.to_string()).unwrap();
    write(&q);
    let full = run(root, &args[..4], 0);
    let r = run(root, &args, 0);
    assert_eq!(r["check_count"], 4);
    assert_eq!(r["passed"], 2);
    assert_eq!(
        r["measurement_counts"],
        json!({"pass":1,"measured":0,"violation":3,"unchecked":1})
    );
    assert_eq!(r["coverage"]["drive_component_instances"], 2);
    assert_eq!(r["coverage"]["solved_samples"], 4);
    assert_eq!(r["coverage"]["moved_sample"], json!(["slide"]));
    assert_eq!(r["closest_separated"]["index"], 2);
    assert_eq!(r["frames"][0]["error"], full["frames"][0]["error"]);
    assert_eq!(r["frames"][0]["error"]["code"], "E_JOINT_LIMIT");
    assert_eq!(r["omitted"]["frames"], 1);
    assert_eq!(r["frames"][1]["index"], 2);
    assert_eq!(r["frames"][1]["measurements"][0]["status"], "violation");
    for (at, state) in [(2, "contact"), (3, "penetrating")] {
        assert_eq!(r["frames"][at]["state"], state);
        assert_eq!(
            r["frames"][at]["interference"],
            full["frames"][at + 1]["interference"]
        );
    }
    q["pairs"] = json!([]);
    write(&q);
    let r = run(root, &args, 0);
    assert_eq!(r["frames"][1]["state"], "unchecked");
    assert_eq!(r["check_count"], 0);
    assert_eq!(r["passed"], 0);
}

#[test]
fn study_worker_and_issue_projection_keep_the_failed_invariants() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    fs::write(root.join("p.iforge"),"param x_pos=6;param height=3;part block=box(4,4,height);instance base=place(block);instance slide=place(block,at=(x_pos,0,0));mate g=ground(base)").unwrap();
    let q = json!({"kind":"study","cases":[{"id":"base","set":{"x_pos":6}},{"id":"out","set":{"x_pos":18}},{"id":"clash","set":{"x_pos":2}},{"id":"grown","set":{"height":7}},{"id":"invalid","set":{"height":-2}}],
        "checks":[{"id":"p","type":"point_distance","a":"base","b":"slide","range":[0,10]}],"rigid":["slide"],"interference":true});
    fs::write(root.join("q.json"), q.to_string()).unwrap();
    let args = ["inspect", "p.iforge", "--query", "@q.json", "--issues-only"];
    let full = run(root, &args[..4], 0);
    let r = run(root, &args, 0);
    assert_eq!(
        r["counts"],
        json!({"pass":1,"violation":3,"unresolved":0,"build_failed":1}),
        "{r}"
    );
    assert_eq!(r["passed"], 9);
    assert_eq!(r["check_count"], 15);
    assert_eq!(r["cases"][1]["results"][0], full["cases"][1]["results"][0]);
    assert_eq!(
        r["cases"][2]["interference"]["pairs"][0]["state"],
        "penetrating"
    );
    assert_eq!(r["cases"][3]["results"][0]["id"], "rigid:slide");
    assert!(r["cases"][4]["error"].is_object());
}
#[test]
fn spherical_exchange_uses_independent_material_evidence() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    fs::write(root.join("ball.iforge"), "part ball=sphere(12)").unwrap();
    run(root, &["export", "ball.iforge", "--out", "ball.step"], 0);
    let args = [
        "inspect",
        "ball.step",
        "--against",
        "ball.iforge",
        "--query",
        r#"{"kind":"export","material":true}"#,
        "--issues-only",
    ];
    let full = run(root, &args[..6], 0);
    assert_eq!(full["status"], "verified", "{full}");
    let candidate = &full["evidence"]["candidates"][0];
    let evidence = &candidate["material"];
    if evidence["method"] == "conservative_subset" {
        assert_eq!(evidence["primary_error"]["code"], "E_BOOLEAN_FAILED");
        assert_eq!(evidence["subset"]["source_only"]["matches"], true);
        assert_eq!(evidence["subset"]["readback_only"]["matches"], true);
        assert_eq!(run(root, &args, 0)["evidence"]["candidates"][0], *candidate);
    } else {
        assert_eq!(evidence["matches"], true);
    }
}

#[test]
fn worker_channel_streams_large_requests_and_receipts_without_host_pipes() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let source = format!(
        "# {}\npart tile=box(4,6,2)\ninstance tiles=place_array(tile,positions=grid(30,20,290,190),fixed=true)",
        "test-数据".repeat(35_000)
    );
    fs::write(root.join("large.iforge"), source).unwrap();
    let r = run(root, &["eval", "large.iforge", "--summary"], 0);
    assert_eq!(r["part_count"], 600, "{r}");
    assert_eq!(r["valid"], true);
}
