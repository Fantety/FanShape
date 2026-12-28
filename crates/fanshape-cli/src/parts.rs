//! Discovery is separate from model evaluation. Preparing a selected model uses
//! exactly the same isolated reference / locked assembly paths as local files.
use crate::Isolated;
use clap::Subcommand;
use fanshape_core::session::Session;
use fanshape_parts::{Change, Filter, Result, Store};
use serde_json::{Value, json};
use std::path::PathBuf;

#[derive(Subcommand, Debug)]
pub enum Library {
    /// Register a read-only folder or .jsonl/.csv index for this user. No CAD copies.
    Add {
        path: PathBuf,
        #[arg(long)]
        id: Option<String>,
        #[arg(long)]
        name: Option<String>,
        #[arg(long, default_value_t = 100, allow_negative_numbers = true)]
        priority: i32,
    },
    /// Discover registrations and source status in any project.
    List,
    /// Show one registration.
    Info { id: String },
    /// Check paths, sizes, repeated identities and package variants (not geometry).
    Check { id: String },
    /// Rebuild a metadata snapshot without changing the source.
    Refresh { id: String },
    /// Reindex at a new location. Does not rewrite any projects.
    Relocate { id: String, path: PathBuf },
    /// Include a library in searches.
    Enable { id: String },
    /// Exclude a library from searches without unregistering it.
    Disable { id: String },
    /// Prefer a larger number for otherwise equivalent search results.
    Priority {
        id: String,
        #[arg(allow_negative_numbers = true)]
        value: i32,
    },
    /// Forget a registration; never delete the original models.
    Remove { id: String },
}

impl Library {
    pub fn run(self) -> Result<Value> {
        let change = match self {
            Self::List => return Ok(Store::open()?.list()),
            Self::Info { id } => return Store::open()?.info(&id, false),
            Self::Check { id } => return Store::open()?.info(&id, true),
            Self::Add {
                path,
                id,
                name,
                priority,
            } => Change::Add {
                path,
                id,
                name,
                priority,
            },
            Self::Refresh { id } => Change::Refresh(id),
            Self::Relocate { id, path } => Change::Relocate(id, path),
            Self::Enable { id } => Change::Enable(id, true),
            Self::Disable { id } => Change::Enable(id, false),
            Self::Priority { id, value } => Change::Priority(id, value),
            Self::Remove { id } => Change::Remove(id),
        };
        Store::change(change)
    }
}

#[derive(Subcommand, Debug)]
pub enum Parts {
    /// Create a new pinned .iforge rigid subset of a local STEP/STP/BREP, without a registry.
    Subset {
        file: PathBuf,
        /// Digest from the global reference listing. Node ordinals are not valid here.
        #[arg(long)]
        sha256: String,
        /// JSON array of distinct global occurrence numbers or @members.json.
        #[arg(long)]
        members: String,
        /// A new .iforge path; never overwrite a previous version.
        #[arg(long)]
        out: PathBuf,
    },
    /// Search enabled libraries. Terms are ANDed; --pn and --vendor are exact.
    Search {
        #[arg(default_value = "")]
        query: String,
        #[arg(long)]
        library: Option<String>,
        #[arg(long)]
        pn: Option<String>,
        #[arg(long)]
        vendor: Option<String>,
        #[arg(long)]
        category: Option<String>,
        #[arg(long)]
        status: Option<String>,
        #[arg(long, alias = "ext")]
        format: Option<String>,
        #[arg(long, default_value_t = 0)]
        offset: usize,
        #[arg(long, default_value_t = 12)]
        limit: usize,
    },
    /// Inspect catalog metadata and actual package variants for a search result id.
    Show { id: String },
    /// Validate one CAD occurrence or an entire rigid group; return a pinned external declaration.
    Prepare {
        id: String,
        /// For a DIR result, select a relative path from parts show.
        #[arg(long)]
        variant: Option<String>,
        /// Verify a specific 1-based occurrence (not a strict solid index).
        #[arg(long, conflicts_with = "assembly")]
        member: Option<u32>,
        /// Require all occurrences to build as one rigid group.
        #[arg(long)]
        assembly: bool,
        /// Require an earlier asset digest.
        #[arg(long)]
        sha256: Option<String>,
    },
}

