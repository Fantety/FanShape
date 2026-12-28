use super::*;
use fanshape_kernel::Op;

fn reference(m: &mut TestSession, file: &str) -> Json {
    let result = m.call("inspect", json!({"file":file,"query":{"kind":"reference"}}));
    assert_eq!(result["aggregate_verified"], false, "{result}");
    result
}

#[test]
fn mixed_occurrences_keep_errors_local_and_cannot_escape_into_the_design() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let k = OcctKernel::new().unwrap();
    let good = k.make(&Op::Box([10., 4., 6.]), &[], 0).unwrap();
    let path = root.join("fixture.brep");
    k.write(&good, &path, Format::Brep).unwrap();
    // Reuse the writer's real shell (record 2), and reverse the solid
    // (record 1) to test a readable but invalid member without a binary fixture.
    let body = fs::read_to_string(&path).unwrap();
    let prefix = body.rsplit_once("+1 0").unwrap().0;
    let read = |root: &str| {
        fs::write(&path, format!("{prefix}{root} 0 \n")).unwrap();
        k.read(&path, Format::Brep).unwrap()
    };
    let shell = read("+2");
    let bad = read("-1");
    let pair = k.make(&Op::Compound, &[&shell, &bad], 0).unwrap();
    let mixed = k.make(&Op::Compound, &[&pair, &good, &good], 0).unwrap();
    k.write(&mixed, &root.join("mixed.brep"), Format::Brep)
        .unwrap();
    let mut m = TestSession::new(root);
    let strict = m.call("inspect", json!({"file":"mixed.brep"}));
    assert_eq!(strict["error"]["code"], "E_ASSET", "{strict}");
    let r = reference(&mut m, "mixed.brep");
    assert_eq!(r["total"], 4, "{r}");
    let rows = &r["members"];
    assert_eq!(rows[0]["kind"], "shell", "{rows}");
    assert_eq!(rows[0]["path"], json!([1, 1]));
    assert_eq!(rows[0]["status"], "reference_only");
    assert!(rows[0]["bbox"].is_array());
    assert_eq!(rows[1]["status"], "unavailable", "{rows}");
    assert!(rows[1]["error"]["reason"].is_string());
    for i in [2, 3] {
        assert_eq!(rows[i]["status"], "verified");
    }
    let sha = &r["asset"]["sha256"];
    let hash = sha.as_str().unwrap();
    fs::write(root.join("ids.json"), "\u{feff}[4,3]").unwrap();
    let subset = |members: &str, hash: &str, out: &str, exit| {
        super::agent::run(
            root,
            &[
                "parts",
                "subset",
                "mixed.brep",
                "--sha256",
                hash,
                "--members",
                members,
                "--out",
                out,
            ],
            exit,
        )
    };
    let partial = subset("@ids.json", hash, "module.iforge", 0);
    assert_eq!(partial["aggregate_verified"], false);
    assert_eq!(partial["members"], json!([3, 4]));
    assert_eq!(partial["excluded_ranges"], json!([[1, 2]]));
    let pinned = format!(
        "{};instance imported=place(module)",
        partial["forge_script"].as_str().unwrap()
    );
    let rebuilt = super::agent::run(
        root,
        &["eval", "--code", &pinned, "--bundle", "portable"],
        0,
    );
    assert_eq!(rebuilt["parts"].as_object().unwrap().len(), 2);
    let e = subset("[1,3]", hash, "bad.iforge", 3);
    assert!(
        e["error"]["reason"].as_str().unwrap().contains("member 1"),
        "{e}"
    );
    subset("[3]", &"0".repeat(64), "bad.iforge", 3);
    subset("[3,3]", hash, "bad.iforge", 2);
    assert!(!root.join("bad.iforge").exists());
    let selected=m.call("inspect",json!({"file":"mixed.brep","sha256":sha,"query":{"kind":"reference","member":4,"detail":{"kind":"section"}}}));
    assert_eq!(
        selected["members"][0]["detail"]["length"], 28.,
        "{selected}"
    );
    for i in [1, 2] {
        let rejected = m.call(
            "inspect",
            json!({"query":{"kind":"compare","objects":[
            {"id":"bad","file":"mixed.brep","member":i,"sha256":sha},
            {"id":"good","file":"mixed.brep","member":3,"sha256":sha}]}}),
        );
        assert!(rejected["error"].is_object(), "{rejected}");
        assert_eq!(rejected["revision"], 0);
    }
    assert!(m.call("export", json!({"paths":["leak.step"]}))["error"].is_object());
    assert!(!root.join("leak.step").exists());
    let code = format!(
        "{};instance i=place(component_3)",
        rows[2]["forge_script"].as_str().unwrap()
    );
    let exact = m.call("eval", json!({"code":code}));
    assert_eq!(
        exact["assets"]["component_3"]["aggregate_verified"], false,
        "{exact}"
    );
    assert_eq!(exact["parts"]["i"]["size"], json!([10., 4., 6.]));
    for invalid in ["assembly=true", "member=1", "member=2"] {
        let failed = m.call("eval", json!({"code":code.replace("member=3",invalid)}));
        assert_eq!(failed["state_changed"], false, "{failed}");
        assert_eq!(failed["revision"], exact["revision"]);
    }
}

