use induforge_core::{Engine, session::Session};
use induforge_occt::OcctKernel;
use serde_json::{Value, json};
use std::f64::consts::PI;

const BRACKET: &str = include_str!("../../../examples/sketch-bracket.iforge");
const ORIGINAL: &str = include_str!("../../../examples/bracket.iforge");
fn engine() -> Engine<OcctKernel> {
    Engine::new(OcctKernel::new().unwrap())
}
fn close(value: &Value, want: f64) {
    let actual = value.as_f64().unwrap();
    assert!((actual - want).abs() < 1e-6, "{actual} vs {want}")
}
fn draft(source: &str, name: &str) -> Value {
    let mut session = Session::new(engine());
    let out = session.call(
        "inspect",
        json!({"query":{"kind":"sketch","name":name,"code":source}}),
    );
    assert_eq!(out["revision"], 0, "{out}");
    out
}
fn blank() -> String {
    BRACKET.split("  | mirror").next().unwrap().to_owned()
}
#[test]
fn solved_bracket_agrees_with_analytic_blank_and_explicit_features() {
    let mut e = engine();
    let blank = blank();
    for (height, volume) in [(50, 24960.), (55, 26160.)] {
        let raw = e
            .rebuild(blank.replace("height = 50", &format!("height = {height}")))
            .unwrap();
        close(&raw["parts"]["bracket"]["volume"], volume);
        let explicit = ORIGINAL.replace(",50)", &format!(",{height})"));
        let reference = e.rebuild(explicit).unwrap();
        let sections = |e: &Engine<OcctKernel>| {
            [
                json!({"kind":"section","axis":"x","offset":-28}),
                json!({"kind":"section","axis":"z","offset":3}),
            ]
            .map(|q| e.inspect(Some("bracket"), false, Some(&q)).unwrap())
        };
        let expected = sections(&e);
        let candidate = BRACKET
            .replace("height = 50", &format!("height = {height}"))
            .replace("pt(e,5,45)", "pt(e,-25,-2)");
        let solved = e.rebuild(candidate).unwrap();
        for (actual, section) in sections(&e).iter().zip(expected) {
            assert_eq!(actual["edges"], section["edges"]);
            close(&actual["length"], section["length"].as_f64().unwrap());
        }
        for field in ["volume", "area"] {
            close(
                &solved["parts"]["bracket"][field],
                reference["parts"]["bracket"][field].as_f64().unwrap(),
            )
        }
        for i in 0..3 {
            for key in ["size", "centroid"] {
                close(
                    &solved["parts"]["bracket"][key][i],
                    reference["parts"]["bracket"][key][i].as_f64().unwrap(),
                )
            }
        }
    }
    let d = draft(BRACKET, "outline");
    assert_eq!(d["rank"], 12);
    assert_eq!(d["dof"], 0);
    assert_eq!(d["closed"], true);
    close(&d["references"][0]["distance"], 6. * 2_f64.sqrt());
}
#[test]
fn underconstraint_redundancy_and_conflict_are_distinct() {
    let mut e = engine();
    let missing = blank().replace("dy(a,f,height),", "");
    let d = draft(&missing, "outline");
    assert_eq!(d["dof"], 1, "{d}");
    assert_eq!(d["movable"], json!(["e", "f"]));
    assert_eq!(e.rebuild(missing).unwrap_err().code, "E_SKETCH_DOF");
    let extra = blank().replace("reference(a,d)", "\n dy(a,f,50)");
    let d = draft(&extra, "outline");
    assert_eq!(d["dependent"], json!([12]));
    assert_eq!(d["redundant"], json!([12]));
    assert_eq!(d["status"], "fully_constrained");
    let accepted = e.rebuild(extra.clone()).unwrap();
    let conflict = extra.replace("dy(a,f,50)", "dy(a,f,55)");
    let d = draft(&conflict, "outline");
    assert_eq!(d["status"], "conflict");
    assert_eq!(d["redundant"], json!([]));
    assert_eq!(d["equations"][9]["conflict"], true);
    assert_eq!(d["equations"][12]["conflict"], true);
    let err = e.rebuild(conflict).unwrap_err();
    assert_eq!(err.code, "E_SKETCH_CONFLICT");
    assert_eq!(err.line, 12);
    assert_eq!(
        e.inspect(None, true, None).unwrap()["parts"],
        accepted["parts"]
    );
}
#[test]
fn nonlinear_slot_reorders_edges_and_preserves_arc_direction() {
    let src="let s=sketch([pt(a,-5,-2),pt(b,5,-2),pt(c,5,2),pt(d,-5,2),pt(l,-5,0),pt(r,5,0)],
        [segment(ab,a,b),segment(cd,c,d),sarc(leftcap,d,a,l),sarc(rightcap,c,b,r,clockwise=true),segment(axisline,l,r,construction=true)],
        [fix(l,-6,0),fix(r,6,0),vertical(a,l),vertical(d,l),vertical(b,r),vertical(c,r),radius(leftcap,3),radius(rightcap,3),tangent(ab,leftcap)])
        part p=extrude(s,4)";
    let d = draft(src, "s");
    assert_eq!(d["dof"], 0, "{d}");
    assert_eq!(d["closed"], true, "{d}");
    let built = engine().rebuild(src.into()).unwrap();
    close(&built["parts"]["p"]["volume"], 4. * (72. + 9. * PI));
}
#[test]
fn circles_line_tangency_and_direction() {
    let source="let s=sketch([pt(a,0,0),pt(b,4,1),pt(c,1,1)],
        [scircle(outer,a,4,construction=true),scircle(inner,b,1),segment(base,a,c,construction=true)],
        [fix(a,0,0),radius(outer,5),radius(inner,2),horizontal(a,b),tangent(outer,inner),direction(a,c,45),distance(a,c,10)])";
    let d = draft(source, "s");
    assert_eq!(d["status"], "fully_constrained", "{d}");
    close(&d["points"]["b"]["xy"][0], 7.);
    close(&d["points"]["c"]["xy"][1], 5. * 2_f64.sqrt());
    let internal = source.replace("tangent(outer,inner)", "tangent(outer,inner,internal=true)");
    let d = draft(&internal, "s");
    close(&d["points"]["b"]["xy"][0], 3.);
    let line = "let s=sketch([pt(a,0,0),pt(b,10,0),pt(o,3,2)],[segment(l,a,b,construction=true),scircle(c,o,1)], [fix(a,0,0),fix(b,10,0),dx(a,o,3),radius(c,4),tangent(l,c,side=right)])";
    close(&draft(line, "s")["points"]["o"]["xy"][1], -4.);
    let built = engine()
        .rebuild(format!("{line}\npart p=extrude(s,2)"))
        .unwrap();
    close(&built["parts"]["p"]["volume"], 32. * PI);
}
#[test]
fn rigid_frames_and_reused_profiles() {
    let base = "let s=sketch([pt(o,2,3)],[scircle(c,o,1)],[fix(o,2,3),radius(c,2)]";
    for (axes, expect) in [
        ("u=(0,0,2),v=(1,0,0)", [13., 22., 32.]),
        ("u=(0,1,0),v=(0,0,1)", [12., 22., 33.]),
        ("u=(1,0,0),v=(0,-1,0)", [12., 17., 28.]),
    ] {
        let src = format!("{base},origin=(10,20,30),{axes})\npart p=extrude(s,4)");
        let out = engine().rebuild(src).unwrap();
        for (i, val) in expect.iter().enumerate() {
            close(&out["parts"]["p"]["centroid"][i], *val)
        }
    }
    let mut e = engine();
    for case in ["u=(0,0,0)", "u=(0,1,0)", "v=(1,1,0)"] {
        assert!(
            e.rebuild(format!("{base},{case})\npart p=extrude(s,1)"))
                .is_err()
        )
    }
    let r = e
        .rebuild(format!("{base})\npart p=box(30,30,10)|pocket(s,3)"))
        .unwrap();
    close(&r["parts"]["p"]["volume"], 9000. - 12. * PI);
    let r = e
        .rebuild(format!(
            "{})\npart p=revolve(s)",
            base.replace("fix(o,2,3)", "fix(o,6,3)")
        ))
        .unwrap();
    close(&r["parts"]["p"]["volume"], 48. * PI * PI);
}
#[test]
fn strict_closed_loop_diagnostics_preserve_legacy_autoclose() {
    let mut e = engine();
    let src = "let s=sketch([pt(a,0,0),pt(b,5,0),pt(c,5,5),pt(d,0,5)], [segment(l1,a,b),segment(l2,b,c),segment(l3,c,d),segment(l4,d,a)], [fix(a,0,0),fix(b,5,0),fix(c,5,5),fix(d,0,5)])\npart p=extrude(s,2)";
    for bad in [
        src.replace(",segment(l4,d,a)", ""),
        src.replace("segment(l4,d,a)", "segment(l4,a,b)"),
        src.replace("fix(b,5,0)", "fix(b,0,0)"),
        src.replace("segment(l2,b,c)", "segment(l1,b,c)"),
        src.replace("segment(l2,b,c)", "segment(l2,b,unknown)"),
        src.replace("fix(b,5,0),fix(c,5,5)", "fix(b,5,5),fix(c,5,0)"),
    ] {
        assert!(e.rebuild(bad.clone()).is_err(), "{bad}");
        let r = draft(&bad, "s");
        assert!(r["closed"] != true, "{r}");
    }
    let out = e
        .rebuild("part p=extrude(profile([(0,0),(5,0),(5,5),(0,5)]),2)".into())
        .unwrap();
    close(&out["parts"]["p"]["volume"], 50.);
}
#[test]
fn reject_singular_seeds_invalid_dimensions_and_large_systems() {
    let s = "let s=sketch([pt(a,0,0),pt(b,0,0)],[],[distance(a,b,5)])";
    assert_eq!(draft(s, "s")["error"]["code"], "E_SKETCH_SINGULAR");
    assert_eq!(
        draft(&s.replace(",5)", ",-2)"), "s")["error"]["code"],
        "E_TYPE"
    );
    let pts = (0..65)
        .map(|n| format!("pt(p{n},0,1)"))
        .collect::<Vec<_>>()
        .join(",");
    assert_eq!(
        draft(&format!("let s=sketch([{pts}],[])"), "s")["error"]["code"],
        "E_BUDGET"
    );
}

