//! Serializable worker protocol. Only state-changing requests produce a commit receipt.
use crate::{Engine, Kernel, Query};
use fanshape_kernel::{ShapeSummary, ValidationReport};
use fanshape_lang::{Error, Params, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;
use std::{collections::BTreeMap, path::PathBuf};

#[derive(Debug, Serialize, Deserialize)]
pub struct BuildReport {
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
    Cleared,
    Exported(Option<f64>),
    // Read-only presentation payloads are never used to recover model state.
    Report(Json),
}
impl BuildReport {
    // A receipt must describe the whole committed model, not a partial diff.
    fn complete(&self) -> bool {
        if !self.valid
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
            return self.rebuilt.iter().all(|n| self.parts.contains_key(n));
        };
        // In instance mode the rebuild list names definitions, never occurrences.
        a.instances == self.parts.len()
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
    pub(super) fn built(self) -> Result<BuildReport> {
        match self {
            Self::Built(r) if r.complete() => Ok(r),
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
    Build(String),
    ProfileBuild(String),
    Sketch {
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
        part: Option<String>,
        lint: bool,
        query: Option<Query>,
    },
    Export {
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
            (Self::Build(_), Response::Built(report)) => {
                report.complete() && report.profile.is_none()
            }
            (Self::ProfileBuild(_), Response::Built(report)) => {
                report.complete() && report.profile.as_ref().is_some_and(Json::is_object)
            }
            (Self::Clear, Response::Cleared) => true,
            (Self::Export { profile, .. }, Response::Exported(ms)) => {
                *profile == ms.is_some() && ms.is_none_or(|x| x.is_finite() && x >= 0.)
            }
            (
                Self::Probe | Self::Inspect { .. } | Self::External { .. } | Self::Sketch { .. },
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
            Request::Probe => self.probe().map(Response::Report),
            Request::Build(s) => self.build(s, false).map(Response::Built),
            Request::ProfileBuild(s) => self.build(s, true).map(Response::Built),
            Request::Sketch { source, name } => {
                crate::sketch::inspect(&self.kernel, &source, &name).map(Response::Report)
            }
            Request::External {
                path,
                sha256,
                member,
                query,
            } => crate::external::inspect(self, &path, sha256.as_deref(), member, query)
                .map(Response::Report),
            Request::Clear => {
                self.parts.clear();
                self.definitions.clear();
                self.datums.clear();
                self.paths.clear();
                self.sources = Default::default();
                self.sketch_sources = Default::default();
                self.datum_warnings.clear();
                self.assembly = None;
                Ok(Response::Cleared)
            }
            Request::Inspect { part, lint, query } => self
                .inspect_query(part.as_deref(), lint, query)
                .map(Response::Report),
            Request::Export {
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
                    part.as_deref(),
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
