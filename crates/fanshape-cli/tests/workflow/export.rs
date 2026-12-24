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
