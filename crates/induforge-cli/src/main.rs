mod isolation;
use clap::{Parser, Subcommand};
use induforge_core::session::Session;
use induforge_lang::{Params, spec};
use isolation::Isolated;
use serde_json::{Value, json};
use std::{
    io::{self, Read},
    path::PathBuf,
    process::ExitCode,
};
#[derive(Parser, Debug)]
#[command(
    name = "induforge",
    version,
    about = "Agent-native parametric CAD using OCCT exact B-Rep"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}
#[derive(Subcommand, Debug)]
enum Command {
    Doctor {
        #[arg(long)]
        json: bool,
    },
    Spec {
        #[arg(long, default_value = "core")]
        topic: String,
    },
    Eval {
        source: Option<PathBuf>,
        #[arg(long)]
        code: Option<String>,
        #[arg(long="set",value_parser=parse_set)]
        set: Vec<(String, f64)>,
        #[arg(long = "out")]
        out: Vec<PathBuf>,
        #[arg(long)]
        save: Option<PathBuf>,
        #[arg(long, default_value = "quad")]
        view: String,
        #[arg(long, default_value_t = 1024)]
        size: usize,
        #[arg(long)]
        part: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Inspect a design or read a STEP/BREP file without committing it.
    Inspect {
        source: PathBuf,
        /// Select a solid (1-based) in an external CAD file.
        #[arg(long)]
        member: Option<u32>,
        /// Require a specific SHA-256 digest for the input CAD file.
        #[arg(long)]
        sha256: Option<String>,
        #[arg(long)]
        part: Option<String>,
        #[arg(long)]
        query: Option<String>,
        #[arg(long)]
        json: bool,
    },
    Lint {
        source: PathBuf,
        #[arg(long)]
        part: Option<String>,
        #[arg(long)]
        json: bool,
    },
    Export {
        source: PathBuf,
        #[arg(long = "out", required = true)]
        out: Vec<PathBuf>,
        #[arg(long)]
        part: Option<String>,
        #[arg(long, default_value = "quad")]
        view: String,
        #[arg(long, default_value_t = 1024)]
        size: usize,
        #[arg(long)]
        json: bool,
    },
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
            induforge_mcp::run(&mut session).map_err(|e| e.to_string())?;
            return Ok(None);
        }
        Command::Doctor { json } => {
            use induforge_core::session::{Backend, Request};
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
                spec(&topic).ok_or_else(|| format!("unknown spec topic: {topic}"))?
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
                .map_err(|e| e.to_string())?;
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
                q["file"] = json!(source);
                return Ok(Some((
                    session.call("inspect", json!({"part":part,"query":q})),
                    json,
                )));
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
                json!({"error":induforge_lang::invalid(reason),"revision":0,"state_changed":false})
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
    let (result, json) = match run(cli.command) {
        Ok(None) => return ExitCode::SUCCESS,
        Ok(Some(pair)) => pair,
        Err(e) => return input_error(e),
    };
    let code = result["error"]["code"].as_str();
    if json {
        println!("{result}")
    } else if code.is_some() {
        eprintln!("{result:#}")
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
