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
fn directed_arc_length_solves_minor_major_and_seam_crossing_sectors() {
    for cw in [false, true] {
        let sign = if cw { -1. } else { 1. };
        for (start, sweep, seed, r) in [
            (170., 35., 50., 7.),
            (-173., 180., 159., 13.),
            (18., 270., 90., 9.),
            (10., 65., 280., 15.),
            (42., 345., 325., 2.),
            (-36., 2., 20., 40.),
        ] {
            let src = format!("param r={r}; param start={start}; param guess=start+{sign}*{seed};
                let s=sketch([pt(o,0,0),pt(a,r*cos(start),r*sin(start)),pt(b,r*cos(guess),r*sin(guess))],
                [segment(end,b,o),sarc(edge,a,b,o,clockwise={cw}),segment(begin,o,a)],
                [fix(o,0,0),direction(o,a,start),radius(edge,r),arc_length(edge,r*pi*{sweep}/180)],
                u=(1,1,0),v=(1,-1,2));part p=extrude(s,3)");
            let d = draft(&src, "s");
            assert_eq!(d["ready"], true, "{src}: {d}");
            let arc = &d["curves"]["edge"];
            assert_eq!(arc["clockwise"], cw);
            close(&arc["sweep_deg"], sweep);
            let length = r * PI * sweep / 180.;
            close(&arc["length"], length);
            let eq = d["equations"]
                .as_array()
                .unwrap()
                .iter()
                .find(|e| e["constraint"] == "arc_length(edge)")
                .unwrap();
            assert_eq!(eq["unit"], "mm");
            close(&eq["target"], length);
            let angle = (start + sign * sweep) * PI / 180.;
            close(&d["points"]["b"]["xy"][0], r * angle.cos());
            close(&d["points"]["b"]["xy"][1], r * angle.sin());
            let built = engine().rebuild(src).unwrap();
            close(&built["parts"]["p"]["volume"], 1.5 * r * length);
        }
    }
}

#[test]
fn arc_length_can_drive_radius_and_invalid_arcs_do_not_commit() {
    let src = "let s=sketch([pt(o,0,0),pt(a,4,0),pt(b,0,4)],
        [sarc(edge,a,b,o),segment(chord,b,a)],
        [fix(o,0,0),direction(o,a,0),direction(o,b,90),arc_length(edge,5*pi)])";
    let d = draft(src, "s");
    assert_eq!(d["ready"], true, "{d}");
    close(&d["curves"]["edge"]["radius"], 10.);
    let mut s = Session::new(engine());
    let initial = s.call("eval", json!({"code":format!("{src};part p=extrude(s,2)")}));
    assert_eq!(initial["revision"], 1, "{initial}");
    for (from, to, code) in [
        ("5*pi", "0", "E_TYPE"),
        ("5*pi", "-3", "E_TYPE"),
        ("arc_length(edge", "arc_length(chord", "E_SKETCH"),
        ("arc_length(edge", "arc_length(missing", "E_SKETCH"),
        ("pt(b,0,4)", "pt(b,4,0)", "E_SKETCH_DEGENERATE"),
        ("5*pi)", "5*pi),arc_length(edge,15)", "E_SKETCH_CONFLICT"),
    ] {
        let bad = s.call(
            "eval",
            json!({"code":format!("{};part p=extrude(s,2)",src.replace(from,to))}),
        );
        assert_eq!(bad["error"]["code"], code, "{bad}");
        assert_eq!(bad["state_changed"], false);
    }
    assert_eq!(s.call("inspect", json!({}))["parts"], initial["parts"]);
}

#[test]
fn only_a_proven_radius_limits_arc_length() {
    for size in [
        "radius(edge,4)",
        "diameter(edge,8)",
        "distance(o,b,4)",
        "fix(o,0,0),fix(a,4,0)",
        "rigid([a,o,b])",
    ] {
        let src = format!(
            "let s=sketch([pt(o,0,0),pt(a,4,0),pt(b,0,4)],
            [sarc(edge,a,b,o),segment(chord,b,a)],
            [arc_length(edge,8*pi),{size}])"
        );
        let d = draft(&src, "s");
        assert_eq!(d["status"], "conflict", "{size}: {d}");
        assert!(
            d["diagnostic"]["reason"]
                .as_str()
                .unwrap()
                .contains("circumference")
        );
    }
    let free = "let s=sketch([pt(o,0,0),pt(a,1,0),pt(b,0,1)],
        [sarc(edge,a,b,o),segment(chord,b,a)],
        [fix(o,0,0),direction(o,a,0),direction(o,b,90),arc_length(edge,8*pi)])";
    let d = draft(free, "s");
    assert_eq!(d["ready"], true, "{d}");
    close(&d["curves"]["edge"]["radius"], 16.);
}

