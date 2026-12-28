use super::*;

fn checks() -> Json {
    json!([{"id":"gap","type":"clearance","a":"installed","b":"moving","minimum":0.5},
           {"id":"reverse","type":"clearance","a":"moving","b":"installed","minimum":0.0}])
}
fn query(candidates: Json) -> Json {
    json!({"query":{"kind":"trial","checks":checks(),"candidates":candidates}})
}
fn near(value: &Json, expected: f64) {
    assert!(
        value.as_f64().is_some_and(|v| (v - expected).abs() < 1e-6),
        "{value} != {expected}"
    );
}

#[test]
fn independent_candidates_never_commit_or_publish_and_can_be_applied_explicitly() {
    let mut s = session();
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join("fit.iforge");
    let pin = root.path().join("pin.brep");
    fs::write(&file, FIT).unwrap();
    let q = query(json!([
        {"id":"nominal","set":{"shift":0}},
        {"id":"limit","set":{"shift":0.1}},
        {"id":"tight","set":{"shift":0.42}},
        {"id":"interference","set":{"shift":0.7}},
        {"id":"bad","set":{"radial_gap":15}},
        {"id":"typo","set":{"no_such_param":1}},
        {"id":"wider","set":{"radial_gap":0.8}}
    ]));
    assert_eq!(s.call("inspect", q.clone())["error"]["code"], "E_TYPE");
    s.call("eval", json!({"file":file}));
    s.call("tx", json!({"action":"checkpoint","tag":"start"}));
    let base = s.call(
        "eval",
        json!({"set":{"bore_d":24},"part":"moving","out":[pin]}),
    );
    assert_eq!(base["revision"], 2, "{base}");
    let bytes = fs::read(&pin).unwrap();
    let before = s.call("inspect", json!({}));
    let saved = s.current.as_ref().unwrap().snapshot.input.clone();
    let history = s.history.len();
    let r = s.call("inspect", q);
    assert_eq!(r["mode"], "trial", "{r}");
    assert_eq!(r["base_revision"], 2);
    assert_eq!(r["revision"], 2);
    assert_eq!(r["read_only"], true);
    assert_eq!(r["distinct_pairs"], 1);
    assert_eq!(
        r["counts"],
        json!({"pass":2,"violation":2,"unresolved":1,"build_failed":2}),
        "{r}"
    );
    let c = &r["candidates"];
    for (i, d) in [(0, 0.6), (1, 0.5), (2, 0.18), (3, 0.), (6, 0.8)] {
        let results = &c[i]["results"];
        near(&results[0]["measured"], d);
        assert_eq!(
            results[0]["evidence"]["closest"][1],
            results[1]["evidence"]["closest"][0]
        );
    }
    assert_eq!(c[1]["status"], "unresolved");
    near(&c[2]["results"][0]["shortfall"], 0.32);
    assert_eq!(c[3]["results"][0]["evidence"]["state"], "penetrating");
    for i in [4, 5] {
        assert_eq!(c[i]["status"], "build_failed");
        assert_eq!(c[i]["unchecked"], 2);
        assert!(c[i]["error"]["code"].is_string() && c[i].get("results").is_none());
    }
    assert_eq!(c[6]["id"], "wider");
    assert_eq!(c[6]["status"], "pass");
    near(&c[6]["geometry"]["samples"]["moving"]["size"][0], 22.4);
    assert!(Arc::ptr_eq(
        &saved,
        &s.current.as_ref().unwrap().snapshot.input
    ));
    assert_eq!(s.history.len(), history);
    assert_eq!(s.call("inspect", json!({})), before);
    assert_eq!(fs::read_to_string(file).unwrap(), FIT);
    assert_eq!(fs::read(&pin).unwrap(), bytes);
    let exported = s.call("inspect", json!({"file":pin,"query":{"kind":"export"}}));
    assert_eq!(exported["provenance"]["status"], "current_revision");
    let apply = json!({"base_revision":r["base_revision"],"set":c[6]["set"]});
    assert_eq!(s.call("eval", apply.clone())["revision"], 3);
    let accepted = s.call(
        "inspect",
        json!({"query":{"kind":"acceptance","checks":checks()}}),
    );
    assert_eq!(accepted["results"], c[6]["results"]);
    assert_eq!(s.call("eval", apply)["error"]["code"], "E_REVISION");
    s.call("tx", json!({"action":"undo"}));
    assert_eq!(s.call("inspect", json!({}))["parts"], before["parts"]);
    s.call("tx", json!({"action":"rollback","tag":"start"}));
    assert_eq!(s.current.unwrap().report.params["bore_d"], 20.);
}

