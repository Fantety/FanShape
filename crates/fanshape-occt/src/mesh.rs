use super::*;

// The bridge checks for finite numbers before decoding the variable-stride rows.
pub(super) fn decode(data: &[f64], settings: MeshSettings) -> Result<MeshSample> {
    let [error, fallbacks, count, rows @ ..] = data else {
        return Err("missing mesh header".into());
    };
    let stride = if settings.shading { 6 } else { 3 };
    let mut chunks = rows.chunks_exact(3 * stride);
    let n = chunks.len();
    if n == 0
        || !chunks.remainder().is_empty()
        || *count != n as f64
        || n > settings.triangle_limit as usize
        || !(*error == -1. || *error >= 0.)
        || *fallbacks != (*fallbacks as usize) as f64
        || *fallbacks > (3 * n) as f64
        || (!settings.shading && *fallbacks != 0.)
    {
        return Err("invalid mesh header".into());
    }
    let mut triangles = Vec::with_capacity(n);
    let mut normals = Vec::with_capacity(if settings.shading { n } else { 0 });
    for row in &mut chunks {
        triangles.push(std::array::from_fn(|i| point(&row[i * stride..])));
        if settings.shading {
            let ns = [point(&row[3..]), point(&row[9..]), point(&row[15..])];
            if ns.iter().any(|&v| (geometry::dot(v, v) - 1.).abs() > 1e-5) {
                return Err("invalid mesh normal".into());
            }
            normals.push(ns.map(|v| v.map(|x| x as f32)));
        }
    }
    Ok(MeshSample {
        triangles,
        normals,
        estimated_mm: (*error >= 0.).then_some(*error),
        fallback_corners: *fallbacks as usize,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_inconsistent_header_stride_and_directions() {
        let settings = MeshSettings {
            deflection: 0.05,
            boundary_angle: 14.,
            interior_angle: 18.,
            triangle_limit: 1,
            shading: true,
        };
        let valid = [
            -1., 0., 1., 0., 0., 0., 0., 0., 1., 1., 0., 0., 0., 0., 1., 0., 1., 0., 0., 0., 1.,
        ];
        assert_eq!(decode(&valid, settings).unwrap().estimated_mm, None);
        assert!(decode(&valid[..20], settings).is_err());
        for (i, value) in [(0, -2.), (1, 0.5), (1, 4.), (2, 2.), (8, 0.), (14, 2.)] {
            let mut bad = valid;
            bad[i] = value;
            assert!(decode(&bad, settings).is_err());
        }
    }
}