#[test]
fn rigid_groups_preserve_handedness_and_leave_only_pose_free() {
    // The local ID b is not the global parameter b. Shared endpoints are
    // counted once even when referred to both directly and through curves.
    let src = "param b=99; let s=sketch([pt(a,0,0),pt(b,8,0),pt(c,2,3),pt(d,2,0)],
        [segment(ab,a,b),segment(bc,b,c),segment(ca,c,a),scircle(guide,d,1,construction=true)],
        [rigid([ab,c,ca,guide])])";
    let free = draft(src, "s");
    assert_eq!(free["status"], "underconstrained", "{free}");
    assert_eq!(free["dof"], 3);
    assert_eq!(free["movable"], json!(["a", "b", "c", "d"]));
    assert_eq!(free["rigid_groups"][0]["equation_count"], 6);
    assert_eq!(
        free["rigid_groups"][0]["members"],
        json!(["ab", "c", "ca", "guide"])
    );
    let pinned = src.replace("guide])", "guide]),fix(a,7,-3)");
    assert_eq!(draft(&pinned, "s")["dof"], 1);
    for relation in ["parallel(ab,bc)", "radius(guide,2)", "equal_length(bc,ca)"] {
        let incompatible = src.replace("guide])", &format!("guide]),{relation}"));
        assert_eq!(draft(&incompatible, "s")["status"], "conflict");
    }
    for angle in [0_f64, 48., -87., 165., 270.] {
        let posed = pinned.replace(
            "fix(a,7,-3)",
            &format!("fix(a,7,-3),direction(a,b,{angle})"),
        );
        let d = draft(&posed, "s");
        assert_eq!(d["ready"], true, "{angle}: {d}");
        let (sin, cos) = angle.to_radians().sin_cos();
        for (id, x, y) in [("b", 8., 0.), ("c", 2., 3.), ("d", 2., 0.)] {
            close(&d["points"][id]["xy"][0], 7. + x * cos - y * sin);
            close(&d["points"][id]["xy"][1], -3. + x * sin + y * cos);
        }
        close(&d["curves"]["guide"]["radius"], 1.);
        let solid = engine()
            .rebuild(format!("{posed};part p=extrude(s,4)"))
            .unwrap();
        close(&solid["parts"]["p"]["volume"], 48.);
    }
}

#[test]
fn rigid_arcs_overlapping_groups_and_degeneracy() {
    let src = "let s=sketch([pt(a,4,0),pt(o,0,0),pt(b,0,4)],
        [sarc(edge,a,b,o,clockwise=true),segment(chord,b,a)],[rigid([edge])])";
    let free = draft(src, "s");
    assert_eq!(free["dof"], 3, "{free}");
    assert_eq!(free["status"], "underconstrained", "{free}");
    let posed = src.replace(
        "[edge])",
        "[edge]),fix(o,1,3),direction(o,a,71),arc_length(edge,6*pi)",
    );
    let d = draft(&posed, "s");
    assert_eq!(d["ready"], true, "{d}");
    close(&d["curves"]["edge"]["sweep_deg"], 270.);
    for constraint in ["distance(a,o,5)", "arc_length(edge,2*pi)", "radius(edge,5)"] {
        let bad = draft(
            &src.replace("[edge])", &format!("[edge]),{constraint}")),
            "s",
        );
        assert_eq!(bad["status"], "conflict", "{bad}");
        assert_eq!(bad["diagnostic"]["code"], "E_SKETCH_CONFLICT");
    }
    let line = "let s=sketch([pt(a,0,0),pt(b,5,0),pt(c,10,0),pt(d,5,0)],[],[rigid([a,b,c,d])])";
    assert_eq!(draft(line, "s")["dof"], 3);
    let hinge = line.replace("rigid([a,b,c,d])", "rigid([a,b,d]),rigid([b,c])");
    assert_eq!(draft(&hinge, "s")["dof"], 4);
    for (members, code) in [
        ("b,d", "E_SKETCH_DEGENERATE"),
        ("a", "E_SKETCH_DEGENERATE"),
        ("a,a,b", "E_SKETCH"),
        ("a,missing", "E_SKETCH"),
    ] {
        assert_eq!(
            draft(&line.replace("a,b,c,d", members), "s")["error"]["code"],
            code
        );
    }
    let many = vec!["rigid([a,b,c,d])"; 52].join(",");
    assert_eq!(
        draft(&line.replace("rigid([a,b,c,d])", &many), "s")["error"]["code"],
        "E_BUDGET"
    );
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

