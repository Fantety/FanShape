//! Serializable worker protocol. Only state-changing requests produce a commit receipt.
use crate::{
    Engine, Kernel, Query,
    acceptance::{Clearance, Pass, Plan},
};
use fanshape_kernel::{ShapeSummary, ValidationReport};
use fanshape_lang::{Error, Params, RadiusBinding, Result};
use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};
use std::{collections::BTreeMap, path::PathBuf, sync::Arc};

/// One replayable input for plain, profiled, pinned and trial builds. Profiling
/// and trial mode are execution options, never part of the committed input.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BuildInput {
    pub(super) source: String,
    pub(super) files: BTreeMap<String, PathBuf>,
    #[serde(default, skip_serializing_if = "<[Clearance]>::is_empty")]
    pub(super) checks: Arc<[Clearance]>,
    #[serde(default, skip_serializing_if = "<[RadiusBinding]>::is_empty")]
    pub(super) radii: Arc<[RadiusBinding]>,
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Placement {
    pub definition: String,
    pub origin: [f64; 3],
    pub u: [f64; 3],
    pub v: [f64; 3],
}

#[derive(Debug, Serialize, Deserialize)]
pub struct BuildReport {
    // Optional worker evidence for changed occurrences. Not an input to replay.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) placements: BTreeMap<String, Placement>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) checks: Vec<Pass>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) readings: BTreeMap<String, crate::datum::binding::Reading>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub assets: Arc<BTreeMap<String, Json>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<Json>,
    pub valid: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub datum_warnings: Vec<Json>,
    pub params: Params,
    pub parts: BTreeMap<String, ShapeSummary>,
    pub rebuilt: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assembly: Option<Box<crate::assembly::Summary>>,
    pub validation: BTreeMap<String, ValidationReport>,
    pub reused_features: BTreeMap<String, usize>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub sketch_solve: BTreeMap<String, crate::sketch::Stats>,
}

