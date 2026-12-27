use super::*;

fn integer(x: f64, max: u32) -> Result<u32> {
    if x.fract() != 0. || x < 0. || x > max.into() {
        return Err("invalid reference integer".into());
    }
    Ok(x as u32)
}

pub(super) fn file(shape: Option<Shape>, data: &[f64]) -> Result<ReferenceFile<Shape>> {
    let &[members, roots, transferred] = data else {
        return Err("invalid reference counts".into());
    };
    Ok(ReferenceFile {
        catalog: shape.ok_or("missing reference catalog")?,
        members: integer(members, u32::MAX)?,
        roots: integer(roots, u32::MAX)?,
        transferred: integer(transferred, u32::MAX)?,
    })
}

pub(super) fn member(shape: Option<Shape>, d: &[f64]) -> Result<ReferenceMember<Shape>> {
    // TopAbs_ShapeEnum followed by 3x4 location, two flags, optional bounds,
    // path length, one-based child indices, and optional UTF-8 label bytes.
    let kinds = [
        "compound",
        "compsolid",
        "solid",
        "shell",
        "face",
        "wire",
        "edge",
        "vertex",
        "shape",
    ];
    if d.len() < 16 || d.iter().any(|x| !x.is_finite()) {
        return Err("invalid reference metadata".into());
    }
    let kind = kinds[integer(d[0], 8)? as usize];
    let location = std::array::from_fn(|i| std::array::from_fn(|j| d[1 + 4 * i + j]));
    let within_budget = integer(d[13], 1)? == 1;
    let (bbox, rest) = if integer(d[14], 1)? == 1 {
        if d.len() < 22 || (0..3).any(|i| d[15 + i] > d[18 + i]) {
            return Err("invalid reference bounds".into());
        }
        (Some([point(&d[15..]), point(&d[18..])]), &d[21..])
    } else {
        (None, &d[15..])
    };
    let (indices, bytes) = rest[1..]
        .split_at_checked(integer(rest[0], 32)? as usize)
        .ok_or("invalid occurrence path")?;
    let path = indices
        .iter()
        .map(|&i| integer(i, u32::MAX))
        .collect::<Result<_>>()?;
    let bytes = bytes
        .iter()
        .map(|&x| integer(x, 255).map(|n| n as u8))
        .collect::<Result<Vec<_>>>()?;
    let name = String::from_utf8(bytes)
        .ok()
        .filter(|s| !s.trim().is_empty());
    Ok(ReferenceMember {
        shape: shape.ok_or("missing reference member")?,
        kind,
        path,
        name,
        location,
        bbox,
        within_budget,
    })
}