const COVER: &str = include_str!("../../../examples/projected-cover.iforge");
#[test]
fn projected_cover_follows_both_sketch_and_semantic_solid_edge() {
    let mut e = engine();
    let init = e.rebuild(COVER.into()).unwrap();
    assert_eq!(init["sketch_solve"]["cover"]["reused_components"], 0);
    for (pitch, port) in [(46, 12), (46, 15), (38, 16)] {
        let code = COVER
            .replace("pitch = 44", &format!("pitch = {pitch}"))
            .replace("outlet = 12", &format!("outlet = {port}"));
        let r = e.rebuild(code.clone()).unwrap();
        let stats = &r["sketch_solve"]["cover"];
        assert!(
            stats["solved_components"].as_u64().unwrap() > 0
                && stats["reused_components"].as_u64().unwrap() > 0,
            "{stats}"
        );
        let cold = engine().rebuild(code.clone()).unwrap();
        assert_eq!(r["parts"], cold["parts"]);
        let d = draft(&code, "profile");
        assert_eq!(d["ready"], true, "{d}");
        close(&d["points"]["a"]["xy"][0], -(pitch as f64) * 0.5);
        close(&d["points"]["b"]["xy"][0], pitch as f64 * 0.5);
        close(&d["curves"]["flow"]["radius"], port as f64 * 0.5);
        assert_eq!(d["curves"]["port"]["projected"], true);
        assert_eq!(d["points"]["rail_a"]["free"], json!([false, false]));
        assert_eq!(d["chains"].as_array().unwrap().len(), 4);
    }
    // Selection is repeated against the source, not against persistent edge IDs.
    let bad = COVER.replace("from=port,z=0", "from=port");
    assert_eq!(e.rebuild(bad).unwrap_err().code, "E_SELECTION");
    let moved = COVER.replace("gap = 8", "gap = 18");
    let r = e.rebuild(moved).unwrap();
    assert_eq!(r["sketch_solve"]["cover"]["solved_components"], 0);
    assert_eq!(r["sketch_solve"]["cover"]["iterations"], 0);
    close(&r["parts"]["cover"]["bbox"][0][2], 18.);
}

