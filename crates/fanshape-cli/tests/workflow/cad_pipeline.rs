//! Exercise actual per-command processes, not a process-local mock of the cache.
use super::*;
use fanshape_kernel::Op;

fn run(root: &Path, args: &[&str], success: bool) -> Json {
    let output = cli_command()
        .current_dir(root)
        .args(args)
        .args(["--json", "--profile"])
        .output()
        .unwrap();
    assert_eq!(output.status.success(), success, "{output:?}");
    let r: Json = serde_json::from_slice(&output.stdout).unwrap();
    assert!(r["profile"]["wall_ms"].is_number(), "{r}");
    r
}
fn block(dir: &Path, name: &str) -> std::path::PathBuf {
    for entry in fs::read_dir(dir).unwrap() {
        let p = entry.unwrap().path();
        if p.is_dir() {
            for item in fs::read_dir(p).unwrap() {
                let file = item.unwrap().path().join(name);
                if file.is_file() {
                    return file;
                }
            }
        }
    }
    panic!("missing {name}")
}
#[test]
fn source_tree_is_lazy_and_node_locations_match_transferred_occurrences() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let code = "part block=box(10,4,6);instance placed=place_array(block,grid(2,1,20,0),frame=datum((3,4,5),(0,1,0),(-1,0,0)),fixed=true)";
    run(
        root,
        &["eval", "--code", code, "--out", "fixture.step"],
        true,
    );
    assert_eq!(fs::read_dir(root).unwrap().count(), 1);
    let inspect = |q: Json, ok| {
        run(
            root,
            &[
                "inspect",
                "fixture.step",
                "--cad-cache",
                "cache",
                "--query",
                &q.to_string(),
            ],
            ok,
        )
    };
    let query = json!({"kind":"tree"});
    let tree = inspect(query.clone(), true);
    assert_eq!(tree["geometry_loaded"], false);
    assert_eq!(tree["total"], 3);
    assert!(tree["profile"]["phases"]["conversions"].is_null());
    let path = block(&root.join("cache"), "tree");
    assert!(!path.with_file_name("index").exists());
    assert_eq!(
        inspect(query.clone(), true)["profile"]["phases"]["cache_hits"],
        1.
    );
    fs::write(&path, b"truncated").unwrap();
    assert_eq!(inspect(query, true)["nodes"], tree["nodes"]);
    let leaf = &tree["nodes"][2]["path"];
    let lazy = inspect(
        json!({"kind":"batch","queries":[
            {"kind":"tree"}, {"kind":"node","path":leaf},
            {"kind":"node","path":leaf,"reference":{"member":1,"verify":true}},
            {"kind":"node","path":[]},{"kind":"export"},{"kind":"tree"}
        ]}),
        true,
    );
    for key in [
        "products",
        "nodes",
        "roots",
        "geometry_loaded",
        "asset",
        "total",
    ] {
        assert_eq!(lazy["results"][0][key], tree[key]);
    }
    assert_eq!(lazy["results"][0], lazy["results"][5]);
    assert_eq!(lazy["results"][1]["members"][0]["status"], "unchecked");
    assert_eq!(lazy["results"][2]["members"][0]["status"], "verified");
    assert!(
        lazy["results"][2]["members"][0]
            .get("forge_script")
            .is_none()
    );
    assert!(lazy["results"][3]["error"].is_object());
    assert!(lazy["results"][4]["error"].is_object());
    assert_eq!(lazy["profile"]["phases"]["conversions"], 1.);
    assert!(!path.with_file_name("index").exists());
    let node = inspect(
        json!({"kind":"node","path":leaf,"reference":{"member":1}}),
        true,
    );
    let global = inspect(json!({"kind":"reference","member":2}), true);
    let r = &node["members"][0];
    assert_eq!(r["member"], 1);
    assert_eq!(r["status"], "verified");
    assert!(r.get("forge_script").is_none());
    for key in ["location", "bbox", "summary"] {
        assert_eq!(r[key], global["members"][0][key]);
    }
    assert!(
        inspect(
            json!({"kind":"node","path":[leaf[0],leaf[1],leaf[1]]}),
            false
        )["error"]
            .is_object()
    );
    let batch = inspect(
        json!({"kind":"batch","queries":[{"kind":"reference","member":2},{"kind":"reference","member":10},{"kind":"reference","member":2,"detail":{"kind":"features"}}]}),
        true,
    );
    assert_eq!(batch["results"][0]["members"], global["members"]);
    assert!(batch["results"][1]["error"].is_object());
    assert!(batch["results"][2]["members"][0]["detail"].is_object());
    assert_eq!(batch["profile"]["phases"]["deep_checks"], 1.);
    assert!(batch["profile"]["phases"]["conversions"].is_null());
}

