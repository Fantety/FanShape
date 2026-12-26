//! Exercise bound datum values without adding a ForgeScript binding rule.
use super::*;
use crate::{BuildReport, Candidate, Engine, Timer, acceptance, assets};
use fanshape_occt::OcctKernel;
use std::{f64::consts::PI, rc::Rc, sync::Arc};

// Only the root of p is patched, using the very same compilation's named
// datum. Scheduling, bindings, validation and commit use the normal path.
fn build(engine: &mut Engine<OcctKernel>, source: &str) -> Result<BuildReport> {
    let mut design = fanshape_lang::compile(source.to_owned())?;
    let Value::Call(root) = design.parts.get_mut("p").unwrap() else {
        unreachable!()
    };
    let op = Arc::get_mut(root).expect("fixture must not share the final operation");
    assert!(matches!(op.name.as_str(), "hole" | "slot" | "pocket"));
    op.args
        .insert("face".into(), design.datums["setup"].clone());
    op.references.insert("face".into(), "setup".into());
    let files = BTreeMap::new();
    let mut loader = assets::Loader::new(&files);
    let staged = Candidate::new(false).finish(engine, &mut loader, design)?;
    engine.finish_project(
        staged,
        &loader,
        &Timer::start(false),
        crate::BuildOptions::default(),
        acceptance::Plan::new(&[])?,
        &[],
    )
}

#[test]
fn inclined_tools_match_machining_before_rigid_placement() {
    let mut engine = Engine::new(OcctKernel::new().unwrap());
    // Work in a translated frame, with a normal oblique to all three axes.
    // The reference uses only the old six-face path and independent transforms.
    let pose = "rotate(z,25)|rotate(x,31)|rotate(z,-19)|move(3,-4,5)";
    for operation in [
        "hole(d=4,depth=5,at=[(-12,3),(9,-5)])",
        "hole(d=4,cbore=8,cbdepth=2,depth=5,at=grid(2,2,24,18))",
        "hole(d=4,csink=8,angle=82,depth=5,at=radial(3,13,17))",
        "slot(12,4,depth=5,at=linear(2,(14,4)))",
        "pocket(polygon([(0,0),(6,0),(0,3)]),5,at=(7,-5))",
    ] {
        let source = format!(
            "let a=datum_relative(datum((3,-4,5)),axis=z,angle=-19);
            let b=datum_relative(a,axis=x,angle=31);
            let setup=datum_relative(b,offset=(0,0,6),axis=z,angle=25);
            part reference=box(64,48,12)|{operation}|{pose};
            part p=box(64,48,12)|{pose}|{operation}"
        );
        let r = build(&mut engine, &source).unwrap_or_else(|e| panic!("{operation}: {e:?}"));
        let (shared, error) = engine
            .kernel
            .overlap(
                engine.parts["p"].solid.shape(),
                engine.parts["reference"].solid.shape(),
            )
            .unwrap();
        for name in ["p", "reference"] {
            assert!(
                (r.parts[name].volume - shared).abs() < error + 1e-6,
                "{operation}"
            );
        }
    }
}

#[test]
fn recessed_entry_uses_placed_footprint_and_never_overruns_outward() {
    let mut engine = Engine::new(OcctKernel::new().unwrap());
    // 5 microns of air, less than the normal extreme-face overrun. The datum
    // origin itself is in material, outside the slot, but each tool is inside.
    for positions in ["[(-15,0),(-9,0)]", "[(-9,0),(-15,0)]"] {
        let source = format!(
            "let setup=datum((12,0,0));
            part p=box(40,30,10)|cut(box(16,32,0.005,at=(0,0,0.0025)))
            |hole(d=4,depth=2,at={positions})"
        );
        let r = build(&mut engine, &source).unwrap();
        let removed = 12000. - 16. * 30. * 0.005 - r.parts["p"].volume;
        assert!((removed - 16. * PI).abs() < 1e-6);
    }
}

