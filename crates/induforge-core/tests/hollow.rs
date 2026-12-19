//! Analytic regression for shells and independent loft passages. No face IDs
//! or enumeration order are part of the expected result.
use induforge_core::{Engine, session::Session};
use induforge_occt::OcctKernel;
use serde_json::{Value, json};
use std::f64::consts::PI;

const TRAY: &str = include_str!("../../../examples/shell-tray.iforge");
const TWIN: &str = include_str!("../../../examples/twin-reducer.iforge");
fn engine() -> Engine<OcctKernel> {
    Engine::new(OcctKernel::new().unwrap())
}
fn close(actual: &Value, expected: f64) {
    let measured = actual.as_f64().unwrap();
    assert!(
        (measured - expected).abs() <= 1e-6 * expected.abs().max(1.),
        "{measured} vs {expected}"
    );
}

#[test]
fn shell_selectors_use_the_current_world_frame_and_recheck_on_edit() {
    let mut s = Session::new(engine());
    let src="param height=10; param tilt=30; param t=2;
        part p=box(20,16,height)|rotate(y,tilt)|shell(t,open=faces(type=plane,normal=(sin(tilt),0,cos(tilt)),area=320,wires=1))";
    for (args, h, t) in [
        (json!({"code":src}), 10., 2.),
        (json!({"set":{"height":12,"tilt":-73,"t":1.5}}), 12., 1.5),
    ] {
        let out = s.call("eval", args);
        assert_eq!(out["valid"], true, "{out}");
        let full = s.call("inspect", json!({}));
        let p = &full["parts"]["p"];
        close(
            &p["volume"],
            320. * h - (20. - 2. * t) * (16. - 2. * t) * (h - t),
        );
        close(&p["area"], 640. + 72. * h + (72. - 8. * t) * (h - t));
    }
    let mut e = engine();
    let out = e
        .rebuild("part p=box(20,16,10)|mirror(z)|shell(2,open=bottom)".into())
        .unwrap();
    close(&out["parts"]["p"]["volume"], 1664.);
    for (normal, z, wires) in [(-1, -5, 2), (-1, 3, 1), (1, 5, 1)] {
        let f=e.inspect(None,false,Some(&json!({"kind":"faces","normal":[0,0,normal],"z":z,"wires":wires,"unique":true}))).unwrap();
        assert_eq!(f["count"], 1);
    }
}

#[test]
fn opposite_adjacent_and_filtered_openings_match_analytic_stock() {
    let mut e = engine();
    for (open, inside, outside) in [
        (
            "[top,bottom]",
            3200. - 16. * 12. * 10.,
            24. * 20. * 10. - 3200.,
        ),
        ("faces(axis=z,unique=false)", 1280., 1600.),
        (
            "[top,faces(normal=(0,-1,0))]",
            3200. - 16. * 14. * 8.,
            24. * 18. * 12. - 3200.,
        ),
        ("right", 3200. - 18. * 12. * 6., 22. * 20. * 14. - 3200.),
    ] {
        for (side, expected) in [("inward", inside), ("outward", outside)] {
            let src = format!("part p=box(20,16,10)|shell(2,open={open},side={side})");
            let out = e
                .rebuild(src.clone())
                .unwrap_or_else(|e| panic!("{src}: {e:?}"));
            close(&out["parts"]["p"]["volume"], expected);
        }
    }
    let out = e
        .rebuild("part p=cyl(12,30)|shell(2,open=[top,bottom],side=outward)".into())
        .unwrap();
    close(&out["parts"]["p"]["volume"], PI * 30. * (196. - 144.));
    close(&out["parts"]["p"]["area"], 2. * PI * (30. * 26. + 52.));
}

#[test]
fn housing_clearance_and_rounded_wall_thickness_are_independent() {
    let mut s = Session::new(engine());
    let src = format!("{TRAY}\npart device=box(66,40,20,z0=wall+2)");
    for (args, t) in [
        (json!({"code":src}), 2.),
        (json!({"set":{"wall":3.5}}), 3.5),
    ] {
        let out = s.call("eval", args);
        let area = |x: f64, y: f64, r: f64| x * y - (4. - PI) * r * r;
        close(
            &out["parts"]["tray"]["volume"],
            area(72. + 2. * t, 46. + 2. * t, 5. + t) * (24. + t) - area(72., 46., 5.) * 24.,
        );
        for r in [5., 5. + t] {
            let q = s.call(
                "inspect",
                json!({"part":"tray","query":{"kind":"faces","type":"cylinder","radius":r}}),
            );
            assert_eq!(q["count"], 4, "{q}");
        }
        let check = s.call(
            "inspect",
            json!({"query":{"kind":"interference","a":"tray","b":"device"}}),
        );
        close(&check["distance"], 2.);
        close(&check["common_volume"], 0.);
    }
}

