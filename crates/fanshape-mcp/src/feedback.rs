//! Text for clients that also receive structuredContent. Keep large graph and
//! evidence arrays out of the text without throwing away dimensions or units.
use serde_json::Value;
use std::collections::BTreeSet;

fn num(n: &Value) -> String {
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
pub(super) fn vector(v: &Value) -> String {
    let Some(values) = v.as_array() else {
        return num(v);
    };
    format!("[{}]", values.iter().map(num).collect::<Vec<_>>().join(","))
}
fn axis(v: &Value) -> String {
    match vector(v).as_str() {
        "[1,0,0]" => "X".into(),
        "[0,1,0]" => "Y".into(),
        "[0,0,1]" => "Z".into(),
        "[-1,0,0]" => "-X".into(),
        "[0,-1,0]" => "-Y".into(),
        "[0,0,-1]" => "-Z".into(),
        s => s.into(),
    }
}
fn recess(item: &Value) -> String {
    if !item["recess_diameter"].is_number() {
        return String::new();
    }
    let mut text = format!(
        " {} head=Ø{}×{}",
        item["termination"].as_str().unwrap_or_default(),
        num(&item["recess_diameter"]),
        num(&item["recess_depth"])
    );
    if item["angle_deg"].is_number() {
        text.push_str(&format!(" {}°", num(&item["angle_deg"])));
    }
    text
}
fn features(data: &Value, items: &[Value]) -> String {
    let counts = data["counts"]
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(_, n)| n.as_u64().unwrap_or(0) > 0)
        .map(|(k, n)| format!("{k}={n}"))
        .collect::<Vec<_>>()
        .join(" ");
    let mut lines = vec![format!(
        "features {}/{}  {counts}",
        data["count"], data["total"]
    )];
    let grouped: BTreeSet<_> = items
        .iter()
        .filter_map(|item| item["members"].as_array())
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    for item in items {
        if lines.len() > 8 {
            lines.push("… see structuredContent".into());
            break;
        }
        let name = item["kind"].as_str().unwrap_or_default();
        let d = num(&item["diameter"]);
        let dir = axis(&item["axis"]);
        match item["type"].as_str().unwrap_or_default() {
            "pattern" => {
                let spacing = if item["pcd"].is_number() {
                    format!("PCD={} step={}°", num(&item["pcd"]), num(&item["step_deg"]))
                } else {
                    format!("pitch={}", vector(&item["pitch"]))
                };
                lines.push(format!(
                    "{name} {} × Ø{d} {}{} axis={dir} {spacing}",
                    item["count"],
                    item["hole_kind"].as_str().unwrap_or_default(),
                    recess(item)
                ));
            }
            "hole" if !grouped.contains(item["id"].as_str().unwrap_or_default()) => {
                lines.push(format!(
                    "{name} Ø{d}{} axis={dir} start={} depth={}",
                    recess(item),
                    vector(&item["start"]),
                    num(&item["depth"])
                ))
            }
            "slot" => lines.push(format!(
                "{name} slot {}×{} {}{} axis={dir} start={} depth={}",
                num(&item["length"]),
                num(&item["width"]),
                item["termination"].as_str().unwrap_or_default(),
                if item["open_ends"] == 2 {
                    " open ends"
                } else {
                    ""
                },
                vector(&item["start"]),
                num(&item["depth"])
            )),
            "pocket" => lines.push(format!(
                "{name} pocket area={} axis={dir} start={} depth={}",
                num(&item["area"]),
                vector(&item["start"]),
                num(&item["depth"])
            )),
            "step" if name == "shoulder" => lines.push(format!(
                "shoulder Ø{}→Ø{} axis={dir} center={} h={}",
                num(&item["large_diameter"]),
                num(&item["small_diameter"]),
                vector(&item["center"]),
                num(&item["height"])
            )),
            "step" => lines.push(format!(
                "linear step span={} run={} axis={dir} h={}",
                num(&item["length"]),
                num(&item["run"]),
                num(&item["height"])
            )),
            "boss" => lines.push(format!(
                "boss Ø{d} axis={dir} base={} h={}",
                vector(&item["start"]),
                num(&item["height"])
            )),
            "plane" if items.iter().all(|f| f["type"] == "plane") => lines.push(format!(
                "face {} n={} origin={}",
                item["face"],
                axis(&item["datum"]["normal"]),
                vector(&item["datum"]["origin"])
            )),
            "cylinder" if items.iter().all(|f| f["type"] == "cylinder") => lines.push(format!(
                "{} {} r={} axis={dir} span={} {}",
                item["id"].as_str().unwrap_or_default(),
                item["side"].as_str().unwrap_or_default(),
                num(&item["radius"]),
                vector(&item["axial_range"]),
                item["classification"].as_str().unwrap_or_default()
            )),
            _ => (),
        }
    }
    lines.join("\n")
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

fn warnings(text: &mut String, data: &Value) {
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

pub(super) fn build(data: &Value) -> String {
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
            text.push_str(&format!(
                "\nfirst 8 of {} (see structuredContent):",
                parts.len()
            ));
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

pub(super) fn summary(data: &Value) -> String {
    let parts = data["parts"].as_object().expect("part summary");
    let mut text = format!("rev={} parts={}", data["revision"], parts.len());
    if data["lint"] == true {
        text.push_str(" deep check passed");
    }
    if parts.len() > 8 {
        text.push_str("; first 8 (use part to focus)");
    }
    for (name, item) in parts.iter().take(8) {
        text.push_str(&format!(
            "\n{name} size={} center={} mm volume={} mm³ area={} mm²",
            vector(&item["size"]),
            vector(&item["centroid"]),
            num(&item["volume"]),
            num(&item["area"])
        ));
    }
    if let Some(params) = data["params"].as_object().filter(|p| !p.is_empty()) {
        text.push_str("\nparams:");
        for (key, value) in params.iter().take(8) {
            text.push_str(&format!(" {key}={value}"));
        }
        if params.len() > 8 {
            text.push_str(" … see structuredContent");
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

fn sketch(data: &Value) -> Option<String> {
    let mut text = format!(
        "sketch {} {} dof={} ready={}",
        data["name"].as_str()?,
        data["status"].as_str()?,
        data["dof"],
        data["ready"]
    );
    if let Some(status) = data["projection"]["status"].as_str() {
        text.push_str(&format!(
            "\n{} via {}: {status}; definition mm, legacy world is not projected",
            data["projection"]["definition"].as_str()?,
            data["projection"]["instance"].as_str()?
        ));
        for (name, p) in data["points"].as_object()?.iter().take(8) {
            if p["solved_world"].is_array() {
                text.push_str(&format!(
                    "\n{name} definition={} solved_world={}",
                    vector(&p["definition"]),
                    vector(&p["solved_world"])
                ));
            }
        }
    }
    if let Some(groups) = data["rigid_groups"].as_array() {
        text.push_str(&format!(" rigid={}", groups.len()));
    }
    if let Some(err) = data.get("diagnostic") {
        let reason: String = err["reason"].as_str()?.chars().take(240).collect();
        text.push_str(&format!(
            "\n{} line {}: {reason}\n{}",
            err["code"].as_str()?,
            err["line"],
            err["suggestion"].as_str()?
        ));
    }
    if data["ready"] == false {
        text.push_str(
            "\nSee movable, equations and profile_error in structuredContent (topic=sketches).",
        );
    }
    let curves = data["curves"]
        .as_object()?
        .iter()
        .filter(|(_, v)| matches!(v["kind"].as_str(), Some("arc" | "ellipse" | "elliptic_arc")));
    for (i, (id, curve)) in curves.enumerate() {
        if i == 4 {
            text.push_str("\n… see structuredContent");
            break;
        }
        let sense = if curve["clockwise"] == true {
            "CW"
        } else {
            "CCW"
        };
        if curve["kind"] == "arc" {
            text.push_str(&format!(
                "\n{id} {sense} {}° r={} length={} mm",
                num(&curve["sweep_deg"]),
                num(&curve["radius"]),
                num(&curve["length"])
            ));
        } else {
            let reference = if curve["projected"] == true {
                " [projected]"
            } else {
                ""
            };
            text.push_str(&format!(
                "\n{id}{reference} semi-axes={}×{} mm angle={}°",
                num(&curve["major_radius"]),
                num(&curve["minor_radius"]),
                num(&curve["angle_deg"])
            ));
            if curve["kind"] == "elliptic_arc" {
                text.push_str(&format!(
                    " {sense} param={}°",
                    num(&curve["sweep_param_deg"])
                ));
            }
        }
    }
    Some(text)
}

pub(super) fn assembly(data: &Value) -> String {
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
pub(super) fn inspect(data: &Value) -> Option<String> {
    if data["mode"] == "export_check" {
        let scope = if data["format"] == "stl" {
            format!(
                "binary mesh only: triangles={}, degenerate={}, boundary={}, nonmanifold={}, conflicts={}, components={}",
                data["triangles"],
                data["degenerate_triangles"],
                data["boundary_edges"],
                data["nonmanifold_edges"],
                data["orientation_conflicts"],
                data["connected_components"]
            )
        } else {
            format!(
                "solids={}, source_match={} (null: not checked)",
                data["solids"], data["checks"]["source_match"]
            )
        };
        return Some(format!(
            "{} export check: {}. {}. {} See structuredContent for limits and evidence.",
            data["format"].as_str()?,
            data["status"].as_str()?,
            scope,
            data["reason"].as_str().unwrap_or_default()
        ));
    }
    if data["mode"] == "reach" {
        let mut text = format!(
            "{} discrete poses, {} failed pairs, {} unresolved ({} unchecked); min measured gap={} mm. Not continuous proof.",
            data["frames"].as_array()?.len(),
            data["failed"],
            data["unresolved"],
            data["unchecked"],
            data["min_measured_clearance"]
        );
        if let Some(index) = data["first_issue"]["index"].as_u64() {
            let p = &data["first_issue"]["pair"];
            text.push_str(&format!(
                "\nFirst issue at {index}: {} / {}: {}. See structuredContent for ranges and witnesses.",
                p["a"].as_str()?, p["b"].as_str()?, p["state"].as_str()?
            ));
        }
        return Some(text);
    }
    if data["mode"] == "path" {
        return Some(format!(
            "{} mm, {} segments, {}min bend radius={} mm (null: straight). Required radius={} (null: not checked); failures {}, unresolved {}. Neighbor pairs: {} requested, {} failed, {} unresolved. See structuredContent for discrete design frames, not measured sections.",
            data["length"],
            data["segments"].as_array()?.len(),
            if data.get("radius_evidence").is_some() {
                "sampled "
            } else {
                ""
            },
            data["min_radius"],
            data["required_min_radius"],
            data["failed_segments"],
            data["unresolved_segments"],
            data["pairs"].as_array()?.len(),
            data["failed_pairs"],
            data["unresolved_pairs"]
        ));
    }
    if data["mode"] == "reference" {
        let mut text = format!(
            "{} reference: {} occurrences, aggregate not verified; sha256={}",
            data["asset"]["format"].as_str()?,
            data["total"],
            data["asset"]["sha256"].as_str()?
        );
        for item in data["members"].as_array()?.iter().take(8) {
            text.push_str(&format!(
                "\n{} {}: {}",
                item["member"],
                item["kind"].as_str().unwrap_or("unknown"),
                item["status"].as_str()?
            ));
        }
        if let Some(offset) = data["next_offset"].as_u64() {
            text.push_str(&format!("\nnext offset={offset}"));
        }
        text.push_str("\nUse query.member (reference numbering); see structuredContent for details and errors.");
        return Some(text);
    }
    if data["mode"] == "compare" {
        let pairs = data["pairs"].as_array()?;
        let failed = pairs
            .iter()
            .filter(|p| p["meets_clearance"] == false)
            .count();
        let mut text = format!(
            "{} fixed-pose pairs at {} mm clearance: {failed} failed, {} unresolved",
            pairs.len(),
            data["clearance"],
            data["unresolved"]
        );
        for pair in pairs.iter().take(6) {
            text.push_str(&format!(
                "\n{} / {}: {}",
                pair["a"].as_str()?,
                pair["b"].as_str()?,
                pair["state"].as_str()?
            ));
            if let Some(d) = pair["distance"].as_f64() {
                text.push_str(&format!(" {d} mm"));
            }
        }
        text.push_str("\nSee structuredContent for witnesses, uncertainty and all selected pairs.");
        return Some(text);
    }
    if data["schema"] == "fanshape.interfaces.v1" {
        let entries = data["entries"].as_array()?;
        let mut text = format!(
            "interfaces {}: {} of {} definition-space candidates, not world coordinates; verify intent before using a source rule",
            data["definition"].as_str()?,
            entries.len(),
            data["total"]
        );
        if data["mode"] == "compact" {
            text.push_str("; see structuredContent for forge_script");
            for entry in entries.iter().take(8) {
                let datum = &entry["datum"];
                let radius = if entry["kind"] == "cylindrical_axis" {
                    format!(" r={}", num(&entry["evidence"]["radius_mm"]))
                } else {
                    String::new()
                };
                text.push_str(&format!(
                    "\n{}{} origin={} mm dir={} broad={} rule={}",
                    entry["kind"].as_str()?,
                    radius,
                    vector(&datum["origin"]),
                    axis(&datum["normal"]),
                    entry["resolution"]["count"],
                    entry["forge_script"].is_string()
                ));
            }
            return Some(text);
        }
        for entry in entries.iter().take(8) {
            text.push_str(&format!(
                "\n{}: {}",
                entry["kind"].as_str()?,
                entry["forge_script"]
                    .as_str()
                    .unwrap_or("no unique rule; refine criteria")
            ));
        }
        return Some(text);
    }
    if data["schema"] == "fanshape.datums.v1" {
        let entries = data["entries"].as_object()?;
        let mut text = format!(
            "datums {} of {} (mm); world_frame uses solved poses only for compatible local owners",
            entries.len(),
            data["total"]
        );
        for (n, v) in entries.iter().take(8) {
            text.push_str(&format!(
                "\n{n} {} owner={} origin={}",
                v["space"].as_str()?,
                v["owner"].as_str().unwrap_or("-"),
                vector(&v["frame"]["origin"])
            ));
            if let Some(basis) = v["binding"]["basis"].as_str() {
                text.push_str(&format!(" {} {basis}", v["operation"].as_str()?));
            }
            if v["world_frame"].is_object() {
                text.push_str(&format!(" world={}", vector(&v["world_frame"]["origin"])));
            }
            if let Some(status) = v["projection"]["status"].as_str() {
                text.push_str(&format!(" {status}"));
            }
        }
        return Some(text);
    }
    if data["schema"] == "fanshape.dependencies.v1" {
        let edges = data["edges"].as_array()?;
        let mut text = format!(
            "dependencies {}: {} of {} direct edges",
            data["name"].as_str()?,
            edges.len(),
            data["total"]
        );
        for e in edges.iter().take(8) {
            text.push_str(&format!(
                "\n{} {} {} {} line={}",
                e["from"].as_str()?,
                e["kind"].as_str()?,
                e["to"].as_str()?,
                e["path"].as_str()?,
                e["line"]
            ));
        }
        return Some(text);
    }
    if data["schema"] == "fanshape.scene.v1" {
        let objects = data["objects"].as_object()?;
        let relationships = data["relationships"].as_array()?;
        let mut text = format!(
            "scene {} objects, {} relationships; world mm, right-handed Z-up",
            objects.len(),
            relationships.len()
        );
        for (name, object) in objects.iter().take(8) {
            let candidates = object["semantic_anchors"].as_array()?;
            let ambiguous = candidates
                .iter()
                .filter(|c| c["resolution"]["status"] == "ambiguous")
                .count();
            text.push_str(&format!(
                "\n{name}: {} at={} mm Z={} {} candidates, {} ambiguous",
                object["kind"].as_str()?,
                vector(&object["frame"]["origin"]),
                axis(&object["frame"]["normal"]),
                candidates.len(),
                ambiguous
            ));
        }
        if let Some(datums) = data["source_datums"]["entries"]
            .as_object()
            .filter(|d| !d.is_empty())
        {
            text.push_str(&format!("\n{} source datums: check space/owner before reuse; consumer-space defaults are not inferred world poses. Inspect datums with instance for solved projections. datum_align is not a dynamic constraint.", datums.len()));
        }
        text.push_str("\nUse structuredContent semantic_anchors selectors with inspect part; re-resolve after edits. Candidates do not certify mounting or fit intent.");
        return Some(text);
    }
    if let Some(text) = measurement(data) {
        return Some(text);
    }
    if let Some(frames) = data["frames"].as_array() {
        let counts = data["counts"]
            .as_object()?
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join(" ");
        let mut text = format!(
            "motion {} discrete samples / {}s, {} pairs: {counts}",
            frames.len(),
            num(&data["duration"]),
            data["pairs"].as_array()?.len()
        );
        if data["pairs"].as_array()?.is_empty() {
            text.push_str("; interference unchecked (supply pairs)");
        }
        if let Some(index) = data["first_issue"]["index"].as_u64() {
            let frame = &frames[index as usize];
            text.push_str(&format!(
                "\nfirst {} #{} t={}s values={}",
                frame["state"].as_str()?,
                index,
                num(&frame["time"]),
                vector(&frame["values"])
            ));
            if let Some(code) = frame["error"]["code"].as_str() {
                text.push_str(&format!(" {code}"));
            }
            if let Some(pair) = frame["interference"]
                .as_array()
                .and_then(|items| items.iter().find(|p| p["state"] == frame["state"]))
            {
                text.push_str(&format!(
                    " {} / {}",
                    pair["a"].as_str()?,
                    pair["b"].as_str()?
                ));
            }
        }
        return Some(text);
    }
    if let Some(instances) = data["instances"].as_object() {
        let mut text = assembly(data);
        for (name, i) in instances.iter().take(8) {
            let pose = &i["pose"];
            let color = serde_json::from_value::<[u8; 3]>(i["color_rgb"].clone())
                .map(|[r, g, b]| format!(" #{r:02X}{g:02X}{b:02X}"))
                .unwrap_or_default();
            text.push_str(&format!(
                "\n{name}: {}{}{color} at={} mm X={} Z={}",
                i["definition"].as_str()?,
                if i["grounded"] == true { " fixed" } else { "" },
                vector(&pose["origin"]),
                axis(&pose["u"]),
                axis(&pose["normal"])
            ));
        }
        if let Some(mates) = data["mates"].as_object() {
            for (name, coords) in mates
                .iter()
                .filter_map(|(name, m)| Some((name, m["joint"]["coordinates"].as_object()?)))
                .take(8)
            {
                text.push_str(&format!("\n{name}:"));
                for (key, c) in coords {
                    text.push_str(&format!(
                        " {key}={}{}",
                        num(&c["value"]),
                        c["unit"].as_str()?
                    ));
                    if c["limit"].is_array() {
                        text.push_str(&vector(&c["limit"]));
                    }
                }
            }
        }
        if data["mates"]
            .as_object()?
            .values()
            .any(|m| m["joint"].is_object())
        {
            text.push_str(
                "\nUse kind=motion with drives and pairs for discrete checks (topic=motion).",
            );
        }
        if instances.len() > 8 {
            text.push_str("\n… use part to focus");
        }
        return Some(text);
    }
    if data["equations"].is_array() {
        return sketch(data);
    }
    let target = if let Some(part) = data["part"].as_str() {
        format!("part {part}")
    } else if let Some(i) = data["members"][0]["member"].as_u64() {
        format!("solid {i}")
    } else {
        format!("rev={}", data["revision"])
    };
    let body = if let Some(groups) = data["hole_systems"].as_array() {
        let mut text = format!(
            "structure {}: {} axes, {} holes in {} systems, {} repetitions, {} symmetries; wall {}{}",
            data["mode"].as_str()?,
            data["coaxial_count"],
            data["hole_count"],
            groups.len(),
            data["repetitions"].as_array()?.len(),
            data["symmetries"].as_array()?.len(),
            data["thickness"]["status"].as_str()?,
            if data["partial"] == true {
                "; partial"
            } else {
                ""
            }
        );
        for family in groups
            .iter()
            .filter_map(|g| g["families"].as_array())
            .flatten()
            .take(4)
        {
            text.push_str(&format!(
                "\n{} × Ø{} {}",
                family["count"],
                num(&family["diameter"]),
                family["hole_kind"].as_str()?
            ));
            if let Some(p) = family["patterns"].as_array()?.first() {
                text.push_str(&format!("; {} {}", p["count"], p["kind"].as_str()?));
                if p["pcd"].is_number() {
                    text.push_str(&format!(" PCD={}", num(&p["pcd"])));
                }
            }
        }
        text.push_str(
            "\nCheck limitations in structuredContent; candidates are not verified fits. Use kind=relations with detail=true for evidence.",
        );
        text
    } else if let Some(rows) = data["relations"].as_array() {
        let mut text = format!("relations {}/{}", data["count"], data["total"]);
        if data["partial"] == true {
            text.push_str("; partial");
        }
        for row in rows.iter().take(6) {
            text.push_str(&format!(
                "\n{} {} {}",
                row["id"].as_str()?,
                row["kind"].as_str().unwrap_or("sample"),
                row["status"].as_str()?
            ));
            if let Some(solid) = row["solid_check"].as_str() {
                text.push_str(&format!("; solid {solid}"));
            }
        }
        text
    } else if data["samples"].is_array() {
        format!(
            "local wall: {} verified, {} uncertain; sampled range {}–{} mm (not global)",
            data["valid"],
            data["failed"],
            num(&data["min_sampled"]),
            num(&data["max_sampled"])
        )
    } else if data["type"] == "thickness" {
        if data["status"] == "verified" {
            format!(
                "wall {} → {}: {} mm",
                data["face"],
                data["exit_face"],
                num(&data["thickness"])
            )
        } else {
            format!("wall uncertain: {}", data["reason"].as_str()?)
        }
    } else if let Some(items) = data["features"].as_array() {
        features(data, items)
    } else if let Some(rows) = data["adjacency"].as_array() {
        let mut text = format!(
            "adjacency {}/{} faces, {} edges",
            data["count"],
            data["total"],
            data["edges"].as_array()?.len()
        );
        for row in rows.iter().take(5) {
            let neighbors = row["neighbors"].as_array()?;
            let first = neighbors
                .iter()
                .take(8)
                .map(|n| n["face"].to_string())
                .collect::<Vec<_>>()
                .join(",");
            text.push_str(&format!(
                "\nface {} {} → [{}{}]",
                row["id"],
                row["kind"].as_str()?,
                first,
                if neighbors.len() > 8 { ",…" } else { "" }
            ));
        }
        text
    } else if let Some(items) = data["faces"]
        .as_array()
        .or_else(|| data["edges"].as_array())
    {
        if items.len() <= 4 {
            let faces = data["faces"].is_array();
            let label = if faces { "faces" } else { "edges" };
            let mut text = format!("{target}: {} {label}", items.len());
            for item in items {
                text.push_str(&format!("\n{} {}", item["id"], item["kind"].as_str()?));
                if faces {
                    text.push_str(&format!(
                        " area={} mm² centroid={} mm wires={}",
                        num(&item["area"]),
                        vector(&item["centroid"]),
                        item["wires"]
                    ));
                } else {
                    text.push_str(&format!(
                        " length={} mm center={} mm",
                        num(&item["length"]),
                        vector(&item["center"])
                    ));
                }
                if item["radius"].as_f64().is_some_and(|r| r > 0.) {
                    text.push_str(&format!(" r={} mm", num(&item["radius"])));
                }
                if item["major_radius"].is_number() {
                    text.push_str(&format!(
                        " semi-axes={}×{} mm",
                        num(&item["major_radius"]),
                        num(&item["minor_radius"])
                    ));
                }
                text.push_str(&format!(" axis={}", axis(&item["axis"])));
            }
            text.push_str(
                "\nUse topic=selectors for semantic selection; IDs are local to this geometry.",
            );
            return Some(text);
        }
        let ids = items
            .iter()
            .take(8)
            .map(|f| f["id"].to_string())
            .collect::<Vec<_>>()
            .join(",");
        return Some(format!(
            "{target}: {} {} (first IDs: {ids}); see structuredContent",
            items.len(),
            if data["faces"].is_array() {
                "faces"
            } else {
                "edges"
            }
        ));
    } else {
        let members = data["members"].as_array()?;
        let mut text = format!(
            "{} {} solids; sha256={}",
            data["asset"]["format"].as_str()?,
            data["asset"]["solids"],
            data["asset"]["sha256"].as_str()?
        );
        for m in members.iter().take(6) {
            text.push_str(&format!(
                "\nsolid {} size={} mm",
                m["member"],
                vector(&m["summary"]["size"])
            ));
        }
        text.push_str(
            "\nUse a 1-based member and kind=structure for layout or kind=features for dimensions.",
        );
        return Some(text);
    };
    let mut text = format!("{target} size={} mm\n{body}", vector(&data["size"]));
    if let Some(next) = data["next_offset"].as_u64() {
        text.push_str(&format!("\nnext offset={next}"));
    }
    Some(text)
}
