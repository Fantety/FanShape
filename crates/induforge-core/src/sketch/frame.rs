use super::*;
use induforge_kernel::Point3;
fn vector(c: &Call, key: &str, default: Point3) -> Result<Point3> {
    let Some(v) = c.args.get(key) else {
        return Ok(default);
    };
    let [a, b, d] = v.list()? else {
        return Err(invalid("frame vectors require three coordinates"));
    };
    Ok([a.num()?, b.num()?, d.num()?])
}
pub(crate) fn read(c: &Call) -> Result<Option<Frame>> {
    let inline = ["origin", "u", "v"].iter().any(|k| c.args.contains_key(*k));
    if let Some(frame) = c.args.get("frame") {
        if inline {
            return Err(invalid("frame conflicts with origin/u/v"));
        }
        return read(frame.call()?);
    }
    if !inline {
        return Ok(None);
    }
    let origin = vector(c, "origin", [0.; 3])?;
    if origin.iter().any(|v| v.abs() > 1e9) {
        return Err(error("frame origin outside ±1e9 mm"));
    }
    let u = vector(c, "u", [1., 0., 0.])?;
    let v = vector(c, "v", [0., 1., 0.])?;
    Frame::new(origin, u, v)
        .map(Some)
        .ok_or_else(|| error("sketch u and v must be nonzero and perpendicular"))
}
