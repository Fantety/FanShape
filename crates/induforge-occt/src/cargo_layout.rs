use std::path::Path;

/// Shared by the native installer (OUT_DIR) and Cargo test executables.
/// Cargo 1.100 split the package and hash into separate directories and moved
/// test executables from `deps` into build units. Do not count parent levels.
pub(crate) fn profile_dir(dir: &Path) -> Option<&Path> {
    if dir.ends_with("deps") {
        return dir.parent();
    }
    if !dir.ends_with("out") {
        return None;
    }
    dir.ancestors().find(|p| p.ends_with("build"))?.parent()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installer_and_tests_share_the_profile_in_both_cargo_layouts() {
        for root in [
            "target/debug",
            "custom build/build/x86_64-unknown-linux-gnu/release",
        ] {
            let root = Path::new(root);
            for suffix in [
                "build/induforge-occt-0123456789abcdef/out",
                "deps",
                "build/induforge-occt/0123456789abcdef/out",
                "build/induforge-cli/fedcba9876543210/out",
            ] {
                assert_eq!(profile_dir(&root.join(suffix)), Some(root));
            }
        }
        for dir in [
            "target/release",
            "build/package/bin",
            "skills/induforge/out",
        ] {
            assert_eq!(profile_dir(Path::new(dir)), None);
        }
    }
}