#[test]
fn invalid_shells_preserve_revision_and_cached_geometry() {
    let mut s = Session::new(engine());
    let good = s.call(
        "eval",
        json!({"code":"param t=2;part p=box(20,16,10)|shell(t)"}),
    );
    assert_eq!(good["revision"], 1, "{good}");
    let ambiguous = s.call(
        "eval",
        json!({"code":"part p=box(20,16,10)|shell(1,open=faces(axis=x))"}),
    );
    let selection = &ambiguous["error"]["selection"];
    assert_eq!(selection["object_path"], "shell.open[0]");
    assert_eq!(selection["candidate_count"], 2);
    for arg in [
        "0",
        "-1",
        "0.0000001",
        "8",
        "15",
        "2,side=inside",
        "2,open=[top,top]",
        "2,open=faces(x=99,unique=false)",
        "2,open=faces(axis=z,normal=z)",
        "2,open=faces(normal=(0,0,0))",
        "2,open=faces(type=plane,unique=false)",
        "2,open=faces(wires=1.5)",
    ] {
        let bad = s.call(
            "eval",
            json!({"code":format!("part p=box(20,16,10)|shell({arg})")}),
        );
        assert_eq!(bad["state_changed"], false, "{arg}: {bad}");
        assert_eq!(bad["revision"], 1);
    }
    let edit = s.call("eval", json!({"set":{"t":1}}));
    assert_eq!(edit["reused_features"]["p"], 1, "{edit}");
    close(&edit["parts"]["p"]["volume"], 3200. - 18. * 14. * 9.);
}

#[test]
fn tapered_tracks_keep_identity_under_reversal_and_local_renaming() {
    let mut e = engine();
    let implicit = TWIN
        .replace(",holes=[feed,ret]", "")
        .replace(",holes=[left_out,right_out]", "")
        .replace("left_out", "feed")
        .replace("right_out", "ret");
    let volume = PI * 12. * (24. * 24. + 24. * 18. + 18. * 18. - 2. * (36. + 24. + 16.));
    let area = PI
        * (24. * 24. + 18. * 18. - 2. * (36. + 16.)
            + 42. * 36f64.hypot(6.)
            + 20. * 36f64.hypot(2.));
    for src in [
        TWIN.into(),
        format!("param feed=3; param ret=2;{TWIN}"),
        TWIN.replace("lower,upper", "upper,lower"),
        implicit.clone(),
        implicit.replace("lower,upper", "upper,lower"),
    ] {
        let out = e.rebuild(src).unwrap();
        close(&out["parts"]["reducer"]["volume"], volume);
        close(&out["parts"]["reducer"]["area"], area);
        let caps = e
            .inspect(
                None,
                false,
                Some(&json!({"kind":"faces","type":"plane","wires":3})),
            )
            .unwrap();
        assert_eq!(caps["count"], 2);
    }
}

#[test]
fn annular_loft_accepts_framed_regions_and_smooth_multi_section_paths() {
    let mut e = engine();
    let local = "let s=sketch([pt(o,0,0),pt(p,20,0)],[scircle(r,o,8),scircle(i,o,3),scircle(extra,p,1)],[fix(o,0,0),fix(p,20,0),radius(r,8),radius(i,3),radius(extra,1)])";
    let framed = local.replace("let s=", "let t=").replace(
        "extra,1)])",
        "extra,1)],origin=(12,2,4),u=(0,1,0),v=(0,0,1))",
    );
    let top = "section(region(s,r),origin=(32,2,4),u=(0,1,0),v=(0,0,1))";
    let src = format!("{local};{framed};part tube=loft([region(t,r),{top}])");
    let out = e.rebuild(src).unwrap();
    close(&out["parts"]["tube"]["volume"], PI * 55. * 20.);
    close(&out["parts"]["tube"]["centroid"][0], 22.);
    let src = format!(
        "{local};let a=region(s,r);part tube=loft([a,section(a,origin=(0,0,10)),section(a,origin=(0,0,20))])"
    );
    let out = e.rebuild(src).unwrap();
    close(&out["parts"]["tube"]["volume"], PI * 55. * 20.);
    close(&out["parts"]["tube"]["area"], PI * (110. + 22. * 20.));
}