#[test]
fn missing_targets_are_unchecked_and_pinned_dependencies_survive_replacement() {
    let mut s = session();
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("stock.iforge");
    let stock = "part body=box(10,10,10)";
    fs::write(&path, stock).unwrap();
    let code = format!(
        r#"param x1=12
external block=asset("stock.iforge",part="body",sha256="{:x}")
part plate=box(10,10,10)
instance installed=place(plate)
instance moving=place(block,at=(x1,0,0))"#,
        Sha256::digest(stock.as_bytes())
    );
    let base = s.call("eval", json!({"code":code,"base_dir":root.path()}));
    assert_eq!(base["valid"], true, "{base}");
    fs::write(&path, "part body=box(40,10,10)").unwrap();
    let mut q = query(json!([{"id":"test","set":{"x1":11}}]));
    q["query"]["checks"][1]["a"] = json!("lost");
    for _ in 0..2 {
        let r = s.call("inspect", q.clone());
        let c = &r["candidates"][0];
        assert_eq!(c["status"], "unresolved", "{r}");
        assert_eq!(c["unchecked"], 1);
        assert_eq!(c["passed"], 1);
        near(&c["results"][0]["measured"], 1.);
        assert_eq!(c["results"][1]["evidence"]["state"], "unchecked");
        assert!(c["results"][1]["evidence"]["error"].is_object());
        if path.exists() {
            fs::remove_file(&path).unwrap();
        }
    }
}

#[test]
fn invalid_plans_and_whole_sweep_budgets_are_rejected_before_the_first_build() {
    let mut s = Session::new(Scripted(VecDeque::from([Response::Built(receipt(2.))])));
    assert_eq!(
        s.call("eval", json!({"code":"param t=2;part p=box(1,1,t)"}))["revision"],
        1
    );
    let c = json!({"id":"ok","set":{"t":1}});
    for bad in [
        json!([]),
        json!([c, c]),
        json!([c,{"id":"\n","set":{"t":1}}]),
        json!([c,{"id":"bad","set":{}}]),
        json!([{"id":"bad","set":{"t":false}}]),
        json!([{"id":"bad","set":{"t":1},"out":["bad.step"]}]),
        json!([{"id":"bad","set":{"t":1},"asset_updates":{}}]),
    ] {
        let r = s.call("inspect", query(bad));
        assert_eq!(r["error"]["code"], "E_TYPE", "{r}");
    }
    for mut bad in [
        json!({"part":"p"}),
        json!({"selection":["p"]}),
        json!({"file":"a.iforge"}),
        json!({"lint":true}),
        json!({"topic":"core"}),
    ] {
        bad["query"] = query(json!([c]))["query"].take();
        assert_eq!(s.call("inspect", bad)["error"]["code"], "E_TYPE");
    }
    for (n, m, pairs, code) in [
        (1, 0, 1, "E_TYPE"),
        (17, 1, 1, "E_BUDGET"),
        (16, 33, 1, "E_BUDGET"),
        (16, 17, 17, "E_BUDGET"),
    ] {
        let candidates = (0..n)
            .map(|i| json!({"id":format!("c{i}"),"set":{"t":i}}))
            .collect::<Vec<_>>();
        let checks = (0..m).map(|i| {
            json!({"id":format!("r{i}"),"type":"contact","a":"p","b":format!("q{}",i%pairs)})
        }).collect::<Vec<_>>();
        let r = s.call(
            "inspect",
            json!({"query":{"kind":"trial","candidates":candidates,"checks":checks}}),
        );
        assert_eq!(r["error"]["code"], code, "{r}");
        assert_eq!(r["state_changed"], false);
    }
}

#[test]
fn measured_receipts_require_the_requested_source_pairs_and_consistent_witnesses() {
    let mut s = session();
    s.call("eval", json!({"code":FIT}));
    let base = &s.current.as_ref().unwrap().snapshot.input;
    let mode = BuildMode::Trial(TrialEvidence::Pairs(Arc::new([[
        "installed".into(),
        "moving".into(),
    ]])));
    let request = Request::Build(base.request(mode.clone(), false));
    let wire = json!(
        s.backend
            .request(Request::Build(base.request(mode, false)))
            .unwrap()
    );
    let accepts =
        |v: Json| serde_json::from_value(v).is_ok_and(|r| request.check_response(r).is_ok());
    assert!(accepts(wire.clone()));
    for (path, value) in [
        ("/Measured/build/params/shift", json!(0.42)),
        ("/Measured/build/validation", json!({})),
        (
            "/Measured/build/validation/moving/self_intersection_checked",
            json!(false),
        ),
        ("/Measured/build/parts/installed/volume", json!(0.)),
        ("/Measured/pairs", json!([])),
        ("/Measured/pairs/0/0/0", json!("other")),
        ("/Measured/pairs/0/1/Complete/0/state", json!("contact")),
        ("/Measured/pairs/0/1/Complete/0/distance", json!(5.0)),
        (
            "/Measured/pairs/0/1/Complete/1",
            json!([[100., 0., 0.], [100.6, 0., 0.]]),
        ),
    ] {
        let mut bad = wire.clone();
        *bad.pointer_mut(path).unwrap() = value;
        assert!(!accepts(bad), "{path}");
    }
    // A broken transport must abort, not turn into a per-candidate rejection.
    let mut s = Session::new(Scripted(VecDeque::from([
        Response::Built(receipt(2.)),
        Response::Report(json!({"status":"pass"})),
    ])));
    s.call("eval", json!({"code":"param t=2;part p=box(1,1,t)"}));
    let r = s.call(
        "inspect",
        query(json!([{"id":"one","set":{"t":1}},{"id":"two","set":{"t":3}}])),
    );
    assert_eq!(r["error"]["code"], "E_KERNEL");
    assert_eq!(r["revision"], 1);
    assert_eq!(r["state_changed"], false);
}

