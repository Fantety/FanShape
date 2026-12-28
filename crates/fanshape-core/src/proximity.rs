//! Pair facts are independent of the requested clearance and the wire format.
use crate::{
    ValidatedSolid,
    diagnostic::{classified, query_error},
};
use fanshape_kernel::{
    Closest, Kernel, Point3, ShapeSummary, TOL,
    geometry::{norm, sub},
};
use fanshape_lang::{Error, Result, invalid};
use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};

pub(super) fn check_clearance(clearance: f64) -> Result<()> {
    if !(0.0..=1e9).contains(&clearance) {
        return Err(invalid("clearance must be in 0..=1e9 mm"));
    }
    Ok(())
}

/// Declaration order is the severity order for a sampled motion frame.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum State {
    Separated,
    Contact,
    Uncertain,
    Penetrating,
}
impl State {
    pub fn label(self) -> &'static str {
        match self {
            Self::Separated => "separated",
            Self::Contact => "contact",
            Self::Uncertain => "uncertain",
            Self::Penetrating => "penetrating",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Facts {
    pub state: State,
    pub distance: f64,
    common_volume: f64,
    volume_error: f64,
}
impl Facts {
    pub(crate) fn classify(
        distance: f64,
        volume: f64,
        error: f64,
        apart: bool,
        limit: f64,
    ) -> Result<Self> {
        if ![distance, volume, error]
            .iter()
            .all(|x| x.is_finite() && *x >= 0.)
            || volume > limit + TOL.volume + TOL.relative * limit
        {
            return Err(Error::new(
                "E_MEASUREMENT",
                "inconsistent distance or common volume",
            ));
        }
        let state = if volume > TOL.volume + error && distance <= TOL.length {
            State::Penetrating
        } else if volume == 0. && distance > TOL.length {
            State::Separated
        } else if volume == 0. && distance == 0. && !apart {
            State::Contact
        } else {
            State::Uncertain
        };
        Ok(Self {
            state,
            distance,
            common_volume: volume,
            volume_error: error,
        })
    }

    /// None is unresolved, including the entire tolerance band at the limit.
    fn meets(&self, clearance: f64) -> Option<bool> {
        match self.state {
            State::Penetrating => Some(false),
            State::Contact => Some(clearance == 0.),
            State::Separated if (self.distance - clearance).abs() > TOL.length => {
                Some(self.distance > clearance)
            }
            _ => None,
        }
    }

    /// Reconstruct the classification at the worker boundary, not just a pass flag.
    pub(crate) fn consistent(&self, a: &ShapeSummary, b: &ShapeSummary) -> bool {
        let apart = disjoint(a, b);
        if apart && self.common_volume != 0. {
            return false;
        }
        Self::classify(
            self.distance,
            self.common_volume,
            self.volume_error,
            apart,
            a.volume.min(b.volume),
        )
        .is_ok_and(|f| f.state == self.state)
    }
    pub fn proves(&self, a: &ShapeSummary, b: &ShapeSummary, min: f64) -> bool {
        self.consistent(a, b) && self.meets(min) == Some(true)
    }

    pub fn report(&self, (a, b): (&str, &str)) -> Json {
        json!({"a":a,"b":b,"state":self.state.label(),"distance":self.distance,
            "common_volume":self.common_volume,"volume_error":self.volume_error,"length_tolerance":TOL.length})
    }
}

pub(crate) fn disjoint(aa: &ShapeSummary, bb: &ShapeSummary) -> bool {
    // Only disjoint bounds can exclude containment without a common-solid check.
    (0..3).any(|i| {
        aa.bbox[0][i] > bb.bbox[1][i] + TOL.length || bb.bbox[0][i] > aa.bbox[1][i] + TOL.length
    })
}

fn with_distance<K: Kernel>(
    k: &K,
    a: &ValidatedSolid<K::Shape>,
    b: &ValidatedSolid<K::Shape>,
    distance: f64,
) -> Result<Facts> {
    let (aa, bb) = (a.summary(), b.summary());
    let apart = disjoint(aa, bb);
    let (volume, error) = if apart {
        (0., 0.)
    } else {
        k.overlap(a.shape(), b.shape())
            .map_err(|s| classified("E_BOOLEAN_FAILED", s))?
    };
    Facts::classify(distance, volume, error, apart, aa.volume.min(bb.volume))
}

/// Fixed interference and motion need no closest-point witnesses.
pub(crate) fn interference<K: Kernel>(
    k: &K,
    a: &ValidatedSolid<K::Shape>,
    b: &ValidatedSolid<K::Shape>,
) -> Result<Facts> {
    let distance = k.distance(a.shape(), b.shape()).map_err(query_error)?;
    with_distance(k, a, b, distance)
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) enum Measurement {
    Complete(Facts, [Point3; 2]),
    // A failed overlap still contributes to the measured minimum, never a pass.
    Unchecked(Error, Option<Closest>),
}
impl Measurement {
    /// A missing solid can only have an unchecked reading, never a distance.
    pub(crate) fn consistent(&self, parts: [Option<&ShapeSummary>; 2]) -> bool {
        let (distance, points) = match self {
            Self::Unchecked(e, _) if e.code.is_empty() || e.reason.is_empty() => return false,
            Self::Unchecked(_, None) => return true,
            Self::Unchecked(_, Some(c)) => (c.distance, c.points),
            Self::Complete(f, points) => {
                let [Some(a), Some(b)] = parts else {
                    return false;
                };
                if !f.consistent(a, b) {
                    return false;
                }
                (f.distance, *points)
            }
        };
        valid_distance(distance, points)
            && parts.into_iter().zip(points).all(|(part, point)| {
                part.is_some_and(|p| {
                    point.iter().enumerate().all(|(axis, &x)| {
                        let tol = TOL.position(x.abs());
                        p.bbox[0][axis] - tol <= x && x <= p.bbox[1][axis] + tol
                    })
                })
            })
    }
    fn witnessed(closest: Closest, facts: Result<Facts>) -> Self {
        match facts {
            Ok(facts) => Self::Complete(facts, closest.points),
            Err(e) => Self::Unchecked(e, Some(closest)),
        }
    }
    pub fn distance(&self) -> Option<f64> {
        match self {
            Self::Complete(facts, _) => Some(facts.distance),
            Self::Unchecked(_, closest) => closest.as_ref().map(|c| c.distance),
        }
    }
    pub fn meets(&self, clearance: f64) -> Option<bool> {
        match self {
            Self::Complete(facts, _) => facts.meets(clearance),
            Self::Unchecked(..) => None,
        }
    }
    pub fn report(&self, (a, b): (&str, &str), clearance: f64) -> Json {
        let mut pair = self.evidence((a, b));
        pair["meets_clearance"] = json!(self.meets(clearance));
        pair
    }
    pub fn evidence(&self, (a, b): (&str, &str)) -> Json {
        match self {
            Self::Complete(facts, points) => {
                let mut pair = facts.report((a, b));
                pair["closest"] = json!(points);
                pair
            }
            Self::Unchecked(error, closest) => {
                let mut pair = json!({"a":a,"b":b,"state":"unchecked","error":error});
                if let Some(c) = closest {
                    pair["distance"] = json!(c.distance);
                    pair["length_tolerance"] = json!(TOL.length);
                    pair["distance_only"] = json!(true);
                    pair["closest"] = json!(c.points);
                }
                pair
            }
        }
    }
}

fn valid_distance(distance: f64, [p, q]: [Point3; 2]) -> bool {
    let delta = norm(sub(p, q)) - distance;
    distance >= 0. && delta.is_finite() && delta.abs() <= TOL.position(distance)
}

pub(crate) fn measure<K: Kernel>(
    k: &K,
    a: &ValidatedSolid<K::Shape>,
    b: &ValidatedSolid<K::Shape>,
) -> Measurement {
    let closest = match k.closest(a.shape(), b.shape()) {
        Ok(c) => c,
        Err(e) => return Measurement::Unchecked(query_error(e), None),
    };
    let distance = closest.distance;
    if !valid_distance(distance, closest.points) {
        return Measurement::Unchecked(
            Error::new(
                "E_MEASUREMENT",
                "distance witness disagrees with measurement",
            ),
            None,
        );
    }
    Measurement::witnessed(closest, with_distance(k, a, b, distance))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn threshold_is_not_a_pass_and_contact_is_not_penetration() {
        for (gap, expected) in [
            (0.60, Some(true)),
            (0.50, None),
            (0.5 + TOL.length / 2., None),
            (0.5 - TOL.length / 2., None),
            (0.18, Some(false)),
        ] {
            let facts = Facts::classify(gap, 0., 0., true, 1.).unwrap();
            assert_eq!(facts.state, State::Separated);
            assert_eq!(facts.meets(0.5), expected);
        }
        let contact = Facts::classify(0., 0., 0., false, 1.).unwrap();
        assert_eq!(contact.state, State::Contact);
        assert_eq!(contact.meets(0.), Some(true));
        assert_eq!(contact.meets(0.5), Some(false));
        let contained = Facts::classify(0., 1., 0., false, 1.).unwrap();
        assert_eq!(contained.state, State::Penetrating);
        assert_eq!(contained.meets(0.), Some(false));
        for (gap, volume, error, apart) in [
            (TOL.length, 0., 0., false),
            (0., 0.01, 0.02, false),
            (0., 0., 0., true),
        ] {
            let uncertain = Facts::classify(gap, volume, error, apart, 1.).unwrap();
            assert_eq!(uncertain.state, State::Uncertain);
            assert_eq!(uncertain.meets(0.), None);
        }
        assert!(Facts::classify(0., 2., 0., false, 1.).is_err());
        assert!(Facts::classify(f64::NAN, 0., 0., false, 1.).is_err());
    }
    #[test]
    fn incomplete_measurements_never_approve_clearance_or_invent_a_volume() {
        let error = Error::new("E_BOOLEAN_FAILED", "no overlap result");
        let closest = Closest {
            distance: 2.,
            points: [[0.; 3], [0., 0., 2.]],
        };
        let partial = Measurement::witnessed(closest, Err(error.clone()));
        let missing = Measurement::Unchecked(error, None);
        for (m, distance) in [(partial, Some(2.)), (missing, None)] {
            assert_eq!(m.distance(), distance);
            assert_eq!(m.meets(0.5), None);
            let report = m.report(("a", "b"), 0.5);
            assert_eq!(report["state"], "unchecked");
            assert_eq!(report.get("meets_clearance"), Some(&Json::Null));
            assert!(report.get("common_volume").is_none() && report.get("volume_error").is_none());
            assert_eq!(report["distance"].as_f64(), distance);
            for key in ["distance_only", "closest", "length_tolerance", "distance"] {
                assert_eq!(report.get(key).is_some(), distance.is_some());
            }
        }
    }
    #[test]
    fn frame_priority_is_independent_of_pair_order() {
        use State::*;
        for [low, high] in [
            [Separated, Contact],
            [Contact, Uncertain],
            [Uncertain, Penetrating],
        ] {
            assert_eq!(low.max(high), high);
            assert_eq!(high.max(low), high);
        }
    }
}