#[test]
fn mixed_slot_and_circle_tracks_bind_by_loop_not_curve_index() {
    let mut e = engine();
    let local="let s=sketch([pt(o,0,0),pt(a,3,0),pt(b,-4,-1),pt(c,-1,-1),pt(d,-1,1),pt(e,-4,1)],
        [segment(l,b,c),segment(r,c,d),segment(u,d,e),segment(v,e,b),scircle(rim,o,8),scircle(port,a,1)],
        [fix(o,0,0),fix(a,3,0),fix(b,-4,-1),fix(c,-1,-1),fix(d,-1,1),fix(e,-4,1),radius(rim,8),radius(port,1)])";
    let src = format!(
        "{local};part adapter=loft([section(s,holes=[l,port]),section(s,origin=(0,0,10),holes=[v,port])],ruled=true)"
    );
    let out = e.rebuild(src.clone()).unwrap();
    close(&out["parts"]["adapter"]["volume"], (63. * PI - 6.) * 10.);
    assert_eq!(
        e.rebuild(src.replace("[v,port]", "[v,u]"))
            .unwrap_err()
            .code,
        "E_SELECTION"
    );
}

#[test]
fn missing_mixed_and_crossed_tracks_fail_closed() {
    let mut s = Session::new(engine());
    let good = s.call("eval", json!({"code":TWIN}));
    assert_eq!(good["revision"], 1);
    for src in [
        TWIN.replace("[left_out,right_out]", "[left_out,left_out]"),
        TWIN.replace("[left_out,right_out]", "[rim,right_out]"),
        TWIN.replace("[left_out,right_out]", "[left_out]"),
        TWIN.replace(",holes=[feed,ret]", ""),
        TWIN.replace(",holes=[feed,ret]", "")
            .replace(",holes=[left_out,right_out]", ""),
        TWIN.replace(
            "lower,upper",
            "lower,section(circle(18),origin=(0,0,height))",
        ),
    ] {
        let bad = s.call("eval", json!({"code":src}));
        assert_eq!(bad["error"]["code"], "E_SELECTION", "{bad}");
        assert_eq!(bad["revision"], 1);
    }
    let crossed = TWIN.replace("[left_out,right_out]", "[right_out,left_out]");
    let bad = s.call("eval", json!({"code":crossed}));
    assert_eq!(bad["error"]["code"], "E_FEATURE_FAILED", "{bad}");
    assert_eq!(bad["state_changed"], false);
    assert_eq!(
        s.call("inspect", json!({"lint":true}))["parts"],
        good["parts"]
    );
}

#[test]
fn smooth_loft_support_can_lie_between_sections() {
    let src = TWIN
        .replace(
            "lower,upper",
            "lower,section(base,origin=(0,0,12),holes=[feed,ret]),upper",
        )
        .replace("ruled=true", "ruled=false");
    let mut e = engine();
    let out = e.rebuild(src).unwrap();
    let bbox = &out["parts"]["reducer"]["bbox"];
    // The interpolating circular outer skin bulges beyond both end caps.
    // The seam is an independent witness to the +X extremum.
    let r = bbox[1][0].as_f64().unwrap();
    assert!(r > 24. && r < 25.);
    close(&bbox[0][0], -r);
    close(&bbox[0][1], -r);
    close(&bbox[1][1], r);
}

#[test]
fn a_passage_cannot_escape_through_a_concave_side_between_valid_sections() {
    let section="sketch([pt(a,-6,-5),pt(b,6,-5),pt(c,6,5),pt(d,2,5),pt(e,2,0),pt(f,-2,0),pt(g,-2,5),pt(h,-6,5),pt(o,-4,2)],
        [segment(ab,a,b),segment(bc,b,c),segment(cd,c,d),segment(de,d,e),segment(ef,e,f),segment(fg,f,g),segment(gh,g,h),segment(ha,h,a),scircle(bore,o,1)],
        [fix(a,-6,-5),fix(b,6,-5),fix(c,6,5),fix(d,2,5),fix(e,2,0),fix(f,-2,0),fix(g,-2,5),fix(h,-6,5),fix(o,-4,2),radius(bore,1)])";
    let mut e = engine();
    let src = format!(
        "let low={section}; let high={};part p=loft([low,section(high,origin=(0,0,12))],ruled=true)",
        section.replace("o,-4,2", "o,4,2")
    );
    let err = e.rebuild(src.clone()).unwrap_err();
    assert!(err.reason.contains("outer loft wall"), "{err:?}");
    let good = e.rebuild(src.replace("o,4,2", "o,-4,2")).unwrap();
    close(&good["parts"]["p"]["volume"], 12. * (100. - PI));
}
