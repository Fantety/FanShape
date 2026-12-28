mod evidence;
mod isolation;
mod issues;
mod obj;
mod parts;
mod update;
use clap::{Parser, Subcommand};
use fanshape_core::{
    Query, QueryScope,
    session::{Session, parse_json, text},
};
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
    /// Optional JSON resource policy (memory_mb and/or timeout_ms), overriding the environment.
    #[arg(long, global = true)]
    budget: Option<PathBuf>,
    /// Skip the cached GitHub release check (also FANSHAPE_NO_UPDATE_CHECK=1).
    #[arg(long, global = true)]
    no_update_check: bool,
    /// Bound CPU parallelism (1 = serial; default limited by available CPUs and memory).
    #[arg(long,global=true,value_parser=clap::value_parser!(u16).range(1..=256))]
    jobs: Option<u16>,
    /// Explicit writable CAD project cache. Separate from read-only layout mode.
    #[arg(long, global = true)]
    cad_cache: Option<PathBuf>,
    #[arg(long, global = true, hide = true)]
    worker_profile: bool,
    /// With --json, omit passing rows and large geometry tables; retain issues and counts.
    #[arg(long, global = true)]
    issues_only: bool,
    #[command(flatten)]
    evidence: evidence::Evidence,
    #[command(subcommand)]
    command: Command,
}
#[derive(Subcommand, Debug)]
enum Command {
    /// Register and manage optional local parts libraries across projects.
    Library {
        #[command(subcommand)]
        action: parts::Library,
        #[arg(long, global = true)]
        json: bool,
    },
    /// Find existing components and prepare digest-pinned CAD references.
    Parts {
        #[command(subcommand)]
        action: parts::Parts,
        #[arg(long, global = true)]
        json: bool,
    },
    /// Stream a world-space .fscene into a new OBJ/MTL directory (no geometry rebuild).
    Obj {
        scene: PathBuf,
        destination: PathBuf,
        #[arg(long)]
        json: bool,
    },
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
        /// Only the registered signatures, e.g. --op box,place,place_array. Repeatable.
        #[arg(long, value_delimiter = ',', conflicts_with = "topic")]
        op: Vec<String>,
        /// Return registered signatures or topic text in a JSON object.
        #[arg(long)]
        json: bool,
    },
    /// Build and validate a complete design; optionally change parameters and save outputs.
    Eval(Box<EvalArgs>),
    /// Draw STEP/STP/BREP directly. Display only: never an engineering validation.
    Preview {
        source: PathBuf,
        /// STEP source path from tree, e.g. 25/47/43195. Members become node-local.
        #[arg(long, value_delimiter = '/')]
        node: Vec<u32>,
        /// Destination PNG. Published atomically after rendering succeeds.
        #[arg(long)]
        out: PathBuf,
        #[arg(long)]
        no_overwrite: bool,
        #[arg(long)]
        sha256: Option<String>,
        /// Reuse geometry and meshes, but bypass final PNG cache reads and writes.
        #[arg(long)]
        redraw: bool,
        /// Explicit single-pass 0.5 mm display, never used for fine output or validation.
        #[arg(long)]
        quick: bool,
        /// Show incomplete meshes in magenta for diagnosis; never counts as complete.
        #[arg(long, conflicts_with = "quick")]
        show_partial: bool,
        /// Repeat member_N to render only selected occurrences.
        #[arg(long)]
        selection: Vec<String>,
        #[arg(long, default_value = "quad")]
        view: String,
        #[arg(long, default_value_t = 1024)]
        size: usize,
        /// JSON object or @file: camera, visibility, colors, clipping, ghost, offsets and markers.
        #[arg(long)]
        preview: Option<String>,
        #[arg(long, requires = "json")]
        profile: bool,
        #[arg(long)]
        json: bool,
    },
    /// Measure a design, inspect external CAD or verify a written STL/STEP/BREP.
    Inspect {
        /// .iforge, .step/.stp/.brep or binary .stl (kind=export). Omit only for file-to-file compare or reach.
        source: Option<PathBuf>,
        /// Compare STEP/BREP summaries; add material or interfaces via --query (see spec --topic export).
        #[arg(long)]
        against: Option<PathBuf>,
        /// Isolate each verified reference/node member (also in batches); timeout is indeterminate.
        #[arg(long, requires = "source", conflicts_with_all = ["against", "member"],
              value_parser = clap::value_parser!(u64).range(1..))]
        member_timeout_ms: Option<u64>,
        /// Strict mode only: select one external solid (1-based). Reference uses query.member.
        #[arg(long)]
        member: Option<u32>,
        /// Pin external file bytes to the previously returned asset.sha256.
        #[arg(long)]
        sha256: Option<String>,
        /// Focus a named .iforge part or assembly instance, not an external member.
        #[arg(long)]
        part: Option<String>,
        /// Repeat visible paths for summaries, scene, fit, BOM, or --against.
        #[arg(long, conflicts_with = "part")]
        selection: Vec<String>,
        /// Static .iforge proximity groups and clashes. Gap in mm is a grouping radius, not clearance.
        #[arg(long, value_parser=parse_fit, requires_all = ["source", "json"], conflicts_with_all = ["query", "against"])]
        fit: Option<f64>,
        /// JSON object or @file, e.g. '{"kind":"structure"}'. See spec --topic inspection for kinds.
        #[arg(long)]
        query: Option<String>,
        /// Include phase timings, execution counts, memory and cache activity.
        #[arg(long)]
        profile: bool,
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
        /// Write .iforge, .step/.stp, .brep, .stl, .fscene or .png. Repeat up to 16; parent must exist.
        #[arg(long = "out", required_unless_present = "bundle")]
        out: Vec<PathBuf>,
        /// Refuse to replace existing files. Each output succeeds or fails independently.
        #[arg(long)]
        no_overwrite: bool,
        /// Debug only: publish unverified STEP/STP/BREP files. Never use for delivery.
        #[arg(long)]
        skip_verify: bool,
        /// Select a leaf path or rigid group. Repeat for multiple objects.
        #[arg(long, conflicts_with = "part")]
        selection: Vec<String>,
        /// Save a portable project into a new directory.
        #[arg(long)]
        bundle: Option<PathBuf>,
        /// Export one part or instance; .iforge always saves the whole design.
        #[arg(long)]
        part: Option<String>,
        /// PNG view: quad, front, back, left, right, top or iso. Exact: one or comma list in PNG order.
        #[arg(long, default_value = "quad")]
        view: String,
        /// PNG JSON or @file. Exact: share one style or repeat once per PNG. See spec --topic views.
        #[arg(long)]
        preview: Vec<String>,
        /// PNG size in pixels (128..2048).
        #[arg(long, default_value_t = 1024)]
        size: usize,
        /// Include build, feature and output timings in JSON.
        #[arg(long, requires = "json")]
        profile: bool,
        /// Print JSON; check exports and failures separately if any output fails.
        #[arg(long)]
        json: bool,
    },
    #[command(hide = true, name = "__worker")]
    Worker,
}

