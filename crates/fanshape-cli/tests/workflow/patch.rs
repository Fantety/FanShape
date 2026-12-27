use super::*;

const BASE: &str = include_str!("../../../../examples/incremental-base.iforge");
const PATCH: &str = "extend plate | hole(d=8)\npart lid=box(width,depth,3) | move(0,0,20)";

#[test]
fn cli_patch_starts_from_the_file_and_saves_a_complete_design() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::write(root.join("base.iforge"), BASE).unwrap();
    let cli = |args: &[&str], success: bool| {
        let out = Command::new(EXE)
            .current_dir(root)
            .args(args)
            .arg("--json")
            .output()
            .unwrap();
        let report: Json = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(out.status.success(), success, "{report}");
        report
    };
    let edited = cli(
        &[
            "eval",
            "base.iforge",
            "--patch",
            PATCH,
            "--save",
            "next.iforge",
            "--out",
            "next.step",
            "--out",
            "next.brep",
            "--profile",
        ],
        true,
    );
    assert_eq!(edited["revision"], 2);
    assert_eq!(edited["added"], json!(["lid"]));
    assert!(edited["profile"]["build_ms"].is_number());
    for path in ["next.step", "next.brep"] {
        let check = cli(&["inspect", path, "--against", "next.iforge"], true);
        assert_eq!(check["verified"], true, "{check}");
    }
    let read = cli(
        &[
            "inspect",
            "next.iforge",
            "--query",
            r#"{"kind":"source","name":"plate"}"#,
        ],
        true,
    );
    assert_eq!(
        read["source"],
        "part plate = box(width,depth,8) | hole(d=8)"
    );
    assert_eq!(read["revision"], 1);
    let wide = cli(&["eval", "next.iforge", "--set", "width=110"], true);
    for name in ["plate", "lid"] {
        assert_eq!(wide["parts"][name]["size"][0], 110.);
    }
    for args in [
        vec!["eval", "--patch", PATCH],
        vec![
            "eval",
            "base.iforge",
            "--patch",
            PATCH,
            "--set",
            "width=110",
        ],
        vec!["eval", "base.iforge", "--patch", PATCH, "--mode", "layout"],
        vec![
            "eval",
            "base.iforge",
            "--patch",
            "extend plate | hole(d=999)",
            "--save",
            "bad.iforge",
        ],
    ] {
        assert_eq!(cli(&args, false)["state_changed"], false);
    }
    let fail = cli(
        &[
            "eval",
            "base.iforge",
            "--patch",
            PATCH,
            "--save",
            "base.iforge",
        ],
        false,
    );
    assert_eq!(fail["state_changed"], true);
    assert_eq!(fs::read_to_string(root.join("base.iforge")).unwrap(), BASE);
    assert!(!root.join("bad.iforge").exists());
}

#[test]
fn patch_mcp_discovery_feedback_and_selection_recovery() {
    let dir = tempfile::tempdir().unwrap();
    let mut m = Mcp::new(dir.path());
    let tools = m.rpc("tools/list", json!({}));
    let props = &tools["tools"][0]["inputSchema"]["properties"];
    assert_eq!(props["patch"]["type"], "string");
    assert_eq!(props["base_revision"]["type"], "integer");
    assert!(
        tools["tools"][1]["inputSchema"]["properties"]["query"]["properties"]["kind"]["enum"]
            .as_array()
            .unwrap()
            .contains(&json!("source"))
    );
    let initial = "part p=box(60,30,10) | hole(d=4,at=(-10,0)) | hole(d=6,at=(10,0))";
    m.call("eval", json!({"code":initial}));
    let r=m.rpc("tools/call",json!({"name":"eval","arguments":{"base_revision":1,"patch":"let shaft=datum_axis(p,faces(axis=z))"}}));
    assert_eq!(
        r["structuredContent"]["error"]["code"], "E_SELECTION",
        "{r}"
    );
    let text = r["content"][0]["text"].as_str().unwrap();
    for field in ["unchanged", "source_line", "patch_line", "candidates"] {
        assert!(text.contains(field), "{text}");
    }
    let read = m.rpc(
        "tools/call",
        json!({"name":"inspect","arguments":{"query":{"kind":"source","name":"p"}}}),
    );
    assert_eq!(read["structuredContent"]["source"], initial);
    assert!(
        read["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("rev=1 line=1")
    );
    let r=m.rpc("tools/call",json!({"name":"eval","arguments":{"base_revision":1,"patch":"let shaft=datum_axis(p,faces(axis=z,radius=3))\npart insert=cyl(2,6)"}}));
    let text = r["content"][0]["text"].as_str().unwrap();
    for field in [
        "rev=2",
        "added: shaft, insert",
        "rebuilt: 1",
        "unchanged: 1",
    ] {
        assert!(text.contains(field), "{text}");
    }
    let result=m.call("eval",json!({"base_revision":2,"patch":"extend insert | move(1,0,0)","out":["missing/no.step","ok.iforge"]}));
    assert_eq!(result["state_changed"], true);
    assert_eq!(result["revision"], 3);
    assert_eq!(
        m.call("export", json!({"paths":["ok.step"]}))["revision"],
        3
    );
    assert_eq!(
        m.call(
            "eval",
            json!({"base_revision":2,"patch":"extend insert | move(1,0,0)"})
        )["error"]["code"],
        "E_REVISION"
    );
}
