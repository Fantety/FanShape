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

pub(super) fn detailed(data: &[f64], settings: MeshSettings) -> Result<RecoveryMesh> {
    let [payload @ .., time, n, -4.] = data else {
        return Err("missing local mesh diagnostics".into());
    };
    if !time.is_finite() || *time < 0. || !(1.0..=50000.).contains(n) || n.fract() != 0. {
        return Err("invalid analysis header".into());
    }
    let count = *n as usize;
    let (mesh, rows) = payload.split_at(
        payload
            .len()
            .checked_sub(count * 10)
            .ok_or("truncated local mesh")?,
    );
    let mut result = recovery(mesh, settings)?;
    if result.faces.len() != count || rows.iter().any(|v| !v.is_finite()) {
        return Err("invalid analysis rows".into());
    }
    let mut changed = 0;
    let mut attempts = 0;
    let mut rejected = 0;
    let mut offset = 0;
    for (
        face,
        &[
            before,
            param,
            spatial,
            u,
            v,
            residual,
            kind,
            rounds,
            reason,
            added,
        ],
    ) in result.faces.iter_mut().zip(rows.as_chunks::<10>().0)
    {
        let triangle_offset = offset;
        offset += face.triangles;
        if ![kind, rounds, reason, added]
            .iter()
            .all(|v| v.fract() == 0. && *v >= 0.)
            || rounds > 2.
            || (rounds == 0.) != (added == 0.)
            || (added > 0. && (added >= f64::from(face.triangles) || added % 2. != 0.))
            || [before, param, spatial, residual]
                .iter()
                .any(|&x| x < 0. && x != -1.)
        {
            return Err("invalid analysis metadata".into());
        }
        if kind == 0. && reason == 0. && rounds == 0. {
            continue;
        }
        let classification = [
            "unknown",
            "uv_interpolation",
            "spatial_chord",
            "surface_node_mismatch",
            "zero_area",
            "zero_area_reversed_boundary",
            "collapsed_uv",
            "meshing_failed",
            "invalid_uv",
            "unknown",
        ]
        .get(kind as usize)
        .ok_or("invalid mesh issue")?;
        let fallback = [
            "",
            "unknown_error",
            "incomplete_or_region_limit",
            "boundary_or_seam",
            "budget",
            "no_safe_improvement",
            "analysis_failed",
        ]
        .get(reason as usize)
        .ok_or("invalid mesh fallback")?;
        if rounds > 0. {
            if reason != 0.
                || before <= 0.05
                || !face.estimated_mm.is_some_and(|d| d <= 0.05)
                || !(0.0..=0.05).contains(&param)
                || !(0.0..=0.05).contains(&spatial)
                || face.triangles == 0
            {
                return Err("invalid local refinement".into());
            }
            changed += 1;
            attempts += 1;
        } else if reason != 0. {
            rejected += 1;
            attempts += 1;
        }
        face.analysis = Some(FaceAnalysis {
            classification: classification.to_string(),
            before_mm: (before >= 0.).then_some(before),
            uv_interpolation_mm: (param >= 0.).then_some(param),
            spatial_sample_mm: (spatial >= 0.).then_some(spatial),
            worst_uv: (param >= 0.).then_some([u, v]),
            node_residual_mm: (residual >= 0.).then_some(residual),
            local_rounds: rounds as u32,
            triangle_offset,
            added_triangles: added as u32,
            fallback: (reason != 0.).then(|| fallback.to_string()),
        });
    }
    performance::add("mesh_error_analysis_ms", *time);
    performance::add("mesh_local_attempts", attempts as f64);
    performance::add("mesh_faces_rebuilt", changed as f64);
    performance::add(
        "mesh_faces_reused",
        if changed > 0 {
            (count - changed) as f64
        } else {
            0.
        },
    );
    performance::add("mesh_local_fallbacks", rejected as f64);
    performance::add("mesh_quality_rejections", rejected as f64);
    Ok(result)
}

