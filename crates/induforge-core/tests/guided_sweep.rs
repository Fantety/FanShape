//! Witnesses use world-space geometry, not persistent OCCT face numbers.
use induforge_core::{Engine, session::Session};
use induforge_occt::OcctKernel;
use serde_json::{Value, json};
use std::f64::consts::PI;

fn engine() -> Engine<OcctKernel> {
    Engine::new(OcctKernel::new().unwrap())
}
fn close(value: &Value, expected: f64) {
    let n = value.as_f64().unwrap();
    assert!(
        (n - expected).abs() < expected.abs().max(1.) * 1e-6,
        "{n} vs {expected}"
    );
}
fn vertices(e: &Engine<OcctKernel>) -> Vec<[f64; 3]> {
    let graph = e
        .inspect(None, false, Some(&json!({"kind":"adjacency","limit":128})))
        .unwrap();
    graph["edges"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|edge| {
            ["start", "end"].map(|key| serde_json::from_value(edge[key].clone()).unwrap())
        })
        .collect()
}
fn witness(points: &[[f64; 3]], expected: [f64; 3]) {
    assert!(
        points
            .iter()
            .any(|p| p.iter().zip(expected).all(|(&a, b)| (a - b).abs() < 0.001)),
        "missing {expected:?}"
    );
}

#[test]
fn twist_tracks_signed_travel_even_when_end_profiles_coincide() {
    let mut e = engine();
    for (angle, sign) in [(360, 1.), (-360, -1.)] {
        let report = e.rebuild(format!("part blade=sweep(polygon([(1,0),(4,0),(1,2)]),path([(0,0,0),(0,0,40)]),twist={angle})")).unwrap();
        close(&report["parts"]["blade"]["volume"], 120.);
        close(&report["parts"]["blade"]["centroid"][2], 20.);
        let pts = vertices(&e);
        for p in [
            [4., 0., 0.],
            [0., 4. * sign, 10.],
            [-4., 0., 20.],
            [0., -4. * sign, 30.],
            [4., 0., 40.],
        ] {
            witness(&pts, p);
        }
    }
}

#[test]
fn projected_guide_uses_independent_arc_lengths_then_twist() {
    let mut e = engine();
    // Different segment counts, axial offset and a non-uniformly turning X.
    // At 1/4, projected PQ=(6,1) in world YZ. Twist adds another 15 degrees.
    let src = "part p=sweep(polygon([(1,0),(3,0),(1,1)]),path([(0,0,0),(10,0,0),(40,0,0)]),guide=path([(7,8,0),(47,0,4)]),twist=60)";
    let angle = 1_f64.atan2(6.) + PI / 12.;
    for (suffix, sign) in [("", 1.), ("|mirror(axis=z)", -1.)] {
        let r = e.rebuild(format!("{src}{suffix}")).unwrap();
        close(&r["parts"]["p"]["volume"], 40.);
        let pts = vertices(&e);
        witness(&pts, [10., 3. * angle.cos(), sign * 3. * angle.sin()]);
        witness(&pts, [40., -3. * (PI / 3.).sin(), sign * 1.5]);
    }
}

#[test]
fn closed_paths_have_no_caps_and_keep_a_continuous_seam() {
    let mut e = engine();
    for (r, twist) in [(15, 0), (19, -360)] {
        let report=e.rebuild(format!("part ring=sweep(rect(4,2),path([({r},0),arc((0,{r}),(-{r},0)),arc((0,-{r}),({r},0))],closed=true),twist={twist})|rotate(axis=x,angle=38)")).unwrap();
        close(
            &report["parts"]["ring"]["volume"],
            8. * 2. * PI * f64::from(r),
        );
        assert_eq!(report["parts"]["ring"]["solids"], 1);
        let caps=e.inspect(None,false,Some(&json!({"kind":"faces","type":"plane","normal":[0.,38_f64.to_radians().cos(),38_f64.to_radians().sin()]}))).unwrap();
        assert_eq!(caps["count"], 0, "{caps}");
    }
    let report=e.rebuild("part seal=sweep(circle(1),path([(0,-6),(20,-6),arc((26,0),(20,6)),(0,6),arc((-6,0),(0,-6))],closed=true))".into()).unwrap();
    close(&report["parts"]["seal"]["volume"], PI * (40. + 12. * PI));
}

#[test]
fn station_law_is_by_length_and_smooth_has_flat_profile_slopes() {
    let mut e = engine();
    for smooth in [false, true] {
        // Radius 5 -> 3 in 10 mm, then 3 -> 2 in 30 mm; reverse the path, too.
        let src = format!(
            "part p=sweep([station(circle(5),0),station(circle(3),0.25),station(circle(2),1)],path([(0,0,40),(0,0,17),(0,0,0)]),smooth={smooth})"
        );
        let report = e.rebuild(src).unwrap();
        // Integral of f^2 over [0,1] for f=t or f=3t²-2t³.
        let second = if smooth { 13. / 35. } else { 1. / 3. };
        close(
            &report["parts"]["p"]["volume"],
            PI * (10. * (15. + 4. * second) + 30. * (6. + second)),
        );
        witness(&vertices(&e), [3., 0., 30.]);
        for (z, f) in [(37.5, 0.25_f64), (39.99, 0.001)] {
            let cut = e
                .inspect(
                    None,
                    false,
                    Some(&json!({"kind":"section","axis":"z","offset":z})),
                )
                .unwrap();
            let radius = 5. - 2. * if smooth { f * f * (3. - 2. * f) } else { f };
            assert!(
                (cut["length"].as_f64().unwrap() / (2. * PI) - radius).abs() < 0.001,
                "{cut}"
            );
        }
    }
}

