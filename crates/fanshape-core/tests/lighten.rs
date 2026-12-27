//! Check the volume and topology of the reachable cutter region, independent
//! of OCCT's face enumeration. No preview or mesh is used as an oracle.
use fanshape_core::{Engine, session::Session};
use fanshape_occt::OcctKernel;
use serde_json::{Value, json};
use std::f64::consts::PI;

const PLATE: &str = include_str!("../../../examples/lighten-plate.iforge");

fn engine() -> Engine<OcctKernel> {
    Engine::new(OcctKernel::new().unwrap())
}
fn close(actual: &Value, expected: f64) {
    let value = actual.as_f64().unwrap();
    assert!(
        (value - expected).abs() <= 1e-7 * expected.abs().max(1.),
        "{value} vs {expected}"
    );
}
fn rounded(w: f64, h: f64, r: f64) -> f64 {
    w * h - (4. - PI) * r * r
}
fn build(expr: &str) -> Value {
    engine()
        .rebuild(format!("part p={expr}"))
        .unwrap_or_else(|e| panic!("{expr}: {e:?}"))
}

#[test]
fn exact_disk_sweep_rounds_only_tool_limited_corners() {
    for (stock, area, removed) in [
        ("box(40,30,5)", 1200., rounded(34., 24., 2.)),
        (
            "box(40,30,5)|fillet(vertical,5)",
            rounded(40., 30., 5.),
            rounded(34., 24., 2.),
        ),
        (
            "box(40,30,5)|fillet(vertical,9)",
            rounded(40., 30., 9.),
            rounded(34., 24., 6.),
        ),
        ("cyl(20,5)", 400. * PI, 17. * 17. * PI),
    ] {
        let r = build(&format!("{stock}|lighten(3,2)"));
        let report = &r["validation"]["p"]["lighten"][0];
        assert_eq!(report["pocket_count"], 1);
        assert_eq!(report["through"], true);
        assert_eq!(report["face"], "top");
        close(&report["volume_before"], area * 5.);
        close(&report["removed_volume"], removed * 5.);
        close(&report["reduction_percent"], 100. * removed / area);
        close(&r["parts"]["p"]["volume"], (area - removed) * 5.);
    }
}

#[test]
fn blind_pocket_preserves_hole_boss_floor_and_placed_keepouts() {
    let result = build(
        "box(80,60,6)|hole(d=10)|lighten(4,2,hole_wall=3,depth=2,
        keep=[keepout(circle(3),at=grid(2,2,36,26)),keepout(rect(6,8),at=(24,0))])",
    );
    let area = rounded(72., 52., 2.) - PI * (8. * 8. + 4. * 3. * 3.) - 6. * 8.;
    let before = (80. * 60. - PI * 25.) * 6.;
    let after = before - 2. * area;
    let report = &result["validation"]["p"]["lighten"][0];
    assert_eq!(report["through"], false);
    close(&report["removed_volume"], 2. * area);
    close(&report["volume_after"], after);
    close(
        &result["parts"]["p"]["centroid"][2],
        -2. * area * 2. / after,
    );
    let annulus = build("pipe(22,8,5)|lighten(4,2,depth=3)");
    close(
        &annulus["validation"]["p"]["lighten"][0]["removed_volume"],
        PI * (18. * 18. - 12. * 12.) * 3.,
    );
}

#[test]
fn closed_arc_rib_and_annular_sketch_reserve_the_same_material() {
    let sketch = "let pad=sketch([pt(o,0,0)],[scircle(outer,o,8),scircle(inner,o,4)],
        [fix(o,0,0),radius(outer,8),radius(inner,4)])";
    let ring = "path([(-6,0),arc((0,6),(6,0)),arc((0,-6),(-6,0))],closed=true)";
    for protection in [
        "keep=keepout(region(pad,outer))".to_owned(),
        format!("ribs={ring},rib_width=4"),
    ] {
        let code = format!("{sketch};part p=box(60,40,6)|lighten(3,2,depth=3,{protection})");
        let r = engine().rebuild(code).unwrap();
        let report = &r["validation"]["p"]["lighten"][0];
        assert_eq!(report["pocket_count"], 2);
        close(
            &report["removed_volume"],
            3. * (rounded(54., 34., 2.) - PI * (8. * 8. - 4. * 4.)),
        );
    }
}

#[test]
fn axial_workplanes_use_local_coordinates_and_cut_inward() {
    for (face, axis, sign) in [
        ("top", 2, 1.),
        ("bottom", 2, -1.),
        ("front", 1, -1.),
        ("back", 1, 1.),
        ("left", 0, -1.),
        ("right", 0, 1.),
    ] {
        let r = build(&format!(
            "box(40,40,40)|mirror(z)|lighten(3,2,face={face},depth=4,keep=keepout(circle(3),at=(8,0)))"
        ));
        let removed = (rounded(34., 34., 2.) - PI * 9.) * 4.;
        let centroid = &r["parts"]["p"]["centroid"];
        close(&centroid[axis], -sign * 18. * removed / (64000. - removed));
        let u = if axis == 0 { -sign } else { 1. };
        close(
            &centroid[if axis == 0 { 2 } else { 0 }],
            u * 8. * PI * 9. * 4. / (64000. - removed),
        );
    }
    let r = build(
        "box(60,40,6)|rotate(z,90)|move(50,70,2)|lighten(3,2,ribs=path([(30,70),(70,70)]),rib_width=4)",
    );
    let report = &r["validation"]["p"]["lighten"][0];
    assert_eq!(report["pocket_count"], 2);
    close(&report["removed_volume"], 2. * rounded(34., 25., 2.) * 6.);
}

