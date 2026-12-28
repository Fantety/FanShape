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
fn fit_separates_nearby_groups_and_preserves_clashes_in_the_receipt() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::write(root.join("rack.iforge"),"part p=box(4,4,4);instance pads=place_array(p,[(0,0),(4,0),(8.25,0),(11,0),(40,0)],fixed=true)").unwrap();
    let q = json!({"kind":"fit","gap":0});
    let zero = run(
        root,
        &["inspect", "rack.iforge", "--query", &q.to_string()],
        0,
    );
    assert_eq!(
        zero["groups"],
        json!([["pads_1", "pads_2"], ["pads_3", "pads_4"], ["pads_5"]])
    );
    assert_eq!(zero["pair_counts"], json!({"contact":1,"penetrating":1}));
    let small = run(
        root,
        &[
            "inspect",
            "rack.iforge",
            "--fit",
            "0.3",
            "--selection",
            "pads",
            "--issues-only",
            "--receipt",
            "all.json",
        ],
        0,
    );
    assert_eq!(small["mode"], "fit");
    assert_eq!(
        small["groups"],
        json!([["pads_1", "pads_2", "pads_3", "pads_4"], ["pads_5"]])
    );
    assert_eq!(small["total_pairs"], 10);
    assert_eq!(small["excluded_by_bounds"], 7);
    assert_eq!(small["resolved"], true);
    assert_eq!(
        small["pair_counts"],
        json!({"contact":1,"penetrating":1,"separated":1})
    );
    let full: Json = serde_json::from_slice(&fs::read(root.join("all.json")).unwrap()).unwrap();
    assert_eq!(full["pairs"].as_array().unwrap().len(), 3);
    assert_eq!(small["pairs"], json!([full["pairs"][2]]));
    assert_eq!(small["pairs"][0]["state"], "penetrating");
    assert_eq!(small["omitted"]["pairs"], 2);
    let filter = run(
        root,
        &[
            "inspect",
            "rack.iforge",
            "--fit",
            "0.3",
            "--selection",
            "pads_3",
            "--selection",
            "pads_2",
            "--issues-only",
        ],
        0,
    );
    assert_eq!(filter["group_count"], 1);
    assert_eq!(filter["omitted"]["groups"], 1);
    assert_eq!(filter["total_pairs"], 1);
    assert_eq!(filter["pairs"], json!([]));
}

#[test]
fn eval_fit_uses_the_edited_selection_and_does_not_gate_outputs() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::write(root.join("edit.iforge"),"param xoff=20; part a=box(4,4,4);part b=box(4,4,4,at=(xoff,0,0));part c=box(4,4,4,at=(0,40,0))").unwrap();
    let small = run(
        root,
        &[
            "eval",
            "edit.iforge",
            "--set",
            "xoff=3",
            "--fit",
            "0",
            "--selection",
            "a",
            "--selection",
            "b",
            "--out",
            "out.step",
            "--issues-only",
        ],
        0,
    );
    assert_eq!(small["fit"]["selected"], 2, "{small}");
    assert_eq!(small["fit"]["revision"], small["revision"]);
    assert_eq!(small["fit"]["pairs"][0]["state"], "penetrating");
    assert_eq!(small["exchange_checks"][0]["verified"], true);
    let patched = run(
        root,
        &[
            "eval",
            "edit.iforge",
            "--patch",
            "extend a | move(16,0,0)",
            "--fit",
            "0",
            "--issues-only",
        ],
        0,
    );
    assert_eq!(patched["fit"]["pair_counts"]["contact"], 1, "{patched}");
    assert_eq!(patched["fit"]["pairs"], json!([]));
    for invalid in ["NaN", "inf", "1e10"] {
        run(
            root,
            &["eval", "edit.iforge", "--fit", invalid, "--out", "bad.step"],
            2,
        );
    }
    assert!(!root.join("bad.step").exists());
    let partial = run(
        root,
        &[
            "eval",
            "edit.iforge",
            "--set",
            "xoff=3",
            "--fit",
            "0",
            "--out",
            "missing/bad.step",
            "--issues-only",
        ],
        5,
    );
    assert_eq!(partial["error"]["code"], "E_EXPORT");
    assert_eq!(partial["fit"]["pair_counts"]["penetrating"], 1, "{partial}");
    let failed = run(
        root,
        &[
            "eval",
            "edit.iforge",
            "--patch",
            "extend a | cut(box(90,90,90))",
            "--fit",
            "0",
        ],
        3,
    );
    assert!(
        failed.get("fit").is_none(),
        "must not scan an earlier revision: {failed}"
    );
}