#[test]
fn mirrored_boundary_keeps_shared_points_and_inverts_sweep_without_adding_material() {
    let src = "let s=sketch([pt(o,0,0),pt(a,5,0),pt(b,0,5)],
        [sarc(r,a,b,o,clockwise=true),segment(chord,b,a),scircle(aux,o,1,construction=true)],
        [fix(o,0,0),fix(a,5,0),fix(b,0,5),radius(aux,1)],origin=(4,8,1),u=(0,1,0),v=(0,0,1));
        let t=sketch([pt(p,1,1)],[scircle(body,p,2)],
        [coincident(p,anchor),equal_radius(body,ref)],origin=(6,0,0),u=(0,0,1),v=(0,1,0),
        references=[project_boundary(q,s,chord),project(anchor,s,o),project(ref,s,aux)]);
        part disk=extrude(t,3)";
    let d = draft(src, "t");
    assert_eq!(d["ready"], true, "{d}");
    assert_eq!(d["curves"]["q_r"]["clockwise"], false);
    close(&d["curves"]["q_r"]["sweep_deg"], 270.);
    assert_eq!(d["points"]["q_a"]["xy"], json!([1., 13.]));
    assert_eq!(d["points"]["q_b"]["xy"], json!([6., 8.]));
    assert_eq!(d["points"]["q_o"]["world"], json!([6., 8., 1.]));
    assert_eq!(d["points"].as_object().unwrap().len(), 6);
    assert_eq!(d["curves"]["q_chord"]["construction"], true);
    assert_eq!(d["chains"].as_array().unwrap().len(), 1);
    let r = engine().rebuild(src.into()).unwrap();
    close(&r["parts"]["disk"]["volume"], 3. * PI);
    close(&r["parts"]["disk"]["centroid"][0], 4.5);
    close(&r["parts"]["disk"]["centroid"][1], 8.);
}
#[test]
fn projection_rejects_cycles_edge_on_circles_collapsed_and_driven_references() {
    let base =
        "let a=sketch([pt(o,1,2),pt(e,1,7)],[scircle(r,o,4),segment(l,o,e,construction=true)],
       [fix(o,1,2),fix(e,1,7),radius(r,4)]);
       let s=sketch([pt(p,1,1)],[scircle(c,p,2)],[coincident(p,k),radius(c,2)],
       references=[project(k,a,o),project(t,a,r)]);part p=extrude(s,2)";
    let mut e = engine();
    e.rebuild(base.into()).unwrap();
    for (find, replace, code) in [
        ("project(k,a,o)", "project(k,s,p)", "E_DEPENDENCY"),
        (
            "project(k,a,o)",
            "project_edge(k,p,edges(type=line))",
            "E_DEPENDENCY",
        ),
        ("project(t,a,r)", "project(t,a,missing)", "E_SKETCH"),
        ("project(t,a,r)", "project(p,a,r)", "E_SKETCH"),
        (
            "references=",
            "v=(0,0,1), references=",
            "E_SKETCH_DEGENERATE",
        ),
        (
            "project(t,a,r)]",
            "project(t,a,l)],v=(0,0,1)",
            "E_SKETCH_DEGENERATE",
        ),
        ("radius(c,2)", "radius(c,2),fix(k,1,2)", "E_SKETCH"),
        ("radius(c,2)", "radius(c,2),rigid([p,k])", "E_SKETCH"),
        ("radius(c,2)", "radius(c,2),diameter(t,8)", "E_SKETCH"),
        ("radius(r,4)", "reference(o,e)", "E_SKETCH_DOF"),
    ] {
        let failed = e.rebuild(base.replace(find, replace)).unwrap_err();
        assert_eq!(failed.code, code, "{replace}: {failed:?}");
    }
    let d = draft(&base.replace("radius(c,2)", "radius(c,2),fix(p,15,0)"), "s");
    assert_eq!(d["status"], "conflict", "{d}");
    assert_eq!(d["points"]["k"]["xy"], json!([1., 2.]));
    assert_eq!(e.rebuild(base.into()).unwrap()["rebuilt"], json!([]));
}
#[test]
fn solid_segment_and_sketch_point_project_onto_an_oblique_datum() {
    let code = "let blank=box(16,12,6);let s=sketch([pt(c,2,3)],[scircle(d,c,1)],
       [midpoint(c,topline),radius(d,2)],u=(1,0,1),v=(0,1,0),
       references=[project_edge(topline,blank,edges(type=line,y=6,z=3))]);part p=extrude(s,1)";
    let d = draft(code, "s");
    assert_eq!(d["ready"], true, "{d}");
    close(&d["points"]["topline_a"]["xy"][0], -5. / 2f64.sqrt());
    close(&d["points"]["topline_b"]["xy"][0], 11. / 2f64.sqrt());
    close(&d["points"]["c"]["xy"][0], 3. / 2f64.sqrt());
    close(&d["points"]["c"]["xy"][1], 6.);
    let r = engine().rebuild(code.into()).unwrap();
    close(&r["parts"]["p"]["volume"], 4. * PI);
}
#[test]
fn component_keys_cover_branch_seeds_and_equations_and_do_not_commit_failed_candidates() {
    let src = "param branch=3;param span=5;param h=2;
      let s=sketch([pt(o,0,0),pt(a,4,branch)],[scircle(rim,a,2)],
        [fix(o,0,0),dx(o,a,4),distance(o,a,span),radius(rim,2)]);part p=extrude(s,h)";
    let mut e = engine();
    e.rebuild(src.into()).unwrap();
    // Solver succeeds but the subsequent feature fails. Its component must not be published.
    let edit = src.replace("span=5", "span=7");
    assert!(e.rebuild(edit.replace("h=2", "h=0")).is_err());
    for code in [
        edit.clone(),
        edit.replace("branch=3", "branch=-3"),
        edit.replace("dx(o,a,4)", "dy(o,a,4)"),
    ] {
        let warm = e.rebuild(code.clone()).unwrap();
        let cold = engine().rebuild(code).unwrap();
        assert_eq!(warm["parts"], cold["parts"]);
        let stats = &warm["sketch_solve"]["p"];
        assert_eq!(stats["solved_components"], 1, "{warm}");
        assert_eq!(stats["reused_components"], 1, "{warm}");
    }
}

