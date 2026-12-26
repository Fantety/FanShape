//! Read-only text projections shared by the two adapters. Keep transport
//! envelopes, recovery policy and discovery out of this module.
use serde_json::Value;

pub fn num(n: &Value) -> String {
    let Some(x) = n.as_f64() else {
        return "?".into();
    };
    if x.abs() < 0.0000005 {
        return "0".into();
    }
    format!("{x:.6}")
        .trim_end_matches('0')
        .trim_end_matches('.')
        .into()
}
pub fn vector(v: &Value) -> String {
    let Some(values) = v.as_array() else {
        return num(v);
    };
    format!("[{}]", values.iter().map(num).collect::<Vec<_>>().join(","))
}
pub fn datum_warnings(data: &Value) -> String {
    let Some(warnings) = data["datum_warnings"].as_array() else {
        return String::new();
    };
    let mut text = String::new();
    for w in warnings.iter().take(6) {
        text.push_str(&format!(
            "\nwarning {} {} at {}.{} line={} actual={} expected={}",
            w["code"].as_str().unwrap_or_default(),
            w["datum"].as_str().unwrap_or("inline"),
            w["consumer"].as_str().unwrap_or_default(),
            w["path"].as_str().unwrap_or_default(),
            w["consumer_line"],
            w["actual"],
            w["expected"]
        ));
    }
    if warnings.len() > 6 {
        text.push_str(&format!(
            "\n{} datum warnings; see datum_warnings for details",
            warnings.len()
        ));
    }
    text
}

pub fn warnings(text: &mut String, data: &Value) {
    if let Some(reports) = data["validation"].as_object() {
        for (part, report) in reports {
            if let Some(warnings) = report["warnings"].as_array() {
                for warning in warnings.iter().filter_map(Value::as_str) {
                    text.push_str(&format!("\nwarning [{part}] {warning}"));
                }
            }
        }
    }
}