#[test]
fn cache_is_content_scoped_atomic_and_recovers_damaged_blocks() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let k = OcctKernel::new().unwrap();
    let file = root.join("source.brep");
    let b = k.make(&Op::Box([10., 4., 6.]), &[], 0).unwrap();
    let s = k
        .occurrence(
            &b,
            Frame::new([21., 0., 0.], [0., 1., 0.], [-1., 0., 0.]).unwrap(),
        )
        .unwrap();
    let pair = k.make(&Op::Compound, &[&b, &s], 0).unwrap();
    k.write(&pair, &file, Format::Brep).unwrap();
    let inspect = || {
        run(
            root,
            &[
                "inspect",
                "source.brep",
                "--cad-cache",
                "cache",
                "--query",
                r#"{"kind":"reference"}"#,
            ],
            true,
        )
    };
    let (a, b) = std::thread::scope(|scope| {
        let x = scope.spawn(inspect);
        let y = scope.spawn(inspect);
        (x.join().unwrap(), y.join().unwrap())
    });
    assert_eq!(a["members"], b["members"]);
    for response in [&a, &b] {
        assert_eq!(
            response["profile"]["phases"]["deep_checks"], 1.,
            "{response}"
        );
        assert_eq!(response["profile"]["phases"]["validation_reuses"], 1.);
        assert_ne!(
            response["members"][0]["bbox"],
            response["members"][1]["bbox"]
        );
    }
    assert_eq!(
        [a.clone(), b]
            .iter()
            .filter(|r| r["profile"]["phases"]["conversions"] == 1.)
            .count(),
        1
    );
    let path = block(&root.join("cache"), "shape-1");
    fs::write(path.with_file_name(".incomplete"), b"not a committed entry").unwrap();
    fs::write(&path, b"corrupt").unwrap();
    let rebuilt = inspect();
    assert_eq!(rebuilt["profile"]["phases"]["conversions"], 1.);
    assert_eq!(rebuilt["members"], a["members"]);
    assert_eq!(inspect()["profile"]["phases"]["definitions_restored"], 1.);
    fs::write(path.with_file_name("index"), b"corrupt").unwrap();
    assert_eq!(inspect()["members"], a["members"]);
    let draw = |view| {
        run(
            root,
            &[
                "preview",
                "source.brep",
                "--out",
                "draw.png",
                "--size",
                "192",
                "--cad-cache",
                "cache",
                "--view",
                view,
            ],
            true,
        )
    };
    let quick = || {
        run(
            root,
            &[
                "preview",
                "source.brep",
                "--quick",
                "--view",
                "iso",
                "--size",
                "192",
                "--cad-cache",
                "cache",
                "--out",
                "rough.png",
            ],
            true,
        )
    };
    assert_eq!(quick()["quality"]["target_mm"], 0.5);
    assert_eq!(quick()["profile"]["phases"]["raster_hits"], 1.);
    let cold = draw("iso");
    assert_eq!(cold["quality"]["target_mm"], 0.05);
    assert_eq!(cold["profile"]["phases"]["mesh_passes"], 1.);
    assert_eq!(cold["quality"]["unique_meshes"], 1);
    assert_eq!(cold["meshed"], 2);
    assert_eq!(draw("iso")["profile"]["phases"]["raster_hits"], 1.);
    assert_eq!(draw("top")["profile"]["phases"]["mesh_hits"], 1.);
    let strict = || {
        run(
            root,
            &[
                "inspect",
                "source.brep",
                "--cad-cache",
                "cache",
                "--member",
                "2",
            ],
            true,
        )
    };
    let exact = strict();
    let hot = strict();
    assert_eq!(hot["members"], exact["members"]);
    assert_eq!(hot["profile"]["phases"]["aggregate_restores"], 1.);
    assert_eq!(hot["profile"]["phases"]["deep_checks"], 1.);
    let redraw = run(
        root,
        &[
            "preview",
            "source.brep",
            "--cad-cache",
            "cache",
            "--redraw",
            "--view",
            "iso",
            "--size",
            "192",
            "--out",
            "draw.png",
        ],
        true,
    );
    assert_eq!(redraw["profile"]["phases"]["mesh_hits"], 1.);
    assert!(redraw["profile"]["phases"]["raster_hits"].is_null());
    let code = format!(
        r#"external g=asset("source.brep",assembly=true,sha256={});instance a=place(g)"#,
        cold["asset"]["sha256"]
    );
    fs::write(root.join("pinned.iforge"), code).unwrap();
    let render = run(
        root,
        &[
            "export",
            "pinned.iforge",
            "--cad-cache",
            "cache",
            "--out",
            "verified.png",
            "--size",
            "192",
        ],
        true,
    );
    assert_eq!(render["profile"]["phases"]["deep_checks"], 1., "{render}");
    assert_eq!(render["profile"]["phases"]["mesh_hits"], 1., "{render}");
    let mesh = path.with_file_name("mesh-1-0");
    fs::write(mesh, b"bad").unwrap();
    assert_eq!(draw("front")["profile"]["phases"]["mesh_passes"], 1.);
    let replacement = k.make(&Op::Box([8., 2., 3.]), &[], 0).unwrap();
    k.write(&replacement, &file, Format::Brep).unwrap();
    let changed = draw("iso");
    assert_eq!(changed["meshed"], 1);
    assert_ne!(changed["asset"]["sha256"], cold["asset"]["sha256"]);
    assert_eq!(changed["profile"]["phases"]["conversions"], 1.);
}

