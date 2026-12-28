use super::*;
use fanshape_occt::OcctKernel;
use std::f64::consts::PI;

#[test]
fn translated_workplanes_preserve_uv_and_feed_for_all_profiles() {
    let mut engine = crate::Engine::new(OcctKernel::new().unwrap());
    let volume = 62. * 54. * 44.;
    // Each removed section has its centroid at (u,v) = (7,-5). Recover its
    // world position from first moments, independently of Workplane and tags.
    for (face, entry, feed, span) in [
        ("top", [7., -5., 27.], [0., 0., -1.], 44.),
        ("bottom", [7., 5., -17.], [0., 0., 1.], 44.),
        ("front", [7., -31., -5.], [0., 1., 0.], 54.),
        ("back", [7., 23., 5.], [0., -1., 0.], 54.),
        ("left", [-28., -5., 7.], [1., 0., 0.], 62.),
        ("right", [34., -5., -7.], [-1., 0., 0.], 62.),
    ] {
        for (op, area, depth) in [
            ("hole(d=4,depth=through,at=(7,-5)", 4. * PI, span),
            ("slot(10,4,depth=6,at=(7,-5)", 24. + 4. * PI, 6.),
            ("pocket(polygon([(0,0),(6,0),(0,3)]),6,at=(5,-6)", 9., 6.),
        ] {
            let code = format!("part p=box(62,54,44,at=(3,-4,5))|{op},face={face})");
            let receipt = engine.rebuild(code.clone()).unwrap();
            let part = &receipt["parts"]["p"];
            let remaining = part["volume"].as_f64().unwrap();
            let removed = volume - remaining;
            assert!((removed - area * depth).abs() < 1e-6, "{code}");
            for (i, center) in [3., -4., 5.].into_iter().enumerate() {
                let moment = remaining * part["centroid"][i].as_f64().unwrap();
                let actual = (volume * center - moment) / removed;
                let expected = entry[i] + feed[i] * depth / 2.;
                assert!(
                    (actual - expected).abs() < 1e-6,
                    "{code}: {i}: {actual} vs {expected}"
                );
            }
        }
    }
}

#[test]
fn oriented_pattern_preserves_cost_and_tags_on_cache_hits() {
    let kernel = OcctKernel::new().unwrap();
    let frames = crate::datum::Reader::default();
    let sketches = crate::sketch::Cache::default();
    let design = fanshape_lang::compile(
        "param front=3;param next=8;part p=box(60,45,12)|hole(d=front,face=front,depth=next,csink=6,angle=82,tag=drill,at=grid(3,1,30,0))".into(),
    ).unwrap();
    let expr = &design.parts["p"];
    // Legacy cost: 16 for blank + one rotated cutter, 10 per placement
    // (including both transition checks), 8 for the compound and cut.
    const COST: usize = 16 + 3 * 10 + 8;
    let builder = |budget| Builder::isolated(&kernel, &frames, &sketches, budget, 0);
    let mut cold = builder(COST);
    let shape = cold.solid(expr).unwrap();
    assert_eq!(cold.budget.get(), 0);
    let tag = cold.tags["drill"];
    let edges = kernel.edges(&shape).unwrap();
    for x in [-15., 0., 15.] {
        assert!(
            edges
                .iter()
                .any(|e| e.origins.contains(&tag) && (e.center[0] - x).abs() < 1e-6)
        );
    }
    let mut warm = builder(COST);
    warm.cache = cache::FeatureCache::new(&cold.cache.nodes);
    warm.solid(expr).unwrap();
    assert_eq!(warm.cache.reused, 2);
    assert_eq!(warm.tags, cold.tags);
    assert_eq!(warm.budget.get(), 0);
    for previous in [&[][..], cold.cache.nodes.as_slice()] {
        let mut short = builder(COST - 1);
        short.cache = cache::FeatureCache::new(previous);
        assert_eq!(short.solid(expr).err().unwrap().code, "E_BUDGET");
    }
}

#[test]
fn preflight_precedes_overlap_and_failed_members_never_publish() {
    let mut engine = crate::Engine::new(OcctKernel::new().unwrap());
    // Overlapping boxes, but disjoint circular sections: sequential cuts must work.
    let saved = engine
        .rebuild("part p=box(40,30,10)|hole(d=5,depth=8,at=[(1,-2),(5,2)])".into())
        .unwrap();
    let original = &saved["parts"]["p"];
    assert!((original["volume"].as_f64().unwrap() - (12000. - 100. * PI)).abs() < 1e-6);
    for (op, code, reason) in [
        (
            "hole(d=6,at=[(-6,0),(-2,0),(30,0)])",
            "E_TYPE",
            "workplane boundary",
        ),
        (
            "hole(d=6,at=[(-6,0),(-2,0)])",
            "E_FEATURE_FAILED",
            "boundary",
        ),
        (
            "cut(cyl(1,8,at=(9,0,-2)))|slot(10,4,depth=4,at=[(-9,0),(9,0)])",
            "E_FEATURE_FAILED",
            "floor",
        ),
        (
            "cut(box(9,9,8,at=(9,0,-1)))|hole(d=4,cbore=6,cbdepth=3,at=[(-9,0),(9,0)])",
            "E_FEATURE_FAILED",
            "shoulder",
        ),
        (
            "cut(box(9,9,8,at=(9,0,-1)))|hole(d=4,csink=8,at=[(-9,0),(9,0)])",
            "E_FEATURE_FAILED",
            "transition",
        ),
    ] {
        let error = engine
            .rebuild(format!("part p=box(40,30,10)|{op}"))
            .unwrap_err();
        assert_eq!(error.code, code, "{op}: {error:?}");
        assert!(error.reason.contains(reason), "{op}: {error:?}");
        assert_eq!(
            engine.inspect(None, false, None).unwrap()["parts"]["p"],
            *original
        );
    }
}