#[derive(clap::Args, Debug)]
struct EvalArgs {
    /// UTF-8 .iforge source. Use - or omit for stdin unless using --code.
    source: Option<PathBuf>,
    /// Complete ForgeScript text instead of SOURCE, e.g. 'part p=box(80,50,8)'.
    #[arg(long)]
    code: Option<String>,
    /// Edit a .iforge input once: add param/let/template/part or extend a local part. Use --save to persist.
    #[arg(long)]
    patch: Option<String>,
    /// Base directory for relative references in --code or stdin.
    #[arg(long)]
    base_dir: Option<PathBuf>,
    /// Exact build or read-only layout from a prepared cache.
    #[arg(long)]
    mode: Option<String>,
    /// Create a new cache in exact mode; consume it in layout mode.
    #[arg(long)]
    cache: Option<PathBuf>,
    /// JSON object or @file keyed by external declaration name; use --save for the updated source.
    #[arg(long)]
    asset_updates: Option<String>,
    /// Replace a param expression with NAME=NUMBER; repeat for distinct names only.
    #[arg(long="set",value_parser=parse_set)]
    set: Vec<(String, f64)>,
    /// Write .iforge, .step/.stp, .brep, .stl, .fscene or .png; repeat up to 16 including --save.
    #[arg(long = "out")]
    out: Vec<PathBuf>,
    /// Save full edited .iforge to a new path. CLI calls do not share a session.
    #[arg(long)]
    save: Option<PathBuf>,
    /// Refuse to replace existing --save and --out files, including layout previews.
    #[arg(long)]
    no_overwrite: bool,
    /// Debug only: publish unverified STEP/STP/BREP files. Never use for delivery.
    #[arg(long)]
    skip_verify: bool,
    /// PNG view: quad, front, back, left, right, top or iso. Exact: one or comma list in PNG order.
    #[arg(long, default_value = "quad")]
    view: String,
    /// PNG JSON or @file. Exact: share one style or repeat once per PNG. See spec --topic views.
    #[arg(long)]
    preview: Vec<String>,
    /// PNG size in pixels (128..2048).
    #[arg(long, default_value_t = 1024)]
    size: usize,
    /// Select a leaf path or rigid group. Repeat for multiple objects.
    #[arg(long, conflicts_with = "part")]
    selection: Vec<String>,
    /// Save a portable project into a new directory.
    #[arg(long)]
    bundle: Option<PathBuf>,
    /// Export one part or instance; never restricts validation or .iforge source.
    #[arg(long)]
    part: Option<String>,
    /// Include build, feature and output timings in JSON.
    #[arg(long, requires = "json")]
    profile: bool,
    /// Diagnose static proximity on the same exact build after delivery. Not an export gate.
    #[arg(long, requires="json", value_parser=parse_fit)]
    fit: Option<f64>,
    /// Acceptance query JSON or @file for this exact build. With --require-pass block all design outputs on non-pass.
    #[arg(long, requires = "json")]
    checks: Option<String>,
    /// Omit per-occurrence build tables in the JSON receipt; checks and exports still run in full.
    #[arg(long, requires = "json")]
    summary: bool,
    /// Print full-precision JSON including validation, exports and any failures.
    #[arg(long)]
    json: bool,
}

