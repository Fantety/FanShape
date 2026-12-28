use super::*;
use crate::{Query, QueryScope};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Inspect {
    selection: Option<Vec<String>>,
    steps: Option<PathBuf>,
    part: Option<String>,
    file: Option<PathBuf>,
    sha256: Option<String>,
    member: Option<u32>,
    member_timeout_ms: Option<u64>,
    #[serde(default, deserialize_with = "parse_query")]
    query: Option<Query>,
    #[serde(default)]
    lint: bool,
}
fn parse_query<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<Query>, D::Error> {
    Option::<Json>::deserialize(d)?
        .map(Query::parse)
        .transpose()
        .map_err(|e| serde::de::Error::custom(e.reason))
}
fn verifies_member(q: &Query) -> bool {
    match q {
        Query::Reference(r)
        | Query::Node {
            reference: Some(r), ..
        } => r.verify.unwrap_or(true),
        Query::Batch { queries } => queries.iter().any(|v| {
            matches!(v["kind"].as_str(), Some("node" | "reference"))
                && Query::parse(v.clone()).is_ok_and(|q| verifies_member(&q))
        }),
        _ => false,
    }
}
impl<B: Backend> Session<B> {
    pub(super) fn inspect(&mut self, args: Inspect) -> Result<Json> {
        let Inspect {
            steps,
            selection,
            part,
            file,
            sha256,
            member,
            member_timeout_ms,
            query,
            lint,
        } = args;
        if steps.is_some() && (file.is_some() || !matches!(query, Some(Query::Study { .. }))) {
            return Err(invalid("steps require a design study"));
        }
        if let Some(ms) = member_timeout_ms
            && (ms == 0
                || ms > ResourceBudget::current().timeout_ms
                || file.is_none()
                || member.is_some()
                || !query.as_ref().is_some_and(verifies_member))
        {
            return Err(invalid(
                "member_timeout_ms needs a verifying reference, node or batch query and a positive limit within the global timeout",
            ));
        }
        let scope = query.as_ref().map(|q| q.spec().scope);
        if let Some(names) = &selection
            && (part.is_some()
                || file.is_some()
                || names.is_empty()
                || !matches!(scope, None | Some(QueryScope::Selection)))
        {
            return Err(invalid(
                "selection requires nonempty roots for active summary, lint, scene, fit or bom; omit part",
            ));
        }
        let selection = selection.unwrap_or_default();
        if scope == Some(QueryScope::Project) {
            if part.is_some() || lint || member.is_some() || sha256.is_some() {
                return Err(invalid("asset query takes only a project file"));
            }
            let (src, diff) = match query.unwrap() {
                Query::Assets { file } => (file, None),
                Query::AssetDiff {
                    name,
                    path,
                    member,
                    part,
                    file,
                } => (
                    file,
                    Some((
                        name,
                        assets::Update {
                            path: path.map(|p| p.to_string_lossy().into_owned()),
                            member,
                            part,
                            sha256: None,
                        },
                    )),
                ),
                _ => unreachable!(),
            };
            if src.is_some() && file.is_some() {
                return Err(invalid("provide only one project file"));
            }
            return self.asset_query(src.or(file), diff);
        }
        if let Some(path) = file {
            if part.is_some()
                || lint
                || !matches!(scope, None | Some(QueryScope::Shape | QueryScope::External))
            {
                return Err(invalid(
                    "external inspection accepts member, sha256 and faces/edges/section/features/adjacency/structure/relations/thickness, reference or export queries only",
                ).with_suggestion("inspect file alone to list external members; see topic=inspection"));
            }
            let mut report = self
                .backend
                .request(Request::External {
                    member_timeout_ms,
                    path: path.clone(),
                    sha256,
                    member,
                    query,
                })?
                .report()?;
            if report["mode"] == "export_check"
                && let Some(output) = self.outputs.get(&export::target_key(&path))
                && let Some(digest) = &output.digest
            {
                let matches = report["asset"]["sha256"].as_str() == Some(digest);
                let status = if !matches {
                    "unknown"
                } else if output.revision == self.revision {
                    "current_revision"
                } else {
                    "stale_revision"
                };
                report["provenance"] = json!({"status":status,"last_export_revision":output.revision,"digest_match":matches});
            }
            return Ok(report);
        }
        if matches!(query, Some(Query::Export(_))) {
            return Err(invalid("export checks require a file; see topic=export"));
        }
        if sha256.is_some() || member.is_some() {
            return Err(invalid("member and sha256 require an external file"));
        }
        if let Some(Query::Study {
            cases,
            checks,
            measurements,
            rigid,
            interference,
        }) = query
        {
            if lint || part.is_some() {
                return Err(invalid("study requires the complete active design"));
            }
            let rigid = if rigid.len() == 1 && rigid[0] == "*" {
                self.current
                    .as_ref()
                    .ok_or_else(no_design)?
                    .report
                    .parts
                    .keys()
                    .cloned()
                    .collect()
            } else {
                if rigid.iter().any(|name| name == "*") {
                    return Err(invalid("use * alone in study.rigid"));
                }
                rigid
            };
            return self.trial(
                &cases,
                &checks,
                Some(trial::Options {
                    steps: steps.as_deref(),
                    measurements: &measurements,
                    rigid: &rigid,
                    interference,
                }),
            );
        }
        if let Some(Query::Trial { candidates, checks }) = query {
            if lint || part.is_some() {
                return Err(invalid("trial requires only candidates and shared checks"));
            }
            return self.trial(&candidates, &checks, None);
        }
        if let Some(Query::Source { name, offset }) = query {
            if lint || part.is_some() {
                return Err(invalid(
                    "source requires only query with local name and optional offset",
                ));
            }
            let current = self.current.as_ref().ok_or_else(no_design)?;
            let d = fanshape_lang::source_declaration(&current.snapshot.input.source, &name)?;
            if offset >= d.text.len() || !d.text.is_char_boundary(offset) {
                return Err(invalid(
                    "offset must be a UTF-8 boundary inside the declaration",
                ));
            }
            let mut end = (offset + 8192).min(d.text.len());
            while !d.text.is_char_boundary(end) {
                end -= 1;
            }
            let mut result = json!({"name":name,"kind":d.kind,"line":d.line,"span":[d.span.start,d.span.end],
                "source":&d.text[offset..end],"offset":offset,"bytes":d.text.len(),"truncated":end < d.text.len()});
            if end < d.text.len() {
                result["next_offset"] = json!(end);
            }
            return Ok(result);
        }
        if let Some(Query::Sketch {
            name,
            code,
            file,
            instance: None,
        }) = query
        {
            if lint || part.is_some() {
                return Err(invalid(
                    "use sketch query with name and optional code or file",
                ));
            }
            let (source, base, existing) = match (code, file) {
                (Some(s), None) => (s, PathBuf::from("."), None),
                (None, Some(p)) => {
                    let (text, p) = load_source(&p)?;
                    (text, p.parent().unwrap().to_owned(), None)
                }
                (None, None) => {
                    let cur = &self.current.as_ref().ok_or_else(no_design)?.snapshot;
                    if !cur.input.rules.radii.is_empty() {
                        return Err(exact_dimensions_only());
                    }
                    (
                        cur.input.source.to_string(),
                        cur.base.clone(),
                        Some(cur.pins.clone()),
                    )
                }
                _ => return Err(invalid("expected either code or file")),
            };
            check_source(&source)?;
            let pins = match existing {
                Some(pins) => pins,
                None => Arc::new(assets::Pins::load(&source, &base, None, None, None, None)?),
            };
            return self
                .backend
                .request(Request::Sketch {
                    source,
                    name,
                    files: pins.files(),
                })?
                .report();
        }
        if matches!(scope, Some(QueryScope::Standalone | QueryScope::External)) {
            return self
                .backend
                .request(Request::Inspect {
                    part,
                    selection,
                    lint,
                    query,
                })?
                .report();
        }
        let current = self.current.as_ref().ok_or_else(no_design)?;
        let mut r = self
            .backend
            .request(Request::Inspect {
                part,
                selection,
                lint,
                query,
            })?
            .report()?;
        r["params"] = json!(current.report.params);
        Ok(r)
    }
}
