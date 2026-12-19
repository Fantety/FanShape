//! Joint coordinates are local to the supplied datums, including when B is grounded.
use induforge_core::Engine;
use induforge_kernel::geometry::{Frame, norm, sub};
use induforge_occt::OcctKernel;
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