#[test]
fn splitting_necks_and_curved_ribs_create_distinct_windows() {
    let neck = build(
        "extrude(polygon([(-40,-20),(-5,-20),(-5,-5),(5,-5),(5,-20),(40,-20),
        (40,20),(5,20),(5,5),(-5,5),(-5,20),(-40,20)]),6)|lighten(3,3)",
    );
    let arc = build(
        "box(70,46,6)|fillet(vertical,4)|lighten(4,2,ribs=path([(-35,0),arc((0,10),(35,0))]),rib_width=4)",
    );
    for r in [neck, arc] {
        assert_eq!(r["validation"]["p"]["lighten"][0]["pocket_count"], 2);
        assert_eq!(r["parts"]["p"]["solids"], 1);
    }
}

#[test]
fn crossing_braces_follow_parameter_edits_and_keep_edge_provenance() {
    let mut e = engine();
    let start = e.rebuild(PLATE.into()).unwrap();
    let before = (120. * 70. - PI * (4. * 9. + 225.)) * 6.;
    let report = &start["validation"]["plate"]["lighten"][0];
    assert_eq!(report["pocket_count"], 4);
    close(&report["volume_before"], before);
    close(&report["reduction_percent"], 55.22510651);
    let thicker = PLATE.replace("param rib=6", "param rib=8");
    let edit = e.rebuild(thicker.clone()).unwrap();
    assert_eq!(edit["reused_features"]["plate"], 3);
    assert_eq!(
        edit["validation"],
        engine().rebuild(thicker).unwrap()["validation"]
    );
    let reports = &edit["validation"]["plate"]["lighten"];
    assert!(
        reports[0]["removed_volume"].as_f64().unwrap() < report["removed_volume"].as_f64().unwrap()
    );
    let check = e
        .inspect(Some("plate"), false, Some(&json!({"kind":"lighten"})))
        .unwrap();
    assert_eq!(check["count"], 1);
    assert_eq!(check["lighten"], *reports);
    assert_eq!(
        e.inspect(None, true, None).unwrap()["validation"]["plate"]["lighten"],
        *reports
    );
    let edges = e
        .inspect(Some("plate"), false, Some(&json!({"kind":"edges"})))
        .unwrap();
    for tag in ["mounts", "bearing", "windows"] {
        assert!(
            edges["edges"]
                .as_array()
                .unwrap()
                .iter()
                .any(|e| e["origins"] == json!([edges["tags"][tag]])),
            "{tag}"
        );
    }
    let finished = build(
        "box(60,40,5)|lighten(3,2,tag=windows)|chamfer(edges(from=windows,rim=top_inner),0.2)",
    );
    assert_eq!(finished["validation"]["p"]["lighten"][0]["tag"], "windows");
}

#[test]
fn cached_reports_are_ordered_and_failed_candidates_are_atomic() {
    let mut s = Session::new(engine());
    let source = "param dx=0;param r=2;part p=box(60,40,5)
        |lighten(3,r,tag=a)|lighten(1,1,depth=1,tag=b)|move(dx,0,0)";
    let good = s.call("eval", json!({"code":source}));
    let reports = &good["validation"]["p"]["lighten"];
    assert_eq!(reports[0]["tag"], "a", "{good}");
    assert_eq!(reports[1]["tag"], "b");
    assert_eq!(reports[0]["volume_after"], reports[1]["volume_before"]);
    let bad = s.call("eval", json!({"set":{"r":30}}));
    assert_eq!(bad["state_changed"], false, "{bad}");
    assert_eq!(bad["revision"], good["revision"]);
    let unchanged = s.call("inspect", json!({"part":"p","query":{"kind":"lighten"}}));
    assert_eq!(unchanged["lighten"], *reports);
    let moved = s.call("eval", json!({"set":{"dx":7}}));
    assert_eq!(moved["reused_features"]["p"], 3, "{moved}");
    assert_eq!(moved["validation"]["p"]["lighten"], *reports);
}

#[test]
fn reject_islands_non_prismatic_stock_invalid_geometry_and_limits() {
    let mut e = engine();
    let isolated = e
        .rebuild("part p=box(40,30,5)|hole(8)|lighten(3,2)".into())
        .unwrap_err();
    assert_eq!(isolated.code, "E_FEATURE_FAILED");
    assert!(isolated.reason.contains("isolated"), "{isolated:?}");
    for model in [
        "box(40,30,5)|hole(8,depth=2,face=bottom)|lighten(3,2)",
        "box(40,30,5)|hole(8,depth=2)|lighten(3,2)",
        "box(40,30,5)|rotate(x,12)|lighten(3,2)",
        "extrude(ellipse(20,10),6)|lighten(2,2)",
        "box(40,30,5)|lighten(0,2)",
        "box(40,30,5)|lighten(3,-2)",
        "box(40,30,5)|lighten(3,2,depth=5)",
        "box(40,30,5)|lighten(3,12)",
        "box(40,30,5)|lighten(3,2,keep=keepout(ellipse(4,2)))",
        "box(40,30,5)|lighten(3,2,ribs=path([(0,0,1),(2,4,0)]),rib_width=2)",
        "box(40,30,5)|lighten(3,2,ribs=path([(0,0),arc((1,0),(2,0))]),rib_width=2)",
    ] {
        assert!(e.rebuild(format!("part p={model}")).is_err(), "{model}");
    }
    let over = e
        .rebuild("part p=box(80,80,6)|lighten(2,1,keep=keepout(circle(1),at=grid(9,8,6,6)))".into())
        .unwrap_err();
    assert_eq!(over.code, "E_BUDGET", "{over:?}");
}