#[test]
fn datum_changes_invalidate_geometry_and_failed_bindings_preserve_the_commit() {
    let mut engine = Engine::new(OcctKernel::new().unwrap());
    let source = |x, z, depth| {
        format!(
            "param dx={x};param dz={z};param h={depth};
        part jig=box(4,4,2,at=(dx,-3,dz));
        let setup=datum_plane(jig,faces(normal=z),u=y);
        part p=box(48,32,12)|hole(d=4,depth=h,at=(2,-1),tag=drill)"
        )
    };
    let initial = source(-6, 5, 3);
    let first = build(&mut engine, &initial).unwrap();
    let cold = engine.definitions["p"].clone();
    assert_eq!(first.reused_features["p"], 0);
    assert!(build(&mut engine, &initial).unwrap().rebuilt.is_empty());
    assert!(Rc::ptr_eq(&cold, &engine.definitions["p"]));
    let deeper = build(&mut engine, &source(-6, 5, 5)).unwrap();
    assert_eq!(deeper.rebuilt, ["p"]);
    assert_eq!(deeper.reused_features["p"], 1);
    let moved = build(&mut engine, &source(8, 5, 5)).unwrap();
    assert_eq!(moved.rebuilt, ["jig", "p"]);
    assert_eq!(moved.reused_features["p"], 0);
    let part = &engine.parts["p"];
    let tag = part.tags["drill"];
    assert!(engine.kernel.edges(part.solid.shape()).unwrap().iter().any(
        |e| e.origins.contains(&tag)
            && (e.center[0] - 9.).abs() < 1e-6
            && (e.center[1] + 1.).abs() < 1e-6
    ));
    assert!(engine.sources.edges.iter().any(|e| e.kind == "consumed_by"
        && e.from == "setup"
        && e.to == "p"
        && e.path == "hole.face"));
    assert!(
        moved
            .datum_warnings
            .iter()
            .any(|e| e["code"] == "W_DATUM_OWNER_MISMATCH")
    );
    let saved = engine.definitions.clone();
    let error = build(&mut engine, &source(-2, 4, 5)).unwrap_err();
    assert_eq!(error.code, "E_FEATURE_FAILED", "{error:?}");
    for (name, old) in saved {
        assert!(Rc::ptr_eq(&engine.definitions[&name], &old));
    }
    assert_eq!(
        engine.datums["setup"].resolved.frame.origin(),
        [8., -3., 6.]
    );
    assert!(
        build(&mut engine, &source(8, 5, 5))
            .unwrap()
            .rebuilt
            .is_empty()
    );
}

