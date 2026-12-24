use super::*;
use crate::Query;
use fanshape_lang::spec;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Inspect {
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
            part,
            file,
            sha256,
            member,
            topic,
            query,
            lint,
        } = args;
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
            let source = match (code, file) {
                (Some(s), None) => s,
                (None, Some(path)) => load_source(&path)?.0,
                (None, None) => self
                    .current
                    .as_ref()
                    .ok_or_else(|| invalid("no active design, supply code or file"))?
                    .snapshot
                    .source
                    .to_string(),
                _ => return Err(invalid("expected either code or file")),
            };
            check_source(&source)?;
            return self
                .backend
                .request(Request::Sketch { source, name })?
                .report();
        }
        if matches!(
            query,
            Some(Query::Compare(_) | Query::Reference(_) | Query::Reach(_))
        ) {
            return self
                .backend
                .request(Request::Inspect { part, lint, query })?
                .report();
        }
        let current = self.current.as_ref().ok_or_else(no_design)?;
        let mut r = self
            .backend
            .request(Request::Inspect { part, lint, query })?
            .report()?;
        r["params"] = json!(current.report.params);
        Ok(r)
    }
}