#[test]
fn exact_ellipses_use_semi_axes_and_rotate_in_the_sketch_plane() {
    for (a, b, angle) in [
        (15., 6., 30_f64),
        (12., 12., -25.),
        (30., 1., 147.),
        (10., 9.99999, 450.),
    ] {
        let code = format!("part p=extrude(ellipse({a},{b},{angle}),4)");
        let r = engine().rebuild(code).unwrap();
        let p = &r["parts"]["p"];
        let (s, c) = angle.to_radians().sin_cos();
        close(&p["volume"], 4. * PI * a * b);
        close(&p["size"][0], 2. * (a * c).hypot(b * s));
        close(&p["size"][1], 2. * (a * s).hypot(b * c));
    }
    for args in ["1,2", "0,0", "8,-1"] {
        assert!(
            engine()
                .rebuild(format!("part p=extrude(ellipse({args}),2)"))
                .is_err()
        );
    }
}

#[test]
fn elliptic_arcs_use_eccentric_anomaly_and_reversible_directed_trims() {
    for (start, end) in [(0., 90.), (315., 35.), (148., -119.)] {
        for cw in [false, true] {
            let arc = format!("selliptic_arc(e,a,b,o,t,5,clockwise={cw})");
            for curves in [
                format!("{arc},segment(chord,b,a)"),
                format!("segment(chord,a,b),{arc}"),
            ] {
                let code = format!("param i={start};param j={end};
                    let s=sketch([pt(o,0,0),pt(t,10,0),pt(a,10*cos(i),5*sin(i)),pt(b,10*cos(j),5*sin(j))],
                    [{curves}],[fix(o,0,0),fix(t,10,0),minor_radius(e,5),
                    fix(a,10*cos(i),5*sin(i)),fix(b,10*cos(j),5*sin(j))],
                    u=(1,1,0),v=(1,-1,2));part p=extrude(s,3)");
                let d = draft(&code, "s");
                assert_eq!(d["ready"], true, "{code}: {d}");
                let e = &d["curves"]["e"];
                assert_eq!(e["kind"], "elliptic_arc");
                assert_eq!(e["clockwise"], cw);
                let sweep = ((end - start) * if cw { -1_f64 } else { 1. }).rem_euclid(360.);
                close(&e["start_param_deg"], start);
                close(&e["sweep_param_deg"], sweep);
                let theta = sweep.to_radians();
                let volume = 75. * (theta - theta.sin());
                close(
                    &engine().rebuild(code).unwrap()["parts"]["p"]["volume"],
                    volume,
                );
            }
        }
    }
}

#[test]
fn elliptic_arc_constraints_check_real_trimmed_contact_not_the_center_foot() {
    // (6,4) is on x²/100 + y²/25 = 1. The short tangent segment
    // 3x+8y=50 contains the contact but not the foot from (0,0).
    let code =
        "let s=sketch([pt(o,0,0),pt(t,10,0),pt(b,0,5),pt(i,5.2,4.3),pt(j,6.8,3.7),pt(p,6,3)],
        [selliptic_arc(e,t,b,o,t,4),segment(chord,b,t),segment(l,i,j,construction=true)],
        [fix(o,0,0),fix(t,10,0),vertical(o,b),fix(i,5.2,4.3),fix(j,6.8,3.7),
         tangent(l,e,side=right),dx(o,p,6),on_curve(p,e)]);part plate=extrude(s,2)";
    let d = draft(code, "s");
    assert_eq!(d["ready"], true, "{d}");
    close(&d["curves"]["e"]["minor_radius"], 5.);
    close(&d["points"]["p"]["xy"][1], 4.);
    close(&d["points"]["b"]["xy"][1], 5.);
    let reversed = code
        .replace("segment(l,i,j", "segment(l,j,i")
        .replace("side=right", "side=left");
    assert_eq!(draft(&reversed, "s")["ready"], true);
    for (bad, feature) in [
        (code.replace("6.8,3.7", "5.6,4.15"), "tangent"),
        (code.replace("pt(p,6,3)", "pt(p,6,-3)"), "on_curve"),
        (
            code.replace("o,t,4)", "o,t,4,clockwise=true)")
                .replace("pt(p,6,3)", "pt(p,6,-3)"),
            "tangent",
        ),
    ] {
        let d = draft(&bad, "s");
        assert_eq!(d["profile_error"]["feature"], feature, "{bad}: {d}");
    }
}

