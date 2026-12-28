//! Serializable worker protocol. Only state-changing requests produce a commit receipt.
use super::{AssetDetails, BuildRequest};
use crate::{
    Engine, Kernel, Query,
    acceptance::{Clearance, Pass, Plan},
    build::world::Placement,
};
use fanshape_kernel::{ShapeSummary, ValidationReport};
use fanshape_lang::{Error, Params, RadiusBinding, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;
use std::{collections::BTreeMap, path::PathBuf, sync::Arc};

// Only these fields are evidence for a commit. Leave descriptive metadata
// on the wire without allocating a second copy of the asset report.
#[derive(Deserialize)]
struct AssetEvidence<'a> {
    identity: &'a str,
    status: &'a str,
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
        #[serde(default, skip_serializing_if = "Option::is_none")]
        details: Option<AssetDetails>,
    },
    Measured {
        build: BuildReport,
        pairs: super::PairReadings,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        study: Option<Box<super::StudyReadings>>,
    },
    Cleared,
    Exported(ExportReport),
    // Read-only presentation payloads are never used to recover model state.
    Report(Json),
}
#[derive(Debug, Serialize, Deserialize)]
pub struct ExportReport {
    pub mesh_ms: Option<f64>,
    pub quality: Option<crate::MeshQuality>,
}
impl BuildReport {
    pub(super) fn verified_asset(&self, name: &str, expected: &str) -> bool {
        self.assets.get(name).is_some_and(|row| {
            row.is_object()
                && matches!(
                    AssetEvidence::deserialize(row),
                    Ok(AssetEvidence { identity, status: "verified" }) if identity == expected
                )
        })
    }
    pub(crate) fn placements_match(&self, delta: bool) -> bool {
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
                match &r.asset {
                    Some(id) => self.verified_asset(&b.part, id),
                    None if !self.assets.contains_key(&b.part) => {
                        self.assembly.as_ref().map_or_else(
                            || self.parts.contains_key(&b.part),
                            |a| a.definitions.binary_search(&b.part).is_ok(),
                        )
                    }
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
    pub(super) fn complete(
        &self,
        checks: &[Clearance],
        radii: &[RadiusBinding],
        profile: bool,
    ) -> bool {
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
    pub(super) fn mismatch() -> Error {
        Error::new("E_KERNEL", "unexpected worker response")
    }
    pub fn report(self) -> Result<Json> {
        match self {
            Self::Report(data) if data.is_object() => Ok(data),
            _ => Err(Self::mismatch()),
        }
    }
    pub(super) fn cleared(self) -> Result<()> {
        match self {
            Self::Cleared => Ok(()),
            _ => Err(Self::mismatch()),
        }
    }
    pub(super) fn exported(self) -> Result<ExportReport> {
        match self {
            Self::Exported(ms) => Ok(ms),
            _ => Err(Self::mismatch()),
        }
    }
}

#[derive(Serialize, Deserialize, Debug)]
pub enum Request {
    Isolated(Box<super::IsolatedTask>),
    Probe,
    Prepare {
        source: String,
        dir: PathBuf,
    },
    Layout(Box<crate::layout::Layout>),
    Build(BuildRequest),
    Sketch {
        files: BTreeMap<String, PathBuf>,
        source: String,
        name: String,
    },
    Preview(Box<super::CadPreview>),
    External {
        #[serde(default)]
        member_timeout_ms: Option<u64>,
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
impl Request {
    /// Verify the receipt before the supervisor updates its replay source.
    pub fn check_response(&self, response: Response) -> Result<Response> {
        let valid = match (self, &response) {
            (Self::Build(request), _) => request.accepts(&response),
            (Self::Layout(_), Response::Report(r)) => {
                r["mode"] == "layout"
                    && r["verified"] == false
                    && r["read_only"] == true
                    && r["capabilities"]["exact"] == false
            }
            (Self::Clear, Response::Cleared) => true,
            (Self::Export { profile, path, .. }, Response::Exported(report)) => {
                *profile == report.mesh_ms.is_some()
                    && report.mesh_ms.is_none_or(|x| x.is_finite() && x >= 0.)
                    && report.quality.is_some()
                        == matches!(super::ext(path).as_str(), "stl" | "png" | "fscene")
                    && report.quality.as_ref().is_none_or(|q| {
                        q.triangles > 0
                            && (1..=3).contains(&q.attempts)
                            && q.target_mm == crate::MESH_TOL
                            && q.estimated_mm.is_none_or(|d| d.is_finite() && d >= 0.)
                            && q.met_target == q.estimated_mm.is_some_and(|d| d <= q.target_mm)
                    })
            }
            (
                Self::Prepare { .. }
                | Self::Probe
                | Self::Inspect { .. }
                | Self::Isolated(_)
                | Self::Preview(_)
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
            Request::Build(request) => request.execute(self),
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
            Request::Preview(args) => {
                crate::external::preview(self.kernel.as_ref(), *args).map(Response::Report)
            }
            Request::Isolated(task) => {
                crate::external::isolated(self.kernel.as_ref(), *task).map(Response::Report)
            }
            Request::External {
                member_timeout_ms,
                path,
                sha256,
                member,
                query,
            } => crate::external::inspect(
                self,
                &path,
                sha256.as_deref(),
                member,
                query,
                member_timeout_ms,
            )
            .map(Response::Report),
            Request::Clear => {
                *self = Self::shared(self.kernel.clone());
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
                let quality = self.export_timed(
                    &path,
                    (part.as_deref(), &selection),
                    &view,
                    size,
                    preview.as_deref(),
                    mesh.as_mut(),
                )?;
                Ok(Response::Exported(ExportReport {
                    mesh_ms: mesh,
                    quality,
                }))
            }
        }
    }
}