#[test]
fn paged_reference_has_independent_resource_limits() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let k = OcctKernel::new().unwrap();
    let solid = k.make(&Op::Box([1.; 3]), &[], 0).unwrap();
    let leaves = (0..257)
        .map(|i| {
            k.make(
                &Op::Place {
                    origin: [2. * i as f64, 0., 0.],
                    u: [1., 0., 0.],
                    v: [0., 1., 0.],
                },
                &[&solid],
                0,
            )
            .unwrap()
        })
        .collect::<Vec<_>>();
    let group = k
        .make(&Op::Compound, &leaves.iter().collect::<Vec<_>>(), 0)
        .unwrap();
    k.write(&group, &root.join("large.brep"), Format::Brep)
        .unwrap();
    let mut m = TestSession::new(root);
    assert_eq!(
        m.call("inspect", json!({"file":"large.brep"}))["asset"]["solids"],
        257
    );
    let page=m.call("inspect",json!({"file":"large.brep","query":{"kind":"reference","verify":false,"offset":254,"limit":2}}));
    assert_eq!(page["total"], 257, "{page}");
    super::agent::run(
        root,
        &[
            "parts",
            "subset",
            "large.brep",
            "--sha256",
            page["asset"]["sha256"].as_str().unwrap(),
            "--members",
            "[1,257]",
            "--out",
            "pair.iforge",
        ],
        0,
    );
    let subset = super::agent::run(root, &["eval", "pair.iforge"], 0);
    let xs = |i: &str| subset["parts"][i]["centroid"][0].as_f64().unwrap();
    assert!((xs("item_257") - xs("item_1") - 512.).abs() < 1e-6);
    assert_eq!(page["next_offset"], 256);
    assert_eq!(page["members"][1]["status"], "unchecked");
    assert!(page["members"][1].get("validation").is_none());
    let last=m.call("inspect",json!({"file":"large.brep","sha256":page["asset"]["sha256"],"query":{"kind":"reference","offset":256}}));
    assert!(last["next_offset"].is_null());
    assert_eq!(last["members"][0]["member"], 257);
    assert_eq!(last["members"][0]["location"][0][3], 512.);
    assert_eq!(last["members"][0]["summary"]["bbox"][0][0], 511.5);
    let wrong_filter = m.call(
        "inspect",
        json!({"file":"large.brep","member":1,"query":{"kind":"reference"}}),
    );
    assert!(
        wrong_filter["error"]["reason"]
            .as_str()
            .unwrap()
            .contains("query.member")
    );
    for args in [
        json!({"kind":"reference","limit":17}),
        json!({"kind":"reference","limit":65,"verify":false}),
        json!({"kind":"reference","member":0}),
        json!({"kind":"reference","member":1,"offset":0}),
        json!({"kind":"reference","member":1,"detail":{"kind":"sketch","file":"x.iforge","name":"x"}}),
    ] {
        let r = m.call("inspect", json!({"file":"large.brep","query":args}));
        assert_eq!(r["state_changed"], false, "{r}");
    }
    let huge = k.make(&Op::Compound, &vec![&solid; 4097], 0).unwrap();
    k.write(&huge, &root.join("too-many.brep"), Format::Brep)
        .unwrap();
    let error = m.call(
        "inspect",
        json!({"file":"too-many.brep","query":{"kind":"reference"}}),
    );
    assert_eq!(error["total"], 4097, "{error}");
    fs::File::create(root.join("too-big.step"))
        .unwrap()
        .set_len(128 * 1024 * 1024 + 1)
        .unwrap();
    let error = m.call(
        "inspect",
        json!({"file":"too-big.step","query":{"kind":"reference"}}),
    );
    assert_eq!(error["error"]["code"], "E_ASSET");
}

