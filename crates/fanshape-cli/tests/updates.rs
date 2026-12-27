//! Exercise both output modes with a fresh local release cache and no network access.
use serde_json::{Value, json};
use std::{
    fs,
    path::Path,
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};

fn cli(home: &Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_fanshape"));
    cmd.env("FANSHAPE_HOME", home)
        .env_remove("FANSHAPE_NO_UPDATE_CHECK")
        .current_dir(home);
    cmd
}

fn cache(home: &Path, version: Option<&str>) {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let entry = json!({"checked_at":now, "latest_version":version, "release_url":"https://example.invalid"});
    fs::write(home.join("update-check.json"), entry.to_string()).unwrap();
}

#[test]
fn new_version_is_actionable_without_breaking_cli_output_or_exit_status() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    cache(home, Some("999.0.0"));
    for args in [
        &["library", "list", "--json"][..],
        &["eval", "--code", "part p=box(3,4,5)", "--json"],
        &["eval", "--code", "part p=box(", "--json"],
    ] {
        let output = cli(home).args(args).output().unwrap();
        let offline = cli(home)
            .arg("--no-update-check")
            .args(args)
            .output()
            .unwrap();
        assert_eq!(output.status, offline.status);
        assert!(output.stderr.is_empty());
        let mut report: Value = serde_json::from_slice(&output.stdout).unwrap();
        let notice = report
            .as_object_mut()
            .unwrap()
            .remove("update_available")
            .unwrap();
        assert_eq!(notice["current_version"], env!("CARGO_PKG_VERSION"));
        assert_eq!(notice["latest_version"], "999.0.0");
        assert_eq!(
            notice["release_url"],
            "https://github.com/Fantety/FanShape/releases/latest"
        );
        assert_eq!(
            report,
            serde_json::from_slice::<Value>(&offline.stdout).unwrap()
        );
    }
    let output = cli(home).arg("spec").output().unwrap();
    let offline = cli(home)
        .env("FANSHAPE_NO_UPDATE_CHECK", "1")
        .arg("spec")
        .output()
        .unwrap();
    assert!(output.status.success() && offline.status.success());
    assert_eq!(output.stdout, offline.stdout);
    assert!(offline.stderr.is_empty());
    let text = String::from_utf8(output.stderr).unwrap();
    assert!(text.contains("FanShape update available") && text.contains("999.0.0"));
}

#[test]
fn no_notification_without_a_newer_release() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    for version in [Some(env!("CARGO_PKG_VERSION")), Some("0.0.0"), None] {
        cache(home, version);
        let output = cli(home)
            .args(["library", "list", "--json"])
            .output()
            .unwrap();
        assert!(output.status.success() && output.stderr.is_empty());
        let report: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert!(report.get("update_available").is_none());
    }
    assert!(!home.join("update-check.lock").exists());
}

#[test]
fn metadata_and_opt_out_skip_the_check_including_the_worker() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    for args in [
        &["--version"][..],
        &["--help"],
        &["doctor", "--no-update-check", "--json"],
    ] {
        let output = cli(home).args(args).output().unwrap();
        assert!(output.status.success() && output.stderr.is_empty());
    }
    let output = cli(home)
        .env("FANSHAPE_NO_UPDATE_CHECK", "1")
        .arg("spec")
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(fs::read_dir(home).unwrap().count(), 0);
}