pub(super) fn recovery(data: &[f64], settings: MeshSettings) -> Result<RecoveryMesh> {
    let [payload @ .., samples, bands, flags, count] = data else {
        return Err("missing recovery diagnostics".into());
    };
    let integer = |n: f64| -> Result<u32> {
        if n != n as u32 as f64 {
            Err("invalid face metadata".into())
        } else {
            Ok(n as u32)
        }
    };
    let n = integer(*count)? as usize;
    if !settings.shading
        || integer(*samples)? > 32768
        || integer(*bands)? as usize > n
        || n == 0
        || n > 50000
        || payload.len() < 4 + n * 8
        || data.iter().any(|v| !v.is_finite())
    {
        return Err("invalid recovery header".into());
    }
    let (mesh, rows) = payload.split_at(payload.len() - n * 8);
    let mut faces = Vec::with_capacity(n);
    let mut total = 0u64;
    let mut fallback_total = 0u64;
    for (i, &[ty, orientation, wires, uv, input, kept, flat, error]) in
        rows.as_chunks::<8>().0.iter().enumerate()
    {
        let surface = [
            "plane",
            "cylinder",
            "cone",
            "sphere",
            "torus",
            "bezier",
            "bspline",
            "revolution",
            "extrusion",
            "offset",
            "other",
        ]
        .get(integer(ty)? as usize)
        .ok_or("invalid surface kind")?
        .to_string();
        let triangles = integer(kept)?;
        let degenerate = integer(input)?
            .checked_sub(triangles)
            .ok_or("invalid triangle count")?;
        if integer(orientation)? > 3
            || integer(uv)? > 1
            || flat > 3. * kept
            || (error < 0. && error != -1.)
        {
            return Err("invalid recovery face".into());
        }
        total += u64::from(triangles);
        fallback_total += u64::from(integer(flat)?);
        faces.push(MeshFace {
            face: (i + 1) as u32,
            surface,
            orientation: orientation as u32,
            wires: integer(wires)?,
            uv: uv == 1.,
            triangles,
            degenerate,
            fallback_corners: flat as u32,
            estimated_mm: (error >= 0.).then_some(error),
            analysis: None,
        });
    }
    if total as f64 != mesh[2]
        || fallback_total as f64 != mesh[1]
        || total == 0 && (mesh.len() != 4 || mesh[3] != 0.)
    {
        return Err("recovery totals mismatch".into());
    }
    let sample = if total > 0 {
        Some(indexed(mesh, settings)?)
    } else {
        None
    };
    let edge_samples = integer(*samples)?;
    performance::add("recovery_edge_samples", edge_samples.into());
    Ok(RecoveryMesh {
        edge_samples,
        periodic_bands: integer(*bands)?,
        sample,
        flags: integer(*flags)?,
        faces,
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
        let mut packed = valid.to_vec();
        packed.extend([
            2., 0., 1., 1., 1., 1., 0., 0.01, 0., 1., 1., 0., 0., 0., 0., -1., 5., 1., 4., 2.,
        ]);
        let r = recovery(&packed, settings).unwrap();
        assert_eq!(r.edge_samples, 5);
        assert_eq!(r.periodic_bands, 1);
        assert_eq!(r.faces[1].triangles, 0);
        assert_eq!(r.faces[1].face, 2);
        let mut analyzed = packed.clone();
        analyzed.extend([
            0.1, 0.02, 0.01, 0.2, 0.3, 0., 1., 0., 5., 0., -1., -1., -1., 0., 0., -1., 5., 0., 0.,
            0., 1., 2., -4.,
        ]);
        let result = detailed(&analyzed, settings).unwrap();
        let row = result.faces[1].analysis.as_ref().unwrap();
        assert_eq!(row.classification, "zero_area_reversed_boundary");
        assert_eq!(row.spatial_sample_mm, None);
        assert_eq!(
            result.faces[0].analysis.as_ref().unwrap().worst_uv,
            Some([0.2, 0.3])
        );
        for (k, v) in [
            (1, -0.2),
            (2, -2.),
            (3, f64::NAN),
            (6, 30.),
            (7, 3.),
            (8, 8.),
            (9, 1.),
            (21, 1.),
        ] {
            let mut bad = analyzed.clone();
            bad[packed.len() + k] = v;
            assert!(detailed(&bad, settings).is_err());
        }
        packed[valid.len() + 5] = 0.;
        assert!(recovery(&packed, settings).is_err());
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