#[test]
fn failed_delivery_identifies_unverified_file_occurrences() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::write(
        root.join("mixed.brep"),
        include_bytes!("../../../../skills/fanshape/assets/studies/mixed-reference.brep"),
    )
    .unwrap();
    let report = run(
        root,
        &[
            "inspect",
            "mixed.brep",
            "--query",
            r#"{"kind":"export"}"#,
            "--issues-only",
        ],
        0,
    );
    let failure = &report["failures"][0];
    assert_eq!(failure["member"], 2);
    assert_eq!(failure["occurrence_hint"]["kind"], "shell");
    assert_eq!(failure["occurrence_hint"]["verified"], false);
    assert_eq!(failure["occurrence_hint"]["path"], json!([2]));
    assert_eq!(report["verified"], false);
}

#[test]
fn exact_quarter_turns_do_not_create_gaps_or_hide_real_ones() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let source = "param gap=0
part panel=box(88,80,14,at=(0,220,7)) | rotate(x,90) | rotate(z,90) | move(76,0,0)
part rail=box(22,112,278,at=(65,8,187))
part cap=cyl(7,5)
instance frame=place(rail)
instance cover=place(panel)
instance knob=place(cap,at=(92.5+gap,0,208),axis=y,angle=90)";
    fs::write(root.join("bracket.iforge"), source).unwrap();
    let fit = |value| {
        run(
            root,
            &["eval", "bracket.iforge", "--set", value, "--fit", "0.5"],
            0,
        )["fit"]
            .clone()
    };
    let seated = fit("gap=0");
    assert_eq!(seated["pair_counts"], json!({"contact":2}));
    assert_eq!(seated["group_count"], 1);
    let tiny = fit("gap=0.0000005");
    assert_eq!(tiny["pair_counts"], json!({"contact":1,"uncertain":1}));
    assert_eq!(tiny["resolved"], false);
    assert_eq!(tiny["group_count"], 2);
    assert!((tiny["pairs"][1]["distance"].as_f64().unwrap() - 5e-7).abs() < 1e-10);
    assert_eq!(
        fit("gap=0.01")["pair_counts"],
        json!({"contact":1,"separated":1})
    );
    assert_eq!(
        fit("gap=-0.01")["pair_counts"],
        json!({"contact":1,"penetrating":1})
    );
}

#[test]
fn fit_requires_exact_proximity_not_just_overlapping_bounds() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::write(
        root.join("bearing.iforge"),
        "part housing=pipe(8,5,10); part shaft=cyl(4,20)",
    )
    .unwrap();
    let small = run(root, &["inspect", "bearing.iforge", "--fit", "0.5"], 0);
    assert_eq!(small["group_count"], 2, "{small}");
    assert_eq!(small["pairs"][0]["state"], "separated");
    assert!((small["pairs"][0]["distance"].as_f64().unwrap() - 1.).abs() < 1e-6);
    let wide = run(root, &["inspect", "bearing.iforge", "--fit", "1.1"], 0);
    assert_eq!(wide["group_count"], 1);
    assert_eq!(wide["pairs"], small["pairs"]);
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

