//! Separate CLI processes and different working directories deliberately share only
//! the explicitly selected user configuration and the registered read-only files.
use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

fn run(home: &Path, cwd: &Path, args: &[&str], success: bool) -> Value {
    let output = Command::new(env!("CARGO_BIN_EXE_fanshape"))
        .current_dir(cwd)
        .env("FANSHAPE_HOME", home)
        .env("FANSHAPE_NO_UPDATE_CHECK", "1")
        .args(args)
        .arg("--json")
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&output.stdout)
        .unwrap_or_else(|e| panic!("{args:?}: {e} {output:?}"));
    assert_eq!(output.status.success(), success, "{args:?}: {v}");
    assert_eq!(v.get("error").is_none(), success, "{args:?}: {v}");
    v
}

#[test]
fn fresh_process_finds_indexed_parts_and_bundle_does_not_need_the_registry() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let home = root.join("profile");
    let catalog = root.join("robot 库");
    let project = root.join("another project");
    fs::create_dir_all(catalog.join("sets/nested")).unwrap();
    fs::create_dir(&project).unwrap();
    let call = |args: &[&str]| run(&home, &project, args, true);
    let bad = |args: &[&str]| run(&home, &project, args, false);
    assert_eq!(call(&["library", "list"])["libraries"], json!([]));
    assert!(!home.exists());
    run(
        &home,
        &catalog,
        &[
            "eval",
            "--code",
            "part shaft=cyl(3,5)",
            "--out",
            "motor.stp",
        ],
        true,
    );
    run(
        &home,
        &catalog,
        &[
            "eval",
            "--code",
            "part a=box(1,1,1);part b=cyl(2,3,at=(8,0,0))",
            "--out",
            "sets/nested/left.step",
        ],
        true,
    );
    fs::copy(
        catalog.join("motor.stp"),
        catalog.join("sets/nested/right.step"),
    )
    .unwrap();
    let entries = r#"{"vendor":"AC","pn":"M-300","name":"Compact motor","relpath":"motor.stp","status_key":"active","drawing":"manual.pdf"}
{"vendor":"AC","pn":"G-2","name":"Gearbox","relpath":"sets/","format":"DIR"}
{"vendor":"AC","pn":"G-2","name":"Gearbox drawing","relpath":"ref.stl"}"#;
    fs::write(catalog.join("index.jsonl"), entries).unwrap();
    fs::write(catalog.join("index.csv"), "invalid alternate").unwrap();
    fs::write(
        catalog.join("search.py"),
        "raise Exception('never execute')",
    )
    .unwrap();
    let added = run(
        &home,
        root,
        &["library", "add", "robot 库", "--id", "my-lib"],
        true,
    );
    assert_eq!(added["library"]["entries"], 3);
    assert_eq!(call(&["library", "add", "../robot 库"])["changed"], false);
    assert_eq!(call(&["doctor"])["parts"]["enabled"], 1);
    assert_eq!(call(&["library", "list"])["libraries"][0]["id"], "my-lib");
    let result = call(&[
        "parts", "search", "电机", "--format", "step", "--vendor", "ac", "--pn", "m-300",
        "--status", "active",
    ]);
    assert_eq!(result["total"], 1);
    let id = result["results"][0]["id"].as_str().unwrap();
    assert_eq!(
        call(&["parts", "show", id])["metadata"]["drawing"],
        "manual.pdf"
    );
    let pin = call(&["parts", "prepare", id]);
    let script = pin["forge_script"].as_str().unwrap();
    let sha = pin["asset"]["sha256"].as_str().unwrap();
    assert!(script.contains(sha));
    assert_eq!(
        bad(&["parts", "prepare", id, "--sha256", &"a".repeat(64)])["error"]["code"],
        "E_ASSET_CHANGED"
    );
    let src = format!("{script}\ninstance rotor=place(component_1)");
    fs::write(project.join("main.iforge"), src).unwrap();
    call(&["export", "main.iforge", "--bundle", "portable"]);
    let package = call(&["parts", "search", "--pn", "G-2", "--format", "dir"]);
    assert_eq!(package["results"][0]["multiple_models"], true);
    let pack = package["results"][0]["id"].as_str().unwrap();
    let show = call(&["parts", "show", pack]);
    assert_eq!(
        show["variants"],
        json!(["sets/nested/left.step", "sets/nested/right.step"])
    );
    bad(&["parts", "prepare", pack]);
    bad(&["parts", "prepare", pack, "--variant", "motor.stp"]);
    let args = [
        "parts",
        "prepare",
        pack,
        "--variant",
        "sets/nested/left.step",
    ];
    let candidates = call(&args);
    assert_eq!(candidates["total"], 2);
    assert_eq!(candidates["selection_required"], true);
    assert!(candidates.get("forge_script").is_none());
    let sha = candidates["asset"]["sha256"].as_str().unwrap();
    let group = call(&[&args[..], &["--assembly", "--sha256", sha]].concat());
    assert_eq!(group["aggregate_verified"], true);
    assert!(
        group["forge_script"]
            .as_str()
            .unwrap()
            .contains("assembly=true")
    );
    let piece = call(&[&args[..], &["--member", "2", "--sha256", sha]].concat());
    assert!(piece["forge_script"].as_str().unwrap().contains("member=2"));
    let other = call(&["parts", "search", "--format", "stl"]);
    bad(&[
        "parts",
        "prepare",
        other["results"][0]["id"].as_str().unwrap(),
    ]);
    fs::rename(&catalog, root.join("moved")).unwrap();
    assert_eq!(
        call(&["parts", "search", "motor"])["results"][0]["library_status"],
        "offline"
    );
    bad(&["parts", "prepare", id]);
    call(&["library", "relocate", "my-lib", "../moved"]);
    assert_eq!(call(&["parts", "show", id])["available"], true);
    bad(&["eval", "main.iforge"]);
    call(&["library", "remove", "my-lib"]);
    assert_eq!(
        fs::read_to_string(root.join("moved/index.jsonl")).unwrap(),
        entries
    );
    assert!(root.join("moved/motor.stp").exists());
    assert_eq!(
        run(
            &root.join("blank"),
            &project,
            &["eval", "portable/main.iforge"],
            true
        )["valid"],
        true
    );
}

