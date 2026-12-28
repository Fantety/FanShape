use fanshape_kernel::*;
use fanshape_occt::OcctKernel;
use std::f64::consts::PI;
fn close(a: f64, b: f64) {
    assert!((a - b).abs() <= b.abs() * 1e-6 + 1e-10, "{a} != {b}")
}

#[test]
fn surface_normals_follow_winding_bores_rigid_poses_and_poles() -> Result<()> {
    use geometry::{cross, dot, norm, sub};
    let k = OcctKernel::new()?;
    let settings = MeshSettings {
        deflection: 0.05,
        boundary_angle: 14.,
        interior_angle: 18.,
        triangle_limit: 100_000,
        shading: true,
    };
    let outer = k.make(&Op::Cylinder(10., 8.), &[], 0)?;
    let bore = k.make(&Op::Cylinder(4., 10.), &[], 0)?;
    let ring = k.make(&Op::Boolean(Boolean::Cut), &[&outer, &bore], 0)?;
    let mirrored = k.make(&Op::Mirror([0., 0., 1.]), &[&ring], 0)?;
    let origin = [17., -3., 6.];
    // Local Z now points along world X. No translation belongs in a normal.
    let placed = k.make(
        &Op::Place {
            origin,
            u: [0., 1., 0.],
            v: [0., 0., 1.],
        },
        &[&mirrored],
        0,
    )?;
    let ball = k.make(&Op::Sphere(6.), &[], 0)?;
    for (shape, sphere) in [(&placed, false), (&ball, true)] {
        let before = k.analyze(shape, true)?;
        let sample = k.mesh_sample(shape, settings)?;
        assert_eq!(sample.triangles.len(), sample.normals.len());
        assert!(sample.estimated_mm.unwrap() > 0.);
        assert_eq!(sample.fallback_corners, 0);
        let mut surfaces = [0; 3];
        for (tri, ns) in sample.triangles.iter().zip(&sample.normals) {
            let flat = cross(sub(tri[1], tri[0]), sub(tri[2], tri[0]));
            for (&p, &n) in tri.iter().zip(ns) {
                let n = n.map(f64::from);
                close(norm(n), 1.);
                assert!(dot(n, flat) > 0.);
                let [x, y, z] = sub(p, origin);
                let expected = if sphere {
                    p.map(|v| v / 6.)
                } else if flat[0].abs() > 0.99 * norm(flat) {
                    surfaces[0] += 1;
                    [x.signum(), 0., 0.]
                } else if y.hypot(z) < 7. {
                    surfaces[1] += 1;
                    [0., -y / 4., -z / 4.]
                } else {
                    surfaces[2] += 1;
                    [0., y / 10., z / 10.]
                };
                assert!(
                    norm(sub(n, expected)) < 1e-5,
                    "{p:?}: {n:?} vs {expected:?}"
                );
            }
        }
        assert!(sphere || surfaces.iter().all(|&n| n > 0));
        let plain = k.mesh_sample(
            shape,
            MeshSettings {
                shading: false,
                ..settings
            },
        )?;
        assert_eq!(plain.triangles, sample.triangles);
        assert!(plain.normals.is_empty());
        let too_big = k
            .mesh_sample(
                shape,
                MeshSettings {
                    triangle_limit: 1,
                    ..settings
                },
            )
            .unwrap_err();
        assert_eq!(too_big.kind, KernelErrorKind::Budget);
        assert_eq!(before, k.analyze(shape, true)?);
    }
    Ok(())
}
#[test]
fn machining_and_exchange() -> Result<()> {
    let k = OcctKernel::new()?;
    let block = k.make(&Op::Box([100., 60., 10.]), &[], 0)?;
    let bore = k.make(&Op::Cylinder(5., 20.), &[], 0)?;
    let body = k.make(&Op::Boolean(Boolean::Cut), &[&block, &bore], 1)?;
    let summary = k.analyze(&body, true)?;
    close(summary.volume, 60000. - 250. * PI);
    close(
        summary.area,
        2. * (6000. + 1000. + 600.) - 50. * PI + 100. * PI,
    );
    let mut ids = Vec::new();
    for e in k.edges(&body)? {
        if e.axis[2].abs() > 0.999 && e.kind == GeometryKind::Line {
            ids.push(e.id)
        }
    }
    assert_eq!(ids.len(), 4);
    let round = k.make(&Op::Fillet(4., ids), &[&body], 2)?;
    close(
        k.analyze(&round, false)?.volume,
        summary.volume - (4. - PI) * 160.,
    );
    let ids = k
        .edges(&round)?
        .iter()
        .filter(|e| e.rim == 1)
        .map(|e| e.id)
        .collect();
    let part = k.make(&Op::Chamfer(1., ids), &[&round], 3)?;
    let a = k.analyze(&part, true)?;
    assert_eq!(a.solids, 1);
    assert!(a.volume < summary.volume);
    assert!(a.area > 0.);
    for (i, x) in [100., 60., 10.].iter().enumerate() {
        assert!((a.size[i] - x).abs() < 0.001)
    }
    assert!(!k.mesh(&part, 0.05)?.is_empty());
    assert_eq!(a, k.analyze(&part, false)?);
    for (format, ext) in [(Format::Step, "step"), (Format::Brep, "brep")] {
        let p = std::env::temp_dir().join(format!("fanshape-m1-{}.{ext}", std::process::id()));
        k.write(&part, &p, format)?;
        let b = k.analyze(&k.read(&p, format)?, false)?;
        assert_eq!(a.solids, b.solids);
        close(a.volume, b.volume);
        close(a.area, b.area);
        for i in 0..3 {
            assert!((a.size[i] - b.size[i]).abs() < 0.001)
        }
        std::fs::remove_file(p).unwrap();
    }
    assert!(k.make(&Op::Cylinder(-1., 3.), &[], 0).is_err());
    assert!(OcctKernel::new()?.analyze(&part, false).is_err());
    assert_eq!(a, k.analyze(&part, false)?);
    Ok(())
}
#[test]
fn analytic_baseline() -> Result<()> {
    let k = OcctKernel::new()?;
    for (op, volume, area, size) in [
        (Op::Box([2., 3., 4.]), 24., 52., [2., 3., 4.]),
        (
            Op::Cylinder(10., 20.),
            2000. * PI,
            600. * PI,
            [20., 20., 20.],
        ),
        (Op::Sphere(3.), 36. * PI, 36. * PI, [6.; 3]),
        (Op::Cone(3., 0., 4.), 12. * PI, 24. * PI, [6., 6., 4.]),
        (
            Op::Torus(10., 2.),
            80. * PI * PI,
            80. * PI * PI,
            [24., 24., 4.],
        ),
    ] {
        let s = k.make(&op, &[], 0)?;
        let a = k.analyze(&s, false)?;
        close(a.volume, volume);
        close(a.area, area);
        for (v, want) in a.size.iter().zip(size) {
            assert!((v - want).abs() < 0.001)
        }
    }
    Ok(())
}
#[test]
fn section_and_clearance() -> Result<()> {
    let k = OcctKernel::new()?;
    let a = k.make(&Op::Box([20., 10., 5.]), &[], 0)?;
    let b = k.make(&Op::Move([0., 0., 12.]), &[&a], 0)?;
    close(k.distance(&a, &b)?, 7.);
    let (n, l) = k.section(&a, [0.; 3], [0., 0., 1.])?;
    assert_eq!(n, 4);
    close(l, 60.);
    Ok(())
}

