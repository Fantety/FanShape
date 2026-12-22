use fanshape_core::{Engine, session::Session};
use fanshape_occt::OcctKernel;
use serde_json::{Value, json};
use std::f64::consts::PI;

fn engine() -> Engine<OcctKernel> {
    Engine::new(OcctKernel::new().unwrap())
}
fn close(actual: &Value, expected: f64) {
    let n = actual.as_f64().unwrap();
    assert!(
        (n - expected).abs() < expected.abs().max(1.) * 1e-7,
        "{n} vs {expected}"
    );
}
fn draft(code: &str) -> Value {
    Session::new(engine()).call(
        "inspect",
        json!({"query":{"kind":"sketch","name":"s","code":code}}),
    )
}
#[test]
fn nested_and_disjoint_material_requires_an_outer_id() {
    let src = "let s=sketch([pt(o,0,0),pt(p,20,0)],
    [scircle(b,o,5),scircle(island,o,2),scircle(rim,o,8),scircle(disc,p,4)],
    [fix(o,0,0),fix(p,20,0),radius(b,5),diameter(island,4),radius(rim,8),radius(disc,4)])";
    let r = draft(src);
    assert_eq!(r["closed"], true, "{r}");
    assert_eq!(r["ready"], false);
    let selection=Session::new(engine()).call("inspect",json!({"query":{"kind":"sketch","name":"chosen","code":format!("{src};let chosen=region(s,rim)")}}));
    assert_eq!(selection["ready"], true, "{selection}");
    assert_eq!(selection["selected"], "rim");
    assert_eq!(r["regions"][0]["depth"], 2);
    assert_eq!(r["regions"][1]["holes"], json!([["b"]]));
    let mut e = engine();
    for profile in ["s", "region(s,b)", "region(s,unknown)"] {
        assert_eq!(
            e.rebuild(format!("{src};part p=extrude({profile},2)"))
                .unwrap_err()
                .code,
            "E_SKETCH_REGION"
        );
    }
    let built=e.rebuild(format!("{src};part ring=extrude(region(s,rim),2);part core=extrude(region(s,island),3);part other=extrude(region(s,disc),4)")).unwrap();
    for (name, factor) in [("ring", 78.), ("core", 12.), ("other", 64.)] {
        close(&built["parts"][name]["volume"], PI * factor);
    }
    for x in [12, 11, 0] {
        let bad = src.replace("fix(p,20", &format!("fix(p,{x}"));
        assert_eq!(draft(&bad)["profile_error"]["code"], "E_SKETCH_REGION");
    }
    assert_eq!(
        e.inspect(None, true, None).unwrap()["parts"],
        built["parts"]
    );
}
#[test]
fn mechanical_relations_and_holes_ignore_orientation_and_order() {
    let src="let s=sketch(
    [pt(a,-10,-5),pt(b,10,-5),pt(c,9,5),pt(d,-10,5),pt(l,-5,0),pt(r,5,0),pt(i,0,-5),pt(j,0,5)],
    [scircle(left,l,2),segment(topedge,c,d),segment(side,d,a),segment(base,a,b),segment(end,b,c),scircle(right,r,2),segment(mirror,i,j,construction=true)],
    [fix(a,-10,-5),fix(b,10,-5),perpendicular(base,end),distance(b,c,10),parallel(base,topedge),equal_length(topedge,base),midpoint(i,base),midpoint(j,topedge),fix(l,-5,0),symmetric(l,r,mirror),diameter(left,4),equal_radius(left,right)])";
    let d = draft(src);
    assert_eq!(d["ready"], true, "{d}");
    close(&d["points"]["r"]["xy"][0], 5.);
    let mut e = engine();
    let out = e
        .rebuild(format!(
            "{src};part p=extrude(region(s,end),2);part cutout=box(30,20,5)|pocket(s,2)"
        ))
        .unwrap();
    let v = (200. - 8. * PI) * 2.;
    close(&out["parts"]["p"]["volume"], v);
    close(&out["parts"]["cutout"]["volume"], 3000. - v);
    let conflict = src.replace(
        "parallel(base,topedge)",
        "parallel(base,topedge),perpendicular(topedge,base)",
    );
    assert_eq!(draft(&conflict)["status"], "conflict");
}
#[test]
fn incidence_concentricity_and_directed_angles() {
    let src="let s=sketch([pt(o,0,0),pt(a,4,0),pt(b,0,4),pt(p,3,3),pt(q,2,0),pt(r,3,0),pt(i,0,0)],
    [scircle(bound,i,5),sarc(cap,a,b,o,construction=true),segment(base,o,a,construction=true),segment(ray,o,p,construction=true),segment(sub,q,r,construction=true)],
    [fix(o,0,0),fix(a,5,0),vertical(o,b),concentric(cap,bound),equal_radius(cap,bound),on_curve(p,cap),angle(base,ray,45),on_curve(q,base),dx(o,q,2),signed_distance(r,base,0),dx(o,r,4),collinear(base,sub)])";
    let d = draft(src);
    assert_eq!(d["ready"], true, "{d}");
    close(&d["points"]["p"]["xy"][1], 5. / 2_f64.sqrt());
    close(&d["curves"]["bound"]["radius"], 5.);
    for bad in [
        src.replace("dx(o,q,2)", "dx(o,q,8)"),
        src.replace("ray,45", "ray,-45"),
    ] {
        let d = draft(&bad);
        assert_eq!(d["profile_error"]["feature"], "on_curve", "{d}");
    }
}
#[test]
fn sweep_straight_and_tangent_elbow_keep_section_area() {
    let mut e = engine();
    let out = e
        .rebuild("part p=sweep(rect(4,2),path([(1,2,3),(1,12,3)]),xdir=(0,0,1))".into())
        .unwrap();
    close(&out["parts"]["p"]["volume"], 80.);
    close(&out["parts"]["p"]["size"][2], 4.);
    let src = include_str!("../../../examples/elbow.iforge");
    for bend in [10, 16] {
        let out = e
            .rebuild(src.replace("bend = 10", &format!("bend = {bend}")))
            .unwrap();
        close(
            &out["parts"]["elbow"]["volume"],
            5. * PI * (20. + bend as f64 * PI / 2.),
        );
    }
}
#[test]
fn loft_sections_in_named_and_inline_frames() {
    let mut e = engine();
    let src = include_str!("../../../examples/reducer.iforge");
    let out = e.rebuild(src.into()).unwrap();
    close(&out["parts"]["reducer"]["volume"], PI * 20. * 175. / 3.);
    let out=e.rebuild("let f=datum((0,0,8));part p=loft([section(rect(8,4)),section(rect(8,4),origin=(0,0,4)),section(rect(8,4),f)])".into()).unwrap();
    close(&out["parts"]["p"]["volume"], 256.);
}
#[test]
fn failed_sections_keep_revision() {
    let mut s = Session::new(engine());
    let good = s.call("eval", json!({"code":"part p=box(4,4,4)"}));
    for op in [
        "loft([section(circle(1))])",
        "loft([section(circle(1)),section(circle(2))])",
        "sweep(rect(2,1),path([(0,0),(3,0),(3,4)]))",
        "sweep(circle(2),path([(0,0),(3,0)]),xdir=(1,0,0))",
        "sweep(circle(1),path([(0,0),(0,0)]))",
        "sweep(rect(1,2),path([(0,0),arc((1,0),(2,0))]))",
    ] {
        let out = s.call("eval", json!({"code":format!("part bad={op}")}));
        assert_eq!(out["state_changed"], false, "{op}: {out}");
        assert_eq!(out["revision"], 1);
    }
    assert_eq!(
        s.call("inspect", json!({"lint":true}))["parts"],
        good["parts"]
    );
}

