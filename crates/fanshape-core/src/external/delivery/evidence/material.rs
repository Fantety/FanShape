//! Directional material differences in world space, in mm³. The integration
//! estimates are not guarantees about the Boolean kernel's geometric tolerance.
use super::both;
use crate::{ValidatedSolid, diagnostic::query_error};
use fanshape_kernel::{Kernel, KernelError, TOL};
use serde_json::{Value as Json, json};

type Volume = (f64, f64); // value and absolute integration error

pub(super) fn measure<K: Kernel>(
    k: &K,
    a: &ValidatedSolid<K::Shape>,
    b: &ValidatedSolid<K::Shape>,
) -> (Option<bool>, Json) {
    let volume =
        |s: &ValidatedSolid<K::Shape>| (s.summary().volume, s.report().measurement.volume_error);
    let overlap = k.overlap(a.shape(), b.shape());
    let distance = matches!(overlap, Ok((0., _))).then(|| k.distance(a.shape(), b.shape()));
    if let Err(e) = &overlap
        && e.kind == fanshape_kernel::KernelErrorKind::Boolean
        && e.message.contains("UnableToOrientTheShape")
    {
        return conservative(
            volume(a),
            volume(b),
            k.subset_overlap(a.shape(), b.shape()),
            e.clone(),
        );
    }
    let (matches, data) = compare(volume(a), volume(b), overlap);
    // Some coincident curved B-Reps yield an empty common without a kernel
    // error. Count that as a difference only with independent separation.
    if let Some(distance) = distance {
        return confirm_empty(matches, data, distance);
    }
    (matches, data)
}

// Only a sufficient condition: a lower bound on the common volume gives
// upper bounds on both directional differences, never proof of mismatch.
fn conservative(
    a: Volume,
    b: Volume,
    overlap: Result<Volume, KernelError>,
    primary: KernelError,
) -> (Option<bool>, Json) {
    let (decision, mut subset) = compare(a, b, overlap);
    let confirmed =
        decision.filter(|ok| *ok && subset["common_volume"].as_f64().is_some_and(|v| v > 0.));
    subset["matches"] = json!(confirmed);
    if confirmed.is_none() {
        for side in ["source_only", "readback_only"] {
            if let Some(row) = subset.get_mut(side) {
                row["matches"] = Json::Null;
            }
        }
    }
    (
        confirmed,
        json!({"matches":confirmed,"method":"conservative_subset","primary_error":query_error(primary),
        "scope":"Removed neighborhoods count against both original volume limits; an insufficient bound is unresolved.","subset":subset}),
    )
}

fn confirm_empty(
    matches: Option<bool>,
    mut data: Json,
    distance: Result<f64, KernelError>,
) -> (Option<bool>, Json) {
    match distance {
        Ok(d) => {
            data["distance_mm"] = json!(d);
            if d.is_finite() && d > TOL.length && matches == Some(false) {
                return (matches, data);
            }
        }
        Err(e) => data["error"] = json!(query_error(e)),
    }
    data["reason"] = json!("empty intersection without independent separation evidence");
    data["matches"] = Json::Null;
    for side in ["source_only", "readback_only"] {
        if let Some(row) = data.get_mut(side) {
            row["matches"] = Json::Null;
        }
    }
    (None, data)
}

fn valid((v, e): Volume) -> bool {
    v.is_finite() && v >= 0. && e >= 0. && e <= TOL.volume + TOL.relative * v
}

fn difference((v, e): Volume, (common, error): Volume) -> Option<(Option<bool>, Json)> {
    let delta = v - common;
    // Reported quadrature errors can be zero. Use the same integration
    // scale as Boolean volume conservation, not the looser pass threshold.
    let numerical_floor = TOL.volume + TOL.integration * v.max(common);
    let uncertainty = e + error + numerical_floor;
    let threshold = TOL.volume + TOL.relative * v;
    if delta < -uncertainty || !(delta + uncertainty).is_finite() {
        return None;
    }
    let range = [(delta - uncertainty).max(0.), delta + uncertainty];
    let matches = if range[1] <= threshold {
        Some(true)
    } else if range[0] > threshold {
        Some(false)
    } else {
        None
    };
    Some((
        matches,
        json!({"volume":v,"volume_error":e,"difference":delta,"error":uncertainty,"numerical_floor":numerical_floor,
        "range":range,"threshold":threshold,"matches":matches}),
    ))
}

