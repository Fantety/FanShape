use super::*;

#[test]
fn exported_stl_step_and_brep_are_checked_from_written_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let mut m = Mcp::new(dir.path());
    let built = m.call("eval", json!({"code":"part body=box(10,8,3)"}));
    let revision = built["revision"].clone();
    let exported = m.call(
        "export",
        json!({"paths":["body.stl","body.step","body.brep"]}),
    );
    assert!(
        exported["exports"].as_array().is_some_and(|v| v.len() == 3),
        "{exported}"
    );
    for (file, format) in [
        ("body.stl", "stl"),
        ("body.step", "step"),
        ("body.brep", "brep"),
    ] {
        let report = m.call(
            "inspect",
            json!({"file":file,"query":{"kind":"export","format":format}}),
        );
        assert_eq!(report["status"], "verified", "{file}: {report}");
        assert_eq!(report["verified"], true, "{file}: {report}");
        assert_eq!(report["asset"]["format"], format);
        assert_eq!(report["provenance"]["status"], "current_revision");
        assert_eq!(
            report["verification_scope"],
            if format == "stl" { "mesh" } else { "geometry" }
        );
        assert!(report["checks"]["summary_match"].is_null());
        if format == "stl" {
            assert_eq!(report["mesh_class"], "single_closed_component");
        }
    }
    assert_eq!(m.call("inspect", json!({}))["revision"], revision);
}

#[test]
fn export_check_reports_corrupt_files_without_touching_the_design() {
    let dir = tempfile::tempdir().unwrap();
    let mut m = Mcp::new(dir.path());
    let built = m.call("eval", json!({"code":"part body=box(10,8,3)"}));
    let revision = built["revision"].clone();
    m.call("export", json!({"paths":["body.stl","body.step"]}));

    let stl = fs::read(dir.path().join("body.stl")).unwrap();
    fs::write(dir.path().join("truncated.stl"), &stl[..stl.len() - 7]).unwrap();
    let truncated = m.call(
        "inspect",
        json!({"file":"truncated.stl","query":{"kind":"export"}}),
    );
    assert_eq!(truncated["status"], "failed", "{truncated}");
    assert_eq!(truncated["verified"], false);
    assert_eq!(truncated["verification_scope"], "file");
    assert_eq!(truncated["mesh_class"], "unchecked");

    let mut count_mismatch = stl.clone();
    count_mismatch[80..84].copy_from_slice(&u32::MAX.to_le_bytes());
    fs::write(dir.path().join("count-mismatch.stl"), count_mismatch).unwrap();
    let mismatch = m.call(
        "inspect",
        json!({"file":"count-mismatch.stl","query":{"kind":"export","format":"stl"}}),
    );
    assert_eq!(mismatch["status"], "failed", "{mismatch}");
    assert!(
        mismatch["reason"]
            .as_str()
            .unwrap()
            .contains("length mismatch")
    );

    let step = fs::read(dir.path().join("body.step")).unwrap();
    fs::write(dir.path().join("broken.step"), &step[..step.len().min(128)]).unwrap();
    let broken = m.call(
        "inspect",
        json!({"file":"broken.step","query":{"kind":"export"}}),
    );
    assert_eq!(broken["status"], "failed", "{broken}");
    assert_eq!(broken["verified"], false);
    assert_eq!(broken["verification_scope"], "file");
    assert_eq!(broken["checks"].get("geometry_valid"), Some(&Json::Null));
    assert_eq!(m.call("inspect", json!({}))["revision"], revision);
}

#[test]
fn export_check_rejects_a_format_mismatch_before_reading_geometry() {
    let dir = tempfile::tempdir().unwrap();
    let mut m = Mcp::new(dir.path());
    m.call("eval", json!({"code":"part body=box(2,3,4)"}));
    m.call("export", json!({"paths":["body.stl"]}));
    let result = m.call(
        "inspect",
        json!({"file":"body.stl","query":{"kind":"export","format":"step"}}),
    );
    assert_eq!(result["error"]["code"], "E_TYPE");
}