#[test]
fn variable_section_follows_a_bend_and_ellipse_axes() {
    let mut e = engine();
    let r=e.rebuild("part p=sweep([station(ellipse(6,4),0),station(ellipse(3,2),1)],path([(0,0,0),arc((12,4,0),(20,20,0))]),xdir=(0,0,1))".into()).unwrap();
    close(&r["parts"]["p"]["volume"], 10. * PI * PI * 14.);
    let pts = vertices(&e);
    witness(&pts, [20. / 2_f64.sqrt(), 20. - 20. / 2_f64.sqrt(), 4.5]);
    witness(&pts, [20., 20., 3.]);
}

#[test]
fn ordered_holes_follow_twist_and_must_not_cross() {
    let twin = include_str!("../../../examples/twin-reducer.iforge")
        .split("let lower")
        .next()
        .unwrap();
    let src = format!(
        "{twin}part duct=sweep([station(base,0,holes=[feed,ret]),station(end,1,holes=[left_out,right_out])],path([(0,0,0),(0,0,height)]),twist=30)"
    );
    let mut e = engine();
    let r = e.rebuild(src.clone()).unwrap();
    close(
        &r["parts"]["duct"]["volume"],
        PI * 12. * (576. + 432. + 324. - 2. * (36. + 24. + 16.)),
    );
    let caps = e
        .inspect(
            None,
            false,
            Some(&json!({"kind":"faces","type":"plane","wires":3})),
        )
        .unwrap();
    assert_eq!(caps["count"], 2);
    let bad = e
        .rebuild(src.replace("left_out,right_out", "right_out,left_out"))
        .unwrap_err();
    assert!(bad.reason.contains("touch or cross"), "{bad:?}");
    for source in [
        src.replace(",holes=[feed,ret]", ""),
        src.replace("left_out,right_out", "left_out,left_out"),
    ] {
        assert_eq!(e.rebuild(source).unwrap_err().code, "E_SELECTION");
    }
}

#[test]
fn path_guide_station_and_fold_failures_preserve_the_last_commit() {
    let mut s = Session::new(engine());
    let first = s.call("eval", json!({"code":"part kept=box(8,9,10)"}));
    for args in [
        "rect(4,2),path([(0,0),(2,0)],closed=true)",
        "rect(4,2),path([(0,0),(2,0),(0,0)],closed=true)",
        "rect(4,2),path([(8,0),arc((0,8),(-8,0)),arc((0,-8),(8,0))],closed=true),twist=180",
        "circle(10),path([(8,0),arc((0,8),(-8,0)),arc((0,-8),(8,0))],closed=true)",
        "circle(1),p,guide=path([(0,0,3),(0,0,19)])",
        "circle(1),p,guide=path([(4,0,0),(-7,0,20)])",
        "circle(1),p,guide=path([(3,0,0),(3,0,20)]),xdir=(1,0,0)",
        "circle(1),p,guide=path([(3,0,0),(3,0,20),(7,0,20)])",
        "circle(1),p,twist=1441",
        "circle(1),p,smooth=true",
        "[station(circle(1),0),station(circle(2),0.8)],p",
        "[station(circle(1),0),station(circle(2),0),station(circle(1),1)],p",
        "[station(circle(1),0),station(rect(2,2),1)],p",
        "[station(rect(2,2),0),station(polygon([(1,1),(-1,1),(-1,-1),(1,-1)]),1)],p",
        "[station(circle(5),0),station(circle(1),1)],path([(2,0),arc((0,2),(-2,0))])",
    ] {
        let result = s.call(
            "eval",
            json!({"code":format!("let p=path([(0,0,0),(0,0,20)]);part bad=sweep({args})")}),
        );
        assert_eq!(result["state_changed"], false, "{args}: {result}");
        assert_eq!(result["revision"], 1);
    }
    assert_eq!(
        s.call("inspect", json!({"lint":true}))["parts"],
        first["parts"]
    );
}

#[test]
fn closed_hollow_sweep_has_an_inner_shell_not_coincident_caps() {
    let mut e = engine();
    let ring = include_str!("../../../examples/elbow.iforge")
        .split("let spine")
        .next()
        .unwrap();
    let circle = "path([(20,0),arc((0,20),(-20,0)),arc((0,-20),(20,0))],closed=true)";
    let r = e
        .rebuild(format!("{ring}part seal=sweep(annulus,{circle})"))
        .unwrap();
    close(&r["parts"]["seal"]["volume"], 200. * PI * PI);
    close(&r["parts"]["seal"]["area"], 400. * PI * PI);
    let guide = "path([(30,0),arc((0,30),(-30,0)),arc((0,-30),(30,0))],closed=true)";
    let r = e
        .rebuild(format!("part ring=sweep(rect(4,2),{circle},guide={guide})"))
        .unwrap();
    close(&r["parts"]["ring"]["volume"], 320. * PI);
    close(&r["parts"]["ring"]["size"][2], 2.);
}
