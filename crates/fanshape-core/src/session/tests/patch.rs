use super::*;
use crate::Engine;
use fanshape_occt::OcctKernel;

fn session() -> Session<Engine<OcctKernel>> {
    Session::new(Engine::new(OcctKernel::new().unwrap()))
}
const BASE: &str = "param w=80\npart plate=box(w,50,8) # 原件";
const EDIT: &str = "extend plate | hole(d=10,tag=bore) | chamfer(top_outer,1)\npart cover=box(w,50,3) | move(0,0,20)";

#[test]
fn checked_batch_replays_one_snapshot_and_rejects_stale_edits() {
    let mut s = session();
    let temp = tempfile::tempdir().unwrap();
    let saved = temp.path().join("model.iforge");
    let edit = json!({"patch":EDIT,"base_revision":1});
    assert_eq!(s.call("eval", edit.clone())["state_changed"], false);
    s.call("eval", json!({"code":BASE,"out":[saved]}));
    s.call("tx", json!({"action":"checkpoint","tag":"before"}));
    for bad in [
        json!({"patch":EDIT}),
        json!({"base_revision":1}),
        json!({"patch":null,"code":BASE}),
        json!({"patch":"","base_revision":1}),
        json!({"patch":EDIT,"base_revision":1.1}),
        json!({"patch":EDIT,"base_revision":0}),
    ] {
        let r = s.call("eval", bad);
        assert_eq!(r["state_changed"], false, "{r}");
    }
    for (key, value) in [
        ("set", json!({})),
        ("code", json!(BASE)),
        ("file", json!(saved)),
        ("mode", json!("layout")),
        ("base_dir", json!(".")),
        ("asset_updates", json!({})),
        ("cache", json!("x")),
        ("bundle", json!("y")),
    ] {
        let mut bad = edit.clone();
        bad[key] = value;
        let r = s.call("eval", bad);
        assert_eq!(r["state_changed"], false, "{r}");
    }
    for patch in [
        "part ok=cyl(2,3)\nextend plate | hole(d=999)",
        "let a=b\nlet b=a",
        "extend plate | move(0,0,1)\npart bad=box(nope,1,3)",
    ] {
        let err = s.call(
            "eval",
            json!({"patch":patch,"base_revision":1,"out":[saved]}),
        );
        assert_eq!(err["state_changed"], false, "{err}");
        assert!(err.get("stale").is_none());
        assert_eq!(s.history.len(), 1);
        assert_eq!(s.current.as_ref().unwrap().snapshot.source.as_ref(), BASE);
        assert_eq!(fs::read_to_string(&saved).unwrap(), BASE);
        assert!(
            (s.call("inspect", json!({}))["parts"]["plate"]["volume"]
                .as_f64()
                .unwrap()
                - 32000.)
                .abs()
                < 1e-6
        );
    }
    let ok = s.call("eval", edit.clone());
    assert_eq!(ok["revision"], 2, "{ok}");
    assert_eq!(ok["stale"], json!([saved]));
    assert_eq!(s.history.len(), 2);
    let stale = s.call("eval", edit.clone());
    assert_eq!(stale["error"]["code"], "E_REVISION");
    assert_eq!(stale["state_changed"], false);
    let merged = s.current.as_ref().unwrap().snapshot.source.clone();
    assert_eq!(
        &*merged,
        "param w=80\npart plate=box(w,50,8) | hole(d=10,tag=bore) | chamfer(top_outer,1) # 原件\npart cover=box(w,50,3) | move(0,0,20)"
    );
    assert_eq!(s.call("tx", json!({"action":"undo"}))["revision"], 3);
    assert_eq!(&*s.current.as_ref().unwrap().snapshot.source, BASE);
    assert_eq!(s.call("eval", edit)["error"]["code"], "E_REVISION");
    let ok=s.call("eval",json!({"patch":EDIT,"base_revision":3,"profile":true,"out":[saved,temp.path().join("missing/x.step")]}));
    assert_eq!(ok["error"]["code"], "E_EXPORT", "{ok}");
    assert_eq!(ok["revision"], 4);
    assert_eq!(ok["state_changed"], true);
    assert!(ok["profile"]["build_ms"].is_number());
    assert_eq!(fs::read_to_string(&saved).unwrap(), &*merged);
    let mut cold = session();
    cold.call("eval", json!({"file":saved}));
    for live in [&mut cold, &mut s] {
        assert_eq!(live.call("eval", json!({"set":{"w":110}}))["valid"], true);
    }
    assert_eq!(
        cold.call("inspect", json!({}))["parts"],
        s.call("inspect", json!({}))["parts"]
    );
    assert_eq!(
        s.call("tx", json!({"action":"rollback","tag":"before"}))["revision"],
        6
    );
    assert_eq!(&*s.current.as_ref().unwrap().snapshot.source, BASE);
    s.call("tx", json!({"action":"reset"}));
    assert_eq!(
        s.call("eval", json!({"patch":EDIT,"base_revision":7}))["state_changed"],
        false
    );
}