#[test]
fn elliptical_rigid_groups_and_axis_dimensions_have_consistent_dof() {
    let src =
        "let s=sketch([pt(o,0,0),pt(t,12,0)],[sellipse(e,o,t,5)],[rigid([e])]);part p=extrude(s,2)";
    assert_eq!(draft(src, "s")["dof"], 3);
    let fixed = src.replace("rigid([e])", "rigid([e]),fix(o,2,3),direction(o,t,37)");
    let d = draft(&fixed, "s");
    assert_eq!(d["ready"], true, "{d}");
    close(&d["curves"]["e"]["angle_deg"], 37.);
    close(
        &engine().rebuild(fixed).unwrap()["parts"]["p"]["volume"],
        120. * PI,
    );
    let free = src.replace("rigid([e])", "fix(o,0,0),fix(t,12,0)");
    assert_eq!(draft(&free, "s")["movable"], json!(["e"]));
    let mut e = engine();
    for (code, expected) in [
        (
            src.replace("rigid([e])", "rigid([e]),minor_radius(e,6)"),
            "E_SKETCH_CONFLICT",
        ),
        (
            src.replace("pt(t,12,0)", "pt(t,0,0)"),
            "E_SKETCH_DEGENERATE",
        ),
        (
            src.replace("sellipse(e,o,t,5)", "selliptic_arc(e,t,t,o,t,5)"),
            "E_SKETCH_DEGENERATE",
        ),
        (
            free.replace("fix(t,12,0)", "fix(t,12,0),minor_radius(e,13)"),
            "E_SKETCH_DEGENERATE",
        ),
        (src.replace("rigid([e])", "radius(e,2)"), "E_SKETCH"),
        (src.replace("rigid([e])", "arc_length(e,2)"), "E_SKETCH"),
    ] {
        let err = e.rebuild(code.clone()).unwrap_err();
        assert_eq!(err.code, expected, "{code}: {err:?}");
    }
}

#[test]
fn oblique_boundary_maps_arcs_to_ellipses_and_preserves_shared_endpoints() {
    let src = "let s=sketch([pt(o,0,0),pt(a,8,0),pt(b,0,8)],
        [sarc(r,a,b,o,clockwise=true),segment(chord,b,a)],
        [fix(o,0,0),fix(a,8,0),fix(b,0,8)]);
        let t=sketch([pt(p,1,2),pt(q,7,0)],[sellipse(body,p,q,4)],
        [concentric(body,f_r),equal_axes(body,f_r),coincident(q,f_r_axis)],
        v=(0,-3,4),references=[project_boundary(f,s,chord)]);part p=extrude(t,3)";
    let d = draft(src, "t");
    assert_eq!(d["ready"], true, "{d}");
    let e = &d["curves"]["f_r"];
    assert_eq!(e["kind"], "elliptic_arc");
    assert_eq!(e["clockwise"], false);
    assert_eq!(e["projected"], true);
    close(&e["sweep_param_deg"], 270.);
    close(&e["major_radius"], 8.);
    close(&e["minor_radius"], 4.8);
    close(&d["points"]["f_b"]["xy"][1], -4.8);
    assert_eq!(d["points"]["f_r_axis"]["xy"], d["points"]["f_a"]["xy"]);
    assert_eq!(d["points"].as_object().unwrap().len(), 6);
    let mut kernel = engine();
    close(
        &kernel.rebuild(src.into()).unwrap()["parts"]["p"]["volume"],
        8. * 4.8 * 3. * PI,
    );
    for drive in [
        "minor_radius(f_r,1)",
        "major_radius(f_r,2)",
        "fix(f_r_axis,1,2)",
    ] {
        let bad = src.replace("equal_axes(body,f_r)", drive);
        assert_eq!(kernel.rebuild(bad).unwrap_err().code, "E_SKETCH");
    }
}