#[test]
fn kernel_rejects_duplicate_occurrences_and_wrong_shape_types() -> Result<()> {
    let k = OcctKernel::new()?;
    let a = k.make(&Op::Box([20., 20., 5.]), &[], 0)?;
    let duplicate = k.make(&Op::Compound, &[&a, &a], 0)?;
    for deep in [false, true] {
        let err = k.analyze(&duplicate, deep).unwrap_err();
        assert_eq!(err.kind, KernelErrorKind::Topology);
        assert!(err.message.contains("repeated solid"), "{err}");
    }
    let profile = k.make(&Op::Circle(1.), &[], 0)?;
    assert!(
        k.make(&Op::Boolean(Boolean::Cut), &[&a, &profile], 0)
            .is_err()
    );
    let err = k.make(&Op::Extrude([0., 0., 10.]), &[&a], 0).err().unwrap();
    assert_eq!(err.kind, KernelErrorKind::Feature);
    let mixed = k.make(&Op::Compound, &[&a, &profile], 0)?;
    assert!(k.analyze(&mixed, true).is_err());
    assert!(
        k.make(&Op::Boolean(Boolean::Cut), &[&a, &duplicate], 0)
            .is_err()
    );
    close(k.analyze(&a, true)?.volume, 2000.);
    Ok(())
}