#[test]
fn locked_subproject_is_not_reread_or_replaced_by_a_patch() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let model = dir.join("paired.iforge");
    let dep = dir.join("locating-unit.iforge");
    fs::write(
        &model,
        include_bytes!("../../../../../examples/paired-units.iforge"),
    )
    .unwrap();
    fs::write(
        &dep,
        include_bytes!("../../../../../examples/locating-unit.iforge"),
    )
    .unwrap();
    let mut s = session();
    let first = s.call("eval", json!({"file":model}));
    assert_eq!(first["valid"], true, "{first}");
    fs::write(&dep, "part changed=cyl(2,3)").unwrap();
    let next = s.call(
        "eval",
        json!({"patch":"extend plate | fillet(vertical,1)","base_revision":1,"out":[model,dep]}),
    );
    assert_eq!(next["state_changed"], true, "{next}");
    assert_eq!(next["failures"].as_array().unwrap().len(), 2);
    assert_eq!(fs::read_to_string(&dep).unwrap(), "part changed=cyl(2,3)");
    assert_eq!(s.call("eval", json!({"set":{"pitch":56}}))["valid"], true);
    assert_eq!(s.call("tx", json!({"action":"undo"}))["revision"], 4);
    assert_eq!(
        s.call(
            "eval",
            json!({"patch":"extend unit | move(1,0,0)","base_revision":4})
        )["state_changed"],
        false
    );
}

#[test]
fn patch_projection_tracks_occurrences_not_source_names() {
    let mut s = session();
    let first = s.call(
        "eval",
        json!({"code":include_str!("../../../../../examples/fixture.iforge")}),
    );
    assert!(first.get("placements").is_none());
    let r = s.call(
        "eval",
        json!({"base_revision":1,"patch":"extend dowel | hole(d=2)"}),
    );
    assert_eq!(r["edited"], json!(["dowel"]), "{r}");
    assert_eq!(r["rebuilt"], r["edited"]);
    assert_eq!(r["unchanged"], 1);
    assert!(r["assembly"].get("definitions").is_none());
    assert_eq!(r["validation"].as_object().unwrap().len(), 2);
    for name in ["pin_a", "pin_b"] {
        assert_eq!(r["parts"][name]["definition"], "dowel");
        assert_eq!(r["parts"][name]["change"], "definition_rebuilt");
        assert!(r["parts"][name]["pose"]["origin"][0].is_number());
    }
    let hidden = s.call(
        "eval",
        json!({"base_revision":2,"patch":"part spare=cyl(2,20)"}),
    );
    assert_eq!(hidden["unplaced"], json!(["spare"]), "{hidden}");
    assert_eq!(hidden["parts"], json!({}));
    assert_eq!(hidden["unchanged"], 3);
    let lift = s.call("eval", json!({"set":{"lift":3}}));
    assert_eq!(lift["rebuilt"], json!([]));
    assert_eq!(lift["assembly"]["changed_instances"], json!(["pin_b"]));
    assert!(lift.get("placements").is_none());
}

#[test]
fn patch_diagnostics_and_source_use_only_committed_local_declarations() {
    let mut s = session();
    let q = json!({"query":{"kind":"source","name":"plate"}});
    assert!(s.call("inspect", q.clone()).get("error").is_some());
    let d = format!("part plate=box(w, #{}\n50,8)", "汉".repeat(3000));
    let src = format!("param w=80\nlet radius=w/2\n{d} # tail");
    assert_eq!(s.call("eval", json!({"code":src}))["valid"], true);
    let a = s.call("inspect", q.clone());
    let next = a["next_offset"].as_u64().unwrap();
    assert!((8190..=8192).contains(&next));
    let b = s.call(
        "inspect",
        json!({"query":{"kind":"source","name":"plate","offset":next}}),
    );
    assert_eq!(
        a["source"].as_str().unwrap().to_owned() + b["source"].as_str().unwrap(),
        d
    );
    assert_eq!(a["line"], 3);
    assert_eq!(b["truncated"], false);
    for bad in [
        json!({"query":{"kind":"source","name":"plate","offset":next-1}}),
        json!({"query":{"kind":"source","name":"plate","file":"a.iforge"}}),
        json!({"query":q["query"],"file":"a.step"}),
        json!({"query":q["query"],"part":"plate"}),
        json!({"query":q["query"],"lint":true}),
        json!({"query":{"kind":"source","name":"../model"}}),
    ] {
        assert_eq!(s.call("inspect", bad)["state_changed"], false);
    }
    let err = s.call(
        "eval",
        json!({"base_revision":1,"patch":"param bore=900\nextend plate | hole(d=bore)"}),
    );
    assert_eq!(err["edit"]["target"], "plate", "{err}");
    assert_eq!(err["edit"]["patch_line"], 2, "{err}");
    assert_eq!(err["edit"]["source_line"], 4);
    assert_eq!(s.call("inspect", q.clone()), a);
    let ok = s.call(
        "eval",
        json!({"base_revision":1,"patch":"param bore=4\nextend plate | hole(d=bore)"}),
    );
    assert_eq!(ok["changed"]["bore"], json!([null, 4.0]));
    assert_eq!(s.call("inspect", q)["revision"], 2);
    assert_eq!(
        s.call("inspect", json!({"query":{"kind":"source","name":"bore"}}))["source"],
        "param bore=4"
    );
    assert_eq!(
        s.call(
            "inspect",
            json!({"query":{"kind":"source","name":"radius"}})
        )["kind"],
        "let"
    );
}