#[test]
fn mixed_members_keep_their_own_entry_direction_and_termination() {
    let kernel = OcctKernel::new().unwrap();
    let frames = crate::datum::Reader::default();
    let sketches = crate::sketch::Cache::default();
    let mut b = Builder::isolated(&kernel, &frames, &sketches, 32768, 0);
    let design = fanshape_lang::compile(
        "part p=box(60,40,30)|cut(box(16,50,6,at=(0,0,15)))|hole(d=4,cbore=6,cbdepth=1)".into(),
    )
    .unwrap();
    let call = design.parts["p"].call().unwrap();
    let stock = b.solid(call.input.as_ref().unwrap()).unwrap();
    let volume = b.info(&stock).unwrap().volume;
    // Explicit internal inputs, not a local-exit solver. The middle top land
    // is 3 mm lower. The fourth tool forces sequential execution (boxes overlap).
    let mut cuts = Vec::new();
    for (face, entry, uv, end) in [
        ("top", 15., [-18., 0., 0.], Depth::Blind(4.)),
        ("top", 12., [0., 0., 0.], Depth::Blind(7.)),
        ("front", -20., [18., 0., 0.], Depth::Blind(11.)),
        ("top", 15., [-13., 5., 0.], Depth::Through(30.)),
    ] {
        let setup = Setup::Extreme(Workplane::new(face).unwrap(), entry);
        let cutter = b.cutter(call, setup, end).unwrap();
        cuts.push(b.plan_cut(&stock, &cutter, uv).unwrap());
    }
    for (n, total_depth) in [(3, 22.), (4, 52.)] {
        let members = &mut cuts[..n];
        assert_eq!(boolean::separated(members, |cut| &cut.bounds), n == 3);
        for _ in 0..2 {
            let result = b.execute_cuts(stock.clone(), members, 0, |_, e| e).unwrap();
            let removed = volume - b.info(&result).unwrap().volume;
            let expected = PI * (4. * total_depth + 5. * n as f64);
            assert!((removed - expected).abs() < 1e-6);
            let faces = kernel.faces(&result).unwrap();
            for floor in [[-18., 0., 11.], [0., 0., 5.], [18., -9., 0.]] {
                assert!(
                    faces.iter().any(|f| f.kind == k::SurfaceKind::Plane
                        && (f.area - 4. * PI).abs() < 1e-6
                        && (0..3).all(|i| (f.centroid[i] - floor[i]).abs() < 1e-6)),
                    "missing floor at {floor:?}"
                );
            }
            members.reverse();
        }
    }
}

#[test]
fn raised_workplanes_name_the_failing_member_and_keep_the_specified_diameter() {
    let mut engine = crate::Engine::new(OcctKernel::new().unwrap());
    for (face, z, sign) in [("top", 16., 1.), ("bottom", -16., -1.)] {
        let error=engine.rebuild(format!("part p=box(50,40,10)|add(cyl(6,12,at=(0,0,{})))|hole(d=9,face={face},at=[(0,0),(15,0)])",10.*sign)).unwrap_err();
        assert_eq!(error.code, "E_TYPE");
        assert!(error.reason.contains("entry coverage 0 of"), "{error:?}");
        assert!(error.suggestion.contains("cyl(d=9,h="));
        let m = error.argument.unwrap().machining.unwrap();
        assert_eq!(m.member, 2);
        assert_eq!(m.face, face);
        assert_eq!(m.uv, [15., 0.]);
        assert_eq!(m.normal, [0., 0., sign]);
        assert!((m.entry[2] - z).abs() < 1e-6);
        assert_eq!(m.diameter, Some(9.));
    }
    for op in ["hole(d=9)", "cut(cyl(d=9,h=12))"] {
        let model = engine
            .rebuild(format!("part p=box(50,40,10)|{op}"))
            .unwrap();
        let removed = 20000. - model["parts"]["p"]["volume"].as_f64().unwrap();
        assert!((removed - PI * 4.5 * 4.5 * 10.).abs() < 1e-6);
    }
    let bad = engine
        .rebuild(
            "template post(x,r)=cyl(r,10,at=(x,0,0))\npart p=fuse_rows(post,[(0,2),(1,-3),(2,4)])"
                .into(),
        )
        .unwrap_err();
    assert!(
        bad.reason.contains("template post called at line 2, row 2"),
        "{bad:?}"
    );
}