#[test]
fn native_study_evidence_preserves_failures_and_never_clobbers() {
    let t = tempfile::tempdir().unwrap();
    let dir = t.path();
    let model = "param t=2\npart pin=cyl(1,5)\ninstance a=place(pin)\ninstance b=place(pin,at=(t,0,0))\nmate ga=ground(a)\nmate gb=ground(b)";
    fs::write(dir.join("a.iforge"), model).unwrap();
    let mut q = json!({"kind":"study","cases":[{"id":"a,b","set":{"t":4}},{"id":"=bad","set":{"t":1}},{"id":"err","set":{"unknown":1}}],"rigid":["a","b"],"interference":true,"measurements":[{"id":"span","a":"a","b":"b","type":"point_distance"}]});
    let invoke = |args: &[&str]| {
        let o = cli_command()
            .current_dir(dir)
            .args([
                "inspect",
                "a.iforge",
                "--json",
                "--issues-only",
                "--require-pass",
                "--query",
                "@q.json",
            ])
            .args(args)
            .output()
            .unwrap();
        (
            o.status.code().unwrap(),
            serde_json::from_slice::<Json>(&o.stdout).unwrap(),
        )
    };
    fs::write(dir.join("q.json"), q.to_string()).unwrap();
    let (code, result) = invoke(&["--receipt", "完整 记录.json", "--table", "case.csv"]);
    assert_eq!(code, 6, "{result}");
    assert_eq!(result["gate_passed"], false);
    assert_eq!(result["omitted"]["cases"], 1);
    let read = || fs::read(dir.join("完整 记录.json")).unwrap();
    let original = read();
    let all: Json = serde_json::from_slice(&original).unwrap();
    assert!(all.get("issues_only").is_none());
    assert_eq!(all["cases"][0]["measurements"][0]["value"], 4.0);
    assert_eq!(all["cases"][1]["status"], "violation");
    assert_eq!(all["cases"][2]["status"], "build_failed");
    let csv = fs::read_to_string(dir.join("case.csv")).unwrap();
    assert_eq!(
        csv,
        concat!(
            "case,status,set.t,set.unknown,measured.span,solids,rigid.required,rigid.passed,",
            "scan.complete,scan.pairs,scan.excluded,scan.candidates,scan.separated,scan.min_candidate_mm\r\n",
            "\"a,b\",pass,4.0,,4.0,2,2,2,true,1,1,0,0,\r\n",
            "'=bad,violation,1.0,,1.0,2,2,2,true,1,0,1,0,0\r\n",
            "err,build_failed,,1.0,,,2,,,,,,,\r\n"
        )
    );
    assert_eq!(invoke(&["--receipt", "完整 记录.json"]).0, 2);
    assert_eq!(invoke(&["--receipt", "q.json"]).0, 2);
    assert_eq!(invoke(&["--table", "case.csv"]).0, 2);
    assert_eq!(read(), original);
    q["cases"].as_array_mut().unwrap().truncate(1);
    fs::write(dir.join("q.json"), q.to_string()).unwrap();
    assert_eq!(invoke(&[]).0, 0);
    fs::write(dir.join("q.json"), r#"{"kind":"assembly"}"#).unwrap();
    assert_eq!(invoke(&[]).0, 2);
}

#[test]
fn delivery_errors_are_kept_in_the_unfiltered_receipt() {
    let t = tempfile::tempdir().unwrap();
    let o = cli_command()
        .current_dir(t.path())
        .args([
            "eval",
            "--code",
            "part p=box(4,2,3)",
            "--out",
            "ok.step",
            "--out",
            "absent/b.step",
            "--receipt",
            "full.json",
            "--issues-only",
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(5));
    let v: Json = serde_json::from_slice(&fs::read(t.path().join("full.json")).unwrap()).unwrap();
    assert_eq!(v["error"]["code"], "E_EXPORT");
    assert_eq!(v["exchange_checks"][0]["verified"], true);
    assert_eq!(v["parts"]["p"]["solids"], 1);
    assert_eq!(v["failures"][0]["path"], "absent/b.step");
}

#[test]
fn study_steps_use_each_case_not_the_baseline_and_withhold_failed_cases() {
    let t = tempfile::tempdir().unwrap();
    let dir = t.path();
    fs::write(
        dir.join("lift.iforge"),
        "param h=9\npart p=box(2,2,2)\ninstance pair=place_array(p,[(0,0,0),(0,0,h)],fixed=true)",
    )
    .unwrap();
    let query = json!({"kind":"study","rigid":["*"],"checks":[{"type":"distance_range","id":"gap","a":"pair_1","b":"pair_2","range":[0.99,6.01]}],"cases":[{"id":"lo","set":{"h":3}},{"id":"hi","set":{"h":8}},{"id":"fail","set":{"h":10}}],"interference":true});
    let check = |q: &Json, args: &[&str], code: i32| {
        fs::write(dir.join("q.json"), q.to_string()).unwrap();
        let mut cmd = vec![
            "inspect",
            "lift.iforge",
            "--query",
            "@q.json",
            "--steps",
            ".",
        ];
        cmd.extend_from_slice(args);
        run(dir, &cmd, code)
    };
    let v = check(
        &query,
        &[
            "--receipt",
            "details.json",
            "--table",
            "case.csv",
            "--issues-only",
        ],
        6,
    );
    assert_eq!(v["exchange_passed"], 2);
    assert_eq!(v["check_count"], 12);
    assert_eq!(v["passed"], 11);
    assert_eq!(v["exchange_checks"][2]["withheld"], true);
    assert!(!dir.join("fail.step").exists());
    for (name, h) in [("lo", 3), ("hi", 8)] {
        let pose = format!("{name}.iforge");
        run(
            dir,
            &[
                "eval",
                "lift.iforge",
                "--set",
                &format!("h={h}"),
                "--save",
                &pose,
            ],
            0,
        );
        let f = format!("{name}.step");
        run(
            dir,
            &["inspect", &f, "--against", &pose, "--require-pass"],
            0,
        );
        run(
            dir,
            &["inspect", &f, "--against", "lift.iforge", "--require-pass"],
            6,
        );
    }
    let table = fs::read_to_string(dir.join("case.csv")).unwrap();
    assert!(
        table.contains("check.gap")
            && table.contains("lo,pass,3.0,1.0")
            && table.contains("fail,violation,10.0,8.0"),
        "{table}"
    );
    let original = fs::read(dir.join("lo.step")).unwrap();
    assert!(
        check(&query, &[], 2)["error"]["reason"]
            .as_str()
            .unwrap()
            .contains("refuses to replace")
    );
    assert_eq!(fs::read(dir.join("lo.step")).unwrap(), original);
    for name in ["../bad", "NUL", "test.foo", "a:b"] {
        let mut q = query.clone();
        q["cases"][0]["id"] = json!(name);
        assert!(
            check(&q, &[], 2)["error"]["reason"]
                .as_str()
                .unwrap()
                .contains("portable")
        );
    }
    assert!(
        !fs::read_dir(dir)
            .unwrap()
            .flatten()
            .any(|e| e.file_name().to_string_lossy().starts_with(".ifg-"))
    );
}

#[test]
fn batch_png_settings_follow_requested_pngs_not_successes_or_exchange_files() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    fs::write(root.join("design.iforge"), "part block=box(14,24,34)").unwrap();
    fs::write(
        root.join("front.json"),
        r#"{"labels":false,"background":[200,240,245]}"#,
    )
    .unwrap();
    fs::write(
        root.join("tilted view.json"),
        r#"{"direction":[1,-2,1],"labels":false}"#,
    )
    .unwrap();
    let read = |p: &str| fs::read(root.join(p)).unwrap();
    let combined = run(
        root,
        &[
            "eval",
            "design.iforge",
            "--size",
            "180",
            "--view",
            "front,quad",
            "--preview",
            "@front.json",
            "--preview",
            "@tilted view.json",
            "--out",
            "a.png",
            "--out",
            "exact.step",
            "--out",
            "b.png",
            "--fit",
            "0.5",
            "--issues-only",
        ],
        0,
    );
    assert_eq!(combined["exchange_checks"][0]["verified"], true);
    assert_eq!(combined["mesh_quality"].as_array().unwrap().len(), 2);
    assert_ne!(read("a.png"), read("b.png"));
    for (out, view, style) in [
        ("a.png", "front", "@front.json"),
        ("b.png", "quad", "@tilted view.json"),
    ] {
        run(
            root,
            &[
                "export",
                "design.iforge",
                "--size",
                "180",
                "--view",
                view,
                "--preview",
                style,
                "--out",
                "single.png",
            ],
            0,
        );
        assert_eq!(read(out), read("single.png"));
    }
    run(
        root,
        &[
            "export",
            "design.iforge",
            "--no-overwrite",
            "--out",
            "a.png",
            "--out",
            "last.png",
            "--size",
            "180",
            "--preview",
            "@front.json",
            "--preview",
            "@tilted view.json",
        ],
        5,
    );
    assert_eq!(read("last.png"), read("b.png"));
    run(
        root,
        &[
            "export",
            "design.iforge",
            "--size",
            "180",
            "--out",
            "top.png",
            "--out",
            "front.png",
            "--view",
            "top,front",
            "--preview",
            "@front.json",
        ],
        0,
    );
    assert_eq!(read("front.png"), read("a.png"));
    assert_ne!(read("top.png"), read("front.png"));
    for bad in [
        vec!["--view", "iso,front"],
        vec!["--preview", "{}", "--preview", "@front.json"],
        vec![
            "--out",
            "also.png",
            "--view",
            "iso,front",
            "--preview",
            "{}",
            "--preview",
            "@tilted view.json",
        ],
        vec!["--out", "also.png", "--view", "front,bad"],
        vec![
            "--out",
            "also.png",
            "--view",
            "front,top",
            "--mode",
            "layout",
        ],
    ] {
        let mut args = vec!["eval", "design.iforge", "--out", "bad.png"];
        args.extend(bad);
        run(root, &args, 2);
        assert!(!root.join("bad.png").exists() && !root.join("also.png").exists());
    }
}
