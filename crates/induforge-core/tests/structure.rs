//! World-space structural facts; no operation tags or construction history.
use induforge_core::{Engine, session::Session};
use induforge_occt::OcctKernel;
use serde_json::{Value as V, json};
use std::collections::BTreeSet;

type Model = Engine<OcctKernel>;
fn model(code: &str) -> Model {
    let mut e = Engine::new(OcctKernel::new().unwrap());
    e.rebuild(code.into()).unwrap();
    e
}
fn query(e: &Model, q: V) -> V {
    e.inspect(None, false, Some(&q)).unwrap()
}
fn list(v: &V) -> &[V] {
    v.as_array().unwrap_or_else(|| panic!("not an array: {v}"))
}
fn near(v: &V, x: f64) {
    assert!((v.as_f64().unwrap() - x).abs() < 0.001, "{v} != {x}");
}
fn find<'a>(v: &'a V, k: &str, x: &str) -> &'a V {
    list(v)
        .iter()
        .find(|s| s[k] == x)
        .unwrap_or_else(|| panic!("no {k}={x} in {v}"))
}
const SHAFT: &str = include_str!("../../../examples/shaft.iforge");
const MIXED: &str = include_str!("../../../examples/mixed-mount.iforge");
const KEYED: &str = include_str!("../../../examples/keyed-flange.iforge");
const BOSSES: &str = include_str!("../../../examples/repeated-bosses.iforge");
const SEATS: &str = include_str!("../../../examples/repeated-seats.iforge");
const HOLLOW: &str = include_str!("../../../examples/hollow-spindle.iforge");
const CASING: &str = include_str!("../../../examples/variable-casing.iforge");
#[test]
fn shoulders_require_connected_full_rims() {
    let e = model(SHAFT);
    let r = query(
        &e,
        json!({"kind":"relations","type":"coaxial","detail":true,"unique":true}),
    );
    let a = &r["relations"][0];
    assert_eq!(a["kind"], "stepped_shaft");
    near(&a["length"], 90.);
    assert_eq!(list(&a["evidence"]["walls"]).len(), 4);
    for (seg, (x, y, d)) in
        list(&a["outer_segments"])
            .iter()
            .zip([(0., 20., 20.), (20., 55., 30.), (55., 90., 20.)])
    {
        near(&seg["range"][0], x);
        near(&seg["range"][1], y);
        near(&seg["diameter"], d);
    }
    near(&a["inner_segments"][0]["range"][0], 72.);
    assert_eq!(a["inner_segments"][0]["termination"], "blind");
    let h = query(&e, json!("structure"));
    assert_eq!(h["candidates"][0]["status"], "candidate");
    assert_eq!(h["symmetries"][0]["kind"], "continuous_rotation");
    for src in [
        "part p=box(50,40,10)|add(cyl(5,8,z0=4))|add(cyl(8,8,z0=-12))",
        "part p=box(50,40,10)|hole(d=6,at=[(0,0),(10,0)])",
        "part p=cyl(20,20)|cut(cyl(4,50)|rotate(y,90))",
    ] {
        let r = query(&model(src), json!("structure"));
        assert!(
            list(&r["coaxial"])
                .iter()
                .all(|a| a["kind"] != "stepped_shaft")
        );
    }
}
#[test]
fn local_symmetry_does_not_imply_solid_symmetry() {
    for (source, status) in [
        (KEYED, "rejected"),
        (include_str!("../../../examples/flange.iforge"), "verified"),
    ] {
        let e = model(source);
        let light = query(&e, json!("structure"));
        let group = find(&light["symmetries"], "kind", "rotational");
        assert_eq!(group["order"], 6);
        assert_eq!(group["solid_check"], "unchecked");
        let q = json!({"kind":"relations","type":"symmetry","id":group["id"],"mode":"full","unique":true,"detail":true});
        let v = query(&e, q);
        let r = &v["relations"][0];
        assert_eq!(r["status"], "verified");
        assert_eq!(r["solid_check"], status, "{r}");
        let mapping = list(&r["evidence"]["mapping"]);
        for column in [0, 1] {
            assert_eq!(
                mapping
                    .iter()
                    .map(|p| p[column].as_str().unwrap())
                    .collect::<BTreeSet<_>>()
                    .len(),
                6
            );
        }
        assert_eq!(light, query(&e, json!("structure")));
    }
    let e = model("part p=box(40,26,8)|rotate(x,27)|move(5,7,9)");
    let full = query(&e, json!({"kind":"structure","mode":"full"}));
    for k in ["central", "mirror", "rotational"] {
        assert_eq!(
            find(&full["symmetries"], "kind", k)["solid_check"],
            "verified"
        );
    }
}
#[test]
fn coplanar_system_preserves_specs_offsets_and_disjoint_arrays() {
    let e = model(MIXED);
    let r = query(
        &e,
        json!({"kind":"relations","type":"hole_system","unique":true,"detail":true}),
    );
    let h = &r["relations"][0];
    assert_eq!(h["count"], 9);
    assert_eq!(list(&h["families"]).len(), 3);
    let ids: BTreeSet<_> = list(&h["members"])
        .iter()
        .map(|v| v["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids.len(), 9);
    assert_eq!(list(&h["evidence"]["offsets"][0]["edge_offsets"]).len(), 4);
    let f = find(&h["families"], "hole_kind", "through");
    let mut pitches: Vec<_> = list(&f["patterns"])
        .iter()
        .map(|r| r["pitch"].as_f64().unwrap().round() as i32)
        .collect();
    pitches.sort_unstable();
    assert_eq!(pitches, [22, 26]);
    assert_eq!(find(&h["families"], "hole_kind", "counterbore")["count"], 2);
    // Neither fabricate the missing slot nor forget the two off-grid points.
    let e = model("part p=box(100,70,5)|hole(d=3,at=[(-30,0),(-20,0),(-10,0),(10,0),(26,3)])");
    let s = query(&e, json!("structure"));
    let f = &s["hole_systems"][0]["families"][0];
    // Two sets of three compete: pitches 10 and 20. Neither may win by enumeration order.
    assert_eq!(s["hole_systems"][0]["ambiguous_layout"], true);
    assert!(list(&f["patterns"]).is_empty());
    assert_eq!(list(&f["independent_centers"]).len(), 5);
    let e =
        model("part p=cyl(45,8)|hole(d=3,at=radial(5,r=18))|hole(d=3,at=radial(7,r=34,angle=9))");
    let r = query(&e, json!("structure"));
    let patterns = list(&r["hole_systems"][0]["families"][0]["patterns"]);
    assert_eq!(patterns.len(), 2, "{r}");
    near(&patterns[0]["pcd"], 68.);
    near(&patterns[1]["pcd"], 36.);
}
#[test]
fn exact_patch_checks_reject_false_copies_and_support_rotation() {
    let e = model(
        "part p=box(70,50,10)|pocket(polygon([(-6,-5),(6,-5),(4,5),(-6,5)]),3,at=(-15,0))|pocket(polygon([(-6,-5),(6,-5),(6,5),(-4,5)]),3,at=(15,0))",
    );
    let r = query(&e, json!("structure"));
    assert!(list(&r["repetitions"]).is_empty(), "{r}");
    assert!(
        list(&r["symmetries"]).iter().any(|a| a["kind"] == "mirror"),
        "{r}"
    );
    let e = model(
        "part p=box(100,100,10)|pocket(rect(16,6),3,at=[(-28,0),(28,0)])|pocket(rect(6,16),3,at=[(0,-28),(0,28)])",
    );
    let r = query(&e, json!("structure"));
    assert_eq!(r["repetitions"][0]["orientation"], "transformed", "{r}");
    assert_eq!(list(&r["repetitions"][0]["transforms"]).len(), 4);
    assert_eq!(find(&r["symmetries"], "kind", "rotational")["order"], 4);
}
fn measure(e: &Model, face: &V, p: V) -> V {
    query(e, json!({"kind":"thickness","face":face,"point":p}))
}
fn plane(e: &Model, z: f64) -> V {
    query(
        e,
        json!({"kind":"faces","type":"plane","z":z,"unique":true}),
    )["faces"][0]["id"]
        .clone()
}
#[test]
fn probes_stop_at_the_first_exit_and_reject_uncertain_points() {
    let e = model("part p=box(60,40,14)|hole(d=10,depth=9)");
    let top = plane(&e, 7.);
    let floor = plane(&e, -2.);
    near(&measure(&e, &floor, json!([1, 0, -2]))["thickness"], 5.);
    near(&measure(&e, &top, json!([10, 0, 7]))["thickness"], 14.);
    for p in [
        json!([0, 0, 7]),
        json!([5, 0, 7]),
        json!([30, 0, 7]),
        json!([10, 1, 5]),
    ] {
        let r = measure(&e, &top, p);
        assert_eq!(r["status"], "uncertain", "{r}");
        assert!(r.get("thickness").is_none());
    }
    let e = model("part p=box(40,40,20)|cut(box(20,20,8))");
    let top = plane(&e, 10.);
    let r = measure(&e, &top, json!([2, 1, 10]));
    near(&r["thickness"], 6.);
    near(&r["exit_point"][2], 4.);
    let e = model("part p=cyl(15,18)|hole(d=20)");
    let id = query(&e, json!({"kind":"faces","radius":15,"unique":true}))["faces"][0]["id"].clone();
    near(&measure(&e, &id, json!([0, 15, 0]))["thickness"], 5.);
    // A periodic seam is not a physical trimming boundary.
    near(&measure(&e, &id, json!([15, 0, 0]))["thickness"], 5.);
    let e = model("part p=box(40,40,20)|cut(box(16,16,4)|rotate(y,30))");
    let top = plane(&e, 10.);
    let wall = measure(&e, &top, json!([0, 0, 10]));
    near(&wall["thickness"], 10. - 2. / 30f64.to_radians().cos());
    let e = model("part p=box(40,40,20)|cut(cyl(3,50)|rotate(y,90))");
    let top = plane(&e, 10.);
    // A ray grazing the bore does not cross an air interval.
    near(&measure(&e, &top, json!([0, 3, 10]))["thickness"], 20.);
    near(&measure(&e, &top, json!([0, 0, 10]))["thickness"], 7.);
    let small = query(&e, json!({"kind":"thickness","samples":1}));
    assert_eq!(small["partial"], true);
    assert!(!list(&small["unmeasured_faces"]).is_empty());
    let e = model(CASING);
    let r = query(&e, json!("thickness"));
    near(&r["min_sampled"], 2.);
    assert!(!r["max_sampled"].is_null());
    let q = json!({"kind":"relations","type":"thickness","limit":2,"offset":2,"detail":true});
    let a = query(&e, q);
    assert_eq!(a["total"], 64);
    assert_eq!(a["next_offset"], 4);
    assert_eq!(a["relations"][0]["point"], r["samples"][2]["point"]);
    let sample = find(&r["samples"], "status", "verified");
    let replay = measure(&e, &sample["face"], sample["point"].clone());
    near(&replay["thickness"], sample["thickness"].as_f64().unwrap());
}
#[test]
fn structure_exchange_and_rigid_transform() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = Session::new(Engine::new(OcctKernel::new().unwrap()));
    let paths = ["input.step", "input.brep"].map(|x| dir.path().join(x));
    for (src, expected) in [
        (HOLLOW, "shaft"),
        (BOSSES, "boss"),
        (SEATS, "slot"),
        (KEYED, "flange"),
        (MIXED, "mixed"),
        (CASING, "wall"),
    ] {
        let built = s.call(
            "eval",
            json!({"code":format!("{src} |rotate(y,36)|rotate(z,19)|move(22,31,16)"),"out":paths}),
        );
        assert!(built.get("error").is_none(), "{built}");
        let mut args = json!({"query":{"kind":"structure"}});
        for file in [None, Some(&paths[0]), Some(&paths[1])] {
            if let Some(path) = file {
                args["file"] = json!(path);
            }
            let data = s.call("inspect", args.clone());
            assert_eq!(data["revision"], built["revision"]);
            assert!(data.get("error").is_none(), "{data}");
            match expected {
                "shaft" => {
                    let a = &data["coaxial"][0];
                    assert_eq!(a["kind"], "stepped_shaft", "{a}");
                    near(&a["length"], 64.);
                    let inner = list(&a["inner_segments"]);
                    assert_eq!(inner.len(), 2);
                    assert!(inner.iter().all(|s| s["termination"] == "through"));
                    assert_eq!(inner[0]["hole"], inner[1]["hole"]);
                    assert_eq!(data["hole_count"], 1);
                }
                "boss" | "slot" => {
                    let r = &data["repetitions"];
                    for label in [
                        expected,
                        if expected == "boss" {
                            "patch"
                        } else {
                            "pocket"
                        },
                    ] {
                        let item = find(r, "feature_type", label);
                        assert_eq!(item["count"], 3);
                        near(
                            &item["patterns"][0]["pitch"],
                            if expected == "boss" { 24. } else { 26. },
                        );
                    }
                }
                "flange" => assert_eq!(find(&data["symmetries"], "kind", "rotational")["order"], 6),
                "mixed" => {
                    assert_eq!(data["hole_count"], 9);
                    assert_eq!(list(&find(&data["hole_systems"][0]["families"],"hole_kind","through")["patterns"]).len(),2);
                }
                _ => {
                    let mut wall = args.clone();
                    wall["query"] = json!({"kind":"thickness"});
                    let t = s.call("inspect", wall);
                    near(&t["min_sampled"], 2.);
                }
            }
        }
    }
}
#[test]
fn cached_relations_are_revision_local_and_summary_is_compact() {
    let mut s = Session::new(Engine::new(OcctKernel::new().unwrap()));
    let code = "param pitch=72;param tilt=0;part plate=box(90,80,6)|hole(d=3,at=grid(8,6,pitch,60));instance mounted=place(plate,axis=y,angle=tilt)";
    let build = s.call("eval", json!({"code":code}));
    assert_eq!(build["revision"], 1, "{build}");
    let q = json!({"part":"mounted","query":{"kind":"structure"}});
    let old = s.call("inspect", q.clone());
    let features = s.call(
        "inspect",
        json!({"query":{"kind":"features","detail":true,"limit":128}}),
    );
    assert!(old.to_string().len() * 2 < features.to_string().len());
    assert_eq!(old["hole_count"], 48);
    s.call("tx", json!({"action":"checkpoint","tag":"start"}));
    let bad = s.call(
        "inspect",
        json!({"query":{"kind":"relations","unique":true,"limit":1}}),
    );
    assert_eq!(bad["error"]["code"], "E_SELECTION");
    let edited = s.call("eval", json!({"set":{"tilt":90,"pitch":70}}));
    assert_eq!(edited["revision"], 2);
    let new = s.call("inspect", q.clone());
    near(&new["hole_systems"][0]["axis"][0], 1.);
    assert_ne!(new["hole_systems"], old["hole_systems"]);
    s.call("tx", json!({"action":"rollback","tag":"start"}));
    assert_eq!(s.call("inspect", q)["hole_systems"], old["hole_systems"]);
}

#[test]
fn outlier_of_the_same_spec_does_not_destroy_the_local_orbit() {
    let e = model("part p=cyl(48,10)|hole(d=4,at=radial(6,r=34,angle=9))|hole(d=4,at=(12,3))");
    let s = query(&e, json!("structure"));
    let family = &s["hole_systems"][0]["families"][0];
    assert_eq!(family["count"], 7);
    assert_eq!(family["patterns"][0]["count"], 6);
    assert_eq!(list(&family["independent_centers"]).len(), 1);
    let rot = find(&s["symmetries"], "kind", "rotational");
    let detail = query(
        &e,
        json!({"kind":"relations","id":rot["id"],"mode":"full","unique":true}),
    );
    let row = &detail["relations"][0];
    assert_eq!(row["order"], 6);
    assert_eq!(row["solid_check"], "rejected");
    assert_eq!(row["status"], "verified");
}

#[test]
fn budgeted_solid_checks_can_be_resumed_by_id() {
    let e = model("part p=cyl(50,8)|hole(d=3,at=radial(32,r=40))");
    let q = json!({"kind":"relations","type":"symmetry","mode":"full","limit":128});
    let all = query(&e, q);
    assert_eq!(all["partial"], true);
    assert!(
        list(&all["limitations"])
            .iter()
            .any(|v| v["reason"] == "solid symmetry budget")
    );
    let rows = list(&all["relations"]);
    assert_eq!(
        rows.iter()
            .filter(|r| r["solid_check"] != "unchecked")
            .count(),
        32
    );
    let target = find(&all["relations"], "solid_check", "unchecked");
    let one = query(
        &e,
        json!({"kind":"relations","mode":"full","id":target["id"],"detail":true,"unique":true}),
    );
    assert_eq!(one["partial"], false);
    assert_eq!(one["relations"][0]["solid_check"], "verified");
    assert_eq!(list(&one["relations"][0]["evidence"]["mapping"]).len(), 32);
    let compact = query(&e, json!({"kind":"relations","id":target["id"]}));
    assert_eq!(compact["relations"][0]["solid_check"], "unchecked");
}

#[test]
fn compound_arrays_fold_only_reconstructible_bores_and_keep_identity() {
    let e = model("part plate=box(100,80,12)|hole(d=4,cbore=7,cbdepth=3,at=grid(6,4,80,60))");
    let compact = query(&e, json!("structure"));
    let features = query(&e, json!({"kind":"features","detail":true,"limit":128}));
    assert!(compact.to_string().len() * 2 < features.to_string().len());
    assert_eq!(compact["hole_count"], 24);
    assert_eq!(compact["coaxial_count"], 24);
    let family = &compact["hole_systems"][0]["families"][0];
    assert_eq!(list(&family["coaxial_refs"]).len(), 24);
    near(&family["straight_depth"], 9.);
    let all = query(
        &e,
        json!({"kind":"relations","type":"hole_system","unique":true}),
    );
    let h = &all["relations"][0]["members"][0];
    let one = query(
        &e,
        json!({"kind":"relations","id":h["coaxial"],"unique":true}),
    );
    let segs = list(&one["relations"][0]["inner_segments"]);
    assert_eq!(segs.len(), 2);
    assert!(
        segs.iter()
            .all(|s| s["hole"] == h["id"] && s["termination"] == "through")
    );
    let sample = query(
        &e,
        json!({"kind":"relations","id":"thickness/1","unique":true}),
    );
    assert_eq!(sample["relations"][0]["type"], "thickness");
}