#[test]
fn compare_pinned_files_and_world_instances_without_committing() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut writer = TestSession::new(root);
    let src = "part block=box(10,4,6);instance installed=place(block,at=(20,0,0));mate fixed=ground(installed)";
    let r = writer.call(
        "eval",
        json!({"code":src,"out":["origin.step","copy.brep"]}),
    );
    assert_eq!(r["valid"], true, "{r}");
    let mut m = TestSession::new(root);
    let step = reference(&mut m, "origin.step");
    let brep = reference(&mut m, "copy.brep");
    assert_eq!(step["members"][0]["name"], "installed", "{step}");
    assert_eq!(step["members"][0]["location"][0][3], 20.);
    let a = json!({"id":"A","file":root.join("origin.step"),"member":1,"sha256":step["asset"]["sha256"]});
    // Map the file-space center (not the local origin) and turn 90 degrees.
    let b = json!({"id":"B","file":root.join("copy.brep"),"member":1,"sha256":brep["asset"]["sha256"],
        "from":{"origin":[20,0,0]},"to":{"origin":[30,0,0],"u":[0,1,0],"v":[-1,0,0]}});
    let q = json!({"kind":"compare","objects":[a,b],"clearance":2});
    let file_only = m.call("inspect", json!({"query":q}));
    assert_eq!(file_only["revision"], 0);
    let pair = &file_only["pairs"][0];
    assert_eq!(pair["state"], "separated", "{file_only}");
    assert_eq!(pair["distance"], 3.);
    assert_eq!(pair["closest"][0][0], 25.);
    assert_eq!(pair["closest"][1][0], 28.);
    assert_eq!(pair["meets_clearance"], true);
    assert_eq!(
        file_only["objects"][1]["keepout_bbox"][0],
        json!([26., -7., -5.])
    );
    let cli = cli_command()
        .current_dir(root)
        .args(["inspect", "--query", &q.to_string(), "--json"])
        .output()
        .unwrap();
    assert!(cli.status.success(), "{cli:?}");
    assert_eq!(
        serde_json::from_slice::<Json>(&cli.stdout).unwrap(),
        file_only
    );
    m.call("eval", json!({"code":src}));
    let before = m.call("inspect", json!({}));
    let aligned = json!({"id":"C","part":"installed"});
    let selected=m.call("inspect",json!({"query":{"kind":"compare","objects":[a,b,aligned],"pairs":[["C","B"],["C","A"]],"clearance":4}}));
    assert_eq!(selected["pairs"].as_array().unwrap().len(), 2);
    assert_eq!(selected["pairs"][0]["distance"], 3.);
    assert_eq!(selected["pairs"][0]["meets_clearance"], false);
    assert_eq!(selected["pairs"][1]["state"], "penetrating", "{selected}");
    assert!((selected["pairs"][1]["common_volume"].as_f64().unwrap() - 240.).abs() < 1e-7);
    assert_eq!(selected["unresolved"], 0);
    let mut reused = a.clone();
    reused["id"] = json!("again");
    reused["to"] = json!({"origin":[12,0,0]});
    let repeated = m.call(
        "inspect",
        json!({"query":{"kind":"compare","objects":[a,reused]}}),
    );
    assert_eq!(repeated["pairs"][0]["distance"], 2., "{repeated}");
    reused["sha256"] = json!("0".repeat(64));
    let conflict = m.call(
        "inspect",
        json!({"query":{"kind":"compare","objects":[a,reused]}}),
    );
    assert_eq!(conflict["error"]["code"], "E_ASSET_CHANGED");
    fs::write(root.join("origin.step"), b"changed").unwrap();
    let changed = m.call("inspect", json!({"query":q}));
    assert_eq!(changed["error"]["code"], "E_ASSET_CHANGED");
    assert_eq!(before, m.call("inspect", json!({})));
    m.call("export", json!({"paths":["after.brep","after.iforge"]}));
    assert_eq!(
        m.call("inspect", json!({"file":"after.brep"}))["asset"]["solids"],
        1
    );
    assert_eq!(
        fs::read_to_string(root.join("after.iforge"))
            .unwrap()
            .trim(),
        src
    );
    assert!(m.call("tx", json!({"action":"undo"}))["active"] == false);
}

#[test]
fn compare_contact_clearance_and_invalid_requests() {
    let dir = tempfile::tempdir().unwrap();
    let mut m = TestSession::new(dir.path());
    m.call("eval", json!({"code":"part block=box(2,4,6)"}));
    let a = json!({"id":"a","part":"block"});
    let b = json!({"id":"b","part":"block","to":{"origin":[2,0,0]}});
    let c = json!({"id":"c","part":"block","to":{"origin":[5,0,0]}});
    let q = json!({"kind":"compare","objects":[a,b,c]});
    let result = m.call("inspect", json!({"query":q}));
    assert_eq!(result["pairs"].as_array().unwrap().len(), 3, "{result}");
    assert_eq!(result["pairs"][0]["state"], "contact");
    assert_eq!(result["pairs"][0]["meets_clearance"], true);
    let mut threshold = q.clone();
    threshold["clearance"] = json!(1);
    let border = m.call("inspect", json!({"query":threshold}));
    assert_eq!(border["unresolved"], 1);
    assert_eq!(border["pairs"][0]["meets_clearance"], false);
    assert!(border["pairs"][2]["meets_clearance"].is_null());
    for bad in [
        json!({"objects":[a,a]}),
        json!({"pairs":[["a","b"],["b","a"]]}),
        json!({"pairs":[["a","x"]]}),
        json!({"pairs":[]}),
        json!({"objects":[a,{"id":"b","file":"x.step","member":1}]}),
        json!({"objects":[a,{"id":"b","part":"block","file":"x.step"}]}),
        json!({"objects":[a,{"id":"b","part":"block","to":{"origin":[0,0,0],"u":[1,0,0],"v":[1,0,0]}}]}),
        json!({"clearance":-1}),
        json!({"objects":vec![&a;17]}),
        json!({"pairs":vec![["a","b"];65]}),
    ] {
        let mut args = q.clone();
        args.as_object_mut()
            .unwrap()
            .extend(bad.as_object().unwrap().clone());
        let error = m.call("inspect", json!({"query":args}));
        assert_eq!(error["state_changed"], false, "{error}");
        assert_eq!(error["revision"], 1);
    }
}
