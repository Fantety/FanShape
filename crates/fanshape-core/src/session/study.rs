//! Extra witnesses for independent parameter trials. Only the supervisor decides
//! whether a measurement meets a requirement. No optimistic empty scan.
use super::*;
use crate::{
    Engine, Kernel,
    build::dependencies,
    proximity::{self, Facts, State},
};
use fanshape_kernel::{ShapeSummary, geometry::Frame};
use serde::Serialize;
use std::collections::BTreeSet;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StudyRequest {
    pub(super) pairs: Arc<[[String; 2]]>,
    pub(super) endpoints: BTreeSet<String>,
    pub(super) rigid: BTreeSet<String>,
    pub(super) interference: bool,
    pub(super) stage: Option<PathBuf>,
}

type Pose = [[f64; 3]; 3];
type Scan = Vec<([String; 2], Result<Facts>)>;
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StudyReadings {
    frames: BTreeMap<String, Option<Pose>>,
    unchanged: BTreeMap<String, Option<bool>>,
    scan: Option<Result<Scan>>,
    pub(super) exchange: Option<Result<Json>>,
}

// This bounded full-selection study uses the same conservative bounds test as
// the single-pair kernel path. Recreate the complete manifest on receipt so a
// truncated, duplicated, or reordered response can never certify a pose.
fn candidates(parts: &BTreeMap<String, ShapeSummary>) -> Result<Vec<[String; 2]>> {
    if !(2..=128).contains(&parts.len()) {
        return Err(Error::new(
            "E_BUDGET",
            "study interference needs 2..128 visible solids",
        ));
    }
    let mut out = vec![];
    for (i, (a, x)) in parts.iter().enumerate() {
        for (b, y) in parts.iter().skip(i + 1) {
            if !proximity::disjoint(x, y) {
                if out.len() >= 256 {
                    return Err(Error::new(
                        "E_BUDGET",
                        "study interference permits 256 overlapping bounds per pose",
                    ));
                }
                out.push([a.clone(), b.clone()]);
            }
        }
    }
    Ok(out)
}