#[test]
fn mixed_display_is_never_a_validation_receipt_and_failure_preserves_output() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let k = OcctKernel::new().unwrap();
    let b = k.make(&Op::Box([10., 4., 6.]), &[], 0).unwrap();
    let file = root.join("fixture.brep");
    k.write(&b, &file, Format::Brep).unwrap();
    let text = fs::read_to_string(&file).unwrap();
    let prefix = text.rsplit_once("+1 0").unwrap().0;
    let read = |id| {
        fs::write(&file, format!("{prefix}{id} 0 \n")).unwrap();
        k.read(&file, Format::Brep).unwrap()
    };
    let (invalid, shell, face, wire) = (read("-1"), read("+2"), read("+3"), read("+4"));
    let mixed = k
        .make(&Op::Compound, &[&invalid, &shell, &face, &wire, &b], 0)
        .unwrap();
    k.write(&mixed, &file, Format::Brep).unwrap();
    let draw = |extra: &[&str], ok| {
        let mut args = vec![
            "preview",
            "fixture.brep",
            "--cad-cache",
            "cache",
            "--out",
            "draw.png",
            "--size",
            "192",
        ];
        args.extend(extra);
        run(root, &args, ok)
    };
    let report = draw(&[], true);
    assert_eq!(report["selected"], 5, "{report}");
    assert_eq!(report["meshed"], 4);
    assert_eq!(report["unverified"], 5);
    assert_eq!(report["complete"], false);
    assert_eq!(report["verified"], false);
    assert_eq!(report["failures"][0]["member"], 4);
    assert_eq!(report["failures"][0]["path"], json!([4]));
    assert_eq!(draw(&["--selection", "member_3"], true)["meshed"], 1);
    let before = fs::read(root.join("draw.png")).unwrap();
    let failure = draw(&["--selection", "member_4"], false);
    assert_eq!(failure["error"]["code"], "E_EXPORT", "{failure}");
    assert!(failure["profile"]["phases"]["worker_ms"].is_number());
    draw(&["--no-overwrite"], false);
    assert_eq!(before, fs::read(root.join("draw.png")).unwrap());
    let sha = &report["asset"]["sha256"];
    let code =
        format!(r#"external p=asset("fixture.brep",member=1,sha256={sha});instance a=place(p)"#);
    fs::write(root.join("design.iforge"), code).unwrap();
    for cmd in ["eval", "export"] {
        let r = run(
            root,
            &[
                cmd,
                "design.iforge",
                "--cad-cache",
                "cache",
                "--out",
                "bad.step",
            ],
            false,
        );
        assert!(r["error"].is_object(), "{r}");
        assert_eq!(r["profile"]["phases"]["deep_checks"], 1., "{r}");
        assert!(!root.join("bad.step").exists());
    }
}

