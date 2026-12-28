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
fn filter(v: &mut Value, key: &str, keep: impl FnMut(&Value) -> bool) {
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
    if let Some(report) = v.get_mut("acceptance") {
        project(report);
    }
    if let Some(scan) = v.get_mut("fit") {
        project(scan);
    }
    if v["parts"].is_object() && v.get("base_revision").is_none() {
        v["part_count"] = json!(table_len(&v["parts"]));
    }
    for k in ["parts", "rebuilt", "reused_features", "objects"] {
        omit(v, k);
    }
    if let Some(rows) = v.get_mut("validation").and_then(Value::as_object_mut) {
        let n = rows.len();
        rows.retain(|_, row| {
            compact_sources(row);
            warned(row) || row.get("error").is_some()
        });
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
// A zero-DOF snapshot is not evidence of a physical linkage. Keep this
// distinction even when we drop the large page of instance poses.
fn assembly(v: &mut Value) {
    let n = table_len(&v["instances"]);
    let fixed = v["instances"]
        .as_object()
        .into_iter()
        .flat_map(|m| m.values())
        .filter(|i| i["grounded"] == true)
        .count();
    v["reported_instances"] = json!(n);
    v["grounded_instances"] = json!(fixed);
    if n > 1 && fixed == n {
        v["all_reported_grounded"] = json!(true);
    }
    if let Some(mates) = v.get_mut("mates").and_then(Value::as_object_mut) {
        let total = mates.len();
        mates.retain(|_, m| {
            m["rank_gain"] == 0
                || m["joint"]["singular"] == true
                || warned(m)
                || m.get("error").is_some()
        });
        let omitted = total - mates.len();
        v["omitted"]["mates"] = json!(omitted);
    }
    for k in ["instances", "groups", "leaves"] {
        omit(v, k);
    }
    filter(v, "components", |c| {
        c["dof"] != 0 || c["drift_dof"] != 0 || warned(c)
    });
    relationships(v);
    filter(v, "measurements", |m| {
        m["status"] != "pass" && m["status"] != "measured"
    });
}
fn relationships(v: &mut Value) {
    filter(v, "relationships", |r| {
        let m = &r["evidence"];
        m["rank_gain"] == 0
            || m["joint"]["singular"] == true
            || warned(r)
            || warned(m)
            || m.get("error").is_some()
            || r.get("error").is_some()
    });
}
// Only positive separation can be suppressed. Contact is not a general
// pass, and an unmeasured pair or failed frame is never counted as clear.
fn interference(v: &mut Value, key: &str) -> (usize, usize) {
    let total = table_len(&v[key]);
    let mut counts = std::collections::BTreeMap::new();
    let mut closest: Option<(f64, Value)> = None;
    filter(v, key, |p| {
        let state = p["state"].as_str().unwrap_or("unknown");
        *counts.entry(state.to_owned()).or_insert(0usize) += 1;
        if state == "separated"
            && let Some(distance) = p["distance"].as_f64()
            && closest.as_ref().is_none_or(|(d, _)| distance < *d)
        {
            closest = Some((distance, json!({"a":p["a"],"b":p["b"],"distance":distance})));
        }
        state != "separated" || warned(p) || p.get("error").is_some()
    });
    // Only the measured candidates, never a claim about broad-phase exclusions.
    if let Some((_, pair)) = closest {
        v["closest_separated"] = pair;
    }
    v["pair_counts"] = json!(counts);
    (total, counts.get("separated").copied().unwrap_or(0))
}
fn scene(v: &mut Value) {
    if let Some(a) = v.get_mut("assembly") {
        assembly(a);
    }
    relationships(v);
    omit(v, "objects");
    if let Some(d) = v.get_mut("source_datums") {
        omit(d, "entries");
    }
    if let Some(i) = v.get_mut("interference") {
        let (total, separated) = interference(i, "pairs");
        v["check_count"] = json!(total);
        v["passed"] = json!(separated);
    } else {
        v["interference_checked"] = json!(false);
    }
}
fn motion(v: &mut Value) {
    let (mut total, mut separated) = (0, 0);
    let mut closest: Option<(f64, Value)> = None;
    if let Some(frames) = v.get_mut("frames").and_then(Value::as_array_mut) {
        for f in frames {
            omit(f, "poses");
            if f["interference"].is_array() {
                let (n, ok) = interference(f, "interference");
                total += n;
                separated += ok;
                if let Some(distance) = f["closest_separated"]["distance"].as_f64()
                    && closest.as_ref().is_none_or(|(d, _)| distance < *d)
                {
                    let mut pair = f["closest_separated"].clone();
                    pair["index"] = f["index"].clone();
                    closest = Some((distance, pair));
                }
            }
            filter(f, "measurements", |m| {
                m["status"] != "pass" && m["status"] != "measured"
            });
        }
    }
    filter(v, "frames", |f| {
        f["state"] != "separated"
            || f["dof"] != 0
            || f.get("error").is_some()
            || warned(f)
            || table_len(&f["interference"]) != 0
            || table_len(&f["measurements"]) != 0
    });
    if let Some((_, pair)) = closest {
        v["closest_separated"] = pair;
    }
    omit(v, "color_rgb");
    v["check_count"] = json!(total);
    v["passed"] = json!(separated);
}

// Kernel events with identical provenance can repeat. Preserve distinct
// source sites and the original full JSON, report multiplicity in this view.
fn compact_sources(row: &mut Value) {
    let Some(sources) = row.get_mut("warning_sources") else {
        return;
    };
    if let Some(by_name) = sources.as_object_mut() {
        for items in by_name.values_mut() {
            compact_events(items);
        }
    } else {
        compact_events(sources);
    }
}
fn compact_events(events: &mut Value) {
    if let Some(items) = events.as_array_mut() {
        if items
            .iter()
            .any(|event| !event.is_object() || event.get("count").is_some())
        {
            return;
        }
        let mut seen = std::collections::BTreeMap::<String, usize>::new();
        let mut unique = Vec::<Value>::new();
        for item in items.drain(..) {
            let index = *seen.entry(item.to_string()).or_insert(unique.len());
            if index == unique.len() {
                unique.push(item);
            } else {
                let n = unique[index]["count"].as_u64().unwrap_or(1);
                unique[index]["count"] = json!(n + 1);
            }
        }
        *items = unique;
    }
}
pub(super) fn project(v: &mut Value) {
    match v["mode"].as_str() {
        None if v["schema"] == "fanshape.scene.v1" => scene(v),
        None if v["sampling"] == "discrete" && v["drives"].is_array() && v["frames"].is_array() => {
            motion(v)
        }
        None if v["instances"].is_object()
            && v["mates"].is_object()
            && v["components"].is_array() =>
        {
            assembly(v)
        }
        Some("fit") => {
            // Fit is a proximity map. Preserve all clashes, ambiguity and errors;
            // even normal contacts are still available in the unprojected receipt.
            filter(v, "pairs", |p| {
                !matches!(p["state"].as_str(), Some("contact" | "separated"))
                    || warned(p)
                    || p.get("error").is_some()
            });
            if v["group_count"] == 1 {
                omit(v, "groups");
            }
        }
        Some("acceptance") => {
            checks(v);
            if let Some(rows) = v["results"].as_array_mut() {
                for row in rows.iter_mut().filter(|r| r["type"] == "keepout") {
                    clearance_pairs(&mut row["evidence"]);
                }
            }
        }
        Some("reach" | "compare") => clearances(v),
        Some("trial" | "study") => {
            let key = if v["mode"] == "study" {
                "cases"
            } else {
                "candidates"
            };
            if let Some(rows) = v.get_mut(key).and_then(Value::as_array_mut) {
                let (mut count, mut passed) = (0, 0);
                for row in rows {
                    compact_sources(row);
                    checks(row);
                    if let Some(i) = row.get_mut("interference") {
                        interference(i, "pairs");
                    }
                    filter(row, "measurements", |r| r["status"] != "measured");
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
                if v["receipt"].is_string() {
                    // Summarize only actual completed scans, not requested or theoretical coverage.
                    if v["interference_requested"] == true {
                        let (mut complete, mut pairs, mut pruned, mut exact) = (0, 0, 0, 0);
                        for r in v[key].as_array().unwrap() {
                            let scan = &r["interference"];
                            if scan["complete"] == true
                                && let (Some(n), Some(a), Some(b)) = (
                                    scan["pair_count"].as_u64(),
                                    scan["excluded_by_bounds"].as_u64(),
                                    scan["candidate_count"].as_u64(),
                                )
                            {
                                complete += 1;
                                pairs += n;
                                pruned += a;
                                exact += b;
                            }
                        }
                        v["completed_scans"] = json!({"cases":complete,"pair_count":pairs,"excluded_by_bounds":pruned,"candidate_count":exact});
                    }
                    // Only the durable full receipt permits hiding routine passing poses.
                    filter(v, key, |r| {
                        r["status"] != "pass"
                            || warned(r)
                            || table_len(&r["interference"]["pairs"]) != 0
                            || r["interference"]["complete"] == false
                    });
                }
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
                filter(e, "candidates", |r| {
                    r["matches"] != true || r["material"].get("primary_error").is_some()
                });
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
        if v["mode"] == "study" {
            v["exchange_count"] = json!(n);
            v["exchange_passed"] = json!(passed);
        } else {
            v["check_count"] = json!(n);
            v["passed"] = json!(passed);
        }
        if v["receipt"].is_string()
            && let Some(files) = v["exchange_checks"].as_array_mut()
        {
            for f in files.iter_mut().filter(|f| {
                f["published"] == true
                    && f["verified"] == true
                    && f.get("member_warnings").is_none()
                    && !warned(f)
                    && f.get("error").is_none()
            }) {
                if let Some(m) = f.as_object_mut() {
                    m.retain(|k, _| {
                        matches!(
                            k.as_str(),
                            "case"
                                | "path"
                                | "published"
                                | "verified"
                                | "verification_scope"
                                | "status"
                                | "solids"
                        )
                    });
                }
            }
        }
    }
    v["issues_only"] = json!(true);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fit_projection_never_hides_uncertain_or_failed_edges() {
        let mut v = json!({"mode":"fit","resolved":false,"pairs":[{"state":"contact"},
            {"state":"uncertain"},{"state":"separated","error":"unreliable"},{"state":"unknown"},
            {"state":"contact","warnings":["check tool"]} ]});
        let retained = v["pairs"].as_array().unwrap()[1..].to_vec();
        project(&mut v);
        assert_eq!(v["pairs"], json!(retained));
        assert_eq!(v["resolved"], false);
    }
    #[test]
    fn compact_identical_events_but_not_different_features_or_parts() {
        let a = json!({"definition":"p","feature_index":1,"line":3,"operation":"add","kernel_message":"same"});
        let mut b = a.clone();
        b["feature_index"] = json!(2);
        let mut v = json!({"valid":true,"validation":{"p":{"warning_sources":[a,b,a]},"q":{}}});
        project(&mut v);
        let rows = &v["validation"]["p"]["warning_sources"];
        assert_eq!(rows[0]["count"], 2);
        assert_eq!(rows[1], b);
        assert_eq!(v["omitted"]["validation"], 1);
        let mut trial =
            json!({"mode":"trial","candidates":[{"warning_sources":{"p":[a,a],"q":[b]}}]});
        project(&mut trial);
        assert_eq!(
            trial["candidates"][0]["warning_sources"]["p"][0]["count"],
            2
        );
        assert_eq!(trial["candidates"][0]["warning_sources"]["q"][0], b);
    }
}