// Same resolved local recipe and datum bindings as the feature-reuse gate,
// not equal volume or matching world AABBs. Pin imported leaves by identity.
fn unchanged<K: Kernel>(base: &Engine<K>, case: &Engine<K>, name: &str) -> Option<bool> {
    let old = base.leaves.get(name)?;
    let new = case.leaves.get(name)?;
    if old.definition != new.definition || old.key != new.key {
        return Some(false);
    }
    if old.source["kind"] != "local" || new.source["kind"] != "local" {
        return Some(
            old.source == new.source && old.local.solid.summary() == new.local.solid.summary(),
        );
    }
    let def = &old.definition;
    Some(
        dependencies::same_geometry(
            base.expressions.parts.get(def)?,
            case.expressions.parts.get(def)?,
        ) && base.definitions.get(def)?.bindings == case.definitions.get(def)?.bindings,
    )
}
impl StudyRequest {
    pub(super) fn capture<K: Kernel>(
        &self,
        base: &Engine<K>,
        case: &mut Engine<K>,
        build: &BuildReport,
    ) -> StudyReadings {
        let frames = self
            .endpoints
            .iter()
            .map(|name| {
                (
                    name.clone(),
                    case.world_frame(name).map(|p| [p.origin(), p.u(), p.v()]),
                )
            })
            .collect();
        let unchanged = self
            .rigid
            .iter()
            .map(|name| (name.clone(), unchanged(base, case, name)))
            .collect();
        let scan = self.interference.then(|| {
            candidates(&build.parts).map(|names| {
                names
                    .into_iter()
                    .map(|pair| {
                        let result = proximity::interference(
                            case.kernel.as_ref(),
                            &case.parts[&pair[0]].solid,
                            &case.parts[&pair[1]].solid,
                        );
                        (pair, result)
                    })
                    .collect()
            })
        });
        StudyReadings {
            frames,
            unchanged,
            scan,
            exchange: self
                .stage
                .as_ref()
                .map(|path| study_step::stage(case, path)),
        }
    }
    pub(super) fn matches(&self, readings: &StudyReadings, build: &BuildReport) -> bool {
        if self.stage.is_some() != readings.exchange.is_some()
            || !readings.frames.keys().eq(&self.endpoints)
            || !readings.unchanged.keys().eq(&self.rigid)
            || !readings.frames.iter().all(|(k, p)| match p {
                None => build.assembly.is_none() || !build.parts.contains_key(k),
                Some([o, u, v]) => build.assembly.is_some() && Frame::new(*o, *u, *v).is_some(),
            })
            || !readings
                .unchanged
                .iter()
                .all(|(name, v)| v.is_some() == build.parts.contains_key(name))
        {
            return false;
        }
        match (&readings.scan, self.interference) {
            (None, false) => true,
            (Some(Err(e)), true) => candidates(&build.parts).is_err() && !e.reason.is_empty(),
            (Some(Ok(scan)), true) => candidates(&build.parts).is_ok_and(|expected| {
                scan.len() == expected.len()
                    && scan.iter().zip(expected).all(|((names, r), expected)| {
                        *names == expected
                            && match r {
                                Ok(f) => {
                                    f.consistent(&build.parts[&names[0]], &build.parts[&names[1]])
                                }
                                Err(e) => !e.code.is_empty() && !e.reason.is_empty(),
                            }
                    })
            }),
            _ => false,
        }
    }
}
impl StudyReadings {
    pub(super) fn frame(&self, name: &str) -> Option<Frame> {
        let [o, u, v] = self.frames.get(name).copied().flatten()?;
        Frame::new(o, u, v)
    }
    pub(super) fn append(&self, row: &mut Json, build: &BuildReport, base: &BuildReport) {
        let mut add = |result: Json| {
            let counter = match result["status"].as_str() {
                Some("pass") => "passed",
                Some("violation") => "violations",
                _ => "unresolved",
            };
            row[counter] = json!(row[counter].as_u64().unwrap_or(0) + 1);
            if counter == "unresolved" {
                row["unchecked"] = json!(row["unchecked"].as_u64().unwrap_or(0) + 1);
            }
            row["results"].as_array_mut().unwrap().push(result);
        };
        for (name, same) in &self.unchanged {
            let status = match same {
                Some(true) => "pass",
                Some(false) => "violation",
                None => "unresolved",
            };
            add(
                json!({"id":format!("rigid:{name}"),"type":"rigid_definition","part":name,"status":status,
            "baseline_mm3":base.parts.get(name).map(|s|s.volume),"current_mm3":build.parts.get(name).map(|s|s.volume),"same_local_definition":same}),
            );
        }
        if let Some(scan) = &self.scan {
            let mut violation = false;
            let mut unknown = scan.is_err();
            let mut pairs = vec![];
            if let Ok(scan) = scan {
                for ([a, b], r) in scan {
                    match r {
                        Ok(f) => {
                            violation |= f.state == State::Penetrating;
                            unknown |= f.state == State::Uncertain;
                            pairs.push(f.report((a, b)));
                        }
                        Err(e) => {
                            unknown = true;
                            pairs.push(json!({"a":a,"b":b,"state":"uncertain","error":e}));
                        }
                    }
                }
            }
            let status = if violation {
                "violation"
            } else if unknown {
                "unresolved"
            } else {
                "pass"
            };
            add(
                json!({"id":"study:interference","type":"no_penetration","status":status,"complete":!unknown}),
            );
            let n = build.parts.len();
            let total = n * n.saturating_sub(1) / 2;
            row["interference"] = json!({"complete":!unknown,"selected":n,"pair_count":total,
                "excluded_by_bounds":scan.as_ref().ok().map(|p|total-p.len()),
                "candidate_count":scan.as_ref().ok().map(Vec::len),"pairs":pairs,"scope":"all visible solids; disjoint bounds excluded; contact allowed"});
            if let Err(e) = scan {
                row["interference"]["error"] = json!(e);
            }
        }
    }
}