fn compare(a: Volume, b: Volume, overlap: Result<Volume, KernelError>) -> (Option<bool>, Json) {
    let common = match overlap {
        Ok(v) => v,
        Err(e) => return (None, json!({"matches":null,"error":query_error(e)})),
    };
    let mut out = json!({"common_volume":common.0,"common_error":common.1,"matches":null});
    if [a, b, common].into_iter().all(valid)
        && a.0 > 0.
        && b.0 > 0.
        && let (Some((left, source)), Some((right, readback))) =
            (difference(a, common), difference(b, common))
    {
        let matches = both(left, right);
        out["source_only"] = source;
        out["readback_only"] = readback;
        out["matches"] = json!(matches);
        if matches.is_none() {
            out["reason"] = json!("integration range crosses volume threshold");
        }
        (matches, out)
    } else {
        out["reason"] = json!("invalid volume, integration error or inconsistent intersection");
        (None, out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_subset_can_only_prove_a_positive_bound() {
        let a = (100., 0.);
        for (overlap, expected) in [
            (Ok((99.99999, 0.)), Some(true)),
            (Ok((99., 0.)), None),
            (Ok((0., 0.)), None),
            (Err("subset failure".into()), None),
        ] {
            let (ok, data) = conservative(a, a, overlap, "primary failure".into());
            assert_eq!(ok, expected);
            assert_eq!(data["subset"]["matches"], json!(expected));
            assert_eq!(data["subset"]["readback_only"]["matches"], json!(expected));
            assert!(data["primary_error"].is_object());
        }
    }
    #[test]
    fn both_directions_and_all_integration_errors_affect_the_decision() {
        let a = (100., 0.);
        let (ok, data) = compare(a, (100.00008, 0.), Ok((99.99996, 0.)));
        assert_eq!(ok, Some(false));
        assert_eq!(data["source_only"]["matches"], true);
        assert_eq!(data["readback_only"]["matches"], false);
        let (ok, data) = compare(a, (100., 0.00003), Ok((99.99994, 0.00002)));
        assert_eq!(ok, None);
        assert_eq!(data["source_only"]["matches"], true);
        assert_eq!(data["readback_only"]["matches"], Json::Null);
        assert_eq!(compare(a, a, Ok((100. + 1e-13, 0.))).0, Some(true));
    }
    #[test]
    fn tiny_exchange_roundoff_is_not_a_contradiction_or_a_wider_pass_band() {
        let a = (100., 0.);
        assert_eq!(compare(a, a, Ok((100. + 1e-10, 0.))).0, Some(true));
        assert_eq!(compare(a, a, Ok((100. + 1e-6, 0.))).0, None);
        assert_eq!(compare(a, a, Ok((100. - 1e-4, 0.))).0, None);
    }
    #[test]
    fn an_empty_common_needs_independent_separation() {
        let (decision, data) = compare((100., 0.), (100., 0.), Ok((0., 0.)));
        assert_eq!(confirm_empty(decision, data.clone(), Ok(1.)).0, Some(false));
        for d in [
            Ok(0.),
            Ok(TOL.length),
            Ok(f64::INFINITY),
            Err("distance failed".into()),
        ] {
            let (status, report) = confirm_empty(decision, data.clone(), d);
            assert_eq!(status, None);
            assert!(report["source_only"]["matches"].is_null() && report["matches"].is_null());
        }
    }
    #[test]
    fn bad_intersections_are_never_success_or_shape_mismatch() {
        let a = (100., 0.);
        for v in [
            (101., 0.),
            (-1., 0.),
            (f64::NAN, 0.),
            (100., -1.),
            (100., 1.),
            (0., f64::INFINITY),
        ] {
            assert_eq!(compare(a, a, Ok(v)).0, None);
        }
        let (ok, data) = compare(a, a, Err("intersection failed".into()));
        assert_eq!(ok, None);
        assert_eq!(data["error"]["code"], "E_KERNEL");
    }
}
