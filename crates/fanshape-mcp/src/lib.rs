//! MCP stdio, protocol 2025-11-25. One transactional design per connection.
use base64::{Engine as _, engine::general_purpose::STANDARD};
use fanshape_core::session::{Backend, Session};
use serde_json::{Value, json};
mod feedback;
pub use feedback::{datum_warnings, measurement};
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
    tool("eval","Build parts/assemblies: full ForgeScript code OR .iforge file. set alone edits params; out exports. mm/deg, Z up. Help: inspect topic=core.",json!({"code":string,"file":string,"set":{"type":"object","minProperties":1,"additionalProperties":{"type":"number"}},"out":paths,"view":view,"size":size,"part":string}),&[]),
    tool("inspect","Read-only summary, lint or query.kind: scene|datums|dependencies|interfaces|structure|relations|thickness|features|adjacency|faces|edges|section|distance|interference|assembly|motion|sketch. Active or STEP/STP/BREP (member 1-based). topic alone: core=index, inspection=queries. Data: structuredContent.",json!({"file":string,"sha256":{"type":"string","pattern":"^[a-fA-F0-9]{64}$"},"member":{"type":"integer","minimum":1,"maximum":256},"part":string,"lint":{"type":"boolean"},"query":{"type":"object"},"topic":string}),&[]),
    tool("tx","Session checkpoint/rollback require tag; undo/reset omit tag.",json!({"action":{"enum":["checkpoint","rollback","undo","reset"]},"tag":string}),&["action"]),
    tool("export","Save full .iforge; exact STEP/BREP, STL mesh or inline PNG for all or one part/instance.",json!({"paths":paths,"part":string,"view":view,"size":size}),&["paths"])
    ]})
}
// Keep full precision in structuredContent. Only the agent-facing text is rounded.
fn feedback(name: &str, data: &Value) -> String {
    if let Some(spec) = data["spec"].as_str() {
        return spec.to_owned();
    }
    let rev = &data["revision"];
    let mut text = if let Some(e) = data.get("error") {
        let state = if data["state_changed"] == true {
            "committed"
        } else {
            "unchanged"
        };
        let mut text = format!(
            "{} rev={rev} {state}",
            e["code"].as_str().unwrap_or("ERROR")
        );
        if let Some(line) = e["line"].as_u64().filter(|n| *n > 0) {
            text.push_str(&format!(" line={line}"));
        }
        if let Some(feature) = e["feature"].as_str().filter(|f| !f.is_empty()) {
            text.push_str(&format!(" {feature}"));
        }
        text.push_str(&format!(
            "\n{}\n{}",
            e["reason"].as_str().unwrap_or_default(),
            e["suggestion"].as_str().unwrap_or_default()
        ));
        if let Some(failures) = data["failures"].as_array() {
            for f in failures {
                text.push_str(&format!(
                    "\nfailed {}: {}",
                    f["path"],
                    f["error"]["reason"].as_str().unwrap_or_default()
                ));
            }
            text.push_str(
                "\nAfter fixing the cause, retry only failed paths with export in this session.",
            );
        }
        if let Some(mates) = e["assembly"].get("mates") {
            text.push_str(&format!("\nmates: {mates}"));
        }
        if let Some(selection) = e.get("selection") {
            text.push_str(&format!("\ncandidates: {}", selection["candidates"]));
        }
        text
    } else {
        match name {
            "inspect" if data["parts"].is_object() => feedback::summary(data),
            "inspect" => feedback::inspect(data).unwrap_or_else(|| data.to_string()),
            "eval" => feedback::build(data),
            "tx" if data["checkpoint"].is_string() => {
                format!("rev={rev} checkpoint {} (session only)", data["checkpoint"])
            }
            "tx" if data["action"] == "reset" => format!(
                "rev={rev} reset: design, history, checkpoints and output tracking cleared; files unchanged"
            ),
            "tx" => format!(
                "rev={rev} {} active={}",
                data["action"].as_str().unwrap_or_default(),
                data["active"]
            ),
            "export" => format!("OK rev={rev}"),
            _ => return data.to_string(),
        }
    };
    text.push_str(&datum_warnings(data));
    if let Some(paths) = data.get("exports") {
        text.push_str(&format!("\nexports {paths}"));
    }
    if let Some(paths) = data.get("stale") {
        text.push_str(&format!("\nstale (not current): {paths}"));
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
            json!({"protocolVersion":version,"capabilities":{"tools":{}},"serverInfo":{"name":"fanshape","version":env!("CARGO_PKG_VERSION")}})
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
