use induforge_kernel::*;
use induforge_occt::OcctKernel;
use std::f64::consts::PI;
fn close(a: f64, b: f64) {
    assert!((a - b).abs() <= b.abs() * 1e-6 + 1e-10, "{a} != {b}")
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
        let p = std::env::temp_dir().join(format!("induforge-m1-{}.{ext}", std::process::id()));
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
