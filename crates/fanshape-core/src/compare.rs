//! Temporary world-space comparisons. No reference handle survives the request.
mod reach;
use crate::{
    Engine, ValidatedSolid,
    diagnostic::query_error,
    external::Catalog,
    query::{self, Compare, CompareObject},
};
use fanshape_kernel::{
    Kernel, TOL,
    geometry::{Frame, norm, sub},
};
use fanshape_lang::{Error, Result, invalid};
use serde_json::{Value as Json, json};
use std::{
    collections::{BTreeMap, BTreeSet, btree_map::Entry},
    path::Path,
};

pub(super) fn check_clearance(clearance: f64) -> Result<()> {
    if !(0.0..=1e9).contains(&clearance) {
        return Err(invalid("clearance must be in 0..=1e9 mm"));
    }
    Ok(())
}

fn object_ids(objects: &[CompareObject], clearance: f64) -> Result<BTreeMap<&String, usize>> {
    if !(2..=16).contains(&objects.len()) {
        return Err(Error::new("E_BUDGET", "expected 2..16 objects"));
    }
    check_clearance(clearance)?;
    let mut ids = BTreeMap::new();
    for (i, item) in objects.iter().enumerate() {
        if item.id.trim().is_empty()
            || item.id.len() > 128
            || item.id.chars().any(char::is_control)
            || ids.insert(&item.id, i).is_some()
        {
            return Err(invalid(
                "expected distinct nonempty object ids up to 128 bytes",
            ));
        }
    }
    Ok(ids)
}

fn pairs(q: &Compare) -> Result<Vec<[usize; 2]>> {
    let ids = object_ids(&q.objects, q.clearance)?;
    let count = ids.len();
    if q.pairs.as_ref().map_or(count * (count - 1) / 2, Vec::len) > 64 {
        return Err(Error::new("E_BUDGET", "compare supports at most 64 pairs"));
    }
    let Some(requested) = &q.pairs else {
        return Ok((0..count)
            .flat_map(|i| (i + 1..count).map(move |j| [i, j]))
            .collect());
    };
    if requested.is_empty() {
        return Err(invalid("omit pairs for all pairs"));
    }
    let mut seen = BTreeSet::new();
    requested
        .iter()
        .map(|[a, b]| {
            let (Some(&i), Some(&j)) = (ids.get(a), ids.get(b)) else {
                return Err(invalid("unknown compare object id"));
            };
            if i == j || !seen.insert((i.min(j), i.max(j))) {
                return Err(invalid("duplicate or self pair"));
            }
            Ok([i, j])
        })
        .collect()
}

fn transform(item: &CompareObject) -> Result<Option<Frame>> {
    let Some(to) = &item.to else {
        if item.from.is_some() {
            return Err(invalid("from requires a target frame to"));
        }
        return Ok(None);
    };
    let mut pose = to.frame()?;
    if let Some(from) = &item.from {
        pose = pose.compose(from.frame()?.inverse());
    }
    if pose.origin().iter().any(|x| x.abs() > 1e9) {
        return Err(invalid("mapped origin outside ±1e9 mm"));
    }
    Frame::new(pose.origin(), pose.u(), pose.v())
        .map(Some)
        .ok_or_else(|| invalid("invalid frame mapping"))
}

pub(super) fn measure<K: Kernel>(
    k: &K,
    a: &ValidatedSolid<K::Shape>,
    b: &ValidatedSolid<K::Shape>,
    names: (&str, &str),
    clearance: f64,
) -> Result<Json> {
    let closest = k.closest(a.shape(), b.shape()).map_err(query_error)?;
    let distance = closest.distance;
    let [p, q] = closest.points;
    if distance < 0. || (norm(sub(p, q)) - distance).abs() > TOL.position(distance) {
        return Err(Error::new(
            "E_MEASUREMENT",
            "distance witness disagrees with measurement",
        ));
    }
    // Distance and common volume are separate observations. An overlap
    // failure must not silently remove the closest pose from a trajectory.
    let mut result = query::classify_interference(k, a, b, names, distance).unwrap_or_else(|e| {
        let mut partial = unchecked(names, &e);
        partial["distance"] = json!(distance);
        partial["length_tolerance"] = json!(TOL.length);
        partial["distance_only"] = json!(true);
        partial
    });
    let meets = match result["state"].as_str() {
        Some("penetrating") => Some(false),
        Some("contact") => Some(clearance == 0.),
        Some("separated") if (distance - clearance).abs() > TOL.length => {
            Some(distance > clearance)
        }
        _ => None,
    };
    result["closest"] = json!(closest.points);
    result["meets_clearance"] = json!(meets);
    Ok(result)
}

