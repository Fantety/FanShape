//! Joint coordinates are local to the supplied datums, including when B is grounded.
use fanshape_core::Engine;
use fanshape_kernel::geometry::{Frame, norm, sub};
use fanshape_occt::OcctKernel;
use serde_json::{Value as Json, json};

type Model = Engine<OcctKernel>;
const LEVER: &str = include_str!("../../../examples/indexing-lever.iforge");
const STAGE: &str = include_str!("../../../examples/linear-stage.iforge");
const PAIR: &str =
    "part p=box(2,3,4); instance a=place(p); instance b=place(p); mate fixed=ground(a);";
fn model(src: &str) -> Model {
    let mut e = Engine::new(OcctKernel::new().unwrap());
    e.rebuild(src.to_owned()).unwrap();
    e
}
fn inspect(e: &Model, q: Json) -> Json {
    e.inspect(None, false, Some(&q)).unwrap()
}
fn scene(e: &Model) -> Json {
    inspect(e, json!("assembly"))
}
fn near(a: [f64; 3], b: [f64; 3]) {
    assert!(norm(sub(a, b)) < 1e-6, "{a:?} vs {b:?}");
}
fn frame(p: &Json) -> Frame {
    let xyz = |k: &str| serde_json::from_value::<[f64; 3]>(p[k].clone()).unwrap();
    let f = Frame::new(xyz("origin"), xyz("u"), xyz("v")).unwrap();
    near(f.normal(), xyz("normal"));
    f
}
fn compare(f: Frame, g: Frame) {
    near(f.origin(), g.origin());
    near(f.u(), g.u());
    near(f.normal(), g.normal());
}

