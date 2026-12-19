//! Static assembly from local datums. No checks rely on permanent topology IDs.
use induforge_core::{Engine, session::Session};
use induforge_kernel::geometry::{Frame, cross, dot, norm, sub};
use induforge_occt::OcctKernel;
use serde_json::{Value as Json, json};

type Model = Engine<OcctKernel>;
const FIXTURE: &str = include_str!("../../../examples/fixture.iforge");
fn engine() -> Model {
    Engine::new(OcctKernel::new().unwrap())
}
fn query(e: &Model, part: Option<&str>, q: Json) -> Json {
    e.inspect(part, false, Some(&q)).unwrap()
}
fn scene(e: &Model) -> Json {
    query(e, None, json!("assembly"))
}
fn xyz(v: &Json) -> [f64; 3] {
    serde_json::from_value(v.clone()).unwrap()
}
fn near(a: [f64; 3], b: [f64; 3]) {
    assert!(norm(sub(a, b)) < 1e-6, "{a:?} vs {b:?}");
}
fn pose(q: &Json, id: &str) -> Frame {
    let p = &q["instances"][id]["pose"];
    let (u, v) = (xyz(&p["u"]), xyz(&p["v"]));
    near(cross(u, v), xyz(&p["normal"]));
    Frame::new(xyz(&p["origin"]), u, v).unwrap()
}
#[test]
fn definitions_and_world_occurrences_have_separate_lifetimes() {
    let mut e = engine();
    let legacy = "param span=30;part block=box(12,8,4)|hole(d=2,tag=bore);part spare=cyl(3,4)";
    let a = e.rebuild(legacy.into()).unwrap();
    assert!(a.get("assembly").is_none());
    assert!(e.inspect(None, false, Some(&json!("assembly"))).is_err());
    let code = format!(
        "{legacy};instance left=place(block);instance right=place(block,at=(span,3,4),axis=y,angle=90)"
    );
    let b = e.rebuild(code.clone()).unwrap();
    assert_eq!(b["rebuilt"], json!([]));
    assert_eq!(b["assembly"]["instances"], 2);
    assert_eq!(b["parts"]["left"], a["parts"]["block"]);
    assert!(e.inspect(Some("spare"), false, None).is_err());
    near(xyz(&b["parts"]["right"]["centroid"]), [30., 3., 4.]);
    near(xyz(&b["parts"]["right"]["size"]), [4., 8., 12.]);
    let hole = || json!({"kind":"features","type":"hole","unique":true});
    let facts = query(&e, Some("right"), hole());
    near(xyz(&facts["features"][0]["axis"]), [1., 0., 0.]);
    let edges = query(&e, Some("right"), json!("edges"));
    assert!(
        edges["edges"]
            .as_array()
            .unwrap()
            .iter()
            .any(|edge| edge["origins"] == json!([1]))
    );
    assert_eq!(edges["tags"]["bore"], 1);
    let c = e.rebuild(code.replace("span=30", "span=60")).unwrap();
    assert_eq!(c["rebuilt"], json!([]));
    assert_eq!(c["assembly"]["changed_instances"], json!(["right"]));
    let after = query(&e, Some("right"), hole());
    let start = |f: &Json| xyz(&f["features"][0]["start"]);
    near(sub(start(&after), start(&facts)), [30., 0., 0.]);
    let d = e.rebuild(legacy.into()).unwrap();
    assert_eq!(d["rebuilt"], json!([]));
    assert_eq!(a["parts"], d["parts"]);
    assert!(e.inspect(Some("right"), false, None).is_err());
}
#[test]
fn fixture_reuses_definitions_and_follows_rotated_axes() {
    let mut s = Session::new(engine());
    let r = s.call("eval", json!({"code":FIXTURE}));
    assert_eq!(r["rebuilt"], json!(["dowel", "plate"]));
    assert_eq!(r["assembly"]["dof"], 2);
    let lift = s.call("eval", json!({"set":{"lift":3}}));
    assert_eq!(lift["rebuilt"], json!([]));
    assert_eq!(lift["assembly"]["changed_instances"], json!(["pin_b"]));
    assert_eq!(lift["parts"].as_object().unwrap().len(), 1);
    let seated = s.call(
        "inspect",
        json!({"query":{"kind":"interference","a":"base","b":"pin_a"}}),
    );
    assert_eq!(seated["state"], "contact", "{seated}");
    for tilt in [-45., 90., 151., 180.] {
        let tilted = s.call("eval", json!({"set":{"tilt":tilt}}));
        assert_eq!(tilted["rebuilt"], json!([]), "{tilted}");
        let q = s.call("inspect", json!({"query":{"kind":"assembly"}}));
        let base = pose(&q, "base");
        assert_eq!(q["dof"], 2, "{q}");
        assert_eq!(q["mates"]["seat_b"]["rank_gain"], 1);
        for (name, offset) in [("pin_a", [-24., 0., 0.]), ("pin_b", [24., 0., 3.])] {
            let p = pose(&q, name);
            near(base.local(p.origin()), offset);
            near(p.normal(), base.normal());
        }
        let check = s.call(
            "inspect",
            json!({"query":{"kind":"interference","a":"base","b":"pin_b"}}),
        );
        assert_eq!(check["state"], "separated", "{check}");
        assert!((check["distance"].as_f64().unwrap() - 0.2).abs() < 1e-6);
    }
    let bigger = s.call("eval", json!({"set":{"diameter":9}}));
    assert_eq!(bigger["rebuilt"], json!(["dowel"]));
    assert_eq!(
        bigger["assembly"]["changed_instances"],
        json!(["pin_a", "pin_b"])
    );
    let hit = s.call(
        "inspect",
        json!({"query":{"kind":"interference","a":"base","b":"pin_b"}}),
    );
    assert_eq!(hit["state"], "penetrating", "{hit}");
    assert!(
        (hit["common_volume"].as_f64().unwrap()
            - std::f64::consts::PI * (4.5 * 4.5 - 4.2 * 4.2) * 5.)
            .abs()
            < 1e-6
    );
}
#[test]
fn each_mate_reduces_only_its_independent_rigid_modes() {
    let mut e = engine();
    let head = "part p=box(5,6,7);instance a=place(p,frame=datum((4,8,-2),(0,1,0),(0,0,1)));instance b=place(p,(9,12,7),(2,-1,4),31);mate g=ground(a);";
    for (call, dof) in [
        ("mate_point(a,b,(1,2,3),(2,-1,0))", 3),
        ("mate_plane(a,b,z,z,offset=6)", 3),
        ("mate_axis(a,b,z,z,pa=(2,0,0),pb=(0,3,0),flip=true)", 2),
        ("mate_parallel(a,b,z,x)", 4),
        ("mate_angle(a,b,z,x,63)", 5),
        ("mate_angle(a,b,z,x,180)", 4),
        ("mate_angle(a,b,z,x,0)", 4),
        ("mate_offset(a,b,z,-7)", 5),
    ] {
        e.rebuild(format!("{head}mate m={call}")).unwrap();
        let q = scene(&e);
        assert_eq!(q["dof"], dof, "{call}: {q}");
        assert_eq!(q["drift_dof"], 0);
        let (a, b) = (pose(&q, "a"), pose(&q, "b"));
        let gap = a.local(b.origin());
        match q["mates"]["m"]["kind"].as_str().unwrap() {
            "mate_point" => near(a.transform([1., 2., 3.]), b.transform([2., -1., 0.])),
            "mate_plane" => {
                near(a.normal(), b.normal().map(|x| -x));
                assert!((gap[2] - 6.).abs() < 1e-7);
            }
            "mate_axis" => {
                near(a.normal(), b.normal().map(|x| -x));
                let [x, y, _] = a.local(b.transform([0., 3., 0.]));
                near([x, y, 0.], [2., 0., 0.]);
            }
            "mate_parallel" => near(a.normal(), b.u()),
            "mate_angle" => {
                let angle = if dof == 5 {
                    63_f64
                } else if call.ends_with("180)") {
                    180.
                } else {
                    0.
                };
                assert!((dot(a.normal(), b.u()) - angle.to_radians().cos()).abs() < 1e-7);
            }
            "mate_offset" => assert!((gap[2] + 7.).abs() < 1e-7),
            _ => unreachable!(),
        }
    }
}
#[test]
fn drift_redundancy_and_gauge_are_component_local() {
    let mut e = engine();
    let code = "part p=box(2,3,5);instance a=place(p);instance b=place(p);instance c=place(p);instance d=place(p);mate first=mate_point(a,b);mate again=mate_point(b,a);mate axis=mate_parallel(a,b,z,z);mate g=ground(c);mate also=ground(c)";
    e.rebuild(code.into()).unwrap();
    let q = scene(&e);
    assert_eq!(q["dof"], 13);
    assert_eq!(q["drift_dof"], 12);
    assert_eq!(q["redundant"], json!(["again", "also"]));
    let q = query(&e, Some("b"), json!("assembly"));
    assert_eq!(q["dof"], 7);
    assert_eq!(q["drift_dof"], 6);
    assert_eq!(q["components"].as_array().unwrap().len(), 1);
    assert_eq!(q["instances"].as_object().unwrap().len(), 1);
    assert_eq!(q["mates"].as_object().unwrap().len(), 3);
}
#[test]
fn failed_candidates_preserve_solved_scene_and_distinguish_certificates() {
    let mut e = engine();
    let src =
        "part p=box(4,4,4);instance a=place(p);instance b=place(p,(12,0,0));mate g=ground(a);";
    e.rebuild(src.into()).unwrap();
    let previous = scene(&e);
    for bad in [
        "mate q=ground(b);mate err=mate_point(a,b)",
        "mate one=mate_offset(a,b,x,8);mate err=mate_offset(a,b,x,2)",
        "mate one=mate_angle(a,b,x,y,53);mate err=mate_parallel(b,a,y,x)",
        "mate one=mate_point(a,b);mate err=mate_point(b,a,(1,0,0),(0,0,0))",
    ] {
        let err = e.rebuild(format!("{src}{bad}")).unwrap_err();
        assert_eq!(err.code, "E_ASSEMBLY_CONFLICT");
        assert_eq!(err.assembly.unwrap().object_path, "assembly/mates/err");
        assert_eq!(scene(&e), previous);
    }
    let err = e
        .rebuild(format!(
            "{src}mate one=mate_angle(a,b,x,x,30);mate two=mate_angle(a,b,y,x,30)"
        ))
        .unwrap_err();
    assert_eq!(err.code, "E_ASSEMBLY_CONVERGENCE");
    for bad in [
        "instance c=place(p,axis=(0,0,0))",
        "instance c=place(p,frame=datum((1,2,3)),angle=20)",
        "mate m=mate_angle(a,b,x,x,181)",
        "mate m=mate_offset(a,b,(0,0,0),4)",
        "mate m=mate_point(a,b,(0,0))",
    ] {
        assert_eq!(e.rebuild(format!("{src}{bad}")).unwrap_err().code, "E_TYPE");
    }
    assert_eq!(scene(&e), previous);
}
#[test]
fn shared_instances_remain_distinct_on_exchange_even_when_coincident() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = Session::new(engine());
    let src = "part p=box(2,3,4);instance a=place(p);instance b=place(p);instance c=place(p,(1,5,12),x,90)";
    let out = [dir.path().join("all.step"), dir.path().join("all.brep")];
    let r = s.call("eval", json!({"code":src,"out":out}));
    assert!(r.get("error").is_none(), "{r}");
    for path in out {
        let file = s.call("inspect", json!({"file":path}));
        assert_eq!(file["asset"]["solids"], 3, "{file}");
        let members = file["members"].as_array().unwrap();
        assert_eq!(
            members
                .iter()
                .filter(|m| norm(xyz(&m["summary"]["centroid"])) < 1e-6)
                .count(),
            2
        );
        assert!(
            members
                .iter()
                .any(|m| norm(sub(xyz(&m["summary"]["centroid"]), [1., 5., 12.])) < 1e-6)
        );
    }
    let overlap = s.call(
        "inspect",
        json!({"query":{"kind":"interference","a":"a","b":"b"}}),
    );
    assert_eq!(overlap["state"], "penetrating");
    assert!((overlap["common_volume"].as_f64().unwrap() - 24.).abs() < 1e-6);
}
#[test]
fn a_locked_axis_and_angle_from_a_polar_seed_define_a_rigid_pose() {
    let mut e = engine();
    for degrees in [0., 37., 132., 180.] {
        let code = format!(
            "part bar=box(2,3,4);instance a=place(bar);instance b=place(bar);mate g=ground(a);mate center=mate_axis(a,b,z,z);mate lift=mate_offset(a,b,z,12);mate twist=mate_angle(a,b,x,x,{degrees})"
        );
        e.rebuild(code.clone()).unwrap();
        let q = scene(&e);
        assert_eq!(q["dof"], 0, "{q}");
        near(pose(&q, "b").origin(), [0., 0., 12.]);
        assert!((pose(&q, "b").u()[0] - f64::to_radians(degrees).cos()).abs() < 1e-7);
        let mut cold = engine();
        cold.rebuild(code).unwrap();
        assert_eq!(q, scene(&cold));
    }
}
#[test]
fn chained_moving_datums_with_reversed_anchor_and_off_axis_points() {
    let mut e = engine();
    let src="part p=box(4,5,6);instance a=place(p,(1,20,8),(2,1,1),23);instance b=place(p,(12,4,5),y,16);instance c=place(p,(8,3,1),z,-45);
    mate g=ground(c);mate ab=mate_axis(a,b,(1,1,1),z,(2,4,1),(-5,2,7));mate lift=mate_offset(a,b,(1,1,1),4,(2,4,1),(-5,2,7));
    mate bc=mate_point(b,c,(2,6,1),(-2,1,4));mate normals=mate_parallel(b,c,z,x)";
    e.rebuild(src.into()).unwrap();
    let q = scene(&e);
    let (a, b, c) = (pose(&q, "a"), pose(&q, "b"), pose(&q, "c"));
    near(b.transform([2., 6., 1.]), c.transform([-2., 1., 4.]));
    near(b.normal(), c.u());
    near(
        sub(b.transform([-5., 2., 7.]), a.transform([2., 4., 1.])),
        c.u().map(|v| 4. * v),
    );
    assert_eq!(q["dof"], 2, "{q}");
}
#[test]
fn budgets_and_invalid_selection_leave_the_previous_assembly_queryable() {
    let mut e = engine();
    e.rebuild("part p=box(2,2,2);instance a=place(p);instance b=place(p)".into())
        .unwrap();
    let previous = scene(&e);
    let bad = e
        .inspect(Some("p"), false, Some(&json!("assembly")))
        .unwrap_err();
    assert_eq!(bad.selection.unwrap().candidates, ["a", "b"]);
    let mut src = "part p=box(2,2,2);".to_string();
    for i in 0..129 {
        src.push_str(&format!("instance i{i}=place(p);"));
    }
    assert_eq!(e.rebuild(src).unwrap_err().code, "E_BUDGET");
    let mut src = "part p=cyl(1,3);instance root=place(p);mate g=ground(root);".to_string();
    for i in 0..17 {
        src.push_str(&format!(
            "instance i{i}=place(p);mate m{i}=mate_axis(root,i{i},z,z);"
        ));
    }
    assert_eq!(e.rebuild(src).unwrap_err().code, "E_BUDGET");
    assert_eq!(scene(&e), previous);
}