#[test]
fn search_csv_folders_status_priority_conflicts_and_recovery() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let home = root.join("cfg");
    let call = |args: &[&str]| run(&home, root, args, true);
    let bad = |args: &[&str]| run(&home, root, args, false);
    fs::create_dir_all(root.join("plain/nested")).unwrap();
    fs::create_dir(root.join("supplier")).unwrap();
    for path in [
        "plain/nested/M3x12.step",
        "plain/M30x120.step",
        "plain/ref.stl",
        "supplier/M3x12.step",
        "supplier/gear.step",
    ] {
        fs::write(root.join(path), "not opened by catalog").unwrap();
    }
    let index = root.join("supplier/offline.csv");
    let csv = "\u{feff}Manufacturer,Part_Number,Name,Model_path,Category\r\nXY,001,M3x12,M3x12.step,fastener\r\nXY,2,\"gear, 72t\",gear.step,传动\r\nXY,3,gear 74t,gear.step,传动\r\n";
    fs::write(&index, csv).unwrap();
    call(&["library", "add", "plain"]);
    call(&[
        "library",
        "add",
        "supplier/offline.csv",
        "--priority",
        "200",
    ]);
    let search = call(&["parts", "search", "M3 12", "--limit", "1"]);
    assert_eq!(search["total"], 2);
    assert_eq!(search["results"][0]["pn"], "001");
    assert_eq!(search["next_offset"], 1);
    call(&["library", "priority", "supplier", "-10"]);
    assert_eq!(
        call(&["parts", "search", "M3×12"])["results"][0]["library"],
        "plain"
    );
    let gear = call(&["parts", "search", "齿轮 72t", "--category", "传动"]);
    assert_eq!(gear["results"][0]["shared_path"], true);
    bad(&[
        "parts",
        "prepare",
        gear["results"][0]["id"].as_str().unwrap(),
    ]);
    assert_eq!(
        call(&["library", "check", "supplier"])["check"]["shared_paths"],
        1
    );
    call(&["library", "disable", "supplier"]);
    assert_eq!(call(&["parts", "search", "gear"])["total"], 0);
    call(&["library", "enable", "supplier"]);
    fs::write(&index, "path\n../plain/ref.stl").unwrap();
    bad(&["library", "refresh", "supplier"]);
    assert_eq!(call(&["library", "info", "supplier"])["status"], "stale");
    assert_eq!(call(&["parts", "search", "gear"])["total"], 2);
    fs::write(&index, csv).unwrap();
    call(&["library", "refresh", "supplier"]);
    fs::write(root.join("plain/fresh.brep"), "new").unwrap();
    call(&["library", "refresh", "plain"]);
    assert_eq!(call(&["parts", "search", "fresh"])["total"], 1);
    let cfg = home.join("libraries.json");
    fs::write(&cfg, "invalid").unwrap();
    bad(&["library", "remove", "plain"]);
    assert_eq!(fs::read_to_string(cfg).unwrap(), "invalid");
    let doctor = call(&["doctor"]);
    assert_eq!(doctor["parts"]["status"], "unavailable");
    assert_eq!(doctor["ok"], true);
}