pub(super) fn unchecked(names: (&str, &str), error: &Error) -> Json {
    json!({"a":names.0, "b":names.1, "state":"unchecked", "meets_clearance":null, "error":error})
}

struct Scene<S> {
    solids: Vec<ValidatedSolid<S>>,
    objects: Vec<Json>,
}

impl<K: Kernel> Engine<K> {
    fn prepare_scene(&self, items: &[CompareObject], clearance: f64) -> Result<Scene<K::Shape>> {
        let transforms = items.iter().map(transform).collect::<Result<Vec<_>>>()?;
        let mut catalogs = BTreeMap::<&Path, Catalog<K::Shape>>::new();
        let mut remaining = 256 * 1024 * 1024;
        let mut solids = Vec::new();
        let mut objects = Vec::new();
        for (item, pose) in items.iter().zip(transforms) {
            let (solid, source) = match (
                &item.part,
                item.file.as_deref(),
                item.sha256.as_deref(),
                item.member,
            ) {
                (Some(name), None, None, None) => {
                    (self.part(name)?.solid.clone(), json!({"part":name}))
                }
                (None, Some(path), Some(hash), Some(member @ 1..)) => {
                    let count = catalogs.len();
                    let file = match catalogs.entry(path) {
                        Entry::Occupied(entry) => entry.into_mut(),
                        Entry::Vacant(entry) => {
                            if count >= 4 {
                                return Err(Error::new(
                                    "E_BUDGET",
                                    "expected at most four reference files",
                                ));
                            }
                            let file =
                                Catalog::read(self.kernel.as_ref(), path, Some(hash), remaining)
                                    .map_err(|e| e.at(0, &item.id))?;
                            remaining -= file.bytes;
                            entry.insert(file)
                        }
                    };
                    if !hash.eq_ignore_ascii_case(&file.digest) {
                        return Err(Error::new(
                            "E_ASSET_CHANGED",
                            "inconsistent SHA-256 for the same file",
                        ));
                    }
                    let solid = file
                        .solid(self.kernel.as_ref(), member)
                        .map_err(|e| e.at(0, &item.id))?;
                    (
                        solid,
                        json!({"file":path,"sha256":file.digest,"reference_member":member}),
                    )
                }
                _ => {
                    return Err(invalid(
                        "each object requires either part or file + sha256 + reference member",
                    ));
                }
            };
            let solid = match pose {
                Some(frame) => self.place(&solid, frame)?,
                None => solid,
            };
            let bbox = solid.summary().bbox;
            let keepout = [
                bbox[0].map(|x| x - clearance),
                bbox[1].map(|x| x + clearance),
            ];
            objects.push(json!({
                "id":item.id, "source":source, "transform":pose, "bbox":bbox,
                "keepout_bbox":keepout, "validation":solid.report()
            }));
            solids.push(solid);
        }
        Ok(Scene { objects, solids })
    }
    pub(super) fn compare(&self, request: Compare) -> Result<Json> {
        let pairs = pairs(&request)?;
        let Scene { objects, solids } = self.prepare_scene(&request.objects, request.clearance)?;
        let mut results = Vec::new();
        for [i, j] in pairs {
            let names = (
                request.objects[i].id.as_str(),
                request.objects[j].id.as_str(),
            );
            let pair = measure(
                self.kernel.as_ref(),
                &solids[i],
                &solids[j],
                names,
                request.clearance,
            );
            results.push(pair.unwrap_or_else(|e| unchecked(names, &e)));
        }
        let unresolved = results
            .iter()
            .filter(|r| r["meets_clearance"].is_null())
            .count();
        Ok(json!({
            "mode":"compare", "scope":"selected_pairs_fixed_pose", "units":"mm",
            "clearance":request.clearance, "objects":objects, "pairs":results, "unresolved":unresolved
        }))
    }
}