#[test]
fn trimmed_solid_roundtrips_without_losing_support_or_mass() -> Result<()> {
    let k = OcctKernel::new()?;
    let ball = k.make(&Op::Sphere(10.), &[], 0)?;
    let cutter = k.make(&Op::Cylinder(8., 30.), &[], 0)?;
    let cutter = k.make(&Op::Rotate([1., 0., 0.], 90.), &[&cutter], 0)?;
    let part = k.make(&Op::Boolean(Boolean::Cut), &[&ball, &cutter], 1)?;
    let expected = 288. * PI;
    for format in [Format::Step, Format::Brep] {
        let path = std::env::temp_dir().join(format!(
            "fanshape-trimmed-{}-{format:?}",
            std::process::id()
        ));
        k.write(&part, &path, format)?;
        let restored = k.read(&path, format);
        std::fs::remove_file(path).unwrap();
        let measured = k.analyze(&restored?, true)?;
        assert!((measured.size[1] - 12.).abs() < 0.001, "{measured:?}");
        close(measured.volume, expected);
        close(measured.area, 432. * PI);
        assert!(measured.centroid.iter().all(|v| v.abs() < 0.001));
    }
    Ok(())
}

#[test]
fn thick_solid_offsets_are_signed_and_leave_input_immutable() -> Result<()> {
    let k = OcctKernel::new()?;
    for (primitive, inward, outward) in [
        (
            Op::Box([20., 16., 10.]),
            3200. - 16. * 12. * 8.,
            24. * 20. * 12. - 3200.,
        ),
        (
            Op::Cylinder(10., 10.),
            PI * (1000. - 64. * 8.),
            PI * (144. * 12. - 1000.),
        ),
    ] {
        let src = k.make(&primitive, &[], 0)?;
        let before = k.analyze(&src, true)?;
        let id = k
            .faces(&src)?
            .iter()
            .find(|f| f.kind == SurfaceKind::Plane && f.axis[2] > 0.99)
            .unwrap()
            .id;
        for (offset, expected) in [(-2., inward), (2., outward)] {
            let s = k.make(
                &Op::Shell {
                    offset,
                    openings: vec![id],
                },
                &[&src],
                1,
            )?;
            close(k.analyze(&s, true)?.volume, expected);
            assert!(k.history(&s)?.origins.values().any(|ids| ids.contains(&1)));
        }
        for openings in [vec![], vec![0], vec![id, id], vec![u32::MAX]] {
            assert!(
                k.make(
                    &Op::Shell {
                        offset: -1.,
                        openings
                    },
                    &[&src],
                    0
                )
                .is_err()
            );
        }
        assert_eq!(before, k.analyze(&src, true)?);
    }
    Ok(())
}