#[test]
fn assembly_readback_checks_world_positions_and_preserves_history() {
    let dir = tempfile::tempdir().unwrap();
    let mut m = Mcp::new(dir.path());
    let fixture = include_str!("../../../../examples/fixture.iforge");
    let first = m.call(
        "eval",
        json!({"code":fixture,"out":["scene.stp","scene.brep","scene.stl","scene.iforge"]}),
    );
    assert_eq!(first["exports"].as_array().unwrap().len(), 4);
    m.call(
        "export",
        json!({"paths":["single.stl","single.brep"],"part":"pin_b"}),
    );
    m.call("tx", json!({"action":"checkpoint","tag":"saved"}));
    let scene = json!({"file":"scene.stp","query":{"kind":"export","format":"stp","compare":{}}});
    let single = json!({"file":"single.brep","query":{"kind":"export","compare":{"part":"pin_b"}}});
    for args in [
        scene.clone(),
        single.clone(),
        json!({"file":"scene.brep","query":{"kind":"export","compare":{}}}),
    ] {
        let r = m.call("inspect", args);
        assert_eq!(r["checks"]["source_match"], true, "{r}");
        assert_eq!(
            r["comparison"]["pairs"].as_array().unwrap().len() as u64,
            r["solids"].as_u64().unwrap()
        );
        assert_eq!(r["revision"], first["revision"]);
    }
    let enhanced = m.call("inspect",json!({"file":"scene.stp","query":{"kind":"export","compare":{},
        "interfaces":[{"id":"base-axis","part":"base","face":{"type":"cylinder","x":24,"radius":4.2},"tolerance":0.01},
        {"id":"installed","part":"pin_b","face":{"type":"cylinder","x":24,"radius":7},"tolerance":0.01}]}}));
    assert_eq!(enhanced["verified"], true, "{enhanced}");
    assert_eq!(enhanced["evidence"]["pairs"].as_array().unwrap().len(), 3);
    let mismatch = m.call(
        "inspect",
        json!({"file":"single.brep","query":{"kind":"export","compare":{}}}),
    );
    assert_eq!(mismatch["comparison"]["expected_solids"], 3);
    assert_eq!(
        mismatch["comparison"]["unmatched"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    let mesh = m.call(
        "inspect",
        json!({"file":"scene.stl","query":{"kind":"export"}}),
    );
    assert_eq!(mesh["status"], "warning", "{mesh}");
    assert_eq!(mesh["connected_components"], 3);
    assert_eq!(mesh["mesh_class"], "multiple_components");
    let pin = m.call(
        "inspect",
        json!({"file":"single.stl","query":{"kind":"export"}}),
    );
    assert_eq!(pin["verified"], true, "{pin}");
    let edited = m.call("eval", json!({"set":{"lift":3}}));
    for args in [scene.clone(), single.clone()] {
        let r = m.call("inspect", args);
        assert_eq!(r["revision"], edited["revision"]);
        assert_eq!(r["stale"], edited["stale"]);
        assert_eq!(r["status"], "failed", "{r}");
        assert_eq!(r["checks"]["exact_geometry"], true);
        assert_eq!(r["checks"]["source_match"], false);
        assert_eq!(r["checks"]["summary_match"], false);
        assert_eq!(r["provenance"]["status"], "stale_revision");
        assert_eq!(r["comparison"]["unmatched"][0]["part"], "pin_b");
        assert!(r.get("error").is_none());
    }
    m.call("tx", json!({"action":"undo"}));
    assert_eq!(m.call("inspect", scene.clone())["verified"], true);
    m.call("tx", json!({"action":"rollback","tag":"saved"}));
    assert_eq!(m.call("inspect", single)["verified"], true);
    let cli = Command::new(EXE)
        .current_dir(dir.path())
        .args([
            "inspect",
            "single.brep",
            "--against",
            "scene.iforge",
            "--part",
            "pin_b",
            "--json",
        ])
        .output()
        .unwrap();
    let read: Json = serde_json::from_slice(&cli.stdout).unwrap();
    assert_eq!(read["checks"]["source_match"], true, "{read}");
}

#[test]
fn moving_symmetric_features_preserves_summaries_not_interface_evidence() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut m = Mcp::new(root);
    let code =
        "param pitch=32;part p=box(80,50,8)|hole(d=6,at=(-pitch/2,0))|hole(d=6,at=(pitch/2,0))";
    m.call("eval", json!({"code":code,"out":["old.step","old.brep"]}));
    m.call(
        "eval",
        json!({"set":{"pitch":48},"out":["new.iforge","new.brep"]}),
    );
    for file in ["old.step", "old.brep"] {
        let request = json!({"file":file,"query":{"kind":"export","compare":{}}});
        let rpc = m.rpc("tools/call", json!({"name":"inspect","arguments":request}));
        let report = &rpc["structuredContent"];
        assert_eq!(report["verified"], true, "{report}");
        assert_eq!(report["verification_scope"], "summary");
        assert!(
            report.get("evidence").is_none() && report["checks"].get("evidence_match").is_none()
        );
        assert_eq!(report["checks"]["geometry_valid"], true);
        assert_eq!(report["checks"]["summary_match"], true);
        assert_eq!(report["checks"]["source_match"], true);
        for key in ["shape_match", "design_intent"] {
            assert_eq!(report["checks"].get(key), Some(&Json::Null));
        }
        assert!(
            report["unchecked"]
                .as_array()
                .unwrap()
                .contains(&json!("interface_positions"))
        );
        assert_eq!(
            report["provenance"],
            json!({"status":"stale_revision","last_export_revision":1,"digest_match":true})
        );
        let text = rpc["content"][0]["text"]
            .as_str()
            .unwrap()
            .lines()
            .next()
            .unwrap();
        assert!(
            text.contains("summary_match=true")
                && text.contains("unchecked")
                && text.contains("stale_revision")
        );
        let cli = Command::new(EXE)
            .current_dir(root)
            .args(["inspect", file, "--against", "new.iforge"])
            .output()
            .unwrap();
        let text = String::from_utf8(cli.stdout).unwrap();
        let line = text.lines().next().unwrap();
        assert!(
            line.contains("summary_match=true")
                && line.contains("unchecked")
                && line.contains("provenance=unknown")
        );
    }
    let interfaces = json!([
        {"id":"right","part":"p","face":{"type":"cylinder","radius":3,"x":24},"tolerance":0.01},
        {"id":"seat","part":"p","face":{"type":"plane","normal":"z"},"tolerance":0.001}
    ]);
    for file in ["old.step", "old.brep", "new.brep"] {
        let same = file == "new.brep";
        let request = json!({"file":file,"query":{"kind":"export","compare":{},"material":true,"interfaces":interfaces}});
        let rpc = m.rpc("tools/call", json!({"name":"inspect","arguments":request}));
        let report = &rpc["structuredContent"];
        assert_eq!(report["verified"], same, "{report}");
        assert_eq!(report["revision"], 2);
        assert_eq!(report["verification_scope"], "enhanced");
        assert_eq!(report["checks"]["summary_match"], true);
        assert_eq!(report["checks"]["evidence_match"], same);
        assert_eq!(report["checks"]["shape_match"], Json::Null);
        let edge = &report["evidence"]["candidates"][0];
        let measured = &edge["material"];
        assert_eq!(measured["matches"], same, "{edge}");
        for side in ["source_only", "readback_only"] {
            let expected = if same {
                0.
            } else {
                144. * std::f64::consts::PI
            };
            assert!((measured[side]["difference"].as_f64().unwrap() - expected).abs() < 1e-5);
            assert!(measured[side]["error"].is_number());
        }
        let items = &edge["interfaces"]["items"];
        assert_eq!(items[0]["matches"], same, "{items}");
        assert_eq!(items[1]["matches"], true);
        assert!(
            (items[0]["max_length_delta"].as_f64().unwrap() - if same { 0. } else { 8. }).abs()
                < 1e-6
        );
        let text = rpc["content"][0]["text"]
            .as_str()
            .unwrap()
            .lines()
            .next()
            .unwrap();
        assert!(text.contains(&format!("evidence_match={same}")) && text.contains("unchecked"));
        if !same {
            let detail = rpc["content"][0]["text"].as_str().unwrap();
            assert!(
                detail.contains("source-only=") && detail.contains("max length delta="),
                "{detail}"
            );
        }
        let query = json!({"kind":"export","interfaces":interfaces}).to_string();
        let cli = Command::new(EXE)
            .current_dir(root)
            .args([
                "inspect",
                file,
                "--against",
                "new.iforge",
                "--query",
                &query,
                "--json",
            ])
            .output()
            .unwrap();
        let cli: Json = serde_json::from_slice(&cli.stdout).unwrap();
        assert_eq!(cli["verified"], same, "{cli}");
        assert!(cli["evidence"]["candidates"][0].get("material").is_none());
    }
    // The path alone cannot attest that the checked bytes came from this session.
    fs::copy(root.join("new.brep"), root.join("old.brep")).unwrap();
    let replaced = m.call(
        "inspect",
        json!({"file":"./old.brep","query":{"kind":"export","compare":{}}}),
    );
    assert_eq!(replaced["provenance"]["status"], "unknown");
    assert_eq!(replaced["provenance"]["digest_match"], false);
    assert_eq!(replaced["checks"]["summary_match"], true);
}

#[test]
fn cli_rejects_ambiguous_input_and_protects_each_file_at_publication() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::write(
        root.join("base.iforge"),
        "param x=4;param y=5;part p=box(x,y,1)",
    )
    .unwrap();
    let run = |args: &[&str], code| {
        let out = Command::new(EXE)
            .current_dir(root)
            .args(args)
            .arg("--json")
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(code), "{out:?}");
        serde_json::from_slice::<Json>(&out.stdout).unwrap()
    };
    for args in [
        &["eval", "base.iforge", "--set", "x=1", "--set", "x=2"][..],
        &["eval", "base.iforge", "--set", "x=1", "--set", "x=1"],
        &[
            "eval",
            "base.iforge",
            "--asset-updates",
            r#"{"a":{"path":"one","path":"two"}}"#,
        ],
        &[
            "eval",
            "base.iforge",
            "--out",
            "new.iforge",
            "--save",
            "./new.iforge",
        ],
        &[
            "export",
            "base.iforge",
            "--bundle",
            "project",
            "--out",
            "project/main.iforge",
        ],
        &[
            "inspect",
            "base.iforge",
            "--query",
            r#"{"kind":"faces","kind":"edges"}"#,
        ],
    ] {
        let r = run(args, 2);
        assert_eq!(r["state_changed"], false, "{r}");
    }
    assert!(!root.join("new.iforge").exists() && !root.join("project").exists());
    let saved = root.join("existing.iforge");
    fs::write(&saved, "keep").unwrap();
    let r = run(
        &[
            "eval",
            "base.iforge",
            "--set",
            "x=1",
            "--set",
            "y=2",
            "--no-overwrite",
            "--save",
            "existing.iforge",
            "--out",
            "fresh.brep",
        ],
        5,
    );
    assert_eq!(r["exports"], json!(["fresh.brep"]));
    assert_eq!(r["failures"][0]["path"], "existing.iforge");
    assert_eq!(fs::read_to_string(&saved).unwrap(), "keep");
    let bytes = fs::read(root.join("fresh.brep")).unwrap();
    run(
        &[
            "export",
            "base.iforge",
            "--out",
            "fresh.brep",
            "--no-overwrite",
        ],
        5,
    );
    assert_eq!(fs::read(root.join("fresh.brep")).unwrap(), bytes);
    run(&["eval", "base.iforge", "--save", "existing.iforge"], 0);
    assert_ne!(fs::read_to_string(saved).unwrap(), "keep");
}

