//! MCP stdio, protocol 2025-11-25. One transactional design per connection.
use base64::{Engine as _, engine::general_purpose::STANDARD};
use fanshape_core::session::{Backend, Session};
use serde_json::{Value, json};
mod feedback;
use fanshape_core::session::text;
pub use fanshape_core::session::text::{datum_warnings, measurement};
use std::{
    fs,
    io::{self, BufRead, Write},
};
fn tools() -> Value {
    let string = json!({"type":"string"});
    let paths =
        json!({"type":"array","items":string,"minItems":1,"maxItems":16,"uniqueItems":true});
    let mut outputs = json!({
        "base_revision":{"type":"integer","minimum":0,"description":"Require this active revision."},
        "no_overwrite":{"type":"boolean","description":"Create new files only."},
        "selection":{"type":"array","items":string,"minItems":1,"maxItems":256},
        "bundle":string,
        "part":string,"profile":{"type":"boolean"},"view":string,"preview":{"type":"object"},
        "size":{"type":"integer","minimum":128,"maximum":2048}
    });
    let mut eval = outputs.clone();
    eval.as_object_mut().unwrap().extend(json!({
        "base_dir":string,"cache":string,"mode":string,"asset_updates":{"type":"object"},
        "code":string,"patch":string,
        "file":string,"set":{"type":"object","additionalProperties":{"type":"number"}},"out":paths
    }).as_object().unwrap().clone());
    outputs["paths"] = paths;
    let tool = |name: &str, description: &str, properties: Value, required: &[&str]| {
        let mut schema =
            json!({"type":"object","properties":properties,"additionalProperties":false});
        if !required.is_empty() {
            schema["required"] = json!(required);
        }
        json!({"name":name,"description":description,"inputSchema":schema})
    };
    let kinds = fanshape_core::Query::CATALOG
        .iter()
        .map(|s| s.kind)
        .collect::<Vec<_>>();
    let inspect = json!({
        "selection":outputs["selection"],"file":string,"sha256":string,"member":{"type":"integer","minimum":1,"maximum":256},
        "part":string,"lint":{"type":"boolean"},"topic":{"type":"string","description":"Use alone; core lists topics."},
        "query":{"type":"object","required":["kind"],"properties":{"kind":{"enum":kinds}},
            "description":"E.g. {\"kind\":\"interference\",\"a\":\"base\",\"b\":\"lid\"}. Keep file/member/sha256 outside query for external solids. See topic=inspection."}
    });
    json!({"tools":[
        tool("eval","Replace with ForgeScript code/file, edit via set or patch + base_revision. mm/deg Z up. See topic=parameters.",eval,&[]),
        tool("inspect","Read active design, external file or topic. Export compares summaries; optional material/interfaces (topic=export).",inspect,&[]),
        tool("tx","checkpoint/rollback: tag; undo/reset.",json!({"action":{"enum":["checkpoint","rollback","undo","reset"]},"tag":string}),&["action"]),
        tool("export","Save paths or new bundle. Retry failed outputs, not edits.",outputs,&[])
    ]})
}
// Keep full precision in structuredContent. Only the agent-facing text is rounded.
pub fn feedback(name: &str, data: &Value) -> String {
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
        if let Some(edit) = data.get("edit") {
            text.push_str(&format!("\nedit {edit}"));
        }
        if let Some(recovery) = data["recovery"].as_str() {
            text.push_str(&format!("\n{recovery}"));
        }
        if data.get("base_revision").is_some() && data["state_changed"] == true {
            text.push_str(&format!("\n{}", text::build(data, "structuredContent")));
        }
        if let Some(failures) = data["delivery_failures"].as_object() {
            for (stage, info) in failures {
                text.push_str(&format!(
                    "\nfailed {stage} {}: {}",
                    info["path"],
                    info["error"]["reason"].as_str().unwrap_or_default()
                ));
            }
            if failures.contains_key("bundle") {
                text.push_str("\nRetry the bundle with export to a new directory.");
            }
            if failures.contains_key("cache") {
                text.push_str("\nCache creation needs a separate exact eval from the saved design and a new directory; it creates a new revision.");
            }
        }
        if let Some(failures) = data["failures"].as_array() {
            for f in failures {
                text.push_str(&format!(
                    "\nfailed {}: {}",
                    f["path"],
                    f["error"]["reason"].as_str().unwrap_or_default()
                ));
            }
            if data.get("recovery").is_none() {
                text.push_str("\nAfter fixing the cause, retry only failed paths with export in this session.");
            }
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
            "inspect" if data["source"].is_string() && data["span"].is_array() => {
                text::source(data)
            }
            "inspect" if data["parts"].is_object() => feedback::summary(data),
            "inspect" => feedback::inspect(data).unwrap_or_else(|| data.to_string()),
            "eval" if data["mode"] == "layout" => format!(
                "Layout only (unverified); exact revision {rev} unchanged. Capabilities {} unavailable sources {}",
                data["capabilities"], data["unavailable_sources"]
            ),
            "eval" => text::build(data, "structuredContent"),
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
    text::append_status(&mut text, data);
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
            match fanshape_core::session::parse_json(&line) {
                Ok(r) => response(session, r),
                Err(e) if e.is_data() => Some(
                    json!({"jsonrpc":"2.0","id":null,"error":{"code":-32600,"message":e.to_string()}}),
                ),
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