#[test]
fn perforated_loft_validates_all_tracks() -> Result<()> {
    let k = OcctKernel::new()?;
    let a = k.make(&Op::Circle(10.), &[], 0)?;
    let b = k.make(&Op::Circle(5.), &[], 0)?;
    let c = k.make(&Op::Move([0., 0., 12.]), &[&a], 0)?;
    let d = k.make(&Op::Move([0., 0., 12.]), &[&b], 0)?;
    let loft = Op::LoftRegions {
        loops: 2,
        ruled: true,
    };
    let result = k.make(&loft, &[&a, &b, &c, &d], 0)?;
    close(k.analyze(&result, true)?.volume, 900. * PI);
    for bad in [
        vec![&a, &b, &c],
        vec![&a, &a, &c, &d],
        vec![&a, &b, &c, &c],
        vec![&b, &a, &d, &c],
    ] {
        assert!(k.make(&loft, &bad, 0).is_err());
    }
    Ok(())
}

#[test]
fn guided_sweep_validates_paths_and_station_matrix_before_building() -> Result<()> {
    let k = OcctKernel::new()?;
    let profile = k.make(&Op::Circle(2.), &[], 0)?;
    let path = SweepPath {
        start: [0.; 3],
        segments: vec![Segment::Line([0., 0., 15.])],
        closed: false,
    };
    let sweep = |spine: SweepPath, stations| Op::GuidedSweep {
        spine,
        guide: None,
        xdir: None,
        twist_deg: -30.,
        stations,
        smooth: false,
    };
    for ts in [
        vec![],
        vec![0., 0.5],
        vec![0., 1., 1.],
        vec![0., f64::NAN, 1.],
        vec![0.; 33],
    ] {
        let inputs = vec![&profile; ts.len()];
        assert!(k.make(&sweep(path.clone(), ts), &inputs, 0).is_err());
    }
    let op = sweep(path.clone(), vec![0., 1.]);
    assert!(k.make(&op, &[&profile], 0).is_err());
    for segments in [
        vec![],
        vec![Segment::Line([1., 2., 3.]); 129],
        vec![Segment::Line([0.; 3])],
    ] {
        assert!(
            k.make(
                &sweep(
                    SweepPath {
                        segments,
                        ..path.clone()
                    },
                    vec![0.]
                ),
                &[&profile],
                0
            )
            .is_err()
        );
    }
    let result = k.make(&op, &[&profile, &profile], 0)?;
    close(k.analyze(&result, true)?.volume, 60. * PI);
    Ok(())
}

#[test]
fn entry_requires_outward_trimmed_support_not_just_a_material_section() -> Result<()> {
    let k = OcctKernel::new()?;
    let stock = k.make(&Op::Box([40., 30., 10.]), &[], 0)?;
    let tool = k.make(&Op::Cylinder(2., 10.), &[], 0)?;
    let plane = |z, sign| Plane {
        point: [0., 0., z],
        normal: [0., 0., sign],
    };
    let top = plane(5., 1.);
    let mid = plane(0., 1.);
    let sheet = k.make(&Op::Circle(10.), &[], 0)?;
    for (a, b) in [(&tool, &sheet), (&sheet, &stock)] {
        assert_eq!(
            k.verify_entry(a, b, mid).unwrap_err().kind,
            KernelErrorKind::Topology
        );
    }
    let (full, covered) = k.footprint(&tool, &stock, mid)?;
    close(full, 4. * PI);
    close(full, covered);
    let mirrored = k.make(&Op::Mirror([0., 0., 1.]), &[&stock], 0)?;
    for body in [&stock, &mirrored] {
        k.verify_entry(&tool, body, top)?;
        k.verify_entry(&tool, body, plane(-5., -1.))?;
        for bad in [mid, plane(5., -1.), plane(-5., 1.), plane(4.999, 1.)] {
            let e = k.verify_entry(&tool, body, bad).unwrap_err();
            assert_eq!(e.kind, KernelErrorKind::Feature, "{e}");
        }
    }
    for x in [18. - TOL.length / 2., 18., 19., 25.] {
        let shifted = k.make(&Op::Move([x, 0., 0.]), &[&tool], 0)?;
        assert!(k.verify_entry(&shifted, &stock, top).is_err());
    }
    // The missing area is below the relative allowance, off-axis and entirely
    // enclosed by the tool boundary. Comparing only area or outlines would pass.
    let pin = k.make(&Op::Cylinder(0.001, 16.), &[], 0)?;
    let pin = k.make(&Op::Move([1., 0., 0.]), &[&pin], 0)?;
    let open = k.make(&Op::Boolean(Boolean::Cut), &[&stock, &pin], 0)?;
    assert!(k.verify_entry(&tool, &open, top).is_err());
    close(k.analyze(&stock, true)?.volume, 12000.);
    Ok(())
}