#[test]
fn revision_guard_precedes_writes_and_retries_never_repeat_edits() {
    let dir = tempfile::tempdir().unwrap();
    let mut m = Mcp::new(dir.path());
    let initial = m.call(
        "eval",
        json!({"base_revision":0,"code":"param w=10;part p=box(w,5,1)","out":["first.iforge"]}),
    );
    let edit = json!({"base_revision":1,"set":{"w":15},"out":["first.iforge","new.brep"],"no_overwrite":true});
    let partial = m.call("eval", edit.clone());
    assert_eq!(partial["state_changed"], true, "{partial}");
    assert_eq!(partial["exports"], json!(["new.brep"]));
    for (name, args) in [
        ("eval", edit),
        ("eval", json!({"base_revision":1,"file":"missing.iforge"})),
        ("eval", json!({"base_revision":1,"code":"part a=cyl(2,3)"})),
        (
            "eval",
            json!({"base_revision":1,"asset_updates":{"unknown":{"path":"missing.brep"}}}),
        ),
        (
            "export",
            json!({"base_revision":1,"paths":["never.step"],"bundle":"never"}),
        ),
    ] {
        let r = m.call(name, args);
        assert_eq!(r["error"]["code"], "E_REVISION", "{r}");
        assert_eq!(r["revision"], 2);
        assert_eq!(r["state_changed"], false);
    }
    for (name, args) in [
        (
            "eval",
            json!({"set":{"w":20},"out":["never.step","./never.step"]}),
        ),
        (
            "eval",
            json!({"set":{"w":20},"cache":"never","bundle":"never"}),
        ),
        ("export", json!({"paths":["never.step","never.step"]})),
        (
            "export",
            json!({"base_revision":null,"paths":["never.step"]}),
        ),
    ] {
        let r = m.call(name, args);
        assert_eq!(r["error"]["code"], "E_TYPE", "{r}");
        assert_eq!(r["state_changed"], false);
    }
    assert!(!dir.path().join("never").exists() && !dir.path().join("never.step").exists());
    let retry = m.call(
        "export",
        json!({"base_revision":2,"paths":["new.iforge"],"no_overwrite":true}),
    );
    assert_eq!(retry["revision"], 2);
    assert_eq!(retry["exports"], json!(["new.iforge"]));
    m.call("tx", json!({"action":"undo"}));
    assert_eq!(m.call("inspect", json!({}))["params"], initial["params"]);
}