#[test]
fn datum_cuts_reject_partial_support_broken_floors_and_late_conflicts() {
    let mut engine = Engine::new(OcctKernel::new().unwrap());
    let initial =
        "let setup=datum((0,0,5));part p=box(40,30,10)|hole(d=4,depth=3,at=[(-9,0),(9,0)])";
    let expected = build(&mut engine, initial).unwrap();
    let saved = engine.definitions["p"].clone();
    for (setup, stock, operation, reason, uv) in [
        (
            "datum((0,0,4))",
            "box(40,30,10)",
            "hole(d=4,depth=2)",
            "support",
            "0,0",
        ),
        (
            "datum((0,0,6))",
            "box(40,30,10)",
            "hole(d=4,depth=2)",
            "support",
            "0,0",
        ),
        (
            "datum((0,0,5))",
            "sphere(10)",
            "hole(d=4,depth=2)",
            "support",
            "0,0",
        ),
        (
            "datum((0,0,5),(1,0,0),(0,-1,0))",
            "box(40,30,10)|add(box(6,6,8,at=(12,0,6)))",
            "hole(d=4,depth=2)",
            "support",
            "0,0",
        ),
        (
            "datum((0,0,2))",
            "box(40,30,10)|cut(box(16,32,6,at=(0,0,5)))",
            "slot(8,4,depth=2,at=(5,0))",
            "support",
            "5,0",
        ),
        (
            "datum((0,0,5))",
            "box(40,30,10)|cut(cyl(0.01,12,at=(12,0,0)))",
            "hole(d=4,cbore=8,cbdepth=1,depth=4,at=[(-9,0),(9,0)])",
            "support",
            "9,0",
        ),
        (
            "datum((0,0,5))",
            "box(40,30,10)|cut(cyl(1,8,at=(9,0,-2)))",
            "slot(10,4,depth=4,at=[(-9,0),(9,0)])",
            "floor",
            "9,0",
        ),
        (
            "datum((0,0,5))",
            "box(40,30,10)|cut(cyl(0.5,4,at=(12,0,2)))",
            "hole(d=4,cbore=8,cbdepth=2,depth=6,at=[(-9,0),(9,0)])",
            "shoulder",
            "9,0",
        ),
        (
            "datum((0,0,5))",
            "box(40,30,10)|cut(box(9,9,2,at=(9,0,2)))",
            "hole(d=4,csink=8,depth=6,at=[(-9,0),(9,0)])",
            "transition",
            "9,0",
        ),
        (
            "datum((0,0,5))",
            "box(40,30,10)",
            "hole(d=6,depth=2,at=[(-3,0),(1,0)])",
            "support",
            "1,0",
        ),
    ] {
        let code = format!("let setup={setup};part p={stock}|{operation}");
        let error = build(&mut engine, &code).unwrap_err();
        assert_eq!(error.code, "E_FEATURE_FAILED", "{code}: {error:?}");
        assert!(error.reason.contains(reason), "{code}: {error:?}");
        assert!(
            error.reason.starts_with(&format!("at=({uv}):")),
            "{code}: {error:?}"
        );
        assert!(Rc::ptr_eq(&saved, &engine.definitions["p"]));
        assert_eq!(engine.parts["p"].solid.summary(), &expected.parts["p"]);
    }
}

#[test]
fn reordering_a_pattern_preserves_the_cut_or_the_failing_position() {
    let mut engine = Engine::new(OcctKernel::new().unwrap());
    let source = |at| {
        format!(
            "let setup=datum((0,0,5));
        part p=box(40,30,10)|hole(d=5,depth=4,at={at})"
        )
    };
    // AABBs overlap, but the two discs are disjoint. Check on current stock.
    for at in ["[(1,-2),(5,2)]", "[(5,2),(1,-2)]"] {
        let r = build(&mut engine, &source(at)).unwrap();
        assert!((r.parts["p"].volume - (12000. - 50. * PI)).abs() < 1e-6);
    }
    // A conflicting pair must not mask a later off-stock member in preflight.
    for at in ["[(0,0),(3,0),(25,0)]", "[(25,0),(3,0),(0,0)]"] {
        let e = build(&mut engine, &source(at)).unwrap_err();
        assert!(e.reason.starts_with("at=(25,0):"), "{e:?}");
    }
}

#[test]
fn datum_is_not_a_symbol_alias_or_an_implicit_termination_rule() {
    let mut engine = Engine::new(OcctKernel::new().unwrap());
    let prefix = "let setup=datum((0,0,5));part p=box(40,30,10)|";
    for (op, reason) in [
        ("hole(d=4)", "explicit numeric"),
        ("slot(8,4,through)", "explicit numeric"),
        ("pocket(rect(5,5),10)", "remaining floor"),
        ("hole(d=4,depth=0.0000001)", "remaining floor"),
        ("hole(d=4,depth=2,at=(0,0,1))", "2D"),
    ] {
        let error = build(&mut engine, &format!("{prefix}{op}")).unwrap_err();
        assert!(error.reason.contains(reason), "{op}: {error:?}");
        assert!(engine.parts.is_empty());
    }
    let error = engine
        .rebuild(format!("{prefix}hole(d=4,depth=2,face=setup)"))
        .unwrap_err();
    assert!(error.reason.contains("unknown workplane"), "{error:?}");
    let ok = engine.rebuild("let top=datum((90,0,0));param next=2;part p=box(40,30,10)|hole(d=4,depth=next,face=top)".into()).unwrap();
    assert!((ok["parts"]["p"]["volume"].as_f64().unwrap() - (12000. - 8. * PI)).abs() < 1e-6);
}
