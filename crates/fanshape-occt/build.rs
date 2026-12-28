use std::{env, path::PathBuf, process::Command};
#[path = "src/cargo_layout.rs"]
mod cargo_layout;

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
    println!("cargo:rerun-if-env-changed=FANSHAPE_OCCT_DIR");
    println!("cargo:rerun-if-changed=src/cargo_layout.rs");
    println!("cargo:rerun-if-changed=../../native/occt-bridge");
    println!("cargo:rerun-if-changed=../../scripts/runtime.ps1");
    println!("cargo:rerun-if-changed=../../scripts/runtime-unix.sh");
    let root = env::current_dir()
        .unwrap()
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_owned();
    let sdk = env::var_os("FANSHAPE_OCCT_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let local = root.join("target/occt");
            if local.is_dir() {
                local
            } else {
                root.join("target/occt-source-sdk")
            }
        });
    assert!(sdk.is_dir(), "Prepare OCCT first; see docs/Build.md");
    let sdk = std::path::absolute(sdk).unwrap();
    println!("cargo:rerun-if-changed={}", sdk.display());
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
    // Refer to operations by variant in Rust, not by string lookup or magic ID.
    let variants = names
        .iter()
        .enumerate()
        .map(|(id, name)| {
            let variant = name
                .split('_')
                .map(|word| {
                    let mut chars = word.chars();
                    format!(
                        "{}{}",
                        chars
                            .next()
                            .expect("empty operation name")
                            .to_ascii_uppercase(),
                        chars.as_str()
                    )
                })
                .collect::<String>();
            format!("{variant} = {id},")
        })
        .collect::<String>();
    std::fs::write(
        out.join("operations.rs"),
        format!(
            r#"
        #[repr(u32)]
        #[allow(dead_code)] // Append-only ABI also includes operations used by older clients.
        #[derive(Clone, Copy, Debug)]
        pub(super) enum Operation {{ {variants} }}
        impl std::fmt::Display for Operation {{
            fn fmt(&self, f:&mut std::fmt::Formatter<'_>)->std::fmt::Result {{
                f.write_str({names:?}[*self as usize])
            }}
        }}
    "#
        ),
    )
    .unwrap();
    let dest = cargo_layout::profile_dir(&out)
        .unwrap_or_else(|| {
            panic!(
                "Cannot locate Cargo profile directory for {}",
                out.display()
            )
        })
        .join("runtime");
    let build = out.to_str().unwrap();
    let windows = env::var("CARGO_CFG_TARGET_OS").unwrap() == "windows";
    let sdk_arg = format!("-DSDK={}", sdk.display()).replace('\\', "/");
    let mut args = vec![
        "-S",
        "../../native/occt-bridge",
        "-B",
        build,
        "-DCMAKE_BUILD_TYPE=Release",
        &sdk_arg,
    ];
    if windows {
        args.extend(["-A", "x64"]);
    }
    run("cmake", &args);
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
    let sdk = sdk.to_str().unwrap();
    let runtime = dest.to_str().unwrap();
    if windows {
        run(
            "pwsh",
            &[
                "-NoProfile",
                "-File",
                "../../scripts/runtime.ps1",
                sdk,
                runtime,
            ],
        );
    } else {
        run("bash", &["../../scripts/runtime-unix.sh", sdk, runtime]);
    }
}