pub fn build(data: &Value, details: &str) -> String {
    let mut text = format!("OK rev={} valid={}", data["revision"], data["valid"]);
    let patch = data.get("base_revision").is_some();
    if patch {
        for key in ["edited", "added", "unplaced"] {
            if let Some(names) = data[key].as_array().filter(|n| !n.is_empty()) {
                text.push_str(&format!(
                    "\n{key}: {}",
                    names
                        .iter()
                        .filter_map(Value::as_str)
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
            }
        }
        let rebuilt = data["truncated"]["rebuilt"]["total"]
            .as_u64()
            .unwrap_or_else(|| data["rebuilt"].as_array().map_or(0, Vec::len) as u64);
        text.push_str(&format!(
            "\nrebuilt: {rebuilt} definitions; unchanged: {} visible",
            data["unchanged"]
        ));
        if let Some(a) = data.get("assembly") {
            text.push_str(&format!("\n{}", assembly(a)));
        }
        if let Some(t) = data.get("truncated") {
            text.push_str(&format!(
                "\ntruncated: {t} {}",
                data["more"].as_str().unwrap_or_default()
            ));
        }
        if let Some(w) = data.get("warnings") {
            text.push_str(&format!("\nwarnings: {w}"));
        }
    } else if let Some(changes) = data["changed"].as_object() {
        text.push_str(" delta (changed parts/instances only; inspect {} for all)");
        if changes.is_empty() && data["parts"].as_object().is_some_and(|p| p.is_empty()) {
            text.push_str("; no parameter or geometry changes reported");
        }
        for (param, pair) in changes {
            text.push_str(&format!("\n~ {param}: {} -> {}", pair[0], pair[1]));
        }
    } else {
        text.push_str(" full build");
    }
    if !patch && let Some(a) = data.get("assembly") {
        text.push_str(&format!(
            "\n{} rebuilt={} changed={}\nInspect kind=assembly for poses/joints; interference for pairs.",
            assembly(a), data["rebuilt"].as_array().map_or(0, Vec::len),
            a["changed_instances"].as_array().map_or(0, Vec::len)
        ));
    }
    if let Some(parts) = data["parts"].as_object() {
        if parts.len() > 8 {
            text.push_str(&format!("\nfirst 8 of {} (see {details}):", parts.len()));
        }
        for (name, part) in parts.iter().take(8) {
            let volume = part["volume"].as_f64().unwrap_or_default();
            text.push_str(&format!(
                "\n{name} {} mm {volume:.6} mm³",
                vector(&part["size"])
            ));
            if let Some(fits) = data["validation"][name]["fits"].as_array() {
                let max = fits
                    .iter()
                    .filter_map(|f| f["max_sample_error"].as_f64())
                    .fold(0_f64, f64::max);
                text.push_str(&format!(
                    "; {} spline fit(s), max sampled error {max:.3e} mm",
                    fits.len()
                ));
            }
            if data.get("assembly").is_some() && part["centroid"].is_array() {
                text.push_str(&format!(" center={} mm", vector(&part["centroid"])));
            }
            if let Some(change) = part["change"].as_str() {
                text.push_str(&format!(" {change} at={}", vector(&part["pose"]["origin"])));
            }
            if let Some(prev) = part["previous_volume"].as_f64() {
                let percent = (volume / prev - 1.) * 100.;
                if percent.abs() >= 0.005 {
                    text.push_str(&format!(" ({percent:+.2}%)"));
                }
            }
        }
    }
    warnings(&mut text, data);
    text
}

/// Human-readable CLI and MCP measurements. Keep tiny nonzero clearances and
/// overlap volumes distinct from zero, even below the usual display precision.
pub fn measurement(data: &Value) -> Option<String> {
    if let Some(distance) = data["distance"].as_f64() {
        if let Some(state) = data["state"].as_str() {
            return Some(format!(
                "{} / {}: {state} (fixed pose), distance={distance} mm, common volume={} mm³, volume error={} mm³",
                data["a"].as_str()?,
                data["b"].as_str()?,
                data["common_volume"].as_f64()?,
                data["volume_error"].as_f64()?
            ));
        }
        let mut text = format!("distance={distance} mm");
        if distance == 0. {
            text.push_str("; use kind=interference to distinguish contact from overlap");
        }
        return Some(text);
    }
    let edges = data["edges"].as_u64()?;
    let length = data["length"].as_f64()?;
    let mut text = format!("section: {edges} edges, total length={length} mm");
    if let Some(member) = data["members"][0]["member"].as_u64() {
        text.push_str(&format!(" (external member {member})"));
    }
    Some(text)
}

pub fn assembly(data: &Value) -> String {
    let n = data["instances"].as_object().map_or_else(
        || data["instances"].as_u64().unwrap_or(0) as usize,
        |v| v.len(),
    );
    let mut text = format!(
        "assembly {n} instances DOF={} drift={}",
        data["dof"], data["drift_dof"]
    );
    if let Some(ids) = data["redundant"].as_array().filter(|ids| !ids.is_empty()) {
        text.push_str(&format!(
            " redundant={} ({})",
            ids.len(),
            ids.iter()
                .take(4)
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(",")
        ));
    }
    text
}
pub fn source(data: &Value) -> String {
    let next = data
        .get("next_offset")
        .map(|n| format!(" truncated; next offset={n}"))
        .unwrap_or_default();
    format!(
        "rev={} line={} offset={}{}\n{}",
        data["revision"],
        data["line"],
        data["offset"],
        next,
        data["source"].as_str().unwrap_or_default()
    )
}

pub fn append_status(text: &mut String, data: &Value) {
    for key in ["bundle", "cache"] {
        if let Some(info) = data.get(key) {
            text.push_str(&format!("\n{key} {info}"));
        }
    }
    text.push_str(&datum_warnings(data));
    if let Some(paths) = data.get("exports") {
        text.push_str(&format!("\nexports {paths}"));
    }
    if let Some(paths) = data.get("stale") {
        text.push_str(&format!("\nstale (not current): {paths}"));
    }
}