#[test]
fn patch_projection_never_truncates_the_committed_receipt() {
    let mut s = session();
    s.call("eval", json!({"code":BASE}));
    let additions = (0..34)
        .map(|i| format!("part stud{i}=box(w,2,3)\n"))
        .collect::<String>();
    let r = s.call("eval", json!({"patch":additions,"base_revision":1}));
    assert_eq!(r["truncated"]["parts"]["total"], 34, "{r}");
    assert_eq!(r["validation"].as_object().unwrap().len(), 32);
    assert_eq!(s.current.as_ref().unwrap().report.validation.len(), 35);
    assert_eq!(
        s.call("inspect", json!({}))["parts"]
            .as_object()
            .unwrap()
            .len(),
        35
    );
}

#[test]
fn patch_reuse_keeps_lines_for_diagnostics_and_cold_geometry() {
    let base = (0..20)
        .map(|i| format!("part p{i}=box(12,10,5) # {i}\n"))
        .collect::<String>();
    let mut reference = None;
    for (operation, expected, line) in [("hole(d=4)", 1, 20), ("hole(\n  d=4)", 20, 21)] {
        let mut s = session();
        s.call("eval", json!({"code":base}));
        let r = s.call(
            "eval",
            json!({"patch":format!("extend p0 | {operation}"),"base_revision":1}),
        );
        assert_eq!(r["rebuilt"].as_array().unwrap().len(), expected, "{r}");
        assert_eq!(r["unchanged"], 20 - expected);
        assert_eq!(r["validation"].as_object().unwrap().len(), expected);
        let parts = s.call("inspect", json!({}))["parts"].clone();
        assert_eq!(reference.get_or_insert_with(|| parts.clone()), &parts);
        let written = base.replacen(" # 0", &format!(" | {operation} # 0"), 1);
        let mut cold = session();
        assert_eq!(cold.call("eval", json!({"code":written}))["parts"], parts);
        let bad = s.call(
            "eval",
            json!({"patch":"extend p19 | hole(d=999)","base_revision":2}),
        );
        assert_eq!(bad["edit"]["source_line"], line, "{bad}");
        assert_eq!(bad["edit"]["target"], "p19");
    }
}

#[test]
fn patch_distinguishes_a_follower_pose_from_a_rebuilt_definition() {
    let mut s = session();
    let code = "part seat=box(10,12,8)\npart pin=cyl(2,3)\nlet face=datum_plane(seat,faces(type=plane,normal=z),u=x)\ninstance base=place(seat)\ninstance follower=place(pin,frame=face)";
    let r = s.call("eval", json!({"code":code}));
    assert_eq!(r["valid"], true, "{r}");
    let r = s.call(
        "eval",
        json!({"patch":"extend seat | move(0,0,4)","base_revision":1}),
    );
    assert_eq!(r["rebuilt"], json!(["seat"]), "{r}");
    assert_eq!(r["parts"]["base"]["change"], "definition_rebuilt");
    assert_eq!(r["parts"]["follower"]["change"], "pose_only");
    assert_eq!(r["parts"]["follower"]["pose"]["origin"][2], 8.0);
}

#[test]
fn patch_incomplete_validation_never_replaces_the_snapshot() {
    let mut partial = receipt(1.);
    partial.validation.clear();
    let mut s = Session::new(Scripted(VecDeque::from([
        Response::Built(receipt(1.)),
        Response::Built(partial),
    ])));
    let code = "param t=1;part p=box(1,1,t)";
    s.call("eval", json!({"code":code}));
    let r = s.call(
        "eval",
        json!({"patch":"extend p | move(1,0,0)","base_revision":1}),
    );
    assert_eq!(r["error"]["code"], "E_KERNEL");
    assert_eq!(r["state_changed"], false);
    assert_eq!(s.current.unwrap().snapshot.source.as_ref(), code);
    assert_eq!(s.history.len(), 1);
}
