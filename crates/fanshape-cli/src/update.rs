//! Best-effort release notices for the public CLI, never the CAD worker.
use semver::Version;
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::Path,
    thread::{self, JoinHandle},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const CURRENT: &str = env!("CARGO_PKG_VERSION");
const LATEST: &str = "https://api.github.com/repos/Fantety/FanShape/releases/latest";
const RELEASES: &str = "https://github.com/Fantety/FanShape/releases/latest";
const TTL: u64 = 6 * 3600;
const RETRY: u64 = 30 * 60;

#[derive(Serialize)]
pub struct Notice {
    current_version: &'static str,
    latest_version: Version,
    release_url: &'static str,
    message: &'static str,
}

impl Notice {
    pub fn print(&self) {
        let _ = writeln!(
            io::stderr(),
            "FanShape update available: {} -> {}. {} {}",
            self.current_version,
            self.latest_version,
            self.message,
            self.release_url
        );
    }
}

// Do not forward release prose, asset names or arbitrary links to the agent.
#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
}

fn parse_release(bytes: &[u8]) -> Option<Version> {
    let release: Release = serde_json::from_slice(bytes).ok()?;
    let tag = &release.tag_name;
    if release.draft || release.prerelease || tag.len() > 128 {
        return None;
    }
    let version = Version::parse(tag.strip_prefix(['v', 'V']).unwrap_or(tag)).ok()?;
    version.pre.is_empty().then_some(version)
}

fn fetch() -> Option<Version> {
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(2)))
        .max_redirects(0)
        .user_agent("FanShape")
        .build()
        .new_agent();
    let mut response = agent
        .get(LATEST)
        .header("Accept", "application/vnd.github+json")
        .call()
        .ok()?;
    if response.status() != 200 {
        return None;
    }
    let body = response
        .body_mut()
        .with_config()
        .limit(1024 * 1024)
        .read_to_vec()
        .ok()?;
    parse_release(&body)
}

// Cache the remote version, not the comparison: installations can share a user profile.
#[derive(Serialize, Deserialize)]
struct Cache {
    checked_at: u64,
    latest_version: Option<Version>,
}

fn cached(path: &Path, now: u64) -> Option<Cache> {
    let file = File::open(path).ok()?;
    let entry: Cache = serde_json::from_reader(file.take(1024)).ok()?;
    let ttl = if entry.latest_version.is_some() {
        TTL
    } else {
        RETRY
    };
    (now.checked_sub(entry.checked_at)? < ttl).then_some(entry)
}

fn latest(home: &Path, now: u64, fetch: impl FnOnce() -> Option<Version>) -> Option<Version> {
    let path = home.join("update-check.json");
    if let Some(entry) = cached(&path, now) {
        return entry.latest_version;
    }
    // Concurrent commands neither wait for the network nor start duplicate requests.
    fs::create_dir_all(home).ok()?;
    let lock = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(home.join("update-check.lock"))
        .ok()?;
    lock.try_lock().ok()?;
    if let Some(entry) = cached(&path, now) {
        return entry.latest_version;
    }
    let entry = Cache {
        checked_at: now,
        latest_version: fetch(),
    };
    if let Ok(mut temp) = tempfile::NamedTempFile::new_in(home)
        && serde_json::to_writer(&mut temp, &entry).is_ok()
    {
        let _ = temp.persist(path);
    }
    entry.latest_version
}

fn newer(latest: &Version, current: &Version) -> bool {
    latest.pre.is_empty() && latest.cmp_precedence(current).is_gt()
}

pub fn start() -> Option<JoinHandle<Option<Notice>>> {
    if std::env::var_os("FANSHAPE_NO_UPDATE_CHECK").is_some_and(|v| !v.is_empty() && v != "0") {
        return None;
    }
    thread::Builder::new()
        .name("release-check".into())
        .spawn(|| {
            let home = fanshape_parts::user_home().ok()?;
            let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
            let latest_version = latest(&home, now, fetch)?;
            newer(&latest_version, &Version::parse(CURRENT).ok()?).then_some(Notice {
                current_version: CURRENT,
                latest_version,
                release_url: RELEASES,
                message: "Ask the user before updating the complete FanShape Skill.",
            })
        })
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_stable_release_tags_are_accepted() {
        let parse = |tag: &str, draft: bool, prerelease: bool| {
            let response = json!({"tag_name":tag, "draft":draft, "prerelease":prerelease,
                "body":"ignored", "html_url":"https://example.invalid"});
            parse_release(response.to_string().as_bytes())
        };
        for tag in ["v1.2.3", "1.2.3", "V1.2.3"] {
            assert_eq!(parse(tag, false, false), Some(Version::new(1, 2, 3)));
        }
        for tag in ["v1.2", "v1.2.3-rc.1", "1.2.3\nmessage", "latest", "vv1.2.3"] {
            assert_eq!(parse(tag, false, false), None);
        }
        assert_eq!(parse("v1.2.3", true, false), None);
        assert_eq!(parse("v1.2.3", false, true), None);
        assert_eq!(parse_release(br#"{"message":"rate limited"}"#), None);
        assert_eq!(parse_release(b"<html>error"), None);
    }

    #[test]
    fn compare_by_precedence_not_text_or_build_id() {
        for (remote, local, expected) in [
            ("0.3.10", "0.3.9", true),
            ("0.10.0", "0.9.99", true),
            ("1.0.0", "1.0.0-rc.2", true),
            ("1.0.0", "1.0.0", false),
            ("1.0.0+new", "1.0.0+local", false),
            ("2.0.0-rc.1", "1.0.0", false),
            ("1.9.9", "2.0.0", false),
        ] {
            assert_eq!(
                newer(&remote.parse().unwrap(), &local.parse().unwrap()),
                expected,
                "{remote} vs {local}"
            );
        }
    }

    #[test]
    fn concurrent_checks_share_success_and_retry_after_failure() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        let unexpected = || panic!("unnecessary network request");
        let version = Some(Version::new(1, 0, 0));
        let first = latest(home, 0, || {
            assert_eq!(latest(home, 0, unexpected), None);
            version.clone()
        });
        assert_eq!(first, version);
        assert_eq!(latest(home, TTL - 1, unexpected), version);
        assert_eq!(latest(home, TTL, || None), None);
        assert_eq!(latest(home, TTL + RETRY - 1, unexpected), None);
        assert_eq!(latest(home, TTL + RETRY, || version.clone()), version);
    }

    #[test]
    fn damaged_or_future_cache_recovers_and_unusable_home_is_optional() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("update-check.json");
        fs::write(&file, "broken").unwrap();
        assert_eq!(
            latest(dir.path(), 50, || Some(Version::new(1, 2, 3))),
            Some(Version::new(1, 2, 3))
        );
        assert_eq!(latest(dir.path(), 10, || None), None);
        assert_eq!(latest(&file, 10, || panic!("unusable home")), None);
    }
}
