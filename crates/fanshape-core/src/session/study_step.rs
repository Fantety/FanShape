//! Stage from the actual cold candidate, not the active model. Only the
//! supervisor owns publication; no step path is taken from a query alone.
use super::*;
use crate::{Engine, Kernel, TrialCandidate};
use tempfile::TempPath;

fn failure(e: impl ToString) -> Error {
    Error::new("E_EXPORT", e.to_string())
}

pub(super) struct Steps {
    slots: Vec<(PathBuf, TempPath)>,
    checks: Vec<Json>,
    exports: Vec<PathBuf>,
    failures: Vec<Json>,
}
impl Steps {
    pub fn prepare(dir: &Path, cases: &[TrialCandidate], design: &Snapshot) -> Result<Self> {
        if !dir.is_dir() {
            return Err(invalid("--steps needs an existing directory"));
        }
        let mut slots = Vec::new();
        let mut names = std::collections::BTreeSet::new();
        for c in cases {
            let id = &c.id;
            let lower = id.to_ascii_lowercase();
            let device = matches!(lower.as_str(), "con" | "prn" | "aux" | "nul")
                || (lower.len() == 4
                    && (lower.starts_with("com") || lower.starts_with("lpt"))
                    && lower.as_bytes()[3].is_ascii_digit());
            if !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
                || device
                || !names.insert(lower)
            {
                return Err(invalid(
                    "--steps requires unique portable case ids (ASCII letters, digits, hyphens and underscores; case-insensitive)",
                ));
            }
            let path = dir.join(format!("{id}.step"));
            design.protect(&path)?;
            if path.symlink_metadata().is_ok() {
                return Err(invalid(format!(
                    "--steps refuses to replace {}; choose an empty directory or new ids",
                    path.display()
                )));
            }
            let stage = tempfile::Builder::new()
                .prefix(".ifg-")
                .suffix(".step")
                .tempfile_in(dir)
                .map_err(failure)?
                .into_temp_path();
            slots.push((path, stage));
        }
        slots.reverse();
        Ok(Self {
            slots,
            checks: vec![],
            exports: vec![],
            failures: vec![],
        })
    }
    pub fn bind(&self, mode: &mut TrialEvidence) {
        let TrialEvidence::Study(q) = mode else {
            unreachable!("steps require study")
        };
        Arc::make_mut(q).stage = Some(self.slots.last().unwrap().1.to_path_buf());
    }
    pub fn finish(&mut self, row: &mut Json) {
        let (path, stage) = self.slots.pop().unwrap();
        let mut report = row
            .as_object_mut()
            .unwrap()
            .remove("staged_exchange")
            .unwrap_or_else(|| json!({"verified":false,"status":"not_written"}));
        report["case"] = row["id"].clone();
        report["path"] = json!(path);
        report["published"] = json!(false);
        if row["status"] != "pass"
            || row["interference"]["complete"] == false
            || row["valid"] != true
        {
            report["withheld"] = json!(true);
            report["case_status"] = row["status"].clone();
        } else {
            let publish = || -> Result<()> {
                if report["verified"] != true {
                    return Err(failure("candidate STEP verification did not pass"));
                }
                let digest = crate::external::delivery_digest(&stage)
                    .ok_or_else(|| failure("cannot hash staged STEP"))?;
                export::validate_exchange(&report, &digest)?;
                if report["solids"] != row["geometry"]["solids"] {
                    return Err(failure("candidate solid count mismatch"));
                }
                publish_file(stage, &path, true).map_err(failure)
            };
            match publish() {
                Ok(()) => {
                    report["published"] = json!(true);
                    self.exports.push(path);
                }
                Err(error) => {
                    self.failures
                        .push(json!({"path":path,"error":error,"case":row["id"]}));
                }
            }
        }
        self.checks.push(report);
    }
    pub fn append(self, v: &mut Json) {
        v["read_only"] = json!(false);
        v["design_changed"] = json!(false);
        v["exports"] = json!(self.exports);
        v["exchange_checks"] = Json::Array(self.checks);
        if !self.failures.is_empty() {
            v["error"] = json!(failure("one or more study STEP exports failed"));
            v["failures"] = Json::Array(self.failures);
        }
    }
}

pub(super) fn stage<K: Kernel>(candidate: &mut Engine<K>, path: &Path) -> Result<Json> {
    let options = export::Options::new(None, None, None, None, &[], false, true)?;
    candidate.export_timed(path, (None, &[]), "quad", 1024, None, None)?;
    let digest = crate::external::delivery_digest(path);
    export::check_exchange(candidate, path, &options, digest.as_deref())
}
