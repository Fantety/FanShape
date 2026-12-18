use std::{env, path::PathBuf, process::Command};
fn run(program: &str, args: &[&str]) {
    let result = Command::new(program).args(args).status();
    let ok = match result {
        Err(e) if program == "pwsh" && e.kind() == std::io::ErrorKind::NotFound => {
            Command::new("powershell.exe").args(args).status()
        }
        r => r,
    }
    .unwrap()
    .success();
    assert!(ok, "{program} failed; see build output");
}
fn main() {
    println!("cargo:rerun-if-env-changed=INDUFORGE_OCCT_DIR");
    println!("cargo:rerun-if-changed=../../native/occt-bridge");
    println!("cargo:rerun-if-changed=../../scripts/runtime.ps1");
    let root = env::current_dir()
        .unwrap()
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_owned();
    let sdk = env::var_os("INDUFORGE_OCCT_DIR")
        .map(PathBuf::from)
        .unwrap_or(root.join("target/occt"));
    assert!(sdk.is_dir(), "Run scripts/setup-occt.ps1 first");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    // Keep V2 operation IDs identical on both sides of the ABI. Append only.
    let manifest =
        std::fs::read_to_string(root.join("native/occt-bridge/include/operations.inc")).unwrap();
    let mut names = Vec::new();
    for line in manifest.lines() {
        let (name, id) = line
            .strip_prefix("FORGE_OP(")
            .and_then(|v| v.strip_suffix(')'))
            .and_then(|v| v.split_once(','))
            .expect("invalid bridge operation");
        assert_eq!(id.trim().parse::<usize>().unwrap(), names.len());
        names.push(name);
    }
    std::fs::write(
        out.join("operations.rs"),
        format!("const OPERATIONS: &[&str]=&{names:?};"),
    )
    .unwrap();
    let dest = out.ancestors().nth(3).unwrap().join("runtime");
    let build = out.to_str().unwrap();
    run(
        "cmake",
        &[
            "-S",
            "../../native/occt-bridge",
            "-B",
            build,
            "-A",
            "x64",
            &format!("-DSDK={}", sdk.display()).replace('\\', "/"),
        ],
    );
    run("cmake", &["--build", build, "--config", "Release"]);
    run(
        "cmake",
        &[
            "--install",
            build,
            "--config",
            "Release",
            "--prefix",
            dest.to_str().unwrap(),
        ],
    );
    run(
        "pwsh",
        &[
            "-NoProfile",
            "-File",
            "../../scripts/runtime.ps1",
            sdk.to_str().unwrap(),
            dest.to_str().unwrap(),
        ],
    );
}