#[test]
fn face_filters_require_uniqueness_after_edits() {
    let mut s = Session::new(engine());
    let src = "param t=6;part p=box(20,18,t)|hole(d=4)";
    s.call("eval", json!({"code":src}));
    for t in [6, 12] {
        if t != 6 {
            s.call("eval", json!({"set":{"t":t}}));
        }
        for z in [-1, 1] {
            let f=s.call("inspect",json!({"query":{"kind":"faces","type":"plane","wires":2,"normal":[0,0,z],"unique":true}}));
            assert_eq!(f["count"], 1, "{f}");
            close(&f["faces"][0]["centroid"][2], (z * t) as f64 / 2.);
        }
    }
    for q in [
        json!({"kind":"faces","axis":"x","unique":true}),
        json!({"kind":"faces","type":"sphere","unique":true}),
        json!({"kind":"faces","normal":[0,0,0]}),
        json!({"kind":"faces","raduis":2}),
    ] {
        assert_eq!(
            s.call("inspect", json!({"query":q}))["state_changed"],
            false
        );
    }
}

#[test]
fn interference_distinguishes_clearance_contact_overlap_and_containment() {
    let mut e = engine();
    let design = "part a=box(10,10,10);part apart=box(4,4,4,at=(10,0,0));part touching=box(4,4,4,at=(7,0,0));part partial=box(4,4,4,at=(6,0,0));part inside=box(4,4,4);part near=box(4,4,4,at=(7.0000008,0,0));part sleeve=pipe(10,7,10);part pin=cyl(2,8)";
    let before = e.rebuild(design.into()).unwrap();
    for (a, b, state, gap, overlap) in [
        ("a", "apart", "separated", 3., 0.),
        ("a", "touching", "contact", 0., 0.),
        ("a", "partial", "penetrating", 0., 16.),
        ("a", "inside", "penetrating", 0., 64.),
        ("a", "near", "uncertain", 8e-7, 0.),
        ("sleeve", "pin", "separated", 5., 0.),
    ] {
        for (a, b) in [(a, b), (b, a)] {
            let result = e
                .inspect(
                    None,
                    false,
                    Some(&json!({"kind":"interference","a":a,"b":b})),
                )
                .unwrap();
            assert_eq!(result["state"], state, "{result}");
            close(&result["distance"], gap);
            close(&result["common_volume"], overlap);
        }
    }
    assert!(
        e.inspect(
            None,
            false,
            Some(&json!({"kind":"interference","a":"a","b":"a"}))
        )
        .is_err()
    );
    assert_eq!(
        e.inspect(None, true, None).unwrap()["parts"],
        before["parts"]
    );
}
#[test]
fn named_datum_and_hollow_revolution_agree_with_geometry() {
    let mut e = engine();
    let src = "let f=datum((10,2,0),u=(0,1,0),v=(0,0,1));let s=sketch([pt(o,0,0)],[scircle(c,o,2)],[fix(o,0,0),radius(c,2)],frame=f)";
    let d = draft(src);
    assert_eq!(d["space"], "definition");
    assert_eq!(d["points"]["o"]["definition"], json!([10., 2., 0.]));
    assert_eq!(d["points"]["o"]["world"], json!([10., 2., 0.]));
    let out=e.rebuild(format!("{src};part p=extrude(s,6);part l=loft([s,section(circle(2),origin=(16,2,0),u=(0,1,0),v=(0,0,1))],ruled=true)")).unwrap();
    for n in ["p", "l"] {
        close(&out["parts"][n]["volume"], 24. * PI);
        close(&out["parts"][n]["centroid"][0], 13.);
    }
    for invalid in ["extrude(s,6,axis=z)", "sweep(s,path([(0,0),(10,0)]))"] {
        assert!(e.rebuild(format!("{src};part p={invalid}")).is_err());
    }
    let hollow = "let s=sketch([pt(o,12,0)],[scircle(i,o,2),scircle(r,o,3)],[fix(o,12,0),radius(i,2),radius(r,3)])";
    let out = e
        .rebuild(format!("{hollow};part p=revolve(s,180)"))
        .unwrap();
    close(&out["parts"]["p"]["volume"], 60. * PI * PI);
    assert!(
        e.rebuild(format!(
            "{hollow};part p=loft([s,section(circle(2),origin=(0,0,5))])"
        ))
        .is_err()
    );
}
