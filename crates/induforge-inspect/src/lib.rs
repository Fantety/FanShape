use induforge_kernel::*;
pub fn validate(a: &ShapeSummary) -> Result<()> {
    if a.solids != 1 {
        return Err(KernelError::new(
            KernelErrorKind::Topology,
            format!("topology: expected one closed solid, got {}", a.solids),
        ));
    }
    if !(a.volume > 0. && a.area > 0. && a.volume.is_finite() && a.area.is_finite())
        || a.bbox
            .iter()
            .flatten()
            .chain(&a.centroid)
            .any(|x| !x.is_finite())
        || a.size.iter().any(|v| !v.is_finite() || *v <= 0.)
    {
        return Err(KernelError::new(
            KernelErrorKind::Measurement,
            "measurement: nonfinite or nonpositive solid properties",
        ));
    }
    Ok(())
}
pub fn changed(before: f64, after: f64, op: Boolean) -> Result<()> {
    let delta = after - before;
    let epsilon = TOL.volume + TOL.integration * before.max(after);
    if match op {
        Boolean::Add => delta <= epsilon,
        Boolean::Cut | Boolean::Intersect => delta >= -epsilon,
    } {
        Err(KernelError::new(
            KernelErrorKind::Boolean,
            format!("{op:?} had no measurable effect"),
        ))
    } else {
        Ok(())
    }
}
pub fn rim(s: &str) -> std::result::Result<i32, String> {
    match s {
        "top_outer" => Ok(1),
        "top_inner" => Ok(2),
        "bottom_outer" => Ok(-1),
        "bottom_inner" => Ok(-2),
        _ => Err(format!("unknown rim: {s}")),
    }
}
pub fn axis(s: &str) -> std::result::Result<Vector3, String> {
    match s {
        "x" => Ok([1., 0., 0.]),
        "y" => Ok([0., 1., 0.]),
        "z" => Ok([0., 0., 1.]),
        _ => Err(format!("unknown axis: {s}")),
    }
}
pub fn named(e: &Edge, s: &str) -> std::result::Result<bool, String> {
    Ok(match s {
        "vertical" => e.kind == GeometryKind::Line && TOL.parallel(e.axis[2]),
        "horizontal" => e.kind == GeometryKind::Line && e.axis[2].abs() < TOL.direction,
        "top" => e.rim > 0,
        "bottom" => e.rim < 0,
        "all" => true,
        _ => e.rim == rim(s)?,
    })
}

pub fn check_measurement(a: &ShapeSummary, m: &MeasurementReport) -> Result<()> {
    if !(m.volume_error >= 0.
        && m.volume_error <= TOL.volume + TOL.relative * a.volume
        && m.area_error >= 0.
        && m.area_error <= TOL.area + TOL.relative * a.area)
    {
        return Err(KernelError::new(
            KernelErrorKind::Measurement,
            "integration uncertainty exceeds tolerance",
        ));
    }
    for i in 0..3 {
        let [lo, hi] = a.bbox.map(|b| b[i]);
        let tol = TOL.position(lo.abs().max(hi.abs()));
        if (hi - lo - a.size[i]).abs() > tol || a.centroid[i] < lo - tol || a.centroid[i] > hi + tol
        {
            return Err(KernelError::new(
                KernelErrorKind::Measurement,
                "inconsistent centroid or bounds",
            ));
        }
    }
    if a.volume > a.size.iter().product::<f64>() * (1. + TOL.relative) + TOL.volume {
        return Err(KernelError::new(
            KernelErrorKind::Measurement,
            "volume exceeds enclosing box",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_uncertain_or_inconsistent_measurements() {
        let mut s = ShapeSummary {
            solids: 1,
            volume: 1.,
            area: 6.,
            bbox: [[0.; 3], [1.; 3]],
            size: [1.; 3],
            centroid: [0.5; 3],
            faces: 6,
            edges: 12,
        };
        let mut m = MeasurementReport {
            volume_error: 0.,
            area_error: 0.,
            refinement_order: 0,
        };
        check_measurement(&s, &m).unwrap();
        m.volume_error = 1e-4;
        assert!(check_measurement(&s, &m).is_err());
        m.volume_error = 0.;
        m.area_error = f64::NAN;
        assert!(check_measurement(&s, &m).is_err());
        m.area_error = 0.;
        s.centroid[0] = 1.1;
        assert!(check_measurement(&s, &m).is_err());
        s.centroid[0] = 0.5;
        s.volume = 2.;
        assert!(check_measurement(&s, &m).is_err());
        assert!(changed(1., 1. + 1e-12, Boolean::Add).is_err());
    }
}
