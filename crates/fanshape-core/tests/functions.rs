//! Function geometry must survive exact solid validation, not just sampling.
use fanshape_core::{Engine, session::Session};
use fanshape_occt::OcctKernel;
use serde_json::{Value, json};
use std::f64::consts::PI;
fn engine() -> Engine<OcctKernel> {
    Engine::new(OcctKernel::new().unwrap())
}
fn close(v: &Value, x: f64, tol: f64) {
    assert!(
        (v.as_f64().unwrap() - x).abs() <= tol,
        "{v} vs {x} +/- {tol}"
    );
}
fn verify(r: &Value, name: &str) {
    let fits = r["validation"][name]["fits"]
        .as_array()
        .unwrap_or_else(|| panic!("{r}"));
    assert!(!fits.is_empty());
    for f in fits {
        assert!(
            f["max_sample_error"].as_f64().unwrap() <= f["tol"].as_f64().unwrap(),
            "{f}"
        );
    }
    assert_eq!(r["parts"][name]["solids"], 1);
    assert_eq!(r["validation"][name]["self_intersection_checked"], true);
}
#[test]
fn curve_consumers_use_one_smooth_boundary_and_exact_straight_closure() {
    let r = engine()
        .rebuild(
            "let arch(t)=(t,4-t*t);let oval(t)=(5*cos(t),4*sin(t));let bead(t)=(10+cos(t),2*sin(t))
    let rim=profile(oval,t=(0,360),tol=0.0001)
    part archway=extrude(profile(arch,t=(-2,2)),3)
    part cutout=box(30,30,3)|pocket(rim,depth=1)
    part turned=revolve(profile(bead,t=(0,360),tol=0.0001))
    part blend=loft([section(rim),section(circle(2),origin=(0,0,5))])
    part track=sweep(rim,path([(0,0),(0,0,12)]))"
                .into(),
        )
        .unwrap();
    for name in ["archway", "cutout", "turned", "blend", "track"] {
        verify(&r, name);
    }
    close(&r["parts"]["archway"]["volume"], 32., 1e-7);
    assert_eq!(r["parts"]["archway"]["faces"], 4);
    close(&r["parts"]["cutout"]["volume"], 2700. - 20. * PI, 0.005);
    close(&r["parts"]["turned"]["volume"], 40. * PI * PI, 0.04);
    close(&r["parts"]["track"]["volume"], 240. * PI, 0.05);
}
#[test]
fn periodic_poles_caps_and_offset_direction() {
    let mut e = engine();
    let r = e
        .rebuild(
            "let ball(u,v)=(10*cos(u)*cos(v),10*sin(u)*cos(v),10*sin(v))
    let ring(u,v)=((15+3*cos(v))*cos(u),(15+3*cos(v))*sin(u),3*sin(v))
    let side(u,v)=(10*cos(v),10*sin(v),u); let plate(u,v)=(u,v,0)
    part sphereBody=surface(ball,u=(0,360),v=(-90,90),tol=0.001)
    part toroid=surface(ring,u=(0,360),v=(0,360),tol=0.001)
    part capped=surface(side,u=(0,12),v=(0,360),cap=true)
    part upper=surface(plate,u=(-5,5),v=(-8,8),thickness=2)
    part lower=surface(plate,u=(-5,5),v=(-8,8),thickness=-2)"
                .into(),
        )
        .unwrap();
    for name in ["sphereBody", "toroid", "capped", "upper", "lower"] {
        verify(&r, name);
    }
    close(&r["parts"]["sphereBody"]["volume"], 4000. * PI / 3., 0.6);
    close(&r["parts"]["sphereBody"]["area"], 400. * PI, 0.2);
    close(&r["parts"]["toroid"]["volume"], 270. * PI * PI, 0.6);
    close(&r["parts"]["capped"]["volume"], 1200. * PI, 0.4);
    assert_eq!(
        r["validation"]["toroid"]["fits"][0]["periodic"],
        json!([true, true])
    );
    for (name, z) in [("upper", 1.), ("lower", -1.)] {
        close(&r["parts"][name]["centroid"][2], z, 1e-6);
        close(&r["parts"][name]["volume"], 320., 1e-5);
    }
}
#[test]
fn helix_and_nonuniform_spine_use_arc_length_not_parameter_time() {
    let mut e = engine();
    let r = e
        .rebuild(
            "let h(t)=(15*cos(t),15*sin(t),8*t/360);let rail=path(h,t=(0,720),tol=0.001)
    let nonlinear(t)=(10*t+t*t,0);let straight=path(nonlinear,t=(0,3))
    part coil=sweep(circle(1),rail)|move(0,0,10)"
                .into(),
        )
        .unwrap();
    verify(&r, "coil");
    let length = (60. * PI).hypot(16.);
    close(&r["parts"]["coil"]["volume"], PI * length, 0.1);
    let p = e
        .inspect(
            Some("coil"),
            false,
            Some(&json!({"kind":"path","samples":3,"min_radius":10})),
        )
        .unwrap();
    close(&p["length"], length, 0.01);
    close(&p["frames"][1]["frame"]["origin"][2], 18., 0.001);
    assert_eq!(p["segments"][0]["type"], "spline");
    assert_eq!(p["unresolved_segments"], json!([0]));
    assert!(p["frames"][1]["curvature"].as_f64().unwrap() > 0.06);
    assert_eq!(p["fits"][0]["function"], "h");
    let bad = e
        .inspect(
            None,
            false,
            Some(&json!({"kind":"path","name":"rail","min_radius":25})),
        )
        .unwrap();
    assert_eq!(bad["failed_segments"], json!([0]));
    let straight = e
        .inspect(
            None,
            false,
            Some(&json!({"kind":"path","name":"straight","samples":3})),
        )
        .unwrap();
    close(&straight["frames"][1]["frame"]["origin"][0], 19.5, 1e-7);
}
#[test]
fn guide_twist_and_compatible_function_stations() {
    let mut e = engine();
    let r=e.rebuild("let r(t)=(t,2*sin(5*t),sin(6*t));let g(t)=(t,2*sin(5*t),sin(6*t)+8)
    let large(t)=(4*cos(t),3*sin(t));let small(t)=(2*cos(t),sin(t))
    part blade=sweep(rect(2,1),path(r,t=(0,20)),guide=path(g,t=(0,20)),twist=30)
    part tube=sweep([station(profile(large,t=(0,360),tol=0.001),0),station(profile(small,t=(0,360)),1)],path([(0,0),(0,0,10)]))".into()).unwrap();
    verify(&r, "blade");
    verify(&r, "tube");
    let p = e
        .inspect(
            Some("blade"),
            false,
            Some(&json!({"kind":"path","samples":3})),
        )
        .unwrap();
    assert_eq!(p["frame_source"], "guide_projection");
    close(&p["frames"][1]["twist_deg"], 15., 1e-9);
    assert_eq!(p["fits"].as_array().unwrap().len(), 2);
}
#[test]
fn closed_spline_reports_actionable_rotation_compensation() {
    let code = "let p(t)=((12+3*cos(3*t))*cos(t),(12+3*cos(3*t))*sin(t),2*sin(3*t));part a=sweep(circle(0.3),path(p,t=(0,360),closed=true)";
    let mut e = engine();
    let err = e.rebuild(format!("{code})")).unwrap_err();
    let angle = err
        .reason
        .split_once("use twist=")
        .unwrap()
        .1
        .split_whitespace()
        .next()
        .unwrap()
        .parse::<f64>()
        .unwrap();
    let result = e.rebuild(format!("{code},twist={angle})")).unwrap();
    verify(&result, "a");
}
#[test]
fn captured_parameters_cache_patch_recovery_and_instance_reports() {
    let mut s = Session::new(engine());
    let code = "param radius=5;param h=3;param dx=0;let r(t)=radius+cos(3*t);let p(t)=(r(t)*cos(t),r(t)*sin(t));part cam=extrude(profile(p,t=(0,360)),h)|move(dx,0,0);part base=box(2,2,2)";
    let r = s.call("eval", json!({"code":code}));
    verify(&r, "cam");
    assert!(r["validation"]["base"].get("fits").is_none());
    let moved = s.call("eval", json!({"set":{"dx":1}}));
    assert_eq!(moved["reused_features"]["cam"], 1);
    assert_eq!(
        moved["validation"]["cam"]["fits"],
        r["validation"]["cam"]["fits"]
    );
    let changed = s.call("eval", json!({"set":{"radius":7}}));
    assert!(changed["parts"].get("base").is_none());
    assert!(
        changed["parts"]["cam"]["volume"].as_f64().unwrap()
            > r["parts"]["cam"]["volume"].as_f64().unwrap()
    );
    let cold = engine()
        .rebuild(code.replace("dx=0", "dx=1").replace("radius=5", "radius=7"))
        .unwrap();
    assert_eq!(s.call("inspect", json!({}))["parts"], cold["parts"]);
    let fail=s.call("eval",json!({"patch":"let bad(u,v)=(u,v,0);part x=surface(bad,u=(0,1),v=(0,1))","base_revision":3}));
    assert_eq!(fail["revision"], 3);
    assert_eq!(fail["state_changed"], false);
    let patched=s.call("eval",json!({"patch":"let wall(u,v)=(u,v,0);part x=surface(wall,u=(0,1),v=(0,1),thickness=1)","base_revision":3}));
    assert_eq!(
        patched["validation"]["x"]["fits"][0]["function"], "wall",
        "{patched}"
    );
    let placed = engine()
        .rebuild(format!("{code};instance left=place(cam,at=(30,0,0))"))
        .unwrap();
    verify(&placed, "left");
}
#[test]
fn reject_invalid_geometry_without_publishing_candidates() {
    let mut s = Session::new(engine());
    let good = s.call("eval", json!({"code":"part keep=box(1,2,3)"}));
    for code in [
        "let p(t)=(t,1/t);part a=extrude(profile(p,t=(-1,1)),3)",
        "let p(t)=(sin(t),sin(2*t));part a=extrude(profile(p,t=(0,360)),3)",
        "let p(t)=(t,t);part a=sweep(circle(1),path(p,t=(0,1),closed=true))",
        "let p(u,v)=(u,v,u*v);part a=surface(p,u=(0,1),v=(0,1),cap=true)",
        "let p(u,v)=(cos(3*u),sin(3*u),v);part a=surface(p,u=(0,360),v=(0,1),cap=true)",
        "let p(u,v)=(u,v,0);part a=surface(p,u=(0,1),v=(0,1))",
        "let p(u,v)=(u,v,u*u);part a=surface(p,u=(-1,1),v=(0,2),thickness=1)",
        "let p(t)=(t,t*t);part a=extrude(profile(p,t=(0,1),tol=-1),3)",
        "let p(u,v)=(u,0,0);part a=surface(p,u=(0,1),v=(0,1),thickness=1)",
    ] {
        let bad = s.call("eval", json!({"code":code}));
        assert_eq!(bad["state_changed"], false, "{code}: {bad}");
        assert_eq!(bad["revision"], 1);
    }
    let budget=s.call("eval",json!({"code":"let p(t)=(t,sin(1000000*t));part a=sweep(circle(1),path(p,t=(0,1),tol=0.00001))"}));
    assert_eq!(budget["error"]["code"], "E_BUDGET", "{budget}");
    assert_eq!(
        s.call("inspect", json!({"lint":true}))["parts"],
        good["parts"]
    );
}

#[test]
fn capped_function_body_works_in_patterns_and_boolean_pipelines() {
    let mut e = engine();
    let code = "param radius=2;let boss(u,v)=(radius*cos(u),radius*sin(u),v)
    let tool=surface(boss,u=(0,360),v=(-1,5),cap=true,at=[(-6,0),(6,0)])
    part base=box(20,12,2,z0=0)|add(tool)|move(0,0,3)";
    let r = e.rebuild(code.into()).unwrap();
    verify(&r, "base");
    close(&r["parts"]["base"]["volume"], 480. + 32. * PI, 0.15);
    close(&r["parts"]["base"]["bbox"][0][2], 2., 1e-5);
}
#[test]
fn warped_single_sided_sheet_preserves_the_original_face() {
    let mut e = engine();
    let code = include_str!("../../../examples/function-saddle.iforge");
    let r = e.rebuild(code.into()).unwrap();
    verify(&r, "saddle");
    let faces = e
        .inspect(Some("saddle"), false, Some(&json!({"kind":"faces"})))
        .unwrap();
    let original = faces["faces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|face| {
            face["area"].as_f64().unwrap() > 800.
                && face["centroid"][2].as_f64().unwrap().abs() < 0.1
        })
        .unwrap();
    let q = e
        .inspect(
            Some("saddle"),
            false,
            Some(&json!({"kind":"thickness","face":original["id"],"point":[0,0,0]})),
        )
        .unwrap();
    assert_eq!(q["status"], "verified");
    close(&q["thickness"], 1.2, 1e-5);
    close(&q["exit_point"][2], 1.2, 1e-5);
    let reversed = e
        .rebuild(code.replace("wall = 1.2", "wall = -1.2"))
        .unwrap();
    assert!(r["parts"]["saddle"]["centroid"][2].as_f64().unwrap() > 0.);
    assert!(reversed["parts"]["saddle"]["centroid"][2].as_f64().unwrap() < 0.);
}
