//! Bind selectors once on source geometry. Compare measured signatures, not
//! IDs or a second application of the (possibly much tighter) source filter.
use super::both;
use crate::{ExportInterface, ValidatedSolid, diagnostic::query_error};
use fanshape_kernel::{
    Face, Kernel, Point3, Side, SurfaceKind, TOL, TopologyFace,
    geometry::{along, dot, norm, sub, unit},
};
use fanshape_lang::{Error, Result};
use serde::Serialize;
use serde_json::{Value as Json, json};
use std::collections::BTreeMap;

#[derive(Serialize)]
pub(super) struct Signature {
    #[serde(flatten)]
    face: Face,
    #[serde(skip_serializing_if = "Option::is_none")]
    side: Option<Side>,
    #[serde(skip_serializing_if = "Option::is_none")]
    axis_ends: Option<[Point3; 2]>,
}

impl Signature {
    fn read(f: &TopologyFace) -> Option<Self> {
        let mut face = f.face.clone();
        face.axis = unit(face.axis)?;
        if face.id == 0
            || face.wires == 0
            || face.area <= 0.
            || !face.area.is_finite()
            || !norm(face.centroid).is_finite()
        {
            return None;
        }
        let (side, axis_ends) = match face.kind {
            SurfaceKind::Plane => (None, None),
            SurfaceKind::Cylinder => {
                let range = f.axial_range?;
                if !face.radius.is_finite() || face.radius <= 0. || range[0] >= range[1] {
                    return None;
                }
                let axis_point = f.axis_point?;
                let ends = range.map(|t| along(axis_point, face.axis, t));
                if !ends.iter().all(|p| norm(*p).is_finite()) {
                    return None;
                }
                (Some(f.side?), Some(ends))
            }
            _ => return None,
        };
        Some(Self {
            face,
            side,
            axis_ends,
        })
    }

    // Orient the two axial intervals consistently, including reversed axes.
    // Partial cylinders have off-axis centroids: never substitute one for the axis.
    fn delta(&self, b: &Self) -> Option<f64> {
        let a = &self.face;
        let cosine = dot(a.axis, b.face.axis);
        if a.kind != b.face.kind
            || self.side != b.side
            || !TOL.parallel(cosine)
            || a.wires != b.face.wires
            || (a.area - b.face.area).abs() > TOL.area + TOL.relative * a.area
        {
            return None;
        }
        let mut distance = norm(sub(a.centroid, b.face.centroid));
        if let (Some(left), Some(mut right)) = (self.axis_ends, b.axis_ends) {
            if cosine < 0. {
                right.reverse();
            }
            distance = distance.max((a.radius - b.face.radius).abs());
            for (x, y) in left.into_iter().zip(right) {
                distance = distance.max(norm(sub(x, y)));
            }
        } else if cosine < 0. {
            return None;
        }
        Some(distance)
    }
}

fn load<K: Kernel>(k: &K, s: &ValidatedSolid<K::Shape>) -> Result<Vec<TopologyFace>> {
    let faces = k.topology(s.shape()).map_err(query_error)?.faces;
    if faces.len() != s.summary().faces as usize {
        return Err(Error::new("E_TOPOLOGY", "inconsistent face count"));
    }
    Ok(faces)
}

pub(super) type Bindings = Result<Vec<Result<Signature>>>;

pub(super) fn bind<K: Kernel>(
    k: &K,
    s: &ValidatedSolid<K::Shape>,
    rules: &[&ExportInterface],
) -> Bindings {
    let topology = load(k, s)?;
    let faces: Vec<_> = topology.iter().map(|t| t.face.clone()).collect();
    Ok(rules
        .iter()
        .map(|r| {
            let found = r.face.candidates(&faces, &r.id)?;
            let [face] = found.as_slice() else {
                return Err(Error::new(
                    "E_SELECTION",
                    format!("expected one source face, found {}", found.len()),
                ));
            };
            topology
                .iter()
                .find(|t| t.face.id == face.id)
                .and_then(Signature::read)
                .ok_or_else(|| Error::new("E_MEASUREMENT", "incomplete analytic source face"))
        })
        .collect())
}