#[test]
fn oblique_ellipse_projection_recomputes_axes_and_maps_trimmed_ends() {
    let src="let s=sketch([pt(o,0,0),pt(a,8,6),pt(b,-3,4)],
        [selliptic_arc(r,a,b,o,a,5),segment(chord,b,a)],
        [fix(o,0,0),fix(a,8,6),fix(b,-3,4),minor_radius(r,5)]);
        let t=sketch([pt(p,1,2)],[scircle(body,p,2)],
        [fix(p,0,0),radius(body,2)],v=(0,3,4),references=[project(f,s,r),project_boundary(g,s,r)]);part p=extrude(t,3)";
    for v in ["0,3,4", "0,-3,4", "0,-1,0"] {
        let code = src.replace("0,3,4", v);
        let d = draft(&code, "t");
        assert_eq!(d["ready"], true, "{d}");
        let e = &d["curves"]["f"];
        assert_eq!(e, &d["curves"]["g_r"]);
        let k = match v {
            "0,3,4" => 0.6,
            "0,-3,4" => -0.6,
            _ => -1_f64,
        };
        assert_eq!(e["clockwise"], k < 0.);
        close(&e["sweep_param_deg"], 90.);
        let a = e["major_radius"].as_f64().unwrap();
        let b = e["minor_radius"].as_f64().unwrap();
        assert!((a * b - 50. * k.abs()).abs() < 1e-6 && a >= b);
        let (s, c) = e["angle_deg"].as_f64().unwrap().to_radians().sin_cos();
        for (key, x, y) in [("start", 8., 6. * k), ("end", -3., 4. * k)] {
            close(&e[key][0], x);
            close(&e[key][1], y);
            let r = ((x * c + y * s) / a).hypot((y * c - x * s) / b);
            assert!((r - 1.).abs() < 1e-8);
        }
        assert_eq!(e["axis_point"], d["points"]["f_axis"]["xy"]);
        assert_eq!(e["start"], d["points"]["g_a"]["xy"]);
        if k.abs() < 1. {
            assert_ne!(e["axis_point"], e["start"]);
        }
    }
    let edge_on = src.replace("0,3,4", "0,0,1");
    assert_eq!(
        engine().rebuild(edge_on).unwrap_err().code,
        "E_SKETCH_DEGENERATE"
    );
}

#[test]
fn projected_aperture_crosses_circular_limit_and_matches_cold_rebuilds() {
    let src = include_str!("../../../examples/elliptic-aperture.iforge");
    let mut warm = engine();
    for tilt in [48., 0., -30., 120., 75., 0.] {
        let code = src.replace("tilt = 48", &format!("tilt = {tilt}"));
        let d = draft(&code, "outline");
        assert_eq!(d["ready"], true, "{d}");
        let w = &d["curves"]["window"];
        close(&w["major_radius"], 14.);
        let b = 14. * (tilt * PI / 180.).cos().abs();
        close(&w["minor_radius"], b);
        assert_eq!(
            d["curves"]["ref"]["kind"],
            if tilt == 0. { "circle" } else { "ellipse" }
        );
        let r = warm.rebuild(code.clone()).unwrap();
        let cold = engine().rebuild(code).unwrap();
        assert_eq!(r["parts"], cold["parts"]);
        close(
            &r["parts"]["plate"]["volume"],
            5. * PI * (42. * 26. - 14. * b - 25.),
        );
    }
}