#[test]
fn track_open_chains_shared_points_and_trimmed_tangency() {
    let src = "let s=sketch([pt(a,0,0),pt(b,10,0),pt(c,10,5),pt(d,0,5),pt(b2,12,0)],
        [segment(right,b2,c),segment(top,d,c),segment(bottom,a,b)],
        [fix(a,0,0),fix(b,10,0),coincident(b,b2),fix(c,10,5),fix(d,0,5)])";
    let r = draft(src, "s");
    assert_eq!(r["chains"].as_array().unwrap().len(), 1);
    assert_eq!(r["chains"][0]["closed"], false);
    assert_eq!(r["profile_error"]["code"], "E_SKETCH_OPEN");
    assert_eq!(r["ready"], false);
    let filled = src.replace("segment(top,d,c)", "segment(top,d,c),segment(left,a,d)");
    let r = draft(&filled, "s");
    assert_eq!(r["ready"], true, "{r}");
    let src = "let s=sketch([pt(a,0,0),pt(b,3,0),pt(c,5,1)], [segment(axisline,a,b,construction=true),scircle(d,c,1)], [fix(a,0,0),fix(b,3,0),dx(a,c,5),radius(d,1),tangent(axisline,d)])";
    let d = draft(src, "s");
    assert_eq!(d["ready"], false);
    assert_eq!(d["profile_error"]["feature"], "tangent");
    assert!(
        engine()
            .rebuild(format!("{src}\npart p=extrude(s,2)"))
            .is_err()
    );
}

