use induforge_core::Engine;
use induforge_occt::OcctKernel;
use serde_json::json;
use std::f64::consts::PI;

fn engine() -> Engine<OcctKernel> {
    Engine::new(OcctKernel::new().unwrap())
}

#[test]
fn trimmed_support_is_real_and_drives_alignment() {
    let mut e = engine();
    for axis in ["x", "y", "z"] {
        let (rotate, pos) = match axis {
            "y" => ("rotate(x,90)", "0,-16,0"),
            "x" => ("rotate(y,90)", "-16,0,0"),
            _ => ("rotate(x,0)", "0,0,-16"),
        };
        for model in [
            format!("sphere(10)|cut(cyl(8,30)|{rotate})"),
            format!("sphere(10)|cut(cyl(8,30))|{rotate}"),
        ] {
            let result = e
                .rebuild(format!(
                    "part p={model}|align({axis},min,0);part base=box(32,32,32,at=({pos}))"
                ))
                .unwrap();
            let d = e
                .inspect(
                    None,
                    false,
                    Some(&json!({"kind":"distance","a":"p","b":"base"})),
                )
                .unwrap();
            assert!(d["distance"].as_f64().unwrap() < 1e-5, "{model}: {d}");
            let i = "xyz".find(axis).unwrap();
            assert!((result["parts"]["p"]["size"][i].as_f64().unwrap() - 12.).abs() < 1e-5);
        }
    }
}

