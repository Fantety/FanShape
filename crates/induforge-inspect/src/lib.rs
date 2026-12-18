use induforge_kernel::*;
pub fn validate(a: &ShapeSummary) -> Result<()> {
    if a.solids != 1
        || !(a.volume > 0. && a.area > 0. && a.volume.is_finite() && a.area.is_finite())
        || a.bbox
            .iter()
            .flatten()
            .chain(&a.centroid)
            .any(|x| !x.is_finite())
        || a.size.iter().any(|v| !v.is_finite() || *v <= 0.)
    {
        return Err(format!(
            "expected one closed finite solid, got {}",
            a.solids
        ));
    }
    Ok(())
}
pub fn changed(before: f64, after: f64, op: Boolean) -> Result<()> {
    let delta = (after - before) / before.max(after);
    let epsilon = 16. * f64::EPSILON;
    if match op {
        Boolean::Add => delta <= epsilon,
        Boolean::Cut | Boolean::Intersect => delta >= -epsilon,
    } {
        Err(format!("{op:?} had no measurable effect"))
    } else {
        Ok(())
    }
}
pub fn rim(s: &str) -> Result<i32> {
    match s {
        "top_outer" => Ok(1),
        "top_inner" => Ok(2),
        "bottom_outer" => Ok(-1),
        "bottom_inner" => Ok(-2),
        _ => Err(format!("unknown rim: {s}")),
    }
}
pub fn axis(s: &str) -> Result<Vector3> {
    match s {
        "x" => Ok([1., 0., 0.]),
        "y" => Ok([0., 1., 0.]),
        "z" => Ok([0., 0., 1.]),
        _ => Err(format!("unknown axis: {s}")),
    }
}
pub fn named(e: &Edge, s: &str) -> Result<bool> {
    Ok(match s {
        "vertical" => e.kind == GeometryKind::Line && e.axis[2].abs() > 1. - DESIGN_TOL,
        "horizontal" => e.kind == GeometryKind::Line && e.axis[2].abs() < DESIGN_TOL,
        "top" => e.rim > 0,
        "bottom" => e.rim < 0,
        "all" => true,
        _ => e.rim == rim(s)?,
    })
}