#[test]
fn pinned_artifacts_are_independent_and_diagnostics_are_not_tool_errors() {
    let dir = tempfile::tempdir().unwrap();
    let mut m = Mcp::new(dir.path());
    let file = dir.path().join("body.stl");
    m.call(
        "eval",
        json!({"code":"part p=box(3,4,5)","out":["body.stl","body.step"]}),
    );
    let original = fs::read(&file).unwrap();
    let mut reader = Mcp::new(dir.path());
    let query = json!({"file":"body.stl","query":{"kind":"export"}});
    let checked = reader.call("inspect", query.clone());
    assert_eq!(checked["revision"], 0);
    assert_eq!(checked["signed_volume"].as_f64(), Some(60.));
    assert_eq!(checked["size"], json!([3., 4., 5.]));
    let mut pinned = query.clone();
    pinned["sha256"] = checked["asset"]["sha256"].clone();
    assert_eq!(reader.call("inspect", pinned.clone()), checked);
    let mut invalid = original.clone();
    invalid[96..100].copy_from_slice(&f32::NAN.to_le_bytes());
    invalid[100..104].copy_from_slice(&f32::INFINITY.to_le_bytes());
    fs::write(&file, &invalid).unwrap();
    assert_eq!(
        reader.call("inspect", pinned)["error"]["code"],
        "E_ASSET_CHANGED"
    );
    let response = reader.rpc("tools/call", json!({"name":"inspect","arguments":query}));
    assert_eq!(response["isError"], false, "{response}");
    assert!(
        response["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("failed")
    );
    let r = &response["structuredContent"];
    assert_eq!(r["nonfinite_coordinates"], 2);
    assert_eq!(r["first_invalid_triangle"], 0);
    assert_eq!(r["verified"], false);
    assert!(r["checks"]["edge_topology"].is_null());
    assert_eq!(fs::read(&file).unwrap(), invalid);
    let mut invalid = original.clone();
    invalid[84..96].fill(0);
    fs::write(&file, invalid).unwrap();
    let r = reader.call("inspect", query.clone());
    assert_eq!(r["normal_anomalies"], 1);
    assert_eq!(r["checks"]["edge_topology"], true);
    assert_eq!(r["verified"], false);
    let mut invalid = original.clone();
    invalid.copy_within(96..108, 108);
    fs::write(&file, invalid).unwrap();
    assert_eq!(reader.call("inspect", query)["degenerate_triangles"], 1);
    for (file, data) in [
        ("bad.brep", &b"not a brep"[..]),
        ("empty.stl", &[]),
        ("bad.step", &b"not a step\nEND-ISO-10303-21;"[..]),
    ] {
        fs::write(dir.path().join(file), data).unwrap();
        let r = reader.call("inspect", json!({"file":file,"query":{"kind":"export"}}));
        assert_eq!(r["status"], "failed", "{r}");
        assert!(r["reason"].is_string());
        assert!(r.get("error").is_none());
    }
    for args in [
        json!({"query":{"kind":"export"}}),
        json!({"file":"body.stl","sha256":"abc","query":{"kind":"export"}}),
        json!({"file":"body.step","member":1,"query":{"kind":"export"}}),
        json!({"file":"body.step","query":{"kind":"export","compare":{}}}),
        json!({"file":"body.stl","query":{"kind":"export","compare":{}}}),
        json!({"file":"body.stl"}),
    ] {
        assert!(reader.call("inspect", args)["error"].is_object());
    }
    assert!(reader.call("inspect", json!({}))["error"].is_object());
}

#[test]
fn enhanced_export_reassigns_ambiguous_summaries_and_respects_budgets() {
    let dir = tempfile::tempdir().unwrap();
    let mut m = Mcp::new(dir.path());
    let compare = |m: &mut Mcp, file: &str| {
        m.call(
            "inspect",
            json!({"file":file,"query":{"kind":"export","compare":{},"material":true}}),
        )
    };
    let part = |name: &str, x: i32| {
        format!("part {name}=box(80,50,8)|hole(d=6,at=(-{x},0))|hole(d=6,at=({x},0))")
    };
    let model = |x, y| format!("{};{}", part("a", x), part("b", y));
    m.call("eval", json!({"code":model(16,24),"out":["pair.brep"]}));
    let r = compare(&mut m, "pair.brep");
    assert_eq!(r["status"], "verified", "{r}");
    assert_eq!(r["evidence"]["candidates"].as_array().unwrap().len(), 4);
    let assignments = &r["evidence"]["pairs"];
    assert_eq!(assignments.as_array().unwrap().len(), 2);
    m.call("eval", json!({"code":model(24,16)}));
    let swapped = compare(&mut m, "pair.brep");
    assert_eq!(swapped["verified"], true, "{swapped}");
    assert_eq!(
        r["comparison"]["pairs"][0]["member"],
        swapped["comparison"]["pairs"][0]["member"]
    );
    assert_ne!(
        assignments[0]["part"],
        swapped["evidence"]["pairs"][0]["part"]
    );
    m.call("eval", json!({"code":model(16,16),"out":["twins.brep"]}));
    let impossible = compare(&mut m, "pair.brep");
    assert_eq!(impossible["status"], "failed", "{impossible}");
    let twins = compare(&mut m, "twins.brep");
    assert_eq!(twins["status"], "unchecked", "{twins}");
    assert_eq!(twins["checks"]["evidence_match"], Json::Null);
    assert_eq!(twins["evidence"]["pairs"], json!([]));
    let code = (1..=9)
        .map(|i| format!("part p{i}=box(4,5,6)"))
        .collect::<Vec<_>>()
        .join(";");
    m.call("eval", json!({"code":code,"out":["many.brep"]}));
    let large = compare(&mut m, "many.brep");
    assert_eq!(large["status"], "unchecked", "{large}");
    assert_eq!(large["evidence"]["work"]["candidates"], 81);
    assert!(large["evidence"].get("candidates").is_none());
    let mismatch = compare(&mut m, "pair.brep");
    assert_eq!(mismatch["status"], "failed");
    assert_eq!(mismatch["verification_scope"], "summary");
    assert_eq!(mismatch["checks"].get("evidence_match"), Some(&Json::Null));
    assert!(mismatch["evidence"].get("candidates").is_none());
}

#[test]
fn interface_selection_is_strict_scoped_and_never_resolves_by_order() {
    let dir = tempfile::tempdir().unwrap();
    let mut m = Mcp::new(dir.path());
    let code = "part p=box(80,50,8)|hole(d=6,at=(-16,0))|hole(d=6,at=(16,0));part q=box(5,5,5)";
    m.call("eval", json!({"code":code}));
    m.call("export", json!({"part":"p","paths":["one.brep","one.stl"]}));
    let mut rule = json!({"id":"bore","part":"p","face":{"type":"cylinder"},"tolerance":0.01});
    let check = |m: &mut Mcp, rules: Json| {
        m.call("inspect",json!({"file":"one.brep","query":{"kind":"export","compare":{"part":"p"},"interfaces":rules}}))
    };
    for (face, tol) in [
        (json!({"type":"cylinder"}), 0.01),
        (json!({"type":"plane","z":72}), 0.01),
        (json!({"type":"cylinder","x":16}), 40.),
    ] {
        rule["face"] = face;
        rule["tolerance"] = json!(tol);
        let r = check(&mut m, json!([rule]));
        assert_eq!(r["status"], "unchecked", "{r}");
        assert_eq!(r["verified"], false);
        assert_eq!(r["checks"]["evidence_match"], Json::Null);
    }
    for rules in [
        json!([]),
        json!([rule, rule]),
        json!([{"part":"q","face":{"type":"plane"},"id":"a","tolerance":0.01}]),
        json!([{"part":"p","face":{"type":"cone"},"id":"a","tolerance":0.01}]),
        json!([{"part":"p","face":{"type":"plane"},"id":"a","tolerance":0.}]),
    ] {
        let r = check(&mut m, rules);
        assert!(r.get("error").is_some(), "{r}");
    }
    for (file, q) in [
        ("one.brep", json!({"kind":"export","material":true})),
        (
            "one.stl",
            json!({"kind":"export","compare":{},"interfaces":[rule]}),
        ),
    ] {
        let r = m.call("inspect", json!({"file":file,"query":q}));
        assert!(r.get("error").is_some(), "{r}");
    }
    assert_eq!(m.call("inspect", json!({}))["revision"], 1);
}

#[test]
fn a_small_material_difference_does_not_waive_interface_tolerance() {
    let dir = tempfile::tempdir().unwrap();
    let mut m = Mcp::new(dir.path());
    m.call("eval",json!({"code":"param x=16;part p=box(80,50,8)|hole(d=6,at=[(-x,0),(x,0)])","out":["before.brep"]}));
    m.call("eval", json!({"set":{"x":16.00005}}));
    for (tolerance, pass) in [(0.001, true), (0.00001, false)] {
        let report = m.call("inspect",json!({"file":"before.brep","query":{"kind":"export","compare":{},"material":true,
            "interfaces":[{"id":"axis","part":"p","face":{"type":"cylinder","x":16.00005},"tolerance":tolerance}]}}));
        let edge = &report["evidence"]["candidates"][0];
        assert_eq!(edge["material"]["matches"], true, "{report}");
        assert_eq!(edge["interfaces"]["matches"], pass);
        assert_eq!(report["verified"], pass);
    }
}

#[test]
fn moved_planar_interfaces_are_checked_on_both_material_sides() {
    let dir = tempfile::tempdir().unwrap();
    let mut m = Mcp::new(dir.path());
    for (i, features) in [
        "pocket(rect(8,6),3,at=[(-x,0),(x,0)])",
        "cut(box(8,6,3,at=(-x,0,3)))|cut(box(8,6,3,at=(x,0,3)))",
        "add(box(8,6,3,at=(-x,0,6.5)))|add(box(8,6,3,at=(x,0,6.5)))",
    ]
    .iter()
    .enumerate()
    {
        let file = format!("old-{i}.step");
        let code = format!("param x=14;part p=box(70,35,10)|{features}");
        m.call("eval", json!({"code":code,"out":[file]}));
        m.call("eval", json!({"set":{"x":22}}));
        let report = m.call("inspect", json!({"file":file,"query":{"kind":"export","compare":{},"material":true,
            "interfaces":[{"id":"seat","part":"p","face":{"type":"plane","x":22,"area":48,"normal":"z"},"tolerance":0.01}]}}));
        let edge = &report["evidence"]["candidates"][0];
        assert_eq!(report["checks"]["summary_match"], true, "{report}");
        assert_eq!(report["status"], "failed");
        assert_eq!(edge["material"]["matches"], false);
        assert_eq!(edge["interfaces"]["matches"], false);
        assert_eq!(report["evidence"]["interfaces"][0]["face"]["unique"], true);
        assert!(
            (edge["interfaces"]["items"][0]["max_length_delta"]
                .as_f64()
                .unwrap()
                - 8.)
                .abs()
                < 1e-6
        );
        assert!(
            (edge["material"]["source_only"]["difference"]
                .as_f64()
                .unwrap()
                - 288.)
                .abs()
                < 1e-6
        );
    }
}

#[test]
fn a_coincident_sweep_with_an_inconclusive_boolean_is_not_a_proven_mismatch() {
    let dir = tempfile::tempdir().unwrap();
    let mut m = Mcp::new(dir.path());
    let route = include_str!("../../../../examples/clearance-route.iforge");
    m.call("eval", json!({"code":route,"out":["route.step"]}));
    let r = m.call(
        "inspect",
        json!({"file":"route.step","query":{"kind":"export","compare":{},"material":true}}),
    );
    assert_eq!(r["checks"]["summary_match"], true, "{r}");
    assert!(
        r["status"] == "verified" || r["status"] == "unchecked",
        "{r}"
    );
    for edge in r["evidence"]["candidates"].as_array().unwrap() {
        if edge["material"]["common_volume"].as_f64() == Some(0.) {
            assert_eq!(r["status"], "unchecked");
            assert_eq!(edge["matches"], Json::Null);
        }
    }
}