#[test]
fn deterministic_ties_clipping_and_subpixel_views() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let src = (1..=75)
        .map(|i| format!("part p{i}=box(9,7,3)\n"))
        .collect::<String>();
    fs::write(root.join("overlap.iforge"), src).unwrap();
    let preview =
        json!({"ghost":["p1","p13"],"clip":{"normal":[0,-2,0],"offset":2},"markers":[[1,0,1]]})
            .to_string();
    for jobs in ["1", "4"] {
        run(
            root,
            &[
                "export",
                "overlap.iforge",
                "--size",
                "192",
                "--preview",
                &preview,
                "--out",
                &format!("tie{jobs}.png"),
                "--jobs",
                jobs,
            ],
            true,
        );
    }
    assert_eq!(
        fs::read(root.join("tie1.png")).unwrap(),
        fs::read(root.join("tie4.png")).unwrap()
    );
    let r = run(
        root,
        &[
            "eval",
            "--code",
            "part foil=box(1000,800,0.01)",
            "--size",
            "192",
            "--out",
            "thin.png",
        ],
        true,
    );
    assert_eq!(r["profile"]["phases"]["thin_resamples"], 2., "{r}");
}

#[test]
fn repeated_pairs_preserve_serial_contact_and_intersection_facts() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let code = "part a=box(4,4,4);part b=box(2,2,2);instance left=place_array(a,grid(9,1,80,0),fixed=true);instance right=place_array(b,grid(9,1,80,0),frame=datum((2,0,0),x,y),fixed=true);instance top=place_array(b,grid(9,1,80,0),frame=datum((0,0,3),x,y),fixed=true)";
    fs::write(root.join("pairs.iforge"), code).unwrap();
    let inspect = |jobs| {
        run(
            root,
            &[
                "inspect",
                "pairs.iforge",
                "--query",
                r#"{"kind":"scene","interference":true,"limit":1}"#,
                "--jobs",
                jobs,
            ],
            true,
        )
    };
    let baseline = inspect("1");
    let batched = inspect("4");
    for r in [&baseline, &batched] {
        assert_eq!(r["interference"]["candidate_count"], 18);
        assert_eq!(r["interference"]["pairs"].as_array().unwrap().len(), 18);
    }
    for i in 0..18 {
        let a = &baseline["interference"]["pairs"][i];
        let b = &batched["interference"]["pairs"][i];
        for key in ["a", "b", "state", "distance", "length_tolerance"] {
            assert_eq!(a[key], b[key]);
        }
        // Integration in a translated frame may differ in the last bits.
        for key in ["common_volume", "volume_error"] {
            assert!(
                (a[key].as_f64().unwrap() - b[key].as_f64().unwrap()).abs()
                    < fanshape_kernel::TOL.volume
            );
        }
    }
    if batched["profile"]["jobs"].as_u64().unwrap() > 1 {
        assert_eq!(batched["profile"]["phases"]["pair_reuses"], 16.);
    }
}