pub(super) fn compare<K: Kernel>(
    k: &K,
    s: &ValidatedSolid<K::Shape>,
    rules: &[&ExportInterface],
    bindings: &Bindings,
) -> (Option<bool>, Json) {
    let unavailable = |e: &Error| (None, json!({"matches":null,"error":e}));
    let sources = match bindings {
        Ok(v) => v,
        Err(e) => return unavailable(e),
    };
    let faces = match load(k, s) {
        Ok(v) => v,
        Err(e) => return unavailable(&e),
    };
    let mut used = BTreeMap::new();
    let mut results = Vec::new();
    let mut decision = Some(true);
    for (rule, source) in rules.iter().zip(sources) {
        let mut item = json!({"id":rule.id,"matches":null});
        let outcome = match source {
            Err(e) => {
                item["error"] = json!(e);
                None
            }
            Ok(a) => {
                item["source"] = json!(a);
                let mut nearest: Option<(f64, Signature)> = None;
                let mut count = 0;
                let mut incomplete = false;
                for f in faces.iter().filter(|f| f.face.kind == a.face.kind) {
                    let Some(b) = Signature::read(f) else {
                        incomplete = true;
                        continue;
                    };
                    let Some(delta) = a.delta(&b) else {
                        continue;
                    };
                    if delta <= rule.tolerance {
                        count += 1;
                    }
                    if nearest.as_ref().is_none_or(|(d, _)| delta < *d) {
                        nearest = Some((delta, b));
                    }
                }
                item["candidate_count"] = json!(count);
                if let Some((d, b)) = &nearest {
                    item["nearest"] = json!(b);
                    item["max_length_delta"] = json!(d);
                }
                if incomplete || count > 1 {
                    item["reason"] = json!("incomplete or ambiguous analytic readback faces");
                    None
                } else if count == 0 {
                    item["reason"] =
                        json!("no analytic face within the requested signature tolerances");
                    Some(false)
                } else {
                    let (_, b) = nearest.unwrap();
                    if used
                        .insert(b.face.id, a.face.id)
                        .is_some_and(|prev| prev != a.face.id)
                    {
                        item["reason"] = json!("distinct source faces share a readback candidate");
                        None
                    } else {
                        Some(true)
                    }
                }
            }
        };
        decision = both(decision, outcome);
        item["matches"] = json!(outcome);
        results.push(item);
    }
    (decision, json!({"matches":decision,"items":results}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interval_ends_are_axis_based_and_invariant_to_parameter_reversal() {
        let mut surface = TopologyFace {
            face: Face {
                id: 1,
                kind: SurfaceKind::Cylinder,
                centroid: [1., 0., 4.],
                area: 25.,
                radius: 2.,
                wires: 1,
                axis: [0., 0., 1.],
            },
            side: Some(Side::Inner),
            axis_point: Some([0., 0., 0.]),
            axial_range: Some([0., 8.]),
            loops: Vec::new(),
        };
        let a = Signature::read(&surface).unwrap();
        surface.face.axis = [0., 0., -1.];
        surface.axis_point = Some([0., 0., 12.]);
        surface.axial_range = Some([4., 12.]);
        assert_eq!(a.delta(&Signature::read(&surface).unwrap()), Some(0.));
        surface.axis_point = Some([0.5, 0., 12.]);
        assert_eq!(a.delta(&Signature::read(&surface).unwrap()), Some(0.5));
        surface.side = Some(Side::Outer);
        assert_eq!(a.delta(&Signature::read(&surface).unwrap()), None);
        surface.axis_point = None;
        assert!(Signature::read(&surface).is_none());
    }
}