#[test]
fn rank_loss_and_unresolved_nonlinear_system_are_not_proofs_of_conflict() {
    let src = "let s=sketch([pt(a,0,0),pt(b,10,0),pt(c,5,0)],[],[fix(a,0,0),fix(b,10,0),distance(a,c,5),distance(b,c,5)])";
    let d = draft(src, "s");
    assert_eq!(d["status"], "singular", "{d}");
    let impossible = src.replace("distance(b,c,5)", "distance(b,c,3)");
    let r = draft(&impossible, "s");
    assert_eq!(r["status"], "not_converged", "{r}");
    assert_eq!(r["diagnostic"]["code"], "E_SKETCH_CONVERGENCE");
    assert_eq!(r["conflict"], json!([]));
}

#[test]
fn scaled_and_mirrored_branches_rebuild_on_oblique_frames() {
    for scale in [0.01, 1., 1000.] {
        for sign in [-1., 1.] {
            let src=format!("param k={scale}\nlet s=sketch([pt(a,0,0),pt(b,2*k,{sign}*k)],
               [scircle(d,b,k)], [fix(a,0,0),distance(a,b,5*k),direction(a,b,{sign}*30),radius(d,k)],
               origin=(1,2,3),u=(1,1,0),v=(-1,1,2))\npart p=extrude(s,k)");
            let d = draft(&src, "s");
            assert_eq!(d["ready"], true, "{d}");
            close(&d["points"]["b"]["xy"][1], sign * 2.5 * scale);
            let out = engine().rebuild(src).unwrap();
            let normal = [1., -1., 1.];
            for (i, n) in normal.iter().enumerate() {
                let expected =
                    d["points"]["b"]["world"][i].as_f64().unwrap() + n * 0.5 * scale / 3f64.sqrt();
                close(&out["parts"]["p"]["centroid"][i], expected);
            }
            let ratio = out["parts"]["p"]["volume"].as_f64().unwrap() / (PI * scale.powi(3));
            assert!((ratio - 1.).abs() < 1e-6);
        }
    }
}
