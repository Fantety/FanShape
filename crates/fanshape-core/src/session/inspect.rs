use super::*;
use crate::Query;
use fanshape_lang::spec;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Inspect {
    selection: Option<Vec<String>>,
    part: Option<String>,
    file: Option<PathBuf>,
    sha256: Option<String>,
    member: Option<u32>,
    topic: Option<String>,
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
impl<B: Backend> Session<B> {
    pub(super) fn inspect(&mut self, args: Inspect) -> Result<Json> {
        let Inspect {
            selection,
            part,
            file,
            sha256,
            member,
            topic,
            query,
            lint,
        } = args;
        if let Some(names) = &selection
            && (part.is_some()
                || file.is_some()
                || topic.is_some()
                || names.is_empty()
                || names.len() > 256
                || !matches!(query, None | Some(Query::Scene {} | Query::Bom { .. })))
        {
            return Err(invalid(
                "selection requires 1..256 roots for active summary, lint, scene or bom; omit part",
            ));
        }
        let selection = selection.unwrap_or_default();
        if matches!(query, Some(Query::Assets { .. } | Query::AssetDiff { .. })) {
            if part.is_some() || lint || topic.is_some() || member.is_some() || sha256.is_some() {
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
                || topic.is_some()
                || lint
                || query.as_ref().is_some_and(|q| {
                    !q.is_shape() && !matches!(q, Query::Reference(_) | Query::Export(_))
                })
            {
                return Err(invalid(
                    "external inspection accepts member, sha256 and faces/edges/section/features/adjacency/structure/relations/thickness, reference or export queries only",
                ).with_suggestion("inspect file alone to list external members; see topic=inspection"));
            }
            return self
                .backend
                .request(Request::External {
                    path,
                    sha256,
                    member,
                    query,
                })?
                .report();
        }
        if matches!(query, Some(Query::Export(_))) {
            return Err(invalid("export checks require a file; see topic=export"));
        }
        if sha256.is_some() || member.is_some() {
            return Err(invalid("member and sha256 require an external file"));
        }
        if let Some(t) = topic {
            if query.is_some() || lint || part.is_some() {
                return Err(invalid("use topic alone").with_suggestion(
                    "request documentation separately from model queries, lint and part filters",
                ));
            }
            let guide = spec(&t).ok_or_else(|| {
                invalid("unknown spec topic")
                    .with_suggestion("use inspect with topic=core for the topic index")
            })?;
            return Ok(json!({"spec":guide}));
        }
        if let Some(Query::Source { name, offset }) = query {
            if lint || part.is_some() {
                return Err(invalid(
                    "source requires only query with local name and optional offset",
                ));
            }
            let current = self.current.as_ref().ok_or_else(no_design)?;
            let d = fanshape_lang::source_declaration(&current.snapshot.source, &name)?;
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
                    if !cur.radii.is_empty() {
                        return Err(exact_dimensions_only());
                    }
                    (
                        cur.source.to_string(),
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
        if matches!(
            query,
            Some(Query::Compare(_) | Query::Reference(_) | Query::Reach(_))
        ) {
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
