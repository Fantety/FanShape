use super::*;

// The bridge checks for finite numbers before decoding the variable-stride rows.
pub(super) fn indexed(data: &[f64], settings: MeshSettings) -> Result<MeshSample> {
    let [error, fallbacks, count, vertices, rows @ ..] = data else {
        return Err("missing mesh header".into());
    };
    let stride = if settings.shading { 6 } else { 3 };
    let n = *count as usize;
    let v = *vertices as usize;
    if n == 0
        || *count != n as f64
        || n > settings.triangle_limit as usize
        || v == 0
        || v > 3 * n
        || *vertices != v as f64
        || rows.len() != stride * v + 3 * n
        || !(*error == -1. || *error >= 0.)
        || *fallbacks != (*fallbacks as usize) as f64
        || *fallbacks > (3 * n) as f64
        || (!settings.shading && *fallbacks != 0.)
    {
        return Err("invalid indexed mesh header".into());
    }
    let (points, indices) = rows.split_at(stride * v);
    if settings.shading
        && points.chunks_exact(stride).any(|p| {
            let normal = point(&p[3..]);
            (geometry::dot(normal, normal) - 1.).abs() > 1e-5
        })
    {
        return Err("invalid mesh normal".into());
    }
    let mut triangles = Vec::with_capacity(n);
    let mut normals = Vec::with_capacity(if settings.shading { n } else { 0 });
    for face in indices.as_chunks::<3>().0 {
        let offsets = face.map(|i| i as usize);
        if (0..3).any(|j| offsets[j] >= v || offsets[j] as f64 != face[j]) {
            return Err("invalid mesh index".into());
        }
        triangles.push(offsets.map(|i| point(&points[stride * i..])));
        if settings.shading {
            normals.push(offsets.map(|i| point(&points[stride * i + 3..]).map(|x| x as f32)));
        }
    }
    performance::add("mesh_bridge_bytes", std::mem::size_of_val(data) as f64);
    performance::add("mesh_vertices", v as f64);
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
            -1., 0., 1., 3., 0., 0., 0., 0., 0., 1., 1., 0., 0., 0., 0., 1., 0., 1., 0., 0., 0.,
            1., 0., 1., 2.,
        ];
        assert_eq!(indexed(&valid, settings).unwrap().estimated_mm, None);
        assert!(indexed(&valid[..20], settings).is_err());
        for (i, value) in [
            (0, -2.),
            (1, 0.5),
            (1, 4.),
            (2, 2.),
            (3, 4.),
            (9, 0.),
            (15, 2.),
            (22, -1.),
            (23, 1.5),
            (24, 3.),
        ] {
            let mut bad = valid;
            bad[i] = value;
            assert!(indexed(&bad, settings).is_err());
        }
    }
}
