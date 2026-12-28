//! One immutable input for commits, cold trials and replay. Execution options
//! and evidence requests are never persisted with a design.
use super::*;
use crate::{BuildOptions, Engine, Kernel, Query, acceptance::Clearance};
use fanshape_lang::{Asset, RadiusBinding};
use serde::Serialize;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Rules {
    #[serde(default, skip_serializing_if = "<[Clearance]>::is_empty")]
    pub checks: Arc<[Clearance]>,
    #[serde(default, skip_serializing_if = "<[RadiusBinding]>::is_empty")]
    pub radii: Arc<[RadiusBinding]>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BuildInput {
    pub(super) source: String,
    pub(super) files: BTreeMap<String, PathBuf>,
    pub(super) rules: Rules,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum TrialEvidence {
    Validation,
    AssetDiff,
    Pairs(Arc<[[String; 2]]>),
    Study(Arc<StudyRequest>),
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum BuildMode {
    Commit { placements: bool },
    Trial(TrialEvidence),
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BuildRequest {
    input: Arc<BuildInput>,
    mode: BuildMode,
    profile: bool,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct AssetDetails {
    pub(super) interfaces: Json,
    pub(super) features: BTreeMap<String, Json>,
}

impl BuildInput {
    pub(super) fn new(source: String, pins: &assets::Pins, rules: Rules) -> Arc<Self> {
        Arc::new(Self {
            source,
            files: pins.files(),
            rules,
        })
    }
    pub(super) fn request(self: &Arc<Self>, mode: BuildMode, profile: bool) -> BuildRequest {
        BuildRequest {
            input: self.clone(),
            mode,
            profile,
        }
    }
    pub(super) fn commit(
        self: &Arc<Self>,
        backend: &mut impl Backend,
        profile: bool,
        placements: bool,
    ) -> Result<BuildReport> {
        match self
            .request(BuildMode::Commit { placements }, profile)
            .run(backend)?
        {
            Response::Built(report) => Ok(report),
            _ => Err(Response::mismatch()),
        }
    }
    pub(super) fn trial(
        self: &Arc<Self>,
        backend: &mut impl Backend,
        evidence: TrialEvidence,
    ) -> Result<(BuildReport, Option<AssetDetails>)> {
        match self
            .request(BuildMode::Trial(evidence), false)
            .run(backend)?
        {
            Response::Trial { build, details } => Ok((build, details)),
            _ => Err(Response::mismatch()),
        }
    }
    fn accepts(
        &self,
        r: &BuildReport,
        profile: bool,
        details: Option<&AssetDetails>,
        measured_trial: bool,
    ) -> bool {
        if !r.complete(&self.rules.checks, &self.rules.radii, profile) {
            return false;
        }
        if measured_trial
            && !r.parts.iter().all(|(name, part)| {
                let validation = &r.validation[name];
                validation.self_intersection_checked
                    && fanshape_inspect::validate(part).is_ok()
                    && fanshape_inspect::check_measurement(part, &validation.measurement).is_ok()
            })
        {
            return false;
        }
        // Different trials can have identical asset IDs and pair names. Bind
        // measured receipts to the parameters compiled from this exact input.
        let assets = if measured_trial || !self.rules.radii.is_empty() {
            r.checked_source(self.source.clone(), &self.rules.radii)
                .map(|d| d.assets)
        } else if self.source.contains("external") {
            fanshape_lang::assets(&self.source)
        } else {
            Ok(BTreeMap::new())
        };
        assets.is_ok_and(|deps| {
            deps.len() == r.assets.len()
                && details.is_none_or(|d| d.covers(&deps))
                && deps.iter().all(|(name, a)| {
                    self.files.contains_key(&a.sha256) && r.verified_asset(name, &a.key())
                })
        })
    }
}

impl Request {
    pub fn replay(input: &Arc<BuildInput>) -> Self {
        Self::Build(input.request(BuildMode::Commit { placements: false }, false))
    }
    /// The supervisor installs this value only after checking the response.
    pub fn replay_after_success(
        &self,
        current: &Option<Arc<BuildInput>>,
    ) -> Option<Arc<BuildInput>> {
        match self {
            Self::Build(BuildRequest {
                input,
                mode: BuildMode::Commit { .. },
                ..
            }) => Some(input.clone()),
            Self::Clear => None,
            _ => current.clone(),
        }
    }
}

impl BuildRequest {
    pub(super) fn run(self, backend: &mut impl Backend) -> Result<Response> {
        // Custom/in-process backends have no transport envelope. Apply the
        // same gate as the supervisor before updating history or publishing.
        let response = backend.request(Request::Build(self.clone()))?;
        Request::Build(self).check_response(response)
    }
    pub(super) fn accepts(&self, response: &Response) -> bool {
        let (report, placements, details) = match (&self.mode, response) {
            (BuildMode::Commit { placements }, Response::Built(r)) => (r, *placements, None),
            (
                BuildMode::Trial(TrialEvidence::Pairs(expected)),
                Response::Measured {
                    build,
                    pairs,
                    study: None,
                },
            ) if pairs.matches(expected, &build.parts) => (build, false, None),
            (
                BuildMode::Trial(TrialEvidence::Study(q)),
                Response::Measured {
                    build,
                    pairs,
                    study: Some(readings),
                },
            ) if pairs.matches(&q.pairs, &build.parts) && q.matches(readings, build) => {
                (build, false, None)
            }
            (
                BuildMode::Trial(TrialEvidence::Validation),
                Response::Trial {
                    build,
                    details: None,
                },
            ) => (build, false, None),
            (
                BuildMode::Trial(TrialEvidence::AssetDiff),
                Response::Trial {
                    build,
                    details: Some(d),
                },
            ) => (build, false, Some(d)),
            _ => return false,
        };
        self.input.accepts(
            report,
            self.profile,
            details,
            matches!(response, Response::Measured { .. }),
        ) && report.placements_match(placements)
    }
    pub(super) fn execute<K: Kernel>(self, engine: &mut Engine<K>) -> Result<Response> {
        let BuildInput {
            source,
            files,
            rules,
        } = Arc::unwrap_or_clone(self.input);
        let mut loader = crate::assets::Loader::new(&files);
        match self.mode {
            BuildMode::Trial(evidence) => {
                let mut candidate = Engine::shared(engine.kernel.clone());
                let build = candidate.project(
                    source,
                    BuildOptions {
                        profile: self.profile,
                        placements: false,
                    },
                    &mut loader,
                    &rules,
                )?;
                let details = match evidence {
                    TrialEvidence::Pairs(pairs) => {
                        return Ok(Response::Measured {
                            build,
                            pairs: candidate.measure_pairs(&pairs),
                            study: None,
                        });
                    }
                    TrialEvidence::Study(q) => {
                        let study = Some(Box::new(q.capture(engine, &mut candidate, &build)));
                        return Ok(Response::Measured {
                            build,
                            pairs: candidate.measure_pairs(&q.pairs),
                            study,
                        });
                    }
                    TrialEvidence::Validation => None,
                    TrialEvidence::AssetDiff => Some(AssetDetails::capture(&candidate)?),
                };
                Ok(Response::Trial { build, details })
            }
            BuildMode::Commit { placements } => {
                let build = engine.project(
                    source,
                    BuildOptions {
                        profile: self.profile,
                        placements,
                    },
                    &mut loader,
                    &rules,
                )?;
                Ok(Response::Built(build))
            }
        }
    }
}

impl AssetDetails {
    fn covers(&self, deps: &BTreeMap<String, Asset>) -> bool {
        // Rigid groups have no single local shape. For each other dependency,
        // a reported analysis failure is evidence; an omitted result is not.
        let singles = deps
            .iter()
            .filter(|(_, a)| !a.assembly)
            .map(|(name, _)| name);
        self.interfaces.is_object()
            && self.features.keys().eq(singles)
            && self.features.values().all(|row| match row.get("error") {
                Some(error) => error["code"].is_string() && row.get("features").is_none(),
                None => row["features"].is_array(),
            })
    }

    fn capture<K: Kernel>(candidate: &Engine<K>) -> Result<Self> {
        let mut features = BTreeMap::new();
        for name in candidate.assets.keys() {
            if let Some(def) = candidate.definitions.get(name) {
                let p = &def.local;
                let q = Query::parse(json!({"kind":"features","limit":8}))?;
                let r = p
                    .analysis
                    .query(candidate.kernel.as_ref(), &p.solid, q, name)
                    .unwrap_or_else(|e| json!({"error":e}));
                features.insert(name.clone(), r);
            }
        }
        Ok(Self {
            interfaces: json!(candidate.datums),
            features,
        })
    }
}