impl Parts {
    pub fn run(self, session: &mut Session<Isolated>) -> Result<Value> {
        match self {
            Self::Subset {
                file,
                sha256,
                members,
                out,
            } => subset(session, file, sha256, members, out),
            Self::Search {
                query,
                library,
                pn,
                vendor,
                category,
                status,
                format,
                offset,
                limit,
            } => Store::open()?.search(&Filter {
                query,
                library,
                pn,
                vendor,
                category,
                status,
                format,
                offset,
                limit,
            }),
            Self::Show { id } => Store::open()?.show(&id),
            Self::Prepare {
                id,
                variant,
                member,
                assembly,
                sha256,
            } => {
                let (part, file) = Store::open()?.resolve(&id, variant.as_deref())?;
                let query = if let Some(member) = member {
                    json!({"kind":"reference","member":member})
                } else {
                    json!({"kind":"reference","verify":false,"limit":if assembly {1} else {16}})
                };
                let mut report = session.call(
                    "inspect",
                    json!({"file":file,"query":query,"sha256":sha256}),
                );
                // Do not deeply validate an arbitrary page of an unselected assembly.
                // A second read must use exactly the bytes from the discovery pass.
                if !assembly && member.is_none() && report["total"] == 1 {
                    report = session.call(
                        "inspect",
                        json!({
                            "file":file,"sha256":report["asset"]["sha256"],
                            "query":{"kind":"reference","member":1}
                        }),
                    );
                }
                report["candidate"] = part;
                report["file"] = json!(file);
                if report.get("error").is_some() {
                    return Ok(report);
                }
                if assembly {
                    let decl = format!(
                        "external component = asset({}, assembly=true, sha256={})",
                        json!(file),
                        report["asset"]["sha256"]
                    );
                    let code = format!("{decl}\ninstance item = place(component)");
                    let built = session.call("eval", json!({"code":code,"summary":true}));
                    if let Some(error) = built.get("error") {
                        report["error"] = error.clone();
                        return Ok(report);
                    }
                    if built["valid"] != true {
                        return Err("rigid group did not pass validation".into());
                    }
                    report["aggregate_verified"] = json!(true);
                    report["forge_script"] = json!(decl);
                } else if member.is_none() && report["total"] != 1 {
                    report["selection_required"] = json!(true);
                    report["suggestion"] =
                        json!("Choose --member N or --assembly; pin --sha256 to asset.sha256");
                } else if let Some(script) = report["members"][0]["forge_script"].as_str() {
                    report["forge_script"] = json!(script);
                } else {
                    report["error"] = json!(fanshape_lang::invalid(
                        "member not verified; inspect members[].status"
                    ));
                }
                Ok(report)
            }
        }
    }
}

fn subset(
    session: &mut Session<Isolated>,
    file: PathBuf,
    sha256: String,
    members: String,
    out: PathBuf,
) -> Result<Value> {
    use std::{collections::BTreeSet, fmt::Write};
    let format = file
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if !matches!(format.as_str(), "step" | "stp" | "brep")
        || !out
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("iforge"))
    {
        return Err("parts subset requires STEP/STP/BREP input and a new .iforge output".into());
    }
    if sha256.len() != 64 || !sha256.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err("pin --sha256 to the 64 hex digits returned by global reference".into());
    }
    let sha256 = sha256.to_ascii_lowercase();
    let ids: Vec<u32> = serde_json::from_value(super::json_arg("--members", &members)?)
        .map_err(|_| "--members expects a JSON array of positive global occurrence numbers")?;
    let selected = ids.iter().copied().collect::<BTreeSet<_>>();
    if selected.is_empty() || selected.contains(&0) || selected.len() != ids.len() {
        return Err("--members must be nonempty, distinct and 1-based".into());
    }
    let mut source =
        String::from("# Explicit subset of global CAD occurrences, not a verified aggregate.\n");
    let path = json!(file.to_str().ok_or("non UTF-8 CAD path")?);
    for i in &selected {
        // The original occurrence already includes its cumulative world transform.
        writeln!(
            source,
            "external origin_{i} = asset({path}, member={i}, sha256=\"{sha256}\")"
        )?;
        writeln!(
            source,
            "instance item_{i} = place(origin_{i})\nmate fix_{i} = ground(item_{i})"
        )?;
        fanshape_lang::ResourceBudget::current()
            .check_source(source.len())
            .map_err(|e| e.reason.to_string())?;
    }
    // One exact build loads a single immutable catalog for all pins. No preliminary
    // reference page or second conversion; ordinary source-save rebases paths.
    let mut result = session.call(
        "eval",
        json!({"code":source,"out":[out],"no_overwrite":true}),
    );
    if result.get("error").is_some() {
        result["aggregate_verified"] = json!(false);
        result["subset_verified"] = json!(false);
        result["selection"] = json!(selected);
        return Ok(result);
    }
    let first = &result["assets"][format!("origin_{}", ids[0])];
    let total = first["members"]
        .as_u64()
        .ok_or("missing source occurrence count")?;
    // Represent exclusions as closed intervals; never expand a huge complement.
    let mut excluded = Vec::new();
    let mut start = 1u64;
    for end in selected.iter().map(|i| u64::from(*i)).chain([total + 1]) {
        if end > start {
            excluded.push([start, end - 1]);
        }
        start = end + 1;
    }
    let digest = session
        .saved_source_sha256(&out)
        .ok_or("missing published source digest")?;
    let mut warnings = json!({});
    for (name, validation) in result["validation"].as_object().into_iter().flatten() {
        if validation["warnings"]
            .as_array()
            .is_some_and(|a| !a.is_empty())
        {
            warnings[name] = validation["warnings"].clone();
        }
    }
    Ok(
        json!({"mode":"subset","scope":"global_occurrences","aggregate_verified":false,
        "asset":{"file":file,"sha256":sha256,"roots":first["roots"],"transferred":first["transferred"]},
        "total":total,"selected":selected.len(),"members":selected,"excluded_ranges":excluded,
        "subset_verified":true,"warnings":warnings,"exports":[out],"sha256":digest,
        "forge_script":format!("external module = asset({}, assembly=true, sha256=\"{digest}\")",json!(out))}),
    )
}

pub fn summary() -> Value {
    Store::open()
        .map(|s| s.summary())
        .unwrap_or_else(|e| json!({"status":"unavailable","reason":e.to_string()}))
}
