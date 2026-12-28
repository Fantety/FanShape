//! Terminal projection only. Never change worker requests, measurement budgets or decisions.
use serde_json::{Value, json};

fn table_len(v: &Value) -> usize {
    match v {
        Value::Array(a) => a.len(),
        Value::Object(o) => o.len(),
        _ => 0,
    }
}
fn omit(v: &mut Value, key: &str) {
    if let Some(table) = v.as_object_mut().and_then(|o| o.remove(key)) {
        v["omitted"][key] = json!(table_len(&table));
    }
}
fn filter(v: &mut Value, key: &str, keep: impl Fn(&Value) -> bool) {
    if let Some(rows) = v.get_mut(key).and_then(Value::as_array_mut) {
        let total = rows.len();
        rows.retain(keep);
        let omitted = total - rows.len();
        v["omitted"][key] = json!(omitted);
    }
}
fn checks(v: &mut Value) {
    if let Some(n) = v["results"].as_array().map(Vec::len) {
        v["check_count"] = json!(n);
        filter(v, "results", |row| row["status"] != "pass");
    }
}
fn warned(row: &Value) -> bool {
    table_len(&row["warning_sources"]) != 0
        || table_len(&row["warnings"]) != 0
        || table_len(&row["datum_warnings"]) != 0
}
fn clearance_pairs(row: &mut Value) -> (usize, usize) {
    let n = table_len(&row["pairs"]);
    filter(row, "pairs", |p| {
        p["meets_clearance"] != true || p.get("error").is_some() || warned(p)
    });
    (n, n - table_len(&row["pairs"]))
}
fn clearances(v: &mut Value) {
    // Keep object identities, transforms and the aggregate minimum. Only an
    // explicit positive decision can suppress a pair, never distance alone.
    if let Some(objects) = v.get_mut("objects").and_then(Value::as_array_mut) {
        let mut n = 0;
        for item in objects {
            if !warned(&item["validation"])
                && item["validation"].get("error").is_none()
                && let Some(fields) = item.as_object_mut()
                && fields.remove("validation").is_some()
            {
                n += 1;
            }
        }
        v["omitted"]["validation"] = json!(n);
    }
    let (count, passed) = if let Some(frames) = v.get_mut("frames").and_then(Value::as_array_mut) {
        let mut totals = (0, 0);
        for frame in frames {
            let (n, ok) = clearance_pairs(frame);
            totals.0 += n;
            totals.1 += ok;
        }
        filter(v, "frames", |row| {
            row["state"] != "clear"
                || table_len(&row["pairs"]) != 0
                || warned(row)
                || row.get("error").is_some()
        });
        totals
    } else {
        clearance_pairs(v)
    };
    v["check_count"] = json!(count);
    v["passed"] = json!(passed);
}
fn geometry(v: &mut Value) {
    if v["parts"].is_object() && v.get("base_revision").is_none() {
        v["part_count"] = json!(table_len(&v["parts"]));
    }
    for k in ["parts", "rebuilt", "reused_features", "objects"] {
        omit(v, k);
    }
    if let Some(rows) = v.get_mut("validation").and_then(Value::as_object_mut) {
        let n = rows.len();
        rows.retain(|_, row| warned(row) || row.get("error").is_some());
        let omitted = n - rows.len();
        v["omitted"]["validation"] = json!(omitted);
    }
    if let Some(a) = v.get_mut("assembly") {
        for k in ["changed_instances", "definitions"] {
            if a[k].is_array() {
                omit(a, k);
            }
        }
    }
    if let Some(assets) = v.get_mut("assets").and_then(Value::as_object_mut) {
        for row in assets.values_mut() {
            omit(row, "leaves");
        }
    }
}
pub(super) fn project(v: &mut Value) {
    match v["mode"].as_str() {
        Some("acceptance") => checks(v),
        Some("reach" | "compare") => clearances(v),
        Some("trial") => {
            if let Some(rows) = v.get_mut("candidates").and_then(Value::as_array_mut) {
                let (mut count, mut passed) = (0, 0);
                for row in rows {
                    checks(row);
                    count += row["check_count"]
                        .as_u64()
                        .or_else(|| row["unchecked"].as_u64())
                        .unwrap_or(0);
                    passed += row["passed"].as_u64().unwrap_or(0);
                    if let Some(g) = row.get_mut("geometry") {
                        omit(g, "samples");
                    }
                }
                v["check_count"] = json!(count);
                v["passed"] = json!(passed);
            }
        }
        Some("export_check") => {
            // Count independent requested stages, not aliased compatibility
            // fields or the optional checks outside the requested scope.
            if v["comparison_requested"].is_boolean() {
                let mut stages = vec!["file_read", "transfer", "exact_geometry"];
                if v["comparison_requested"] == true {
                    stages.push("summary_match");
                }
                if v["checks"].get("evidence_match").is_some() {
                    stages.push("evidence_match");
                }
                v["check_count"] = json!(stages.len());
                v["passed"] = json!(
                    stages
                        .iter()
                        .filter(|&&key| v["checks"][key] == true)
                        .count()
                );
            }
            filter(v, "members", |row| {
                warned(&row["validation"]) || row.get("error").is_some()
            });
            if let Some(c) = v.get_mut("comparison") {
                omit(c, "pairs");
            }
            if let Some(e) = v.get_mut("evidence") {
                omit(e, "pairs");
                filter(e, "candidates", |r| r["matches"] != true);
            }
        }
        Some("reference" | "node") => filter(v, "members", |row| {
            row["status"] != "verified" || warned(&row["validation"]) || row.get("detail").is_some()
        }),
        Some("batch") => {
            if let Some(rows) = v.get_mut("results").and_then(Value::as_array_mut) {
                for row in rows {
                    project(row);
                }
            }
        }
        None | Some("layout")
            if v.get("valid").is_some() || v.get("lint").is_some() || v["mode"] == "layout" =>
        {
            if v["lint"] == true && v["validation"].is_object() {
                let n = table_len(&v["validation"]);
                v["check_count"] = json!(n);
                v["passed"] = json!(n);
            }
            geometry(v)
        }
        _ => (), // Unknown payloads are never filtered heuristically.
    }
    if let Some(files) = v["exchange_checks"].as_array() {
        let n = files.len();
        let passed = files
            .iter()
            .filter(|f| f["verified"] == true && f["published"] == true)
            .count();
        v["check_count"] = json!(n);
        v["passed"] = json!(passed);
    }
    v["issues_only"] = json!(true);
}