#[test]
fn concurrent_additions_are_not_lost_and_unsafe_paths_are_rejected() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let home = root.join("cfg");
    std::thread::scope(|scope| {
        for name in ["one", "two", "three"] {
            fs::create_dir(root.join(name)).unwrap();
            fs::write(root.join(name).join("match.step"), "data").unwrap();
            let profile = &home;
            scope.spawn(move || run(profile, root, &["library", "add", name], true));
        }
    });
    assert_eq!(
        run(&home, root, &["parts", "search", "match"], true)["total"],
        3
    );
    let index = root.join("untrusted.jsonl");
    for path in [
        "../escape.step",
        "C:\\other.step",
        "\\\\host\\drive\\bad.step",
        "/root/private.step",
    ] {
        fs::write(&index, json!({"relpath":path}).to_string()).unwrap();
        run(
            &root.join("one/profile"),
            &root.join("two"),
            &["library", "add", "../untrusted.jsonl"],
            false,
        );
        fs::write(
            root.join("one/index.jsonl"),
            json!({"relpath":path}).to_string(),
        )
        .unwrap();
        run(&home, root, &["library", "relocate", "one", "one"], false);
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(root.join("two/match.step"), root.join("one/link.step"))
            .unwrap();
        fs::write(root.join("one/index.jsonl"), r#"{"relpath":"link.step"}"#).unwrap();
        run(&home, root, &["library", "relocate", "one", "one"], true);
        let check = run(&home, root, &["library", "check", "one"], true);
        assert_eq!(check["check"]["issues"]["unavailable"], 1);
    }
}

#[test]
fn no_sources_is_not_a_search_miss() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let home = root.join("h");
    let call = |a: &[&str]| run(&home, root, a, true);
    let state = || call(&["parts", "search", "none"])["status"].clone();
    assert_eq!(state(), "unregistered");
    assert_eq!(call(&["doctor"])["parts"]["status"], "unregistered");
    for name in ["first", "second"] {
        fs::create_dir(root.join(name)).unwrap();
        fs::write(root.join(name).join("a.stp"), "example").unwrap();
        call(&["library", "add", name, "--id", name]);
    }
    assert_eq!(state(), "no_match");
    fs::rename(root.join("first"), root.join("offline")).unwrap();
    assert_eq!(state(), "partial");
    call(&["library", "disable", "second"]);
    assert_eq!(state(), "unavailable");
    call(&["library", "disable", "first"]);
    assert_eq!(state(), "disabled");
    assert_eq!(call(&["doctor"])["parts"]["status"], "disabled");
}