#[test]
fn semantic_elliptic_edge_reselection_tracks_rotated_solid_and_trims() {
    let src="let blank=extrude(ellipse(12,6,37),4);
        let t=sketch([pt(o,0,0),pt(tip,10,7)],[sellipse(r,o,tip,5)],
        [concentric(r,ref),coincident(tip,ref_axis),equal_axes(r,ref)],
        references=[project_edge(ref,blank,edges(type=ellipse,major_radius=12,minor_radius<7,z=4))]);
        part p=extrude(t,2)";
    let mut k = engine();
    let d = draft(src, "t");
    assert_eq!(d["ready"], true, "{d}");
    close(&d["curves"]["r"]["angle_deg"], 37.);
    close(
        &k.rebuild(src.into()).unwrap()["parts"]["p"]["volume"],
        144. * PI,
    );
    for bad in [
        src.replace("minor_radius<7", "minor_radius<5"),
        src.replace(",z=4", ""),
    ] {
        assert_eq!(k.rebuild(bad).unwrap_err().code, "E_SELECTION");
    }
    let lug = include_str!("../../../examples/elliptic-lug.iforge");
    for (rise, width) in [(18., 28.), (14., 34.)] {
        let src = lug
            .replace("rise = 18", &format!("rise = {rise}"))
            .replace("half_width = 28", &format!("half_width = {width}"));
        let r = k.rebuild(src.clone()).unwrap();
        let volume = 7. * (2. * width * 16. + PI * (width * rise / 2. - 49. - 12.5));
        close(&r["parts"]["bracket"]["volume"], volume);
        let source=format!("{src}\nlet t=sketch([pt(p,0,0)],[scircle(c,p,2)],
            [fix(p,0,0),radius(c,2)],v=(0,-3,4),references=[project_edge(ref,bracket,edges(type=ellipse,z=7))])");
        let d = draft(&source, "t");
        assert_eq!(d["ready"], true, "{d}");
        let e = &d["curves"]["ref"];
        assert_eq!(e["kind"], "elliptic_arc");
        assert_eq!(e["clockwise"], true);
        close(&e["major_radius"], width);
        close(&e["minor_radius"], 0.6 * rise);
        close(&e["sweep_param_deg"], 180.);
        close(&e["center"][1], 5.6);
    }
}

#[test]
fn trimmed_solid_circle_projects_as_an_arc_not_a_full_loop() {
    let src = "let s=sketch([pt(o,0,0),pt(a,8,0),pt(b,0,8)],
        [sarc(r,a,b,o,clockwise=true),segment(chord,b,a)],
        [fix(o,0,0),fix(a,8,0),fix(b,0,8)]);
        let source=extrude(s,2);
        let t=sketch([pt(p,0,0)],[scircle(c,p,2)],[fix(p,0,0),radius(c,2)],
          references=[project_edge(ref,source,edges(type=circle,z=2))]);part p=extrude(t,1)";
    let d = draft(src, "t");
    assert_eq!(d["ready"], true, "{d}");
    let arc = &d["curves"]["ref"];
    assert_eq!(arc["kind"], "arc");
    close(&arc["sweep_deg"], 270.);
    let d = draft(&src.replace("references=", "v=(0,-3,4),references="), "t");
    assert_eq!(d["ready"], true, "{d}");
    let ellipse = &d["curves"]["ref"];
    assert_eq!(ellipse["kind"], "elliptic_arc");
    assert_ne!(arc["clockwise"], ellipse["clockwise"]);
    close(&ellipse["minor_radius"], 4.8);
    close(&ellipse["sweep_param_deg"], 270.);
}

#[test]
fn circular_and_elliptic_arcs_share_a_contour_and_an_elliptic_cut() {
    let code = "let s=sketch([pt(o,0,0),pt(a,20,0),pt(b,-20,0)],
        [sarc(lower,b,a,o),selliptic_arc(upper,a,b,o,a,10)],
        [fix(o,0,0),fix(a,20,0),fix(b,-20,0),minor_radius(upper,10)]);
        part p=extrude(s,4)|pocket(ellipse(8,3,23),depth=2)";
    let r = engine().rebuild(code.into()).unwrap();
    close(&r["parts"]["p"]["volume"], PI * (4. * 300. - 2. * 24.));
    close(&r["parts"]["p"]["size"][1], 30.);
}
