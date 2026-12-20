//! MCP stdio, protocol 2025-11-25. One transactional design per connection.
use base64::{Engine as _, engine::general_purpose::STANDARD};
use induforge_core::session::{Backend, Session};
use serde_json::{Value, json};
mod feedback;
use std::{
    fs,
    io::{self, BufRead, Write},
};
fn tools() -> Value {
    let string = json!({"type":"string"});
    let paths = json!({"type":"array","items":string,"minItems":1,"maxItems":16});
    let view = json!({"enum":["quad","front","back","left","right","top","iso"]});
    let size = json!({"type":"integer","minimum":128,"maximum":2048});
    let tool = |name: &str, description: &str, properties: Value, required: &[&str]| json!({"name":name,"description":description,"inputSchema":{"type":"object","properties":properties,"required":required,"additionalProperties":false}});
    json!({"tools":[
    tool("eval","Build full code/file or edit via set. Optional out exports on success. mm, degrees, Z up. param t=6; part p=box(80,60,t) | hole(d=8). For syntax and topics inspect topic=core.",json!({"code":string,"file":string,"set":{"type":"object","minProperties":1,"additionalProperties":{"type":"number"}},"out":paths,"view":view,"size":size,"part":string}),&[]),
    tool("inspect","Read-only summary, lint or query {kind:structure|relations|thickness|features|adjacency|faces|edges|section|distance|interference|assembly|motion|sketch}. Use part or external STEP/BREP file (member 1-based). Start with structure (compact); topic=structure or inspection for details. See structuredContent for full precision.",json!({"file":string,"sha256":{"type":"string","pattern":"^[a-fA-F0-9]{64}$"},"member":{"type":"integer","minimum":1,"maximum":256},"part":string,"lint":{"type":"boolean"},"query":{"type":"object"},"topic":string}),&[]),
    tool("tx","Named checkpoint or rollback, undo last revision, or reset session.",json!({"action":{"enum":["checkpoint","rollback","undo","reset"]},"tag":string}),&["action"]),
    tool("export","Save .iforge, exact STEP/BREP, STL or inline PNG. All parts unless part specified.",json!({"paths":paths,"part":string,"view":view,"size":size}),&["paths"])
    ]})
}
// Keep full precision in structuredContent. Only the agent-facing text is rounded.
fn feedback(name: &str, data: &Value) -> String {
    if let Some(e) = data.get("error") {
        let state = if data["state_changed"] == true {
            "committed"
        } else {
            "unchanged"
        };
        let mut text = format!(
            "{} rev={} {state} line={} {}\n{}\n{}",
            e["code"].as_str().unwrap_or("ERROR"),
            data["revision"],
            e["line"],
            e["feature"].as_str().unwrap_or_default(),
            e["reason"].as_str().unwrap_or_default(),
            e["suggestion"].as_str().unwrap_or_default()
        );
        if let Some(failures) = data.get("failures") {
            text.push_str(&format!("\n{failures}"));
        }
        if let Some(mates) = e["assembly"].get("mates") {
            text.push_str(&format!("\nmates: {mates}"));
        }
        if let Some(selection) = e.get("selection") {
            text.push_str(&format!("\ncandidates: {}", selection["candidates"]));
        }
        return text;
    }
    if let Some(spec) = data["spec"].as_str() {
        return spec.to_owned();
    }
    if name == "inspect"
        && let Some(text) = feedback::inspect(data)
    {
        return text;
    }
    if name != "eval" {
        return data.to_string();
    }
    let mut text = format!("OK rev={} valid=true", data["revision"]);
    if let Some(a) = data.get("assembly") {
        text.push_str(&format!(
            "\n{} rebuilt={} changed={}",
            feedback::assembly(a),
            data["rebuilt"].as_array().map_or(0, Vec::len),
            a["changed_instances"].as_array().map_or(0, Vec::len)
        ));
    }
    if let Some(changes) = data["changed"].as_object() {
        for (param, pair) in changes {
            text.push_str(&format!("\n~ {param}: {} -> {}", pair[0], pair[1]));
        }
    }
    if let Some(parts) = data["parts"].as_object() {
        let limit = if data.get("assembly").is_some() {
            8
        } else {
            parts.len()
        };
        if parts.len() > limit {
            text.push_str("\nfirst 8 instances:");
        }
        for (name, part) in parts.iter().take(limit) {
            let size = (0..3)
                .map(|i| {
                    let value = part["size"][i].as_f64().unwrap_or_default();
                    format!("{value:.6}")
                        .trim_end_matches('0')
                        .trim_end_matches('.')
                        .to_owned()
                })
                .collect::<Vec<_>>()
                .join(",");
            let volume = part["volume"].as_f64().unwrap_or_default();
            text.push_str(&format!("\n{name} [{size}] mm {volume:.6} mm³"));
            if data.get("assembly").is_some() && part["centroid"].is_array() {
                text.push_str(&format!(" center={}", feedback::vector(&part["centroid"])));
            }
            if let Some(prev) = part["previous_volume"].as_f64() {
                text.push_str(&format!(" ({:+.2}%)", (volume / prev - 1.) * 100.));
            }
        }
    }
    if let Some(reports) = data["validation"].as_object() {
        for (part, report) in reports {
            if let Some(warnings) = report["warnings"].as_array() {
                for warning in warnings.iter().filter_map(Value::as_str) {
                    text.push_str(&format!("\nwarning [{part}] {warning}"));
                }
            }
        }
    }
    for key in ["exports", "stale"] {
        if let Some(v) = data.get(key) {
            text.push_str(&format!("\n{key} {v}"));
        }
    }
    text
}
fn response<B: Backend>(session: &mut Session<B>, r: Value) -> Option<Value> {
    if r["jsonrpc"] != "2.0"
        || !r["method"].is_string()
        || r.get("id")
            .is_some_and(|v| !v.is_string() && !v.is_i64() && !v.is_u64())
    {
        return Some(
            json!({"jsonrpc":"2.0","id":null,"error":{"code":-32600,"message":"invalid request"}}),
        );
    }
    let id = r.get("id")?;
    let err = |code: i32, message: &str| {
        Some(json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}}))
    };
    let method = r["method"].as_str().unwrap_or_default();
    let p = &r["params"];
    let result = match method {
        "initialize" => {
            let version = p["protocolVersion"]
                .as_str()
                .filter(|v| matches!(*v, "2025-06-18" | "2025-03-26" | "2024-11-05"))
                .unwrap_or("2025-11-25");
            json!({"protocolVersion":version,"capabilities":{"tools":{}},"serverInfo":{"name":"induforge","version":env!("CARGO_PKG_VERSION")}})
        }
        "ping" => json!({}),
        "tools/list" => tools(),
        "tools/call" => {
            let name = p["name"].as_str().unwrap_or_default();
            if !matches!(name, "eval" | "inspect" | "tx" | "export") {
                return err(-32602, "unknown tool");
            }
            let data = session.call(name, p.get("arguments").cloned().unwrap_or(json!({})));
            let mut content = vec![json!({"type":"text","text":feedback(name,&data)})];
            if let Some(list) = data["exports"].as_array() {
                for path in list
                    .iter()
                    .filter_map(Value::as_str)
                    .filter(|p| p.to_ascii_lowercase().ends_with(".png"))
                {
                    if let Ok(bytes) = fs::read(path) {
                        content.push(json!({"type":"image","mimeType":"image/png","data":STANDARD.encode(bytes)}))
                    }
                }
            }
            json!({"content":content,"structuredContent":data,"isError":data.get("error").is_some()})
        }
        _ => return err(-32601, "method not found"),
    };
    Some(json!({"jsonrpc":"2.0","id":id,"result":result}))
}
pub fn run<B: Backend>(session: &mut Session<B>) -> io::Result<()> {
    let mut out = io::stdout().lock();
    let mut input = io::stdin().lock();
    // Account for escaped Unicode and framing around a 1 MiB source.
    const MAX_LINE: u64 = 8 * 1024 * 1024;
    let mut line = Vec::new();
    loop {
        line.clear();
        let n = std::io::Read::take(&mut input, MAX_LINE + 1).read_until(b'\n', &mut line)?;
        if n == 0 {
            break;
        }
        let reply = if n as u64 > MAX_LINE {
            if !line.ends_with(b"\n") {
                input.skip_until(b'\n')?;
            }
            Some(
                json!({"jsonrpc":"2.0","id":null,"error":{"code":-32600,"message":"request exceeds 8 MiB"}}),
            )
        } else {
            match serde_json::from_slice(&line) {
                Ok(r) => response(session, r),
                Err(_) => Some(
                    json!({"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"parse error"}}),
                ),
            }
        };
        if let Some(r) = reply {
            writeln!(out, "{r}")?;
            out.flush()?
        }
    }
    Ok(())
}
