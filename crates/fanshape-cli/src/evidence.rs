//! Native evidence sinks: never derive artifacts or pass/fail from terminal projections.
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    io::{self, Write},
    path::{Path, PathBuf},
};

#[derive(Debug, clap::Args)]
pub struct Evidence {
    /// With --json, save the full result before --issues-only filtering (new .json file).
    #[arg(long, global = true)]
    receipt: Option<PathBuf>,
    /// Write one CSV row per study case, including actual observations (new .csv file).
    #[arg(long, global = true)]
    table: Option<PathBuf>,
    /// Study only: write passing cases as verified <case-id>.step files in an existing directory. Implies --require-pass.
    #[arg(long, global = true)]
    pub steps: Option<PathBuf>,
    /// Exit 6 on unmet checks. With eval --checks, withhold design outputs as well.
    #[arg(long, global = true)]
    pub require_pass: bool,
}
impl Evidence {
    pub fn validate(&self, command: &super::Command) -> Result<(), String> {
        use super::Command::*;
        if !matches!(command, Inspect { json: true, .. }) {
            if self.steps.is_some() || self.table.is_some() {
                return Err("--steps and --table need inspect --json".into());
            }
            if self.require_pass && !matches!(command, Eval(a) if a.json && a.checks.is_some()) {
                return Err("--require-pass needs inspect --json or eval --checks --json".into());
            }
        }
        if let Some(p) = &self.receipt {
            if !matches!(command, Eval(a) if a.json && !a.summary)
                && !matches!(
                    command,
                    Inspect { json: true, .. }
                        | Lint { json: true, .. }
                        | Export { json: true, .. }
                )
            {
                return Err(
                    "--receipt requires eval, export, lint or inspect with --json; omit --summary"
                        .into(),
                );
            }
            validate_path(p, "json", "--receipt")?;
            let mut paths = vec![p.to_owned()];
            let (cache, bundle) = match command {
                Eval(a) => {
                    paths.extend_from_slice(&a.out);
                    paths.extend(a.save.iter().cloned());
                    (a.cache.as_deref(), a.bundle.as_deref())
                }
                Export { out, bundle, .. } => {
                    paths.extend_from_slice(out);
                    (None, bundle.as_deref())
                }
                _ => (None, None),
            };
            fanshape_core::session::validate_output_targets(&paths, cache, bundle)
                .map_err(|e| format!("--receipt: {}", e.reason))?;
        }
        if let Some(p) = &self.table {
            validate_path(p, "csv", "--table")?;
        }
        Ok(())
    }
    pub fn check_query(&self, query: Option<&Value>, against: bool) -> Result<(), String> {
        let kind = query.and_then(|q| q["kind"].as_str());
        if (self.table.is_some() || self.steps.is_some()) && (kind != Some("study") || against) {
            return Err("--steps and --table require kind=study".into());
        }
        if self.require_pass
            && !against
            && !matches!(kind, Some("study" | "trial" | "acceptance" | "export"))
        {
            return Err(
                "--require-pass needs acceptance, trial, study, export or --against".into(),
            );
        }
        Ok(())
    }
    pub fn publish(&self, result: &mut Value) -> Option<u8> {
        let mut exit = None;
        if self.require_pass || self.steps.is_some() {
            let pass = result.get("error").is_none()
                && match result["mode"].as_str() {
                    Some("study" | "trial") => {
                        result["status"] == "pass"
                            && result["complete"] == true
                            && (self.steps.is_none()
                                || result["exchange_checks"].as_array().is_some_and(|r| {
                                    !r.is_empty()
                                        && r.iter().all(|f| {
                                            f["published"] == true && f["verified"] == true
                                        })
                                }))
                    }
                    None if result["acceptance"]["mode"] == "acceptance" => {
                        result["delivery_blocked"] != true
                            && result["acceptance"]["status"] == "pass"
                    }
                    Some("acceptance") => {
                        result["status"] == "pass"
                            && result["unchecked"] == 0
                            && result["unresolved"] == 0
                    }
                    Some("export_check") => {
                        result["verified"] == true && result["status"] == "verified"
                    }
                    _ => false,
                };
            result["gate_passed"] = json!(pass);
            if !pass && result.get("error").is_none() {
                exit = Some(6);
            }
        }
        if let Some(path) = &self.table
            && result["mode"] == "study"
        {
            let data = table(result);
            match publish(path, data.as_bytes()) {
                Ok(()) => result["table"] = json!(path),
                Err(e) => {
                    result["evidence_failures"]["table"] =
                        json!(format!("{}: {e}", path.display()));
                    exit = Some(5);
                }
            }
        }
        if let Some(path) = &self.receipt {
            match publish(path, result.to_string().as_bytes()) {
                Ok(()) => result["receipt"] = json!(path),
                Err(e) => {
                    result["evidence_failures"]["receipt"] =
                        json!(format!("{}: {e}", path.display()));
                    exit = Some(5);
                }
            }
        }
        exit
    }
}
fn validate_path(p: &Path, ext: &str, flag: &str) -> Result<(), String> {
    if (cfg!(windows)
        && p.file_name()
            .is_some_and(|s| s.to_string_lossy().contains(':')))
        || !p.extension().is_some_and(|e| e.eq_ignore_ascii_case(ext))
        || p.symlink_metadata().is_ok()
        || !parent(p).is_dir()
    {
        return Err(format!(
            "{flag} {}: choose a new .{ext} file in an existing directory",
            p.display()
        ));
    }
    Ok(())
}
fn parent(p: &Path) -> &Path {
    p.parent()
        .filter(|d| !d.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
}
fn publish(p: &Path, data: &[u8]) -> io::Result<()> {
    let mut temp = tempfile::NamedTempFile::new_in(parent(p))?;
    temp.write_all(data)?;
    temp.as_file().sync_all()?;
    temp.persist_noclobber(p).map_err(|e| e.error)?;
    Ok(())
}
fn field(s: &str) -> String {
    // An id is untrusted text, not a spreadsheet formula.
    let guard = if s.trim_start().starts_with(['=', '+', '-', '@']) {
        "'"
    } else {
        ""
    };
    if s.contains([',', '"', '\r', '\n']) {
        format!("\"{guard}{}\"", s.replace('"', "\"\""))
    } else {
        format!("{guard}{s}")
    }
}
fn table(v: &Value) -> String {
    let rows = v["cases"].as_array().expect("validated study");
    let keys: BTreeSet<_> = rows
        .iter()
        .flat_map(|r| r["set"].as_object().into_iter().flat_map(|o| o.keys()))
        .collect();
    let ids: Vec<_> = v["observation_ids"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let checks: Vec<_> = v["check_ids"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let rigid = v["rigid_requested"].as_u64().unwrap_or(0);
    let scan = v["interference_requested"] == true;
    let mut data = "case,status".to_string();
    for k in &keys {
        data.push_str(&format!(",{}", field(&format!("set.{k}"))));
    }
    for id in &ids {
        data.push_str(&format!(",{}", field(&format!("measured.{id}"))));
    }
    for id in &checks {
        data.push_str(&format!(",{}", field(&format!("check.{id}"))));
    }
    if rigid > 0 || scan {
        data.push_str(",solids");
    }
    if rigid > 0 {
        data.push_str(",rigid.required,rigid.passed");
    }
    if scan {
        data.push_str(",scan.complete,scan.pairs,scan.excluded,scan.candidates,scan.separated,scan.min_candidate_mm");
    }
    data.push_str("\r\n");
    for r in rows {
        data.push_str(&field(r["id"].as_str().unwrap_or_default()));
        data.push(',');
        data.push_str(r["status"].as_str().unwrap_or("unresolved"));
        for k in &keys {
            data.push(',');
            if r["set"][*k].is_number() {
                data.push_str(&r["set"][*k].to_string());
            }
        }
        for (i, id) in ids.iter().enumerate() {
            data.push(',');
            let m = &r["measurements"][i];
            if m["id"] == *id && m["status"] == "measured" && m["value"].is_number() {
                data.push_str(&m["value"].to_string());
            }
        }
        for (i, id) in checks.iter().enumerate() {
            data.push(',');
            let c = &r["results"][i];
            if c["id"] == *id
                && matches!(c["status"].as_str(), Some("pass" | "violation"))
                && c["measured"].is_number()
            {
                data.push_str(&c["measured"].to_string());
            }
        }
        if rigid > 0 || scan {
            data.push(',');
            if let Some(n) = r["geometry"]["solids"].as_u64() {
                data.push_str(&n.to_string());
            }
        }
        if rigid > 0 {
            data.push_str(&format!(",{rigid},"));
            if let Some(results) = r["results"].as_array() {
                let entries = results.iter().filter(|c| c["type"] == "rigid_definition");
                if entries.clone().count() as u64 == rigid {
                    data.push_str(
                        &entries
                            .filter(|c| c["status"] == "pass")
                            .count()
                            .to_string(),
                    );
                }
            }
        }
        if scan {
            scan_columns(&mut data, &r["interference"]);
        }
        data.push_str("\r\n");
    }
    data
}

// Keep planned pairs separate from measured results. An incomplete scan never
// supplies a minimum, and even a complete, empty candidate set has no distance.
fn scan_columns(data: &mut String, scan: &Value) {
    for key in [
        "complete",
        "pair_count",
        "excluded_by_bounds",
        "candidate_count",
    ] {
        data.push(',');
        if scan[key].is_boolean() || scan[key].is_u64() {
            data.push_str(&scan[key].to_string());
        }
    }
    if scan["complete"] == true
        && let Some(pairs) = scan["pairs"].as_array()
        && scan["candidate_count"].as_u64() == Some(pairs.len() as u64)
    {
        let separated = pairs.iter().filter(|p| p["state"] == "separated").count();
        data.push_str(&format!(",{separated},"));
        if pairs.iter().all(|p| p["distance"].is_number())
            && let Some(min) = pairs
                .iter()
                .filter_map(|p| p["distance"].as_f64())
                .reduce(f64::min)
        {
            data.push_str(&min.to_string());
        }
    } else {
        data.push_str(",,");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn incomplete_scans_and_missing_measurements_have_no_spurious_minimum() {
        let mut scan = json!({"complete":false,"candidate_count":2,"pair_count":3,"excluded_by_bounds":1,
            "pairs":[{"state":"separated","distance":0.2},{"state":"uncertain"}]});
        let columns = |s: &Value| {
            let mut csv = String::new();
            scan_columns(&mut csv, s);
            csv
        };
        assert_eq!(columns(&Value::Null), ",,,,,,");
        assert_eq!(columns(&scan), ",false,3,1,2,,");
        scan["complete"] = json!(true);
        scan["pairs"][1] = json!({"state":"contact","distance":0});
        assert_eq!(columns(&scan), ",true,3,1,2,1,0");
        scan["pairs"][1] = json!({"state":"separated","distance":0.4});
        assert_eq!(columns(&scan), ",true,3,1,2,2,0.2");
    }
}