#[derive(Debug, Serialize, Deserialize)]
pub enum Response {
    Built(BuildReport),
    Trial {
        build: BuildReport,
        interfaces: Json,
        features: BTreeMap<String, Json>,
    },
    Cleared,
    Exported(Option<f64>),
    // Read-only presentation payloads are never used to recover model state.
    Report(Json),
}
impl BuildReport {
    pub(super) fn placements_match(&self, delta: bool) -> bool {
        let Some(scene) = self.assembly.as_ref().filter(|_| delta) else {
            return self.placements.is_empty();
        };
        self.placements.keys().eq(&scene.changed_instances)
            && self.placements.values().all(|p| {
                scene.definitions.binary_search(&p.definition).is_ok()
                    && fanshape_kernel::geometry::Frame::new(p.origin, p.u, p.v).is_some()
            })
    }
    fn readings_match(&self, radii: &[RadiusBinding]) -> bool {
        self.readings.len() == radii.len()
            && radii.iter().all(|b| {
                let Some(r) = self.readings.get(&b.name) else {
                    return false;
                };
                if r.binding != *b || !r.valid() || self.params.contains_key(&b.name) {
                    return false;
                }
                match (&r.asset, self.assets.get(&b.part)) {
                    (Some(id), Some(a)) => a["identity"] == *id && a["status"] == "verified",
                    (None, None) => self.assembly.as_ref().map_or_else(
                        || self.parts.contains_key(&b.part),
                        |a| a.definitions.binary_search(&b.part).is_ok(),
                    ),
                    _ => false,
                }
            })
    }
    // Re-bind the selector and provenance for receipt verification and read-only
    // dependency inspection only. No builder or replay consumes these values.
    pub(super) fn checked_source(
        &self,
        source: String,
        radii: &[RadiusBinding],
    ) -> Result<fanshape_lang::Design> {
        let design = fanshape_lang::compile_with_radii(source, radii, |b, selector, ready| {
            let reading = self.readings.get(&b.name).ok_or_else(Response::mismatch)?;
            let (rule, _) =
                crate::FaceQuery::binding(selector, fanshape_kernel::SurfaceKind::Cylinder)?;
            if rule != reading.rule || ready.assets.get(&b.part).map(|a| a.key()) != reading.asset {
                return Err(Response::mismatch());
            }
            Ok(reading.face.radius)
        })?;
        if design.params != self.params {
            return Err(Response::mismatch());
        }
        Ok(design)
    }
    // A receipt must describe the whole committed model, not a partial diff.
    fn complete(&self, checks: &[Clearance], radii: &[RadiusBinding], profile: bool) -> bool {
        Plan::new(checks).is_ok_and(|plan| self.accepts(plan, radii, profile))
    }
    pub(crate) fn accepts(&self, plan: Plan<'_>, radii: &[RadiusBinding], profile: bool) -> bool {
        if !self.valid
            || profile != self.profile.is_some()
            || self.profile.as_ref().is_some_and(|p| !p.is_object())
            || (!self.checks.is_empty() && self.assembly.is_none())
            || !plan.verified(&self.checks, &self.parts)
            || !self.readings_match(radii)
            || self.parts.is_empty()
            || !self.parts.keys().eq(self.validation.keys())
            || !self.rebuilt.iter().eq(self.reused_features.keys())
            || !self
                .sketch_solve
                .keys()
                .all(|name| self.reused_features.contains_key(name))
        {
            return false;
        }
        let Some(a) = &self.assembly else {
            return self
                .rebuilt
                .iter()
                .all(|n| self.parts.contains_key(n) || self.assets.contains_key(n));
        };
        // In instance mode the rebuild list names definitions, never occurrences.
        a.instances
            == self
                .parts
                .keys()
                .map(|n| n.split('/').next().unwrap())
                .collect::<std::collections::BTreeSet<_>>()
                .len()
            && !a.definitions.is_empty()
            && a.definitions.windows(2).all(|w| w[0] < w[1])
            && a.definitions.iter().all(|n| !self.parts.contains_key(n))
            && self
                .rebuilt
                .iter()
                .all(|n| a.definitions.binary_search(n).is_ok())
            && a.changed_instances
                .iter()
                .all(|n| self.parts.contains_key(n))
            && a.changed_instances.windows(2).all(|w| w[0] < w[1])
            && a.drift_dof <= a.dof
            && a.dof <= 6 * a.instances
    }
}
impl Response {
    fn mismatch() -> Error {
        Error::new("E_KERNEL", "unexpected worker response")
    }
    pub fn report(self) -> Result<Json> {
        match self {
            Self::Report(data) if data.is_object() => Ok(data),
            _ => Err(Self::mismatch()),
        }
    }
    pub(super) fn built(
        self,
        checks: &[Clearance],
        radii: &[RadiusBinding],
        profile: bool,
    ) -> Result<BuildReport> {
        match self {
            Self::Built(r) if r.complete(checks, radii, profile) => Ok(r),
            _ => Err(Self::mismatch()),
        }
    }
    pub(super) fn trial(self, checks: &[Clearance], radii: &[RadiusBinding]) -> Result<Json> {
        match self {
            Self::Trial {
                build,
                interfaces,
                features,
            } if build.complete(checks, radii, false) => Ok(
                json!({"build":build,"interfaces":interfaces,"assets":build.assets,"features":features}),
            ),
            _ => Err(Self::mismatch()),
        }
    }
    pub(super) fn cleared(self) -> Result<()> {
        match self {
            Self::Cleared => Ok(()),
            _ => Err(Self::mismatch()),
        }
    }
    pub(super) fn exported(self) -> Result<Option<f64>> {
        match self {
            Self::Exported(ms) => Ok(ms),
            _ => Err(Self::mismatch()),
        }
    }
}