#[test]
fn planar_support_can_cross_an_internal_partition_but_not_a_step() -> Result<()> {
    let k = OcctKernel::new()?;
    let half = k.make(&Op::Box([20., 30., 10.]), &[], 0)?;
    let left = k.make(&Op::Move([-10., 0., 0.]), &[&half], 0)?;
    let tool = k.make(&Op::Cylinder(3., 10.), &[], 0)?;
    let top = Plane {
        point: [0., 0., 5.],
        normal: [0., 0., 1.],
    };
    for rise in [0., 2.] {
        let right = k.make(&Op::Move([10., 0., rise]), &[&half], 0)?;
        let body = k.make(&Op::Boolean(Boolean::Add), &[&left, &right], 0)?;
        if rise == 0. {
            assert_eq!(
                k.faces(&body)?.iter().filter(|f| f.axis[2] > 0.99).count(),
                2
            );
            k.verify_entry(&tool, &body, top)?;
        } else {
            let (full, covered) = k.footprint(&tool, &body, top)?;
            close(full, covered);
            assert!(k.verify_entry(&tool, &body, top).is_err());
        }
    }
    Ok(())
}

#[test]
fn independent_spline_refinement_preserves_closed_edges_and_brep() -> Result<()> {
    use std::collections::BTreeMap;
    let k = OcctKernel::new()?;
    let mut refined = 0;
    for (scale, rise, warp) in [(1., 1., 0.), (1.7, 2., 0.1), (0.8, 4., -0.12)] {
        // Cubic patches with a planar rim, unequal U/V scales and a family of
        // nonlinear parametrisations. Add a disconnected component whose six
        // planar faces must never be retriangulated by the local modifier.
        let grid = [0., 1. / 12., 0.25, 0.5, 0.75, 11. / 12., 1.];
        let mut poles = vec![];
        for v in grid {
            for u in grid {
                let z = 16. * rise * u * (1. - u) * v * (1. - v);
                poles.push([scale * 20. * (u + warp * z), 15. * v, z]);
            }
        }
        let patch = k.make(
            &Op::Surface {
                spline: Box::new(Spline {
                    poles,
                    fit: FitReport {
                        function: "patch".into(),
                        kind: "surface".into(),
                        tol: 0.001,
                        max_sample_error: 0.,
                        samples: 49,
                        intervals: vec![4, 4],
                        periodic: vec![false, false],
                        closed: false,
                    },
                }),
                cap: true,
                thickness: None,
            },
            &[],
            0,
        )?;
        let cube = k.make(&Op::Box([2.; 3]), &[], 0)?;
        let other = k.make(&Op::Move([-10., 0., 0.]), &[&cube], 0)?;
        let body = k.make(&Op::Compound, &[&patch, &other], 0)?;
        let before = k.analyze(&patch, false)?;
        for deflection in [0.05, 0.09, 0.14] {
            let settings = MeshSettings {
                deflection,
                boundary_angle: 24.,
                interior_angle: 32.,
                triangle_limit: 100000,
                shading: true,
            };
            let ordinary = k.mesh_sample(&body, settings)?;
            let recovery = k.recovery_mesh(&body, settings, 3)?;
            let candidate = recovery.sample.unwrap();
            let changes: Vec<_> = recovery
                .faces
                .iter()
                .filter(|f| f.analysis.as_ref().is_some_and(|a| a.local_rounds > 0))
                .collect();
            if changes.is_empty() {
                assert_eq!(ordinary.triangles, candidate.triangles);
                assert_eq!(ordinary.normals, candidate.normals);
                continue;
            }
            refined += 1;
            assert_eq!(changes.len(), 1);
            let face = changes[0];
            assert_eq!(face.surface, "bspline");
            let info = face.analysis.as_ref().unwrap();
            assert!(info.spatial_sample_mm.is_some_and(|d| d <= 0.05));
            assert!(info.uv_interpolation_mm.is_some_and(|d| d <= 0.05));
            assert!(candidate.estimated_mm.unwrap() < ordinary.estimated_mm.unwrap());
            assert!(candidate.fallback_corners <= ordinary.fallback_corners);
            let a = info.triangle_offset as usize;
            let b = a + face.triangles as usize;
            let old_end = b - info.added_triangles as usize;
            assert_eq!(ordinary.triangles[..a], candidate.triangles[..a]);
            assert_eq!(ordinary.triangles[old_end..], candidate.triangles[b..]);
            assert_eq!(ordinary.normals[old_end..], candidate.normals[b..]);
            // Interior edges cancel in pairs. The directed boundary segments
            // must be identical down to the last bit, including subdivisions.
            let rim = |triangles: &[Triangle]| {
                let mut edges = BTreeMap::new();
                for t in triangles {
                    for i in 0..3 {
                        let x = t[i].map(f64::to_bits);
                        let y = t[(i + 1) % 3].map(f64::to_bits);
                        *edges.entry((x.min(y), x.max(y))).or_insert(0i32) +=
                            if x < y { 1 } else { -1 };
                    }
                }
                edges.retain(|_, n| *n != 0);
                edges
            };
            assert_eq!(
                rim(&ordinary.triangles[a..old_end]),
                rim(&candidate.triangles[a..b])
            );
            let tight = k.recovery_mesh(
                &body,
                MeshSettings {
                    triangle_limit: ordinary.triangles.len() as u32,
                    ..settings
                },
                3,
            )?;
            assert_eq!(tight.sample.unwrap().triangles, ordinary.triangles);
        }
        assert_eq!(before, k.analyze(&patch, false)?);
    }
    assert!(refined > 0);
    Ok(())
}