#[test]
fn trimmed_mass_is_invariant_under_rotation() {
    let mut e = engine();
    let mut failures = Vec::new();
    for r in [0.1_f64, 1., 2., 5., 8., 9.5, 9.9, 9.99] {
        for angle in [0, 1, 30, 45, 60, 89, 90] {
            let h = ((10. - r) * (10. + r)).sqrt();
            let v = 4. * PI * h.powi(3) / 3.;
            let a = 4. * PI * (10. + r) * h;
            let src = format!("part p=sphere(10)|cut(cyl({r},30)|rotate(y,{angle}))");
            match e.rebuild(src.clone()) {
                Err(err) => failures.push(format!("{src} {}", err.reason)),
                Ok(result) => {
                    let p = &result["parts"]["p"];
                    let dv = (p["volume"].as_f64().unwrap() / v - 1.).abs();
                    let da = (p["area"].as_f64().unwrap() / a - 1.).abs();
                    let dc = p["centroid"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|x| x.as_f64().unwrap().abs())
                        .fold(0., f64::max);
                    if dv > 1e-6 || da > 1e-6 || dc > 0.001 {
                        failures.push(format!("{r} {angle}: dv={dv:.3e} da={da:.3e} dc={dc:.3e}"))
                    }
                }
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn invalid_features_never_commit() {
    let mut e = engine();
    let original = e.rebuild("part p=box(20,20,5)".into()).unwrap();
    for model in [
        "box(120,100,5)|hole(d=0.01)|hole(d=60)",
        "box(20,20,5)|cut(box(8,8,4,at=(0,0,-1)))|hole(d=2,csink=6)",
        "box(20,20,5)|cut(box(8,8,4,at=(0,0,-1)))|hole(d=2,cbore=6,cbdepth=2)",
        "box(20,20,5,at=[(0,0),(0,0)])",
        "box(20,20,5,at=grid(3,1,0,0))",
        "box(20,20,5)|cut(cyl(2,7,at=linear(2,(0,0))))",
        "box(20,20,5)|pocket(polygon([(-2,-2,1),(2,-2,1),(2,2,1),(-2,2,1)]),through)",
        "box(20,20,5)|pocket(polygon([(-2,-2,1),(2,-2,1),(2,2,1),(-2,2,1)]),2)",
        "box(20,20,5)|hole(d=4,cbore=8,cbdepth=5.005)",
        "box(20,20,5)|hole(d=4,csink=14,angle=90)",
        "box(20,20,5)|hole(d=4,at=(8.00001,0))",
        "box(20,20,5)|hole(d=4,at=(8,0))",
        "box(20,20,5)|pocket(rect(10,10),2,at=(5,5))",
        "box(20,20,5)|slot(12,4,at=(0,8))",
        "box(20,20,5)|hole(d=4,at=[(-2,0),(2,0)])",
        "box(20,20,5)|hole(d=4,depth=4.99999999)",
        "box(20,20,5)|cut(cyl(2,7,at=[(0,0),(30,0)]))",
    ] {
        assert!(e.rebuild(format!("part p={model}")).is_err(), "{model}");
        assert_eq!(
            original["parts"],
            e.inspect(None, true, None).unwrap()["parts"]
        );
    }
}

#[test]
fn local_floor_openings_and_zero_length_transitions_are_rejected() {
    let mut e = engine();
    for (cavity, face) in [("-1.5", "top"), ("1.5", "bottom")] {
        let stock = format!("box(20,20,5)|cut(box(8,8,4,at=(0,0,{cavity})))");
        e.rebuild(format!("part p={stock}|hole(d=2,csink=5.9,face={face})"))
            .unwrap();
        let error = e
            .rebuild(format!("part p={stock}|hole(d=2,csink=6,face={face})"))
            .unwrap_err();
        assert_eq!(error.code, "E_FEATURE_FAILED");
        for feature in ["hole(d=12", "pocket(rect(12,12)", "slot(14,10"] {
            let code = format!(
                "part p=box(20,20,5)|cut(cyl(0.005,4,at=(0,0,{cavity})))|{feature},depth=3,face={face})"
            );
            let error = e.rebuild(code).unwrap_err();
            assert_eq!(error.code, "E_FEATURE_FAILED", "{error:?}");
            assert!(error.reason.contains("floor"), "{error:?}");
        }
    }
}

#[test]
fn tilted_faces_have_symmetric_rim_classification() {
    let mut e = engine();
    for axis in ["x", "y"] {
        for angle in [-0.05, 0.05] {
            e.rebuild(format!("part p=box(20,20,5)|rotate({axis},{angle})"))
                .unwrap();
            let info = e
                .inspect(Some("p"), false, Some(&json!({"kind":"edges"})))
                .unwrap();
            assert!(
                info["edges"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .all(|e| e["rim"] == 0)
            );
        }
    }
}

#[test]
fn scale_translation_and_mirror_preserve_analytic_properties() {
    let mut e = engine();
    for scale in [0.1_f64, 1., 10., 100.] {
        let (r, t, l) = (10. * scale, 9.99 * scale, 30. * scale);
        let h = ((r - t) * (r + t)).sqrt();
        for axis in ["x", "y"] {
            let src = format!(
                "part p=sphere({r})|cut(cyl({t},{l})|rotate({axis},90))|mirror(y)|move(120,-200,75)"
            );
            let out = e
                .rebuild(src.clone())
                .unwrap_or_else(|err| panic!("{src} {err:?}"));
            let p = &out["parts"]["p"];
            for (name, expected) in [
                ("volume", 4. * PI * h.powi(3) / 3.),
                ("area", 4. * PI * (r + t) * h),
            ] {
                let actual = p[name].as_f64().unwrap();
                assert!(
                    (actual - expected).abs() < 1e-10 + 1e-6 * expected,
                    "{src} {name} {actual} vs {expected}"
                );
            }
            for (i, v) in [120., -200., 75.].into_iter().enumerate() {
                assert!(
                    (p["centroid"][i].as_f64().unwrap() - v).abs() < 0.001,
                    "{src} {p}"
                );
            }
            assert!(
                out["validation"]["p"]["measurement"]["refinement_order"]
                    .as_u64()
                    .unwrap()
                    >= 20
            );
        }
    }
}

#[test]
fn cached_feature_edits_match_cold_build_and_keep_provenance() {
    let mut e = engine();
    for (i, width) in [0.2, 0.4, 0.3, 0.2].into_iter().enumerate() {
        let code = format!(
            "param w={width};part p=box(20,20,5)|hole(d=4,tag=bore)|chamfer(edges(from=bore,rim=top_inner),w,tag=finish)|mirror(x)"
        );
        let out = e.rebuild(code.clone()).unwrap();
        assert_eq!(out["reused_features"]["p"], if i == 0 { 0 } else { 2 });
        assert_eq!(out["validation"]["p"]["feature_count"], 4);
        let cold = engine().rebuild(code).unwrap();
        assert_eq!(out["parts"], cold["parts"]);
        let edges = e
            .inspect(Some("p"), false, Some(&json!({"kind":"edges"})))
            .unwrap();
        assert!(
            edges["edges"]
                .as_array()
                .unwrap()
                .iter()
                .any(|e| e["origins"] == json!([1, 2]))
        );
        assert!(e.rebuild("part p=box(20,20,5)|hole(d=4,tag=bore)|chamfer(edges(from=bore,rim=top_inner),100)".into()).is_err());
        assert_eq!(out["parts"], e.inspect(None, true, None).unwrap()["parts"]);
    }
    e.rebuild("part p=box(20,20,5)|hole(d=4,tag=h)|cut(cyl(4,7),tag=g)".into())
        .unwrap();
    let q = json!({"kind":"edges"});
    assert_eq!(
        e.inspect(Some("p"), false, Some(&q)).unwrap()["history"]["deleted"],
        json!([1])
    );
}

#[test]
fn pattern_batches_and_blind_floors_are_verified() {
    let mut e = engine();
    let a = e
        .rebuild("part p=box(120,100,10)|hole(d=4,at=grid(7,5,100,80),tag=field)".into())
        .unwrap();
    assert!((a["parts"]["p"]["volume"].as_f64().unwrap() - (120000. - 1400. * PI)).abs() < 1e-6);
    let q = json!({"kind":"edges"});
    let result = e.inspect(Some("p"), false, Some(&q)).unwrap();
    assert_eq!(
        result["edges"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|x| x["rim"] == 2 && x["origins"] == json!([1]))
            .count(),
        35
    );
    for model in [
        "box(20,20,5)|cut(box(5,5,2,at=(0,0,-2)))|hole(d=4,depth=4)",
        "box(20,20,5)|pocket(rect(4,4),2,at=[(-2,0),(2,0)])",
        "box(20,20,5)|hole(d=4,at=(0,8),face=left)",
        "box(20,20,5)|hole(d=4,tag=a)|chamfer(edges(from=a,unique=true),0.4)",
    ] {
        assert!(e.rebuild(format!("part p={model}")).is_err(), "{model}");
    }
    assert_eq!(a["parts"], e.inspect(None, true, None).unwrap()["parts"]);
}

#[test]
fn sphere_lens_and_crossed_cylinders_match_closed_forms() {
    let mut e = engine();
    for d in [0.1_f64, 1., 3., 5., 7., 10., 15., 18., 19., 19.9, 19.99] {
        for offset in [format!("{d},0,0"), format!("0,0,{d}")] {
            let src = format!("part p=sphere(10)|intersect(sphere(10,at=({offset})))");
            let result = e
                .rebuild(src.clone())
                .unwrap_or_else(|err| panic!("{src} {err:?}"));
            let p = &result["parts"]["p"];
            for (field, expected) in [
                ("volume", PI * (40. + d) * (20. - d).powi(2) / 12.),
                ("area", 20. * PI * (20. - d)),
            ] {
                let actual = p[field].as_f64().unwrap();
                assert!(
                    (actual - expected).abs() < 1e-10 + 1e-6 * expected,
                    "{src} {field} {actual} vs {expected}"
                );
            }
        }
    }
    for angle in [90_f64, 75., 60., 45., 30.] {
        let src = format!("part p=cyl(10,100)|intersect(cyl(10,100)|rotate(y,{angle}))");
        let result = e
            .rebuild(src.clone())
            .unwrap_or_else(|err| panic!("{src} {err:?}"));
        let p = &result["parts"]["p"];
        for (field, base) in [("volume", 16000. / 3.), ("area", 1600.)] {
            assert!(
                (p[field].as_f64().unwrap() * angle.to_radians().sin() / base - 1.).abs() < 1e-6,
                "{src} {field}"
            );
        }
    }
}