fn step_colors(path: &std::path::Path) -> Vec<[u8; 3]> {
    let step = std::fs::read_to_string(path).unwrap();
    let mut colors: Vec<_> = step
        .split("COLOUR_RGB('',")
        .skip(1)
        .map(|item| {
            let rgb: Vec<_> = item
                .split(')')
                .next()
                .unwrap()
                .split(',')
                .map(|n| (n.trim().parse::<f64>().unwrap() * 255.).round() as u8)
                .collect();
            <[u8; 3]>::try_from(rgb).unwrap()
        })
        .collect();
    assert_eq!(step.matches("STYLED_ITEM(").count(), colors.len());
    colors.sort();
    colors
}
#[test]
fn instance_and_ordinary_part_styles_survive_pose_changes_and_focused_export() {
    let dir = tempfile::tempdir().unwrap();
    let mut e = engine();
    e.rebuild(FIXTURE.to_owned()).unwrap();
    let first = scene(&e);
    let names = ["base", "pin_a", "pin_b"];
    let mut colors = Vec::new();
    for (i, name) in names.iter().enumerate() {
        let color = induforge_render::color(i);
        assert_eq!(first["instances"][name]["color_rgb"], json!(color));
        colors.push(color);
    }
    colors.sort();
    assert!(colors.windows(2).all(|c| c[0] != c[1]));
    e.rebuild(
        FIXTURE
            .replace("tilt = 0", "tilt = 37")
            .replace("lift = 0", "lift = 7"),
    )
    .unwrap();
    let all = dir.path().join("all.step");
    e.export(&all, None, "iso", 256).unwrap();
    assert_eq!(step_colors(&all), colors);
    let step = std::fs::read_to_string(&all).unwrap();
    for name in names {
        assert!(step.contains(&format!("PRODUCT('{name}',")));
        let focused = query(&e, Some(name), json!("assembly"));
        let rgb = &focused["instances"][name]["color_rgb"];
        assert_eq!(rgb, &first["instances"][name]["color_rgb"]);
        let one = dir.path().join(format!("{name}.stp"));
        e.export(&one, Some(name), "quad", 256).unwrap();
        assert_eq!(json!(step_colors(&one)), json!([rgb]));
    }
    e.rebuild("part z=box(3,4,5);part a=cyl(2,4)|move(8,0,0)".into())
        .unwrap();
    e.export(&all, None, "top", 128).unwrap();
    assert_eq!(
        step_colors(&all),
        [induforge_render::color(0), induforge_render::color(1)]
    );
    e.export(&all, Some("z"), "iso", 128).unwrap();
    assert_eq!(step_colors(&all), [induforge_render::color(1)]);
}