#[test]
fn study_separates_disconnection_penetration_shape_change_and_missing_evidence() {
    let mut s = session();
    s.call("eval", json!({"code":FIT}));
    let before = s.call("inspect", json!({}));
    let checks = json!([
      {"id":"center","type":"point_distance","a":"installed","b":"moving","range":[0,0.05]},
      {"id":"coaxial","type":"axis_offset","a":"installed","b":"moving","da":[0,0,2],"range":[0,0.05]},
      {"id":"parallel","type":"axis_angle","a":"installed","b":"moving","da":[0,0,1],"db":[0,0,1],"range":[0,0.05]},
      {"id":"gap","type":"distance_range","a":"installed","b":"moving","range":[0.1,1.1]}
    ]);
    let cases = json!([{"id":"zero","set":{"shift":0}}, {"id":"detached","set":{"shift":58}},
        {"id":"growing","set":{"radial_gap":0.4}}, {"id":"clash","set":{"shift":1}},
        {"id":"bad","set":{"radial_gap":17}}, {"id":"again","set":{"shift":0}}]);
    let r=s.call("inspect",json!({"query":{"kind":"study","cases":cases,"checks":checks,"rigid":["moving"],"interference":true,
      "measurements":[{"id":"offset","type":"projected_displacement","a":"moving","b":"installed","da":[1,0,0]}]}}));
    assert_eq!(
        r["counts"],
        json!({"pass":2,"violation":3,"unresolved":0,"build_failed":1}),
        "{r}"
    );
    assert_eq!(r["complete"], false);
    assert_eq!(r["distinct_pairs"], 1);
    let c = &r["cases"];
    assert_eq!(
        c[0]["compiled_source_sha256"],
        c[5]["compiled_source_sha256"]
    );
    assert_eq!(c[1]["results"][5]["status"], "pass");
    assert_eq!(c[1]["interference"]["candidate_count"], 0);
    near(&c[1]["results"][1]["measured"], 58.);
    near(&c[1]["measurements"][0]["value"], -58.);
    assert_eq!(c[2]["violations"], 1);
    assert_eq!(c[2]["results"][4]["same_local_definition"], false);
    assert_eq!(c[3]["interference"]["pairs"][0]["state"], "penetrating");
    assert_eq!(c[3]["results"][3]["status"], "violation");
    assert_eq!(c[4]["unchecked"], 6);
    let a = s.call(
        "inspect",
        json!({"query":{"kind":"acceptance","checks":checks}}),
    );
    assert_eq!(
        a["results"],
        json!(&c[0]["results"].as_array().unwrap()[..4])
    );
    let t = s.call(
        "inspect",
        json!({"query":{"kind":"trial","candidates":[cases[1]],"checks":[checks[1]]}}),
    );
    assert_eq!(t["status"], "violation", "{t}");
    assert_eq!(t["distinct_pairs"], 1);
    assert_eq!(t["surface_pairs"], 0);
    assert_eq!(s.call("inspect", json!({})), before);
    let u = s.call(
        "inspect",
        json!({"query":{"kind":"study","cases":[cases[0]],"rigid":["missing"],
        "measurements":[{"id":"reading","type":"point_distance","a":"installed","b":"unknown"}]}}),
    );
    assert_eq!(u["cases"][0]["unchecked_observations"], 1, "{u}");
    assert_eq!(u["cases"][0]["unresolved"], 1);
    assert_eq!(u["status"], "unresolved");
    assert_eq!(u["complete"], false);
}
#[test]
fn study_rejects_empty_work_invalid_ranges_and_optimistic_single_solid_scans() {
    let mut s = session();
    s.call("eval", json!({"code":"param side=3;part p=box(side,2,3)"}));
    for mut q in [
        json!({}),
        json!({"rigid":["p","p"]}),
        json!({"checks":[{"id":"g","type":"distance_range","a":"p","b":"q","range":[1,0]}]}),
        json!({"checks":[{"id":"m","type":"point_distance","a":"p","b":"q"}]}),
        json!({"checks":[{"id":"a","type":"axis_offset","a":"p","b":"q","da":[0,0,0],"range":[0,2]}]}),
        json!({"measurements":[{"id":"m","type":"point_distance","a":"p","b":"q"}]}),
    ] {
        q["cases"] = json!([{"id":"one","set":{"side":3}}]);
        q["kind"] = json!("study");
        assert!(
            s.call("inspect", json!({"query":q}))["error"].is_object(),
            "{q}"
        );
    }
    let r=s.call("inspect",json!({"query":{"kind":"study","cases":[{"id":"one","set":{"side":3}}],"interference":true}}));
    assert_eq!(r["status"], "unresolved", "{r}");
    assert_eq!(r["cases"][0]["interference"]["error"]["code"], "E_BUDGET");
}