impl EvalArgs {
    fn run(
        self,
        session: &mut Session<Isolated>,
        require_pass: bool,
    ) -> Result<(Value, bool), String> {
        let EvalArgs {
            mut source,
            mut code,
            patch,
            base_dir,
            asset_updates,
            selection,
            bundle,
            mode,
            cache,
            set,
            mut out,
            save,
            no_overwrite,
            skip_verify,
            view,
            preview,
            size,
            profile,
            summary,
            checks,
            fit,
            part,
            json,
        } = self;
        if fit.is_some() && mode.as_deref().is_some_and(|m| m != "exact") {
            return Err("--fit requires exact mode".into());
        }
        if patch.is_some()
            && (source
                .as_deref()
                .is_none_or(|p| p == std::path::Path::new("-"))
                || code.is_some()
                || base_dir.is_some()
                || !set.is_empty()
                || asset_updates.is_some()
                || cache.is_some()
                || bundle.is_some()
                || mode.as_deref().is_some_and(|m| m != "exact"))
        {
            return Err("--patch requires a .iforge file and exact mode; omit --code, --base-dir, --set, --asset-updates, --cache and --bundle".into());
        }
        if source.is_some() && code.is_some() {
            return Err("use either code or file".into());
        }
        let mut changes = Params::new();
        for (name, value) in set {
            if changes.insert(name.clone(), value).is_some() {
                return Err(format!(
                    "duplicate --set for {name}; supply each parameter once"
                ));
            }
        }
        if code.is_none()
            && source
                .as_deref()
                .is_none_or(|p| p == std::path::Path::new("-"))
        {
            let mut text = String::new();
            io::stdin()
                .take(fanshape_lang::ResourceBudget::current().source_bytes() as u64 + 1)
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
        let (preview, previews) = preview_args(preview)?;
        let mut request = json!({
            "selection":(!selection.is_empty()).then_some(&selection), "out":out, "profile":profile, "summary":summary, "no_overwrite":no_overwrite,
            "view":view, "preview":preview, "previews":previews, "size":size, "part":part, "skip_verify":skip_verify
        });
        if let Some(checks) = checks {
            let query = json_arg("--checks", &checks)?;
            if query["kind"] != "acceptance" {
                return Err("--checks requires a kind=acceptance query".into());
            }
            request["checks"] = query;
            request["require_pass"] = json!(require_pass);
        }
        if let Some(fragment) = patch {
            // Load once, with no outputs. Only this invocation owns this revision.
            let loaded = session.call("eval", json!({"file":source,"summary":true}));
            if loaded.get("error").is_some() {
                return Ok((loaded, json));
            }
            request["patch"] = Value::String(fragment);
            request["base_revision"] = loaded["revision"].clone();
        } else {
            request["code"] = json!(code);
            request["file"] = json!(source);
            request["base_dir"] = json!(base_dir);
            request["mode"] = json!(mode);
            request["cache"] = json!(cache);
            request["bundle"] = json!(bundle);
            request["asset_updates"] = asset_updates
                .map(|s| json_arg("--asset-updates", &s))
                .transpose()?
                .unwrap_or_default();
            request["set"] = json!(changes);
        }
        let mut result = session.call("eval", request);
        // Same committed revision (including --set / --patch), never a second
        // build of the input file. Existing output failures keep precedence.
        if let Some(gap) = fit
            && (result.get("error").is_none() || result["state_changed"] == true)
        {
            let scan = session.call(
                "inspect",
                json!({
                    "part":part,"selection":(!selection.is_empty()).then_some(&selection),
                    "query":{"kind":"fit","gap":gap}
                }),
            );
            // A secondary scan cannot supersede a failed delivery gate (exit 6).
            // Keep the full scan error under fit even when publication was blocked.
            if let Some(error) = scan.get("error")
                && result.get("error").is_none()
                && result["delivery_blocked"] != true
            {
                result["error"] = error.clone();
            }
            result["fit"] = scan;
        }
        if result.get("more").is_some() && result.get("base_revision").is_some() {
            result["more"] = json!(
                "inspect the newly saved .iforge with --json for all parts, or use --query for assembly or source. If not saved, repeat the patch on the original input with --save."
            );
        }
        if result.get("base_revision").is_some()
            && result["state_changed"] == true
            && result["delivery_blocked"] != true
        {
            result["recovery"] = json!(
                "Retry failed outputs from the saved .iforge, or use the original input plus --patch in a fresh process. Never reapply to an edited file."
            );
        }
        Ok((result, json))
    }
}

fn read_json_file(flag: &str, path: &std::path::Path, max: usize) -> Result<Value, String> {
    let label = format!("{flag} {}", path.display());
    let mut data = Vec::new();
    std::fs::File::open(path)
        .and_then(|f| f.take(max as u64 + 1).read_to_end(&mut data))
        .map_err(|e| {
            format!("{label}: {e}; supply a readable UTF-8 file relative to the working directory")
        })?;
    if data.len() > max {
        return Err(format!(
            "{label}: exceeds {max} bytes; split the request or adjust the resource budget"
        ));
    }
    parse_json(&data).map_err(|e| {
        format!("invalid {label} JSON: {e}; check UTF-8 encoding, syntax and duplicate keys")
    })
}
fn json_arg(flag: &str, s: &str) -> Result<Value, String> {
    if let Some(path) = s.strip_prefix('@') {
        return read_json_file(
            flag,
            std::path::Path::new(path),
            fanshape_lang::ResourceBudget::current().source_bytes(),
        );
    }
    parse_json(s.as_bytes()).map_err(|e| {
        format!("invalid {flag} JSON: {e}; try {flag} '@input.json' to avoid shell quoting")
    })
}
fn preview_arg(arg: Option<String>) -> Result<Option<Value>, String> {
    arg.map(|s| {
        let v = json_arg("--preview", &s)?;
        if !v.is_object() {
            return Err("--preview expects a JSON object or @file".into());
        }
        Ok(v)
    })
    .transpose()
}
fn preview_args(mut args: Vec<String>) -> Result<(Option<Value>, Vec<Value>), String> {
    if args.len() < 2 {
        return Ok((preview_arg(args.pop())?, Vec::new()));
    }
    if args.len() > 16 {
        return Err("at most 16 --preview settings per request".into());
    }
    let mut settings = Vec::with_capacity(args.len());
    for s in args {
        if let Some(p) = preview_arg(Some(s))? {
            settings.push(p);
        }
    }
    Ok((None, settings))
}
fn parse_fit(s: &str) -> Result<f64, String> {
    s.parse::<f64>()
        .ok()
        .filter(|gap| (0.0..=1e9).contains(gap))
        .ok_or_else(|| "--fit needs a finite gap in 0..=1e9 mm".into())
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
fn run(cmd: Command, evidence: &evidence::Evidence) -> Result<Option<(Value, bool)>, String> {
    let mut session = Session::new(Isolated::default());
    let (r, machine) = match cmd {
        Command::Library { action, json } => (action.run().map_err(|e|e.to_string())?, json),
        Command::Parts { action, json } => (action.run(&mut session).map_err(|e|e.to_string())?, json),
        Command::Worker => {
            // Keep the bounded parser depth independent of the platform main stack.
            let budget = fanshape_lang::ResourceBudget::current();
            std::thread::Builder::new()
                .name("cad-worker".into())
                .stack_size(16 << 20)
                .spawn(move || budget.scoped(isolation::worker))
                .map_err(|e| e.to_string())?
                .join()
                .map_err(|_| "worker panic")?
                .map_err(|e| e.to_string())?;
            return Ok(None);
        }
        Command::Obj { scene, destination, json } => (
            obj::convert(&scene, &destination).map_err(|e| e.to_string())?,
            json,
        ),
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
                    probe["parts"] = parts::summary();
                    probe["isolated"] = json!(true);
                    probe["budget"] = json!(fanshape_lang::ResourceBudget::current());
                    probe
                }
                Err(e) => json!({"ok":false,"error":e}),
            };
            (report, json)
        }
        Command::Spec { topic,op,json } => {
            if !op.is_empty(){
                let rows=op.iter().map(|name|fanshape_lang::operation_spec(name).ok_or_else(||format!("unknown operation: {name}; run `fanshape spec` for topics"))).collect::<Result<Vec<_>,_>>()?;
                if !json {
                    println!("? optional/alternative; | pipeline\n{}",rows.join("\n"));
                    return Ok(None);
                }
                let operations=op.iter().zip(rows).map(|(name,signature)|json!({"name":name,"signature":signature})).collect::<Vec<_>>();
                (json!({"operations":operations,"legend":"? optional/alternative; | pipeline"}),true)
            } else {
                let text=spec(&topic).ok_or_else(|| format!(
                    "unknown spec topic: {topic}; run `fanshape spec` for the core index"
                ))?;
                if !json {
                    println!("{text}");
                    return Ok(None);
                }
                (json!({"topic":topic,"text":text}),true)
            }
        }
        Command::Eval(args) => args.run(&mut session, evidence.require_pass)?,
        Command::Preview {
            source, node, out, no_overwrite, sha256, redraw, quick, show_partial,
            selection, view, size, preview, profile: _, json,
        } => (
            session.call("preview", json!({
                "file":source, "node":node, "out":out, "no_overwrite":no_overwrite,
                "sha256":sha256, "redraw":redraw, "quick":quick, "show_partial":show_partial, "selection":selection,
                "view":view, "size":size, "preview":preview_arg(preview)?
            })), json
        ),
        Command::Inspect {
            source,
            against,
            member_timeout_ms,
            selection,
            member,
            sha256,
            part,
            query,
            fit,
            profile: _,
            json,
        } => {
            let mut query = query
                .map(|s| json_arg("--query", &s))
                .transpose()
                .map_err(|e| {
                    format!("{e}; see `fanshape spec --topic inspection`")
                })?;
            if let Some(gap) = fit {
                query = Some(json!({"kind":"fit","gap":gap}));
            }
            evidence.check_query(query.as_ref(), against.is_some())?;
            if let Some(against) = against {
                let Some(file) = source.filter(|p| {
                    p.extension().is_some_and(|ext| {
                        ["step", "stp", "brep"]
                            .iter()
                            .any(|x| ext.eq_ignore_ascii_case(x))
                    })
                }) else {
                    return Err("--against needs a STEP/STP/BREP input".into());
                };
                let q = query.get_or_insert_with(|| json!({"kind":"export"}));
                if member.is_some() || q["kind"] != "export" || q.get("compare").is_some() {
                    return Err(
                        "--against sets export.compare; omit --member and query.compare".into(),
                    );
                }
                q["compare"] = if selection.is_empty() {
                    part.map_or_else(|| json!({}), |name| json!({"part":name}))
                } else {
                    json!({"selection":selection})
                };
                let built = session.call("eval", json!({"file":against,"summary":true}));
                if built.get("error").is_some() {
                    return Ok(Some((built, json)));
                }
                return Ok(Some((
                    session.call("inspect", json!({"file":file,"sha256":sha256,"query":q})),
                    json,
                )));
            }
            let selection = (!selection.is_empty()).then_some(selection);
            let scope = query
                .as_ref()
                .and_then(|q| q["kind"].as_str())
                .and_then(Query::lookup)
                .map(|spec| spec.scope);
            let design = source
                .as_ref()
                .and_then(|p| p.extension())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("iforge"));
            if selection.is_some()
                && (!design || (query.is_some() && scope != Some(QueryScope::Selection)))
            {
                return Err("--selection requires .iforge summary/scene/fit/bom or --against".into());
            }
            let Some(source) = source else {
                if member.is_some()
                    || sha256.is_some()
                    || part.is_some()
                    || scope != Some(QueryScope::Standalone)
                {
                    return Err("supply a source file or --query with kind=compare or reach".into());
                }
                return Ok(Some((
                    session.call("inspect", json!({"query":query})),
                    json,
                )));
            };
            if design && member_timeout_ms.is_some() {
                return Err("--member-timeout-ms only applies to external CAD".into());
            }
            if !design {
                let args = json!({
                    "file":source, "part":part, "member":member, "member_timeout_ms":member_timeout_ms,
                    "sha256":sha256, "query":query
                });
                return Ok(Some((session.call("inspect", args), json)));
            }
            if member.is_some() || sha256.is_some() {
                return Err("--member and --sha256 require external CAD input".into());
            }
            if scope == Some(QueryScope::Project) {
                let args = json!({"file":source,"part":part,"query":query});
                return Ok(Some((session.call("inspect", args), json)));
            }
            if let Some(q) = query.as_mut().filter(|_| scope == Some(QueryScope::Sketch)) {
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
            let r = session.call("eval", json!({"file":source,"summary":true}));
            if r.get("error").is_some() {
                (r, json)
            } else {
                (
                    session.call(
                        "inspect",
                        json!({"part":part,"selection":selection,"query":query,"steps":evidence.steps}),
                    ),
                    json,
                )
            }
        }
        Command::Lint { source, part, json } => {
            let r = session.call("eval", json!({"file":source,"summary":true}));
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
            no_overwrite,
            skip_verify,
            selection,
            bundle,
            out,
            part,
            view,
            preview,
            size,
            profile,
            json,
        } => {
            let (preview, previews) = preview_args(preview)?;
            (
                session.call(
                    "eval",
                    json!({
                        "file":source,"selection":(!selection.is_empty()).then_some(selection),
                        "bundle":bundle,"part":part,"out":out,"profile":profile,"no_overwrite":no_overwrite,
                        "view":view,"preview":preview,"previews":previews,"size":size,"skip_verify":skip_verify
                    }),
                ),
                json,
            )
        }
    };
    Ok(Some((r, machine)))
}
fn policy(path: Option<&std::path::Path>) -> Result<fanshape_lang::ResourceBudget, String> {
    let mut b = fanshape_lang::ResourceBudget::default();
    b.memory_mb = std::env::var("FANSHAPE_MEMORY_MB")
        .ok()
        .and_then(|s| s.parse().ok())
        .filter(|n| (128..=65536).contains(n))
        .unwrap_or(b.memory_mb);
    b.timeout_ms = std::env::var("FANSHAPE_TIMEOUT_MS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(b.timeout_ms);
    if let Some(path) = path {
        let mut object = json!(b);
        let v = read_json_file("--budget", path, b.source_bytes())?;
        for (k, v) in v.as_object().ok_or("--budget expects an object")? {
            object[k] = v.clone()
        }
        b = serde_json::from_value(object).map_err(|e| format!("--budget: {e}"))?;
        if !(128..=65536).contains(&b.memory_mb) {
            return Err("--budget memory_mb must be 128..65536".into());
        }
    }
    Ok(b)
}
fn main() -> ExitCode {
    let start = std::time::Instant::now();
    let wants_json = std::env::args_os().any(|s| s == "--json");
    let wants_profile = std::env::args_os().any(|a| a == "--profile");
    let input_error = |reason: String| {
        if wants_json {
            let mut error =
                json!({"error":fanshape_lang::invalid(reason),"revision":0,"state_changed":false});
            if wants_profile {
                error["profile"] = json!({"wall_ms":start.elapsed().as_secs_f64()*1000.,"phases":performance::take()});
            }
            println!("{error}");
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
    if cli.issues_only
        && !matches!(&cli.command,
        Command::Eval(args) if args.json && !args.summary)
        && !matches!(
            &cli.command,
            Command::Inspect { json: true, .. }
                | Command::Lint { json: true, .. }
                | Command::Export { json: true, .. }
        )
    {
        return input_error(
            "--issues-only requires eval, export, lint or inspect with --json; omit --summary"
                .into(),
        );
    }
    if let Err(e) = cli.evidence.validate(&cli.command) {
        return input_error(e);
    }
    let budget = match policy(cli.budget.as_deref()) {
        Ok(b) => b,
        Err(e) => return input_error(e),
    };
    use fanshape_core::performance;
    let profile = cli.worker_profile || wants_profile;
    let cpus = std::thread::available_parallelism().map_or(1, usize::from);
    let jobs = usize::from(cli.jobs.unwrap_or(16))
        .min(cpus)
        .min((budget.memory_mb / 128).max(1));
    // Absolute, verbatim paths on Windows: a digest + a camera key can
    // otherwise cross MAX_PATH inside the temporary-file rename operation.
    let cache = match cli
        .cad_cache
        .map(|path| {
            std::fs::create_dir_all(&path)?;
            std::fs::canonicalize(path)
        })
        .transpose()
    {
        Ok(cache) => cache,
        Err(e) => return input_error(format!("--cad-cache: {e}")),
    };
    performance::configure(performance::Options {
        cache,
        jobs,
        profile,
    });
    let check = if cli.no_update_check || matches!(cli.command, Command::Worker) {
        None
    } else {
        update::start()
    };
    let mut output = budget.scoped(|| run(cli.command, &cli.evidence));
    if let Some(notice) = check.and_then(|thread| thread.join().ok().flatten()) {
        match &mut output {
            Ok(Some((result, true))) if result.is_object() => {
                result["update_available"] = json!(notice);
            }
            Ok(_) => notice.print(),
            Err(_) => (),
        }
    }
    let (mut result, json) = match output {
        Ok(None) => return ExitCode::SUCCESS,
        Ok(Some(pair)) => pair,
        Err(e) => return input_error(e),
    };
    if result.get("delivery_failures").is_some() {
        result["error"]["suggestion"] = json!(
            "check delivery_failures, exports and failures; retry failed targets from the saved .iforge or original inputs and edits; use new directories for cache and bundle"
        );
    } else if result["error"]["code"] == "E_EXPORT" {
        result["error"]["suggestion"] = json!(
            "check exports and failures; retry failed paths only, using the saved .iforge revision or the same inputs and --set overrides in a new CLI call"
        );
    }
    if profile && result.is_object() {
        result["profile"]["wall_ms"] = json!(start.elapsed().as_secs_f64() * 1000.);
        result["profile"]["jobs"] = json!(jobs);
        let mut phases = performance::take();
        if let (Some(cpu), Some(elapsed)) = (phases.get("worker_cpu_ms"), phases.get("worker_ms"))
            && *elapsed > 0.
        {
            let avg = cpu / elapsed;
            let with_children =
                (cpu + phases.get("child_worker_cpu_ms").copied().unwrap_or(0.)) / elapsed;
            phases.insert("worker_average_cores".into(), avg);
            phases.insert("process_tree_average_cores".into(), with_children);
        }
        result["profile"]["phases"] = json!(phases);
    }
    if result["profile"].is_object() {
        result["profile"]["budget"] = json!(budget);
    }
    let evidence_exit = cli.evidence.publish(&mut result);
    if cli.issues_only {
        issues::project(&mut result);
    }
    if !json
        && result["exchange_checks"]
            .as_array()
            .is_some_and(|rows| rows.iter().any(|r| r["status"] == "skipped"))
    {
        eprintln!(
            "WARNING: skipped exchange verification; debug files are not verified deliverables"
        );
    }
    let code = result["error"]["code"].as_str();
    if json {
        println!("{result}")
    } else if code.is_some() {
        eprintln!("{result:#}")
    } else if matches!(result["mode"].as_str(), Some("trial" | "study")) {
        println!(
            "{}\nUse --json for each check, warning and diagnostic.",
            text::trial(&result)
        );
    } else if result["mode"] == "export_check" {
        println!("{}\n{result:#}", text::export_check(&result));
    } else if result.get("base_revision").is_some()
        || (result["source"].is_string() && result["span"].is_array())
    {
        let mut message = if result.get("base_revision").is_some() {
            text::build(&result, "--json")
        } else {
            text::source(&result)
        };
        text::append_status(&mut message, &result);
        println!("{message}");
    } else if let Some(message) = text::measurement(&result) {
        println!("{message}");
    } else if let Some(parts) = result["parts"]
        .as_object()
        .filter(|_| result.get("kernel").is_none())
    {
        println!("OK rev={} parts={}", result["revision"], parts.len());
        if let Some(a) = result.get("assembly") {
            println!(
                "assembly: DOF={} drift={} redundant={} rebuilt={}",
                a["dof"], a["drift_dof"], a["redundant"], result["rebuilt"]
            );
        }
        for (name, p) in parts {
            println!(
                "{name}: size={} mm volume={:.6} mm³ area={:.6} mm²{}",
                p["size"],
                p["volume"].as_f64().unwrap_or_default(),
                p["area"].as_f64().unwrap_or_default(),
                text::lighten(&result["validation"][name])
            );
        }
        let mut warnings = text::datum_warnings(&result);
        text::warnings(&mut warnings, &result);
        if !warnings.is_empty() {
            eprintln!("{}", warnings.trim_start());
        }
        if result["params"].as_object().is_some_and(|p| !p.is_empty()) {
            println!("params: {}", result["params"]);
        }
        for key in ["cache", "bundle"] {
            if let Some(value) = result.get(key) {
                println!("{key}: {value}");
            }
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
    if let Some(exit) = evidence_exit {
        return ExitCode::from(exit);
    }
    ExitCode::from(match code {
        None => 0,
        Some("E_KERNEL") => 4,
        Some("E_EXPORT") => 5,
        Some("E_PARSE" | "E_DEPENDENCY" | "E_TYPE") => 2,
        _ => 3,
    })
}