#[derive(Serialize, Deserialize, Debug)]
pub enum Request {
    Probe,
    Prepare {
        source: String,
        dir: PathBuf,
    },
    Layout(Box<crate::layout::Layout>),
    Build {
        input: Arc<BuildInput>,
        profile: bool,
        trial: bool,
        #[serde(default)]
        delta: bool,
    },
    Sketch {
        files: BTreeMap<String, PathBuf>,
        source: String,
        name: String,
    },
    External {
        path: PathBuf,
        sha256: Option<String>,
        member: Option<u32>,
        query: Option<Query>,
    },
    Clear,
    Inspect {
        #[serde(default)]
        selection: Vec<String>,
        part: Option<String>,
        lint: bool,
        query: Option<Query>,
    },
    Export {
        #[serde(default)]
        selection: Vec<String>,
        path: PathBuf,
        part: Option<String>,
        view: String,
        #[serde(default)]
        preview: Option<Box<crate::Preview>>,
        size: usize,
        #[serde(default)]
        profile: bool,
    },
}
impl BuildInput {
    fn accepts(&self, r: &BuildReport, profile: bool) -> bool {
        if !r.complete(&self.checks, &self.radii, profile) {
            return false;
        }
        let assets = if !self.radii.is_empty() {
            r.checked_source(self.source.clone(), &self.radii)
                .map(|d| d.assets)
        } else if self.source.contains("external") {
            fanshape_lang::assets(&self.source)
        } else {
            return r.assets.is_empty();
        };
        assets.is_ok_and(|deps| {
            deps.len() == r.assets.len()
                && deps.iter().all(|(name, a)| {
                    self.files.contains_key(&a.sha256)
                        && r.assets.get(name).is_some_and(|row| {
                            row["identity"] == a.key() && row["status"] == "verified"
                        })
                })
        })
    }
}
impl Request {
    /// Verify the receipt before the supervisor updates its replay source.
    pub fn check_response(&self, response: Response) -> Result<Response> {
        let valid = match (self, &response) {
            (
                Self::Build {
                    input,
                    profile,
                    trial: false,
                    delta,
                },
                Response::Built(r),
            )
            | (
                Self::Build {
                    input,
                    profile,
                    trial: true,
                    delta,
                },
                Response::Trial { build: r, .. },
            ) => input.accepts(r, *profile) && r.placements_match(*delta),
            (Self::Layout(_), Response::Report(r)) => {
                r["mode"] == "layout"
                    && r["verified"] == false
                    && r["read_only"] == true
                    && r["capabilities"]["exact"] == false
            }
            (Self::Clear, Response::Cleared) => true,
            (Self::Export { profile, .. }, Response::Exported(ms)) => {
                *profile == ms.is_some() && ms.is_none_or(|x| x.is_finite() && x >= 0.)
            }
            (
                Self::Prepare { .. }
                | Self::Probe
                | Self::Inspect { .. }
                | Self::External { .. }
                | Self::Sketch { .. },
                Response::Report(data),
            ) => data.is_object(),
            _ => false,
        };
        if valid {
            Ok(response)
        } else {
            Err(Response::mismatch())
        }
    }
}
pub trait Backend {
    fn request(&mut self, request: Request) -> Result<Response>;
}
impl<K: Kernel> Backend for Engine<K> {
    fn request(&mut self, r: Request) -> Result<Response> {
        match r {
            Request::Build {
                input,
                profile,
                trial,
                delta,
            } => {
                let BuildInput {
                    source,
                    files,
                    checks,
                    radii,
                } = Arc::unwrap_or_clone(input);
                let mut loader = crate::assets::Loader::new(&files);
                if trial {
                    let mut candidate = Self::shared(self.kernel.clone());
                    let build = candidate.project(source, profile, &mut loader, &checks, &radii)?;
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
                    Ok(Response::Trial {
                        build,
                        interfaces: json!(candidate.datums),
                        features,
                    })
                } else {
                    let mut build = self.project(source, profile, &mut loader, &checks, &radii)?;
                    if delta && let (Some(summary), Some(scene)) = (&build.assembly, &self.assembly)
                    {
                        for path in &summary.changed_instances {
                            let root = path.split('/').next().unwrap();
                            let pose = self.leaves[path].pose;
                            build.placements.insert(
                                path.clone(),
                                Placement {
                                    definition: scene.instances[root].definition.clone(),
                                    origin: pose.origin(),
                                    u: pose.u(),
                                    v: pose.v(),
                                },
                            );
                        }
                    }
                    Ok(Response::Built(build))
                }
            }
            Request::Prepare { source, dir } => {
                self.prepare_cache(&source, &dir).map(Response::Report)
            }
            Request::Layout(args) => args.run().map(Response::Report),
            Request::Probe => self.probe().map(Response::Report),
            Request::Sketch {
                source,
                name,
                files,
            } => crate::sketch::inspect(self.kernel.clone(), &source, &name, &files)
                .map(Response::Report),
            Request::External {
                path,
                sha256,
                member,
                query,
            } => crate::external::inspect(self, &path, sha256.as_deref(), member, query)
                .map(Response::Report),
            Request::Clear => {
                self.parts.clear();
                self.leaves.clear();
                self.assets.clear();
                self.asset_report.clear();
                self.definitions.clear();
                self.datums.clear();
                self.paths.clear();
                self.sources = Default::default();
                self.sketch_sources = Default::default();
                self.datum_warnings.clear();
                self.assembly = None;
                Ok(Response::Cleared)
            }
            Request::Inspect {
                part,
                selection,
                lint,
                query,
            } => self
                .inspect_query(part.as_deref(), &selection, lint, query)
                .map(Response::Report),
            Request::Export {
                selection,
                path,
                part,
                view,
                preview,
                size,
                profile,
            } => {
                let mut mesh = profile.then_some(0.);
                self.export_timed(
                    &path,
                    (part.as_deref(), &selection),
                    &view,
                    size,
                    preview.as_deref(),
                    mesh.as_mut(),
                )?;
                Ok(Response::Exported(mesh))
            }
        }
    }
}