#[test]
fn wrong_step_partition_identity_is_not_accepted() -> Result<()> {
    let k = OcctKernel::new()?;
    let a = k.make(&Op::Box([3., 4., 5.]), &[], 0)?;
    let b = k.make(&Op::Cylinder(2., 3.), &[], 0)?;
    let path = std::env::temp_dir().join(format!("fanshape-partition-{}.step", std::process::id()));
    k.write_step_scene(
        &[
            StyledShape {
                name: "first",
                shape: &a,
                rgb: [20, 30, 40],
            },
            StyledShape {
                name: "second",
                shape: &b,
                rgb: [10, 90, 50],
            },
        ],
        &path,
    )?;
    let entities = std::fs::read_to_string(&path)
        .unwrap()
        .lines()
        .filter(|s| s.trim_start().starts_with('#') && s.contains(" = "))
        .count() as u32;
    let (main, first) = k.step_partition(&path, 0, 2)?;
    let (child, mut second) = k.step_partition(&path, 1, 2)?;
    let plan = [first.clone(), second.clone()];
    assert!(k.planned_step(&path, 0, 2, entities, &plan).is_ok());
    assert!(k.planned_step(&path, 0, 2, entities + 1, &plan).is_err());
    assert!(
        k.planned_step(&path, 0, 2, entities, &[first.clone(), first.clone()])
            .is_err()
    );
    second[0] = first[0];
    assert!(k.step_join(&main, &[(child, second)]).is_err());
    assert_eq!(k.read_reference(&path, Format::Step)?.members, 2);
    std::fs::remove_file(path).unwrap();
    Ok(())
}