#[test]
fn joint_rank_and_free_coordinates_are_independent_of_limits() {
    for (kind, params, free) in [
        ("revolute", "angle_limit=[-20,20]", 1),
        ("prismatic", "travel_limit=[5,10]", 1),
        ("cylindrical", "travel_limit=[-4,2]", 2),
        ("spherical", "roll_limit=[20,40]", 3),
        ("planar", "x_limit=[1,5],y_limit=[2,3]", 3),
        ("cylindrical", "angle=75", 1),
        ("spherical", "roll=22,pitch=30", 1),
        ("planar", "y=4,angle=21", 1),
        ("revolute", "angle=-210", 0),
        ("prismatic", "travel=-120", 0),
        ("cylindrical", "travel=-7,angle=390", 0),
        ("spherical", "roll=-3,pitch=-24,yaw=170", 0),
        ("planar", "x=-20,y=20,angle=-35", 0),
    ] {
        let e = model(&format!("{PAIR}mate j={kind}(a,b,{params})"));
        let q = scene(&e);
        assert_eq!(q["dof"], free, "{q}");
        let mate = &q["mates"]["j"];
        assert_eq!(mate["rank_gain"], 6 - free);
        assert_eq!(mate["equations"], 6 - free);
        for (_, v) in mate["joint"]["coordinates"].as_object().unwrap() {
            let actual = v["value"].as_f64().unwrap();
            if let Some(target) = v["target"].as_f64() {
                assert!((actual - target).abs() < 1e-6, "{v}");
            }
            if let Some(lim) = v["limit"].as_array() {
                assert!(
                    actual >= lim[0].as_f64().unwrap() - 1e-6
                        && actual <= lim[1].as_f64().unwrap() + 1e-6,
                    "{v}"
                );
            }
        }
    }
}
#[test]
fn offset_rotated_joint_and_reversed_ground_follow_local_axes() {
    let fa = Frame::new([2., 3., 4.], [0., 1., 0.], [0., 0., 1.]).unwrap();
    let fb = Frame::new([-4., 2., 8.], [1., 0., 0.], [0., 0., -1.]).unwrap();
    for fixed in ["a", "b"] {
        let e=model(&format!("part p=cyl(2,5);instance a=place(p,(4,-3,7),(2,3,4),32);instance b=place(p,(-8,-3,1),(1,-2,1),-78);
            mate g=ground({fixed});mate j=cylindrical(a,b,datum((2,3,4),(0,1,0),(0,0,1)),datum((-4,2,8),(1,0,0),(0,0,-1)),angle_limit=[150,550],travel_limit=[-5,5])"));
        let q = inspect(
            &e,
            json!({"kind":"motion","steps":9,"duration":2,"drives":[{"joint":"j","coordinate":"travel","from":-5,"rate":5},{"joint":"j","coordinate":"angle","from":150,"to":550}]}),
        );
        assert_eq!(q["counts"], json!({"unchecked":9}));
        for (i, f) in q["frames"].as_array().unwrap().iter().enumerate() {
            let t = i as f64 / 4.;
            assert_eq!(f["time"], t);
            assert_eq!(f["dof"], 0);
            let a = frame(&f["poses"]["a"]).compose(fa);
            let b = frame(&f["poses"]["b"]).compose(fb);
            compare(
                a.inverse().compose(b),
                Frame::axis_angle(
                    [0., 0., -5. + 5. * t],
                    [0., 0., 1.],
                    (150. + 200. * t).to_radians(),
                )
                .unwrap(),
            );
        }
    }
}
#[test]
fn parent_motion_preserves_passive_child_coordinates_and_unrelated_components() {
    let e = model(&format!(
        "{PAIR}instance c=place(p,(4,-2,0),z,35);instance free=place(p,(8,1,0));mate yaw=revolute(a,b);mate table=planar(b,c,x_limit=[0,6]);"
    ));
    let q = inspect(
        &e,
        json!({"kind":"motion","steps":5,"duration":2,"drives":[{"joint":"yaw","coordinate":"angle","from":-180,"to":180},{"joint":"table","coordinate":"y","from":-2,"rate":3}]}),
    );
    for (i, f) in q["frames"].as_array().unwrap().iter().enumerate() {
        let p = &f["poses"];
        let child = frame(&p["b"]).inverse().compose(frame(&p["c"]));
        near(child.origin(), [4., -2. + 1.5 * i as f64, 0.]);
        near(child.rotations(), [0., 0., 35.]);
        near(frame(&p["free"]).origin(), [8., 1., 0.]);
        assert_eq!(f["dof"], 8);
    }
}
#[test]
fn spherical_coordinates_use_zyx_and_do_not_silently_lock_at_a_pole() {
    let e = model(&format!(
        "{PAIR}mate ball=spherical(a,b,roll=30,pitch=45,yaw=60)"
    ));
    let q = inspect(
        &e,
        json!({"kind":"motion","steps":5,"duration":1,"drives":[{"joint":"ball","coordinate":"pitch","from":-80,"to":80}]}),
    );
    for (i, f) in q["frames"].as_array().unwrap().iter().enumerate() {
        near(
            frame(&f["poses"]["b"]).rotations(),
            [30., -80. + i as f64 * 40., 60.],
        );
    }
    let mut e = model(&format!(
        "{}mate ball=spherical(a,b)",
        PAIR.replace("b=place(p)", "b=place(p,axis=y,angle=90)")
    ));
    assert_eq!(scene(&e)["mates"]["ball"]["joint"]["singular"], true);
    let err = e
        .rebuild(format!("{PAIR}mate ball=spherical(a,b,pitch=90)"))
        .unwrap_err();
    assert_eq!(err.code, "E_TYPE");
}
#[test]
fn limits_are_checked_on_solved_passive_coordinates_and_explicit_targets() {
    let mut e = model(&format!(
        "{PAIR}mate rail=prismatic(a,b,travel_limit=[-4,4]);mate offset=mate_offset(a,b,z,3)"
    ));
    let before = scene(&e);
    assert_eq!(before["dof"], 0);
    near(
        frame(&before["instances"]["b"]["pose"]).origin(),
        [0., 0., 3.],
    );
    for suffix in [
        "prismatic(a,b,travel_limit=[-4,4]);mate offset=mate_offset(a,b,z,5)",
        "prismatic(a,b,travel=-5,travel_limit=[-4,4])",
        "revolute(a,b,angle=360,angle_limit=[-5,5])",
    ] {
        let err = e.rebuild(format!("{PAIR}mate rail={suffix}")).unwrap_err();
        assert_eq!(err.code, "E_JOINT_LIMIT");
        assert_eq!(err.assembly.unwrap().object_path, "assembly/mates/rail");
    }
    for suffix in [
        "planar(a,b,x_limit=[1])",
        "cylindrical(a,b,angle_limit=[3,3])",
        "revolute(a,b,travel=1)",
        "prismatic(a,b,travel_limit=[9,3])",
        "spherical(a,b,fa=datum((0,0,0),(1,0,0),(1,0,0)))",
    ] {
        assert!(e.rebuild(format!("{PAIR}mate rail={suffix}")).is_err());
    }
    assert_eq!(scene(&e), before);
}
#[test]
fn failed_ranges_keep_drives_but_never_report_clearance_or_poison_later_frames() {
    let e = model(&format!(
        "{PAIR}mate hinge=revolute(a,b,angle_limit=[-15,15])"
    ));
    let q = inspect(
        &e,
        json!({"kind":"motion","steps":7,"duration":3,"drives":[{"joint":"hinge","coordinate":"angle","from":45,"to":-45}],"pairs":[["a","b"]]}),
    );
    assert_eq!(q["failed_ranges"], json!([[0, 1], [5, 6]]));
    assert_eq!(q["counts"]["failed"], 4);
    for i in [0, 1, 5, 6] {
        let f = &q["frames"][i];
        assert_eq!(f["error"]["code"], "E_JOINT_LIMIT");
        assert!(f.get("poses").is_none() && f.get("interference").is_none());
    }
    assert_eq!(q["frames"][3]["state"], "penetrating");
}
#[test]
fn motion_budgets_selection_and_argument_checks_precede_sampling() {
    let e = model(&format!(
        "{PAIR}instance c=place(p);mate slide=prismatic(a,b)"
    ));
    let old = scene(&e);
    let drive = json!({"joint":"slide","coordinate":"travel","from":1,"to":-1});
    let q = json!({"kind":"motion","steps":3,"duration":1,"drives":[drive]});
    for (key, value, code) in [
        ("steps", json!(129), "E_BUDGET"),
        ("steps", json!(1), "E_BUDGET"),
        ("duration", json!(0), "E_TYPE"),
        ("drives", json!([drive, drive]), "E_TYPE"),
        ("drives", json!([]), "E_BUDGET"),
        ("pairs", json!([["a", "b"], ["b", "a"]]), "E_TYPE"),
        ("pairs", json!([["a", "a"]]), "E_TYPE"),
        ("instances", json!(["p"]), "E_SELECTION"),
        ("instances", json!(["a", "a"]), "E_TYPE"),
        ("pairs", json!([["a", "missing"]]), "E_SELECTION"),
    ] {
        let mut bad = q.clone();
        bad[key] = value;
        assert_eq!(
            e.inspect(None, false, Some(&bad)).unwrap_err().code,
            code,
            "{bad}"
        );
    }
    for (key, value, code) in [
        ("joint", json!("fixed"), "E_SELECTION"),
        ("coordinate", json!("pitch"), "E_SELECTION"),
        ("rate", json!(1), "E_TYPE"),
        ("to", json!(1e10), "E_TYPE"),
    ] {
        let mut bad = q.clone();
        bad["drives"][0][key] = value;
        assert_eq!(e.inspect(None, false, Some(&bad)).unwrap_err().code, code);
    }
    let mut bad = q.clone();
    bad["steps"] = json!(65);
    bad["pairs"] = json!([["a", "b"], ["b", "c"]]);
    assert_eq!(
        e.inspect(None, false, Some(&bad)).unwrap_err().code,
        "E_BUDGET"
    );
    assert!(e.inspect(Some("a"), false, Some(&q)).is_err());
    assert!(e.inspect(None, true, Some(&q)).is_err());
    assert_eq!(old, scene(&e));
}
#[test]
fn physical_examples_localize_contact_and_penetration_without_moving_the_design() {
    let mut e = model(LEVER);
    let before = scene(&e);
    let q = inspect(
        &e,
        json!({"kind":"motion","steps":9,"duration":2,"drives":[{"joint":"hinge","coordinate":"angle","from":0,"to":120}],"instances":["arm"],"pairs":[["arm","stop"]]}),
    );
    assert_eq!(
        q["first_issue"],
        json!({"index":5,"time":1.25,"state":"penetrating"})
    );
    assert_eq!(q["counts"], json!({"separated":6,"penetrating":3}));
    assert_eq!(
        q["color_rgb"]["arm"],
        before["instances"]["arm"]["color_rgb"]
    );
    assert_eq!(q["frames"][0]["poses"].as_object().unwrap().len(), 1);
    assert_eq!(scene(&e), before);
    let edit = e
        .rebuild(LEVER.replace("swing = 26", "swing = -30"))
        .unwrap();
    assert_eq!(edit["rebuilt"], json!([]));
    assert_eq!(edit["assembly"]["changed_instances"], json!(["arm"]));
    assert_eq!(
        scene(&e)["instances"]["arm"]["color_rgb"],
        q["color_rgb"]["arm"]
    );
    let e = model(STAGE);
    let q = inspect(
        &e,
        json!({"kind":"motion","steps":4,"duration":3,"drives":[{"joint":"slide","coordinate":"travel","from":20,"rate":5}],"pairs":[["slider","stop"],["slider","rail_a"]]}),
    );
    assert_eq!(
        q["counts"],
        json!({"separated":2,"contact":1,"penetrating":1})
    );
    assert_eq!(q["frames"][0]["interference"][0]["distance"], 10.);
    let at_35 = model(&STAGE.replace("stroke = -12", "stroke = 35"));
    let fixed = inspect(
        &at_35,
        json!({"kind":"interference","a":"slider","b":"stop"}),
    );
    assert_eq!(q["frames"][3]["interference"][0], fixed);
    assert_eq!(q["frames"][3]["interference"][1]["state"], "separated");
}
#[test]
fn exact_overlap_volume_and_an_ambiguous_gap_are_not_both_called_clear() {
    let e = model(&format!("{PAIR}mate rail=prismatic(a,b)"));
    let q = inspect(
        &e,
        json!({"kind":"motion","steps":6,"duration":1,"drives":[{"joint":"rail","coordinate":"travel","from":5,"to":0}],"pairs":[["a","b"]]}),
    );
    for (i, f) in q["frames"].as_array().unwrap().iter().enumerate() {
        let overlap = 6. * (i as f64 - 1.).max(0.);
        assert!((f["interference"][0]["common_volume"].as_f64().unwrap() - overlap).abs() < 1e-6);
    }
    let q = inspect(
        &e,
        json!({"kind":"motion","steps":2,"duration":1,"drives":[{"joint":"rail","coordinate":"travel","from":4.0000008,"to":5}],"pairs":[["a","b"]]}),
    );
    assert_eq!(q["first_issue"]["state"], "uncertain", "{q}");
    assert_eq!(q["frames"][1]["state"], "separated");
}
#[test]
fn drives_cannot_override_a_ground_and_roundoff_is_not_a_limit_violation() {
    let e = model(&format!(
        "{PAIR}mate lock=ground(b);mate rail=prismatic(a,b)"
    ));
    let q = inspect(
        &e,
        json!({"kind":"motion","steps":3,"duration":2,"drives":[{"joint":"rail","coordinate":"travel","from":-1,"rate":1}]}),
    );
    assert_eq!(q["failed_ranges"], json!([[0, 0], [2, 2]]));
    assert_eq!(q["frames"][0]["error"]["code"], "E_ASSEMBLY_CONFLICT");
    let e = model(&format!(
        "{PAIR}mate rail=prismatic(a,b,travel_limit=[0,0.3])"
    ));
    let q = inspect(
        &e,
        json!({"kind":"motion","steps":4,"duration":3,"drives":[{"joint":"rail","coordinate":"travel","from":0,"rate":0.1}]}),
    );
    assert_eq!(q["counts"], json!({"unchecked":4}));
}

const LINKAGE: &str = include_str!("../../../skills/fanshape/assets/studies/paired-linkage.iforge");
#[test]
fn paired_linkage_uses_one_ground_and_solves_independent_lifts_and_cross_slide() {
    let pose: Json = serde_json::from_str(include_str!(
        "../../../skills/fanshape/assets/studies/linkage-pose.json"
    ))
    .unwrap();
    let sweep: Json = serde_json::from_str(include_str!(
        "../../../skills/fanshape/assets/studies/linkage-motion.json"
    ))
    .unwrap();
    let mut e = model(LINKAGE);
    let before = scene(&e);
    let q = inspect(&e, sweep);
    assert_eq!(q["counts"], json!({"separated":9}));
    assert_eq!(q["drives"][1]["from"], -150.);
    assert_eq!(
        q["measurement_counts"],
        json!({"pass":27,"measured":18,"unchecked":0,"violation":0})
    );
    assert!(q["first_measurement_issue"].is_null());
    let sums = &q["measurement_summary"];
    assert_eq!(sums[0]["status"], "pass");
    assert_eq!(sums[2]["status"], "measured");
    assert!(sums[2]["max"].as_f64().unwrap() > 15.);
    assert!(sums[2]["min"].as_f64().unwrap() < -15.);
    assert!((sums[3]["max"].as_f64().unwrap() - 150.).abs() < 1e-6);
    assert_eq!(scene(&e), before);
    for [right, left, x] in [
        [0, 0, 0],
        [30, 0, 0],
        [60, 60, 50],
        [-55, -55, -50],
        [0, 0, 65],
        [-35, 35, -65],
        [70, -65, 0],
        [30, -30, 35],
        [-65, 70, 65],
    ] {
        let settings = [
            ("lift_R".to_owned(), right as f64),
            ("lift_L".to_owned(), left as f64),
            ("slide_mm".to_owned(), x as f64),
        ]
        .into();
        let build = e
            .rebuild(fanshape_lang::set(LINKAGE, &settings).unwrap())
            .unwrap();
        assert!(build["datum_warnings"].is_null() || build["datum_warnings"] == json!([]));
        let q = inspect(&e, pose.clone());
        assert_eq!(q["dof"], 0);
        assert_eq!(
            q["instances"]
                .as_object()
                .unwrap()
                .values()
                .filter(|i| i["grounded"] == true)
                .count(),
            1
        );
        assert_eq!(q["instances"]["base"]["grounded"], true);
        assert_eq!(q["measurement_counts"]["pass"], 3, "{q}");
        let ms = &q["measurements"];
        near(
            [
                ms[0]["value"].as_f64().unwrap(),
                ms[1]["value"].as_f64().unwrap(),
                ms[2]["value"].as_f64().unwrap(),
            ],
            [right as f64, left as f64, 157.012738336735],
        );
        assert_eq!(ms[3]["status"], "measured");
    }
}
#[test]
fn coupled_motion_measures_local_points_and_oriented_axes_outside_the_pose_filter() {
    let e = model(
        "part p=box(2,3,4);instance a=place(p,(8,2,5),y,90);instance b=place(p);mate fix=ground(a);mate j=cylindrical(a,b,angle=0,travel=0,angle_limit=[-100,110])",
    );
    let orig = scene(&e);
    let q = json!({"kind":"motion","steps":3,"duration":2,"instances":["a"],
        "drives":[{"joint":"j","coordinate":"travel","from":-2,"rate":2}],
        "couplings":[{"source_joint":"j","source_coordinate":"travel","joint":"j","coordinate":"angle","ratio":-45,"offset":10}],
        "measurements":[
            {"id":"depth","type":"projected_displacement","a":"a","b":"b","da":[0,0,3],"pa":[0,0,1],"range":[-4,0]},
            {"id":"tilt","type":"axis_angle","a":"a","b":"b","da":[2,0,0],"db":[1,0,0]},
            {"id":"length","type":"point_distance","a":"a","b":"b","pb":[1,0,0]}]});
    let r = inspect(&e, q.clone());
    assert_eq!(r["counts"], json!({"unchecked":3}));
    assert_eq!(
        r["measurement_counts"],
        json!({"pass":2,"measured":6,"violation":1,"unchecked":0})
    );
    assert_eq!(r["first_measurement_issue"]["index"], 2);
    assert!(r["first_issue"].is_null());
    for (i, f) in r["frames"].as_array().unwrap().iter().enumerate() {
        let t = 2. * i as f64 - 2.;
        let angle = 10. - 45. * t;
        assert_eq!(f["values"], json!([t, angle]));
        assert!(f["poses"]["b"].is_null());
        let m = &f["measurements"];
        near(
            [
                m[0]["value"].as_f64().unwrap(),
                m[1]["value"].as_f64().unwrap(),
                m[2]["value"].as_f64().unwrap(),
            ],
            [t - 1., angle.abs(), (t * t + 1.).sqrt()],
        );
    }
    let mut limited = q.clone();
    limited["couplings"][0]["ratio"] = json!(100);
    let partial = inspect(&e, limited);
    assert_eq!(partial["failed_ranges"], json!([[0, 0], [2, 2]]));
    assert_eq!(partial["frames"][0]["error"]["code"], "E_JOINT_LIMIT");
    assert_eq!(partial["measurement_counts"]["unchecked"], 6);
    for (key, value) in [
        ("ratio", json!(1e9)),
        ("ratio", json!(0)),
        ("source_coordinate", json!("angle")),
        ("coordinate", json!("travel")),
    ] {
        let mut bad = q.clone();
        bad["couplings"][0][key] = value;
        assert!(e.inspect(None, false, Some(&bad)).is_err(), "{bad}");
    }
    let mut over = q.clone();
    over["steps"] = json!(128);
    over["measurements"] = json!(vec![q["measurements"][0].clone(); 17]);
    assert_eq!(
        e.inspect(None, false, Some(&over)).unwrap_err().code,
        "E_BUDGET"
    );
    assert_eq!(orig, scene(&e));
}
#[test]
fn an_unsolved_frame_never_inherits_the_last_measurement_or_passes_a_range() {
    let e = model(&format!("{PAIR}mate lock=ground(b);mate j=prismatic(a,b)"));
    let m = json!({"type":"point_distance","id":"gap","a":"a","b":"b","range":[0,0]});
    let q = inspect(
        &e,
        json!({"kind":"motion","steps":3,"duration":1,"drives":[{"joint":"j","coordinate":"travel","from":0,"to":2}],"measurements":[m]}),
    );
    assert_eq!(q["measurement_summary"][0]["status"], "unresolved");
    assert_eq!(q["measurement_counts"]["unchecked"], 2);
    assert_eq!(q["first_measurement_issue"]["index"], 1);
    assert!(q["frames"][1].get("measurements").is_none());
    let request = json!({"kind":"assembly","measurements":[m]});
    assert_eq!(
        inspect(&e, request.clone())["measurement_counts"]["pass"],
        1
    );
    for (key, value) in [
        ("da", json!([0, 0, 0])),
        ("id", json!("\n")),
        ("b", json!("none")),
        ("a", json!("a/wrong")),
        ("range", json!([10, 2])),
        ("type", json!("axis_angle")),
        ("typo", json!(1)),
    ] {
        let mut bad = request.clone();
        bad["measurements"][0][key] = value;
        assert!(e.inspect(None, false, Some(&bad)).is_err(), "{bad}");
    }
    for bad in [
        json!({"kind":"assembly","limit":1,"measurements":[m]}),
        json!({"kind":"assembly","measurements":[m,m]}),
        json!({"kind":"assembly","measurements":[{"id":"d","a":"a","b":"b","type":"projected_displacement","da":[0,0,0]}]}),
    ] {
        assert!(e.inspect(None, false, Some(&bad)).is_err(), "{bad}");
    }
    assert!(e.inspect(Some("a"), false, Some(&request)).is_err());
}

#[test]
fn signed_angles_project_about_local_normals_and_never_fabricate_a_singular_value() {
    let e = model(
        "part p=box(2,3,4);instance a=place(p,(8,2,5),y,90);instance b=place(p);mate fix=ground(a);mate j=revolute(a,b,angle=0)",
    );
    let q = json!({"kind":"motion","steps":3,"duration":2,
        "drives":[{"joint":"j","coordinate":"angle","from":-50,"to":50}],
        "measurements":[
            {"id":"yaw","type":"signed_angle","a":"a","b":"b","da":[1,0,2],"db":[1,0,-1],"normal":[0,0,3]},
            {"id":"reverse","type":"signed_angle","a":"a","b":"b","da":[1,0,0],"db":[1,0,0],"normal":[0,0,-1]},
            {"id":"edge","type":"signed_angle","a":"a","b":"b","da":[0,1,0],"db":[1,0,0],"normal":[1,0,0],"range":[-180,180]}]});
    let r = inspect(&e, q.clone());
    for (i, f) in r["frames"].as_array().unwrap().iter().enumerate() {
        let angle = 50. * i as f64 - 50.;
        let m = &f["measurements"];
        assert!((m[0]["value"].as_f64().unwrap() - angle).abs() < 1e-6);
        assert!((m[1]["value"].as_f64().unwrap() + angle).abs() < 1e-6);
    }
    assert_eq!(r["first_measurement_issue"]["index"], 1);
    assert_eq!(r["measurement_summary"][2]["status"], "unresolved");
    assert_eq!(r["measurement_summary"][2]["unchecked"], 1);
    assert!(r["frames"][1]["measurements"][2].get("value").is_none());
    let mut invalid = q;
    invalid["measurements"][0]["normal"] = json!([0, 0, 0]);
    assert!(e.inspect(None, false, Some(&invalid)).is_err());
}
