mod isolation;
use clap::{Parser, Subcommand};
use fanshape_core::session::Session;
use fanshape_lang::{Params, spec};
use isolation::Isolated;
use serde_json::{Value, json};
use std::{
    io::{self, Read},
    path::PathBuf,
    process::ExitCode,
};
#[derive(Parser, Debug)]
#[command(
    name = "fanshape",
    version,
    about = "Parametric B-Rep CAD for agents. Run `fanshape spec` for capabilities and syntax."
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}
#[derive(Subcommand, Debug)]
enum Command {
    /// Probe the isolated CAD kernel and verify STEP/BREP round trips.
    Doctor {
        /// Print a machine-readable runtime report.
        #[arg(long)]
        json: bool,
    },
    /// Discover capabilities or read a ForgeScript and inspection reference without a model.
    Spec {
        /// Topic from the core index, e.g. sketches, profiles, assembly, motion or inspection.
        #[arg(long, default_value = "core")]
        topic: String,
    },
    /// Build and validate a complete design; optionally change parameters and save outputs.
    Eval {
        /// UTF-8 .iforge source. Use - or omit for stdin unless using --code.
        source: Option<PathBuf>,
        /// Complete ForgeScript text instead of SOURCE, e.g. 'part p=box(80,50,8)'.
        #[arg(long)]
        code: Option<String>,
        /// Replace a param expression with NAME=NUMBER; repeat for multiple parameters.
        #[arg(long="set",value_parser=parse_set)]
        set: Vec<(String, f64)>,
        /// Write .iforge, .step/.stp, .brep, .stl or .png; repeat up to 16 including --save.
        #[arg(long = "out")]
        out: Vec<PathBuf>,
        /// Save full edited .iforge to a new path. CLI calls do not share a session.
        #[arg(long)]
        save: Option<PathBuf>,
        /// PNG view: quad, front, back, left, right, top or iso.
        #[arg(long, default_value = "quad")]
        view: String,
        /// PNG size in pixels (128..2048).
        #[arg(long, default_value_t = 1024)]
        size: usize,
        /// Export one part or instance; never restricts validation or .iforge source.
        #[arg(long)]
        part: Option<String>,
        /// Print full-precision JSON including validation, exports and any failures.
        #[arg(long)]
        json: bool,
    },
    /// Measure a design or inspect external STEP/BREP geometry read-only.
    Inspect {
        /// .iforge or .step/.stp/.brep. Omit only for file-to-file compare or reach.
        source: Option<PathBuf>,
        /// Strict mode only: select one external solid (1-based). Reference uses query.member.
        #[arg(long)]
        member: Option<u32>,
        /// Pin external file bytes to the previously returned asset.sha256.
        #[arg(long)]
        sha256: Option<String>,
        /// Focus a named .iforge part or assembly instance, not an external member.
        #[arg(long)]
        part: Option<String>,
        /// JSON object, e.g. '{"kind":"structure"}'. See spec --topic inspection for kinds.
        #[arg(long)]
        query: Option<String>,
        /// Print full-precision JSON including measurements and query evidence.
        #[arg(long)]
        json: bool,
    },
    /// Recheck topology, self-intersection and measurements against the built design.
    Lint {
        /// UTF-8 .iforge design to build and verify.
        source: PathBuf,
        /// Recheck a single named part or assembly instance.
        #[arg(long)]
        part: Option<String>,
        /// Print full-precision JSON including validation warnings and error estimates.
        #[arg(long)]
        json: bool,
    },
    /// Rebuild a saved design and write exact geometry, mesh, preview or a source copy.
    Export {
        /// UTF-8 .iforge design, not an external CAD file.
        source: PathBuf,
        /// Write .iforge, .step/.stp, .brep, .stl or .png. Repeat up to 16; parent must exist.
        #[arg(long = "out", required = true)]
        out: Vec<PathBuf>,
        /// Export one part or instance; .iforge always saves the whole design.
        #[arg(long)]
        part: Option<String>,
        /// PNG view: quad, front, back, left, right, top or iso.
        #[arg(long, default_value = "quad")]
        view: String,
        /// PNG size in pixels (128..2048).
        #[arg(long, default_value_t = 1024)]
        size: usize,
        /// Print JSON; check exports and failures separately if any output fails.
        #[arg(long)]
        json: bool,
    },
    /// Serve MCP over stdio: one live design per connection, with checkpoints and undo.
    Mcp,
    #[command(hide = true, name = "__worker")]
    Worker,
}
fn parse_set(s: &str) -> Result<(String, f64), String> {
    let (k, v) = s.split_once('=').ok_or("expected name=value")?;
    if k.is_empty() {
        return Err("empty parameter name".into());
    }
    let n: f64 = v.parse().map_err(|_| "expected a number")?;
    if !n.is_finite() {
        return Err("nonfinite parameter".into());
    }
    Ok((k.into(), n))
}
fn run(cmd: Command) -> Result<Option<(Value, bool)>, String> {
    let mut session = Session::new(Isolated::default());
    let (r, machine) = match cmd {
        Command::Worker => {
            isolation::worker().map_err(|e| e.to_string())?;
            return Ok(None);
        }
        Command::Mcp => {
            fanshape_mcp::run(&mut session).map_err(|e| e.to_string())?;
            return Ok(None);
        }
        Command::Doctor { json } => {
            use fanshape_core::session::{Backend, Request};
            let report = match Isolated::default()
                .request(Request::Probe)
                .and_then(|r| r.report())
            {
                Ok(mut probe) => {
                    probe["ok"] = json!(true);
                    probe["kernel"] = json!("OCCT 8.0.2");
                    let arch = match std::env::consts::ARCH {
                        "x86_64" => "x64",
                        "aarch64" => "arm64",
                        name => name,
                    };
                    probe["platform"] = json!(format!("{}-{arch}", std::env::consts::OS));
                    probe["isolated"] = json!(true);
                    probe
                }
                Err(e) => json!({"ok":false,"error":e}),
            };
            (report, json)
        }
        Command::Spec { topic } => {
            println!(
                "{}",
                spec(&topic).ok_or_else(|| format!(
                    "unknown spec topic: {topic}; run `fanshape spec` for the core index"
                ))?
            );
            return Ok(None);
        }
        Command::Eval {
            mut source,
            mut code,
            set,
            mut out,
            save,
            view,
            size,
            part,
            json,
        } => {
            if source.is_some() && code.is_some() {
                return Err("use either code or file".into());
            }
            if code.is_none()
                && source
                    .as_deref()
                    .is_none_or(|p| p == std::path::Path::new("-"))
            {
                let mut text = String::new();
                io::stdin()
                    .take(1048577)
                    .read_to_string(&mut text)
                    .map_err(|e| e.to_string())?;
                code = Some(text);
                source = None
            }
            if let Some(p) = save {
                if !p
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("iforge"))
                {
                    return Err("--save requires .iforge".into());
                }
                out.push(p);
            }
            let changes: Params = set.into_iter().collect();
            (session.call("eval",json!({"file":source,"code":code,"set":changes,"out":out,"view":view,"size":size,"part":part})),json)
        }
        Command::Inspect {
            source,
            member,
            sha256,
            part,
            query,
            json,
        } => {
            let mut query = query
                .map(|s| serde_json::from_str::<Value>(&s))
                .transpose()
                .map_err(|e| {
                    format!("invalid --query JSON: {e}; see `fanshape spec --topic inspection`")
                })?;
            let Some(source) = source else {
                if member.is_some()
                    || sha256.is_some()
                    || part.is_some()
                    || !query
                        .as_ref()
                        .is_some_and(|q| matches!(q["kind"].as_str(), Some("compare" | "reach")))
                {
                    return Err("supply a source file or --query with kind=compare or reach".into());
                }
                return Ok(Some((
                    session.call("inspect", json!({"query":query})),
                    json,
                )));
            };
            if !source
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("iforge"))
            {
                return Ok(Some((session.call("inspect",json!({"file":source,"part":part,"member":member,"sha256":sha256,"query":query})),json)));
            }
            if member.is_some() || sha256.is_some() {
                return Err("--member and --sha256 require external CAD input".into());
            }
            if let Some(q) = query.as_mut().filter(|q| q["kind"] == "sketch") {
                if q.get("file").is_some() || q.get("code").is_some() {
                    return Err("use the positional source file for sketch inspection".into());
                }
                // A projection needs the solved assembly; only drafts bypass eval.
                if q.get("instance").is_none() {
                    q["file"] = json!(source);
                    return Ok(Some((
                        session.call("inspect", json!({"part":part,"query":q})),
                        json,
                    )));
                }
            }
            let r = session.call("eval", json!({"file":source}));
            if r.get("error").is_some() {
                (r, json)
            } else {
                (
                    session.call("inspect", json!({"part":part,"query":query})),
                    json,
                )
            }
        }
        Command::Lint { source, part, json } => {
            let r = session.call("eval", json!({"file":source}));
            if r.get("error").is_some() {
                (r, json)
            } else {
                (
                    session.call("inspect", json!({"part":part,"lint":true})),
                    json,
                )
            }
        }
        Command::Export {
            source,
            out,
            part,
            view,
            size,
            json,
        } => (
            session.call(
                "eval",
                json!({"file":source,"part":part,"out":out,"view":view,"size":size}),
            ),
            json,
        ),
    };
    Ok(Some((r, machine)))
}
fn main() -> ExitCode {
    let wants_json = std::env::args_os().any(|s| s == "--json");
    let input_error = |reason: String| {
        if wants_json {
            println!(
                "{}",
                json!({"error":fanshape_lang::invalid(reason),"revision":0,"state_changed":false})
            );
        } else {
            eprintln!("{reason}");
        }
        ExitCode::from(2)
    };
    let cli = match Cli::try_parse() {
        Ok(cli) => cli,
        Err(e) if wants_json && e.use_stderr() => return input_error(e.to_string()),
        Err(e) => e.exit(),
    };
    let (mut result, json) = match run(cli.command) {
        Ok(None) => return ExitCode::SUCCESS,
        Ok(Some(pair)) => pair,
        Err(e) => return input_error(e),
    };
    if result["error"]["code"] == "E_EXPORT" {
        result["error"]["suggestion"] = json!(
            "check exports and failures; retry failed paths only, using the saved .iforge revision or the same inputs and --set overrides in a new CLI call"
        );
    }
    let code = result["error"]["code"].as_str();
    if json {
        println!("{result}")
    } else if code.is_some() {
        eprintln!("{result:#}")
    } else if let Some(text) = fanshape_mcp::measurement(&result) {
        println!("{text}");
    } else if let Some(parts) = result["parts"].as_object() {
        println!("OK rev={} parts={}", result["revision"], parts.len());
        if let Some(a) = result.get("assembly") {
            println!(
                "assembly: DOF={} drift={} redundant={} rebuilt={}",
                a["dof"], a["drift_dof"], a["redundant"], result["rebuilt"]
            );
        }
        for (name, p) in parts {
            println!(
                "{name}: size={} mm volume={:.6} mm³ area={:.6} mm²",
                p["size"],
                p["volume"].as_f64().unwrap_or_default(),
                p["area"].as_f64().unwrap_or_default()
            );
        }
        let warnings = fanshape_mcp::datum_warnings(&result);
        if !warnings.is_empty() {
            eprintln!("{}", warnings.trim_start());
        }
        if let Some(reports) = result["validation"].as_object() {
            for (part, report) in reports {
                if let Some(warnings) = report["warnings"].as_array() {
                    for warning in warnings.iter().filter_map(Value::as_str) {
                        eprintln!("warning [{part}] {warning}");
                    }
                }
            }
        }
        if result["params"].as_object().is_some_and(|p| !p.is_empty()) {
            println!("params: {}", result["params"]);
        }
        if result["lint"] == true {
            println!("deep check: passed");
        }
        if result["exports"].is_array() {
            println!("exports: {}", result["exports"])
        }
    } else {
        println!("{result:#}")
    }
    ExitCode::from(match code {
        None => 0,
        Some("E_KERNEL") => 4,
        Some("E_EXPORT") => 5,
        Some("E_PARSE" | "E_DEPENDENCY" | "E_TYPE") => 2,
        _ => 3,
    })
}