#[test]
fn validated_native_mesh_blocks_follow_local_geometry_not_pose_or_name() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let render = |span, width| {
        let code = format!(
            "part p=box({width},4,6);instance a=place_array(p,grid(3,1,{span},0),fixed=true)"
        );
        run(
            root,
            &[
                "eval",
                "--code",
                &code,
                "--cad-cache",
                "cache",
                "--out",
                "placed.png",
                "--size",
                "192",
            ],
            true,
        )
    };
    assert_eq!(render(20, 3)["profile"]["phases"]["mesh_passes"], 1.);
    let moved = render(30, 3);
    assert_eq!(moved["profile"]["phases"]["mesh_hits"], 1., "{moved}");
    assert_eq!(moved["profile"]["phases"]["deep_checks"], 1.);
    assert!(moved["profile"]["phases"]["mesh_passes"].is_null());
    let changed = render(30, 5);
    assert!(changed["profile"]["phases"]["mesh_hits"].is_null());
    assert_eq!(changed["profile"]["phases"]["mesh_passes"], 1.);
    // A different format directory must never be mistaken for this version.
    let folder = fs::read_dir(root.join("cache"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    fs::rename(folder, root.join("cache/retired-version")).unwrap();
    assert_eq!(render(30, 5)["profile"]["phases"]["mesh_passes"], 1.);
}

#[test]
fn cold_queue_long_cache_paths_and_corrupt_rasters_preserve_serial_results() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let code = (1..=24)
        .map(|i| format!("part p{i}=box({i},7,5,at=({},0,0))\n", 30 * i))
        .collect::<String>();
    run(root, &["eval", "--code", &code, "--out", "many.brep"], true);
    let delivery = |jobs| {
        run(
            root,
            &[
                "inspect",
                "many.brep",
                "--query",
                r#"{"kind":"export","limit":24}"#,
                "--jobs",
                jobs,
            ],
            true,
        )
    };
    let serial_check = delivery("1");
    let parallel_check = delivery("4");
    assert_eq!(serial_check["verified"], true);
    assert_eq!(parallel_check["verified"], true);
    assert_eq!(parallel_check["profile"]["phases"]["deep_checks"], 24.);
    assert_eq!(serial_check["members"], parallel_check["members"]);
    assert_eq!(serial_check["summary"], parallel_check["summary"]);
    let cache = "assembly-".repeat(10);
    let preview = |jobs, cache: &str| {
        run(
            root,
            &[
                "preview",
                "many.brep",
                "--view",
                "iso",
                "--size",
                "192",
                "--cad-cache",
                cache,
                "--jobs",
                jobs,
                "--out",
                "many.png",
            ],
            true,
        )
    };
    let serial = preview("1", "serial");
    let expected = fs::read(root.join("many.png")).unwrap();
    let parallel = preview("4", &cache);
    assert_eq!(parallel["meshed"], 24);
    assert_eq!(parallel["quality"], serial["quality"]);
    assert_eq!(fs::read(root.join("many.png")).unwrap(), expected);
    if parallel["profile"]["jobs"].as_u64().unwrap() >= 2
        && parallel["profile"]["budget"]["memory_mb"].as_u64().unwrap() >= 512
    {
        assert!(parallel["profile"]["phases"]["mesh_queue_ms"].is_number());
        assert!(
            parallel["profile"]["phases"]["mesh_handoff_bytes"]
                .as_f64()
                .unwrap()
                > 0.
        );
        assert!(parallel["profile"]["phases"]["mesh_hits"].is_null());
    }
    let hit = preview("4", &cache);
    assert_eq!(hit["profile"]["phases"]["raster_hits"], 1.);
    let block_dir = block(&root.join(&cache), "index")
        .parent()
        .unwrap()
        .canonicalize()
        .unwrap();
    let raster = fs::read_dir(&block_dir)
        .unwrap()
        .flatten()
        .find(|e| e.file_name().to_string_lossy().starts_with("raster-"))
        .unwrap();
    fs::write(raster.path(), b"interrupted").unwrap();
    let restored = preview("4", &cache);
    assert_eq!(restored["profile"]["phases"]["mesh_hits"], 24.);
    assert_eq!(fs::read(root.join("many.png")).unwrap(), expected);
    let q = run(
        root,
        &[
            "inspect",
            "many.brep",
            "--cad-cache",
            &cache,
            "--query",
            r#"{"kind":"reference","member":18}"#,
        ],
        true,
    );
    assert_eq!(q["members"][0]["status"], "verified");
    assert_eq!(q["profile"]["phases"]["definitions_restored"], 1.);
    // Emulate an unwritable block, without relying on OS-specific ACLs.
    let mesh = block_dir.join("mesh-1-0");
    fs::remove_file(&mesh).unwrap();
    fs::create_dir(&mesh).unwrap();
    let failure = run(
        root,
        &[
            "preview",
            "many.brep",
            "--redraw",
            "--selection",
            "member_1",
            "--out",
            "many.png",
            "--cad-cache",
            &cache,
        ],
        false,
    );
    assert_eq!(failure["error"]["code"], "E_ASSET");
    assert_eq!(fs::read(root.join("many.png")).unwrap(), expected);
}

#[test]
fn rotated_circular_bounds_are_exact_and_shared_by_basis_not_translation() {
    let dir = tempfile::tempdir().unwrap();
    let code = "part p=cyl(4,1)|hole(d=3);instance arr=place_array(p,grid(2,2,24,39),frame=datum((10,12,5),(0.8,0.6,0),(-0.6,0.8,0)),fixed=true)";
    let r = run(dir.path(), &["eval", "--code", code], true);
    let phases = &r["profile"]["phases"];
    assert_eq!(phases["rotation_bounds"], 1.);
    assert_eq!(phases["deep_checks"], 1.);
    let parts = r["parts"].as_object().unwrap();
    assert_eq!(parts.len(), 4);
    for p in parts.values() {
        // Rotating the square local AABB would give a false diameter 11.2.
        for (i, expected) in [8., 8., 1.].into_iter().enumerate() {
            let center = p["centroid"][i].as_f64().unwrap();
            for (j, sign) in [-1., 1.].into_iter().enumerate() {
                let bound = p["bbox"][j][i].as_f64().unwrap();
                assert!((bound - (center + sign * expected / 2.)).abs() < 1e-9);
            }
        }
        assert!((p["volume"].as_f64().unwrap() - 13.75 * std::f64::consts::PI).abs() < 1e-9);
    }
}
