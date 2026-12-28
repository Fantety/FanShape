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

#[test]
fn isolated_member_limits_are_read_only_and_do_not_poison_later_queries() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    run(
        root,
        &[
            "eval",
            "--code",
            "part a=box(3,4,5); part b=cyl(3,5,at=(20,0,0))",
            "--out",
            "pair.brep",
        ],
        true,
    );
    let batch = r#"{"kind":"batch","queries":[{"kind":"reference","member":1,"detail":{"kind":"faces"}},{"kind":"reference","member":2,"verify":false}]}"#;
    let check = |q: &str, ms: &str, ok| {
        run(
            root,
            &[
                "inspect",
                "pair.brep",
                "--query",
                q,
                "--member-timeout-ms",
                ms,
                "--cad-cache",
                "cache",
            ],
            ok,
        )
    };
    let expired = check(batch, "1", true);
    let row = &expired["results"][0]["members"][0];
    assert_eq!(row["status"], "indeterminate", "{expired}");
    assert_eq!(row["error"]["code"], "E_CHECK_TIMEOUT");
    for key in ["summary", "validation", "forge_script", "detail"] {
        assert!(row.get(key).is_none());
    }
    assert_eq!(expired["results"][1]["members"][0]["status"], "unchecked");
    let timed = check(batch, "30000", true);
    let normal = run(
        root,
        &[
            "inspect",
            "pair.brep",
            "--cad-cache",
            "cache",
            "--query",
            batch,
        ],
        true,
    );
    assert_eq!(normal["results"], timed["results"]);
    assert_eq!(timed["profile"]["phases"]["isolated_checks"], 1.);
    assert_eq!(normal["profile"]["phases"]["deep_checks"], 1.);
    for invalid in [
        r#"{"kind":"export"}"#,
        r#"{"kind":"tree"}"#,
        r#"{"kind":"reference","verify":false}"#,
    ] {
        assert!(check(invalid, "100", false)["error"].is_object());
    }
    run(
        root,
        &[
            "preview",
            "pair.brep",
            "--quick",
            "--show-partial",
            "--out",
            "none.png",
        ],
        false,
    );
    assert!(!root.join("none.png").exists());
    let display = run(
        root,
        &[
            "preview",
            "pair.brep",
            "--show-partial",
            "--out",
            "both.png",
        ],
        true,
    );
    assert_eq!(display["meshed"], 2);
    assert_eq!(display["complete"], true);
    assert_eq!(display["quality"]["recovery_attempts"], 0);
    assert_eq!(display["partial"], 0);
    assert_eq!(display["verified"], false);
}

fn pad_step(file: &Path) {
    // Cross the size threshold without checking in any customer's geometry.
    let mut bytes = fs::read(file).unwrap();
    // Pad inside the exchange file, not after the delivery terminator.
    let end = b"END-ISO-10303-21;";
    let offset = bytes.trim_ascii_end().strip_suffix(end).unwrap().len();
    bytes.truncate(offset);
    bytes.resize(16 * 1024 * 1024, b' ');
    bytes.extend(end);
    fs::write(file, bytes).unwrap();
}

#[test]
fn partitioned_step_retains_serial_identity_and_cannot_answer_delivery_checks() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let code = "part a=box(4,4,4);part b=box(2,3,2);instance left=place_array(a,grid(3,1,40,0),fixed=true);instance right=place_array(b,grid(3,1,40,0),frame=datum((2,10,0),y,(-1,0,0)),fixed=true)";
    run(
        root,
        &["eval", "--code", code, "--out", "assembly.step"],
        true,
    );
    pad_step(&root.join("assembly.step"));
    let read = |jobs| {
        run(
            root,
            &[
                "inspect",
                "assembly.step",
                "--cad-cache",
                "cache",
                "--jobs",
                jobs,
                "--query",
                r#"{"kind":"reference","limit":6}"#,
            ],
            true,
        )
    };
    let serial = read("1");
    let parallel = read("2");
    assert!(
        serial["profile"]["phases"]["step_parsed_entities"]
            .as_f64()
            .is_some_and(|n| n > 0.)
    );
    assert_eq!(serial["total"], 6);
    assert_eq!(serial["members"], parallel["members"]);
    if parallel["profile"]["jobs"] == 2 {
        assert_eq!(
            parallel["profile"]["phases"]["step_parallel_joins"], 1.,
            "{parallel}"
        );
        let phases = &parallel["profile"]["phases"];
        assert_eq!(phases["step_subset_joins"], 1., "{phases}");
        assert!(
            phases["step_parsed_entities"].as_f64().unwrap()
                < 2. * serial["profile"]["phases"]["step_parsed_entities"]
                    .as_f64()
                    .unwrap()
        );
        assert!(
            phases["step_partition_imbalance"]
                .as_f64()
                .is_some_and(|x| (1.0..=2.0).contains(&x))
        );
        // The STEP writer may emit distinct products for equal solids.
        // Never infer identity from repeated dimensions or labels.
        assert_eq!(
            parallel["profile"]["phases"]["definitions"],
            serial["profile"]["phases"]["definitions"]
        );
        assert_eq!(
            parallel["profile"]["phases"]["deep_checks"],
            serial["profile"]["phases"]["deep_checks"]
        );
        let hot = read("2");
        assert!(hot["profile"]["phases"]["conversions"].is_null());
        assert_eq!(hot["members"], parallel["members"]);
        // Keep the catalog generation separate from the thread-independent
        // graph. Damage to either block must remain a recoverable cache miss.
        let graph = block(&root.join("cache"), "p21-graph-v3");
        let index = fs::read_dir(graph.parent().unwrap().parent().unwrap())
            .unwrap()
            .filter_map(|entry| entry.ok().map(|e| e.path()))
            .find(|p| {
                p.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .ends_with("-browse-v4-2")
            })
            .unwrap()
            .join("index");
        fs::write(&index, b"interrupted").unwrap();
        let repaired = read("2");
        assert_eq!(repaired["profile"]["phases"]["step_index_hits"], 1.);
        assert_eq!(repaired["members"], serial["members"]);
        fs::write(&index, b"interrupted").unwrap();
        fs::write(&graph, b"broken").unwrap();
        let repaired = read("2");
        assert!(repaired["profile"]["phases"]["step_index_hits"].is_null());
        assert_eq!(repaired["profile"]["phases"]["step_subset_joins"], 1.);
        assert_eq!(repaired["members"], serial["members"]);
        for camera in [
            "{}",
            r#"{"direction":[1,-1,1],"center":[0,0,0],"span":120}"#,
        ] {
            let draw = |j| {
                run(
                    root,
                    &[
                        "preview",
                        "assembly.step",
                        "--cad-cache",
                        "cache",
                        "--jobs",
                        j,
                        "--preview",
                        camera,
                        "--redraw",
                        "--size",
                        "256",
                        "--out",
                        "test.png",
                    ],
                    true,
                );
                fs::read(root.join("test.png")).unwrap()
            };
            assert_eq!(draw("1"), draw("2"));
        }
    }
    let delivery = run(
        root,
        &[
            "inspect",
            "assembly.step",
            "--cad-cache",
            "cache",
            "--query",
            r#"{"kind":"export","limit":6}"#,
        ],
        true,
    );
    assert!(delivery["profile"]["phases"]["step_readers"].is_null());
    assert_eq!(delivery["verified"], true);
}

#[test]
fn partial_faces_are_opt_in_and_never_certify_a_damaged_solid() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let kernel = OcctKernel::new().unwrap();
    let solid = kernel.make(&Op::Box([3., 4., 5.]), &[], 0).unwrap();
    let source = root.join("damaged.brep");
    kernel.write(&solid, &source, Format::Brep).unwrap();
    // Collapse the last planar wire to one edge traversed in both directions.
    // This produces a genuine zero-area trim without shipping model data.
    let text = fs::read_to_string(&source).unwrap().replace("\r\n", "\n");
    let (head, tail) = text.rsplit_once("\nWi\n").unwrap();
    let (wire, rest) = tail.split_once("\nFa\n").unwrap();
    let (flags, edges) = wire.rsplit_once('\n').unwrap();
    let edge = edges
        .split_ascii_whitespace()
        .next()
        .unwrap()
        .trim_start_matches(['-', '+']);
    let damaged = format!("{head}\nWi\n{flags}\n-{edge} 0 +{edge} 0 *\nFa\n{rest}");
    fs::write(&source, &damaged).unwrap();
    let output = root.join("diagnostic.png");
    fs::write(&output, b"previous").unwrap();
    let preview = |partial: bool| {
        let mut args = vec![
            "preview",
            "damaged.brep",
            "--out",
            "diagnostic.png",
            "--size",
            "192",
            "--view",
            "iso",
            "--cad-cache",
            "blocks",
            "--redraw",
        ];
        if partial {
            args.push("--show-partial");
        }
        run(root, &args, partial)
    };
    let hidden = preview(false);
    assert_eq!(hidden["error"]["code"], "E_EXPORT", "{hidden}");
    assert_eq!(hidden["profile"]["phases"]["recovery_passes"], 2.);
    assert_eq!(fs::read(&output).unwrap(), b"previous");
    let shown = preview(true);
    assert_eq!(shown["profile"]["phases"]["recovery_hits"], 1.);
    assert_eq!(shown["meshed"], 0);
    assert_eq!(shown["partial"], 1);
    assert_eq!(shown["undrawable"], 0);
    assert_eq!(shown["complete"], false);
    assert_eq!(shown["verified"], false);
    assert_eq!(shown["quality"]["met_target"], false);
    assert_eq!(shown["failures"][0]["missing_faces"], 1);
    assert_eq!(
        shown["mesh_diagnostics"][0]["recovery"]["missing"][0]["surface"],
        "plane"
    );
    let diag = &shown["mesh_diagnostics"][0];
    assert_eq!(diag["final_mesh"]["source"], "recovery");
    assert_eq!(diag["final_mesh"]["evidence"], diag["recovery"]);
    let missing = &diag["recovery"]["missing"][0]["analysis"];
    assert!(
        matches!(
            missing["classification"].as_str(),
            Some("zero_area" | "zero_area_reversed_boundary" | "collapsed_uv")
        ),
        "{missing}"
    );
    assert!(missing["spatial_sample_mm"].is_null());
    let pixels = fs::read(&output).unwrap();
    assert!(pixels.starts_with(b"\x89PNG"));
    let path = block(&root.join("blocks"), "index");
    let recovery = fs::read_dir(path.parent().unwrap())
        .unwrap()
        .flatten()
        .find(|e| e.file_name().to_string_lossy().starts_with("recovery-"))
        .unwrap();
    fs::write(recovery.path(), b"truncated").unwrap();
    let rebuilt = preview(true);
    assert_eq!(rebuilt["profile"]["phases"]["recovery_passes"], 2.);
    assert_eq!(rebuilt["mesh_diagnostics"], shown["mesh_diagnostics"]);
    assert_eq!(fs::read(&output).unwrap(), pixels);
    let strict = run(
        root,
        &[
            "inspect",
            "damaged.brep",
            "--cad-cache",
            "blocks",
            "--query",
            r#"{"kind":"reference","member":1}"#,
        ],
        true,
    );
    assert_eq!(strict["members"][0]["status"], "unavailable");
    assert!(strict["members"][0].get("validation").is_none());
    assert_eq!(fs::read_to_string(source).unwrap(), damaged);
}

#[test]
fn one_large_product_falls_back_once_without_publishing_a_partition() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    run(
        root,
        &["eval", "--code", "part pin=cyl(3,12)", "--out", "pin.step"],
        true,
    );
    pad_step(&root.join("pin.step"));
    let read = |jobs| {
        run(
            root,
            &[
                "inspect",
                "pin.step",
                "--query",
                r#"{"kind":"reference","member":1}"#,
                "--cad-cache",
                "cache",
                "--jobs",
                jobs,
            ],
            true,
        )
    };
    let serial = read("1");
    let fallback = read("2");
    assert_eq!(fallback["members"], serial["members"]);
    assert_eq!(fallback["members"][0]["status"], "verified");
    let phases = &fallback["profile"]["phases"];
    assert!(phases["step_parallel_joins"].is_null());
    if phases["step_readers"] == 2. {
        assert_eq!(phases["step_serial_fallbacks"], 1.);
        assert_eq!(phases["conversions"], 2.);
        let restored = read("2");
        assert!(restored["profile"]["phases"]["conversions"].is_null());
        assert_eq!(restored["members"], serial["members"]);
    }
}

#[test]
fn nonuniform_uv_edges_recover_without_changing_the_analytic_solid() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    // A 30 x 20 x 1 plate, but even a straight 3D edge has nonuniform
    // speed in U. Ordinary chord-based refinement misses the UV error.
    let code = "let p(u,v)=(10*u+20*u^3,20*v,0);part test=surface(p,u=(0,1),v=(0,1),thickness=1)";
    run(root, &["eval", "--code", code, "--out", "plate.brep"], true);
    let source = fs::read(root.join("plate.brep")).unwrap();
    let render = |jobs, cache| {
        run(
            root,
            &[
                "preview",
                "plate.brep",
                "--out",
                "plate.png",
                "--cad-cache",
                cache,
                "--redraw",
                "--jobs",
                jobs,
            ],
            true,
        )
    };
    let serial = render("1", "serial");
    let png = fs::read(root.join("plate.png")).unwrap();
    assert_eq!(serial["meshed"], 1);
    assert_eq!(serial["improved"], 1, "{serial}");
    assert_eq!(serial["quality"]["attempts"], 3);
    assert_eq!(serial["quality"]["met_target"], true);
    assert!(serial["quality"]["estimated_mm"].as_f64().unwrap() <= 0.05);
    assert_eq!(serial["verified"], false);
    let evidence = &serial["mesh_diagnostics"][0]["recovery"];
    assert!(evidence["edge_samples"].as_u64().unwrap() > 0);
    assert_eq!(evidence["missing"], json!([]));
    for cold in [true, false] {
        let other = render("4", "auto");
        assert_eq!(other["quality"], serial["quality"]);
        assert_eq!(other["mesh_diagnostics"], serial["mesh_diagnostics"]);
        assert_eq!(fs::read(root.join("plate.png")).unwrap(), png);
        let phases = &other["profile"]["phases"];
        if cold {
            assert_eq!(phases["mesh_passes"], 3.);
            assert!(matches!(phases["recovery_passes"].as_f64(), Some(1. | 2.)));
        } else {
            assert_eq!(phases["recovery_hits"], 1.);
            assert!(phases["recovery_passes"].is_null());
        }
    }
    let checked = run(
        root,
        &[
            "inspect",
            "plate.brep",
            "--cad-cache",
            "auto",
            "--query",
            r#"{"kind":"reference","member":1}"#,
        ],
        true,
    );
    let member = &checked["members"][0];
    assert_eq!(member["status"], "verified");
    assert_eq!(member["validation"]["self_intersection_checked"], true);
    assert!((member["summary"]["volume"].as_f64().unwrap() - 600.).abs() < 1e-8);
    assert_eq!(fs::read(root.join("plate.brep")).unwrap(), source);
}

#[test]
fn strict_solid_order_shares_topology_but_not_lookalikes_or_verdicts() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let k = OcctKernel::new().unwrap();
    let create = || k.make(&Op::Box([3., 5., 7.]), &[], 0).unwrap();
    let (part, other) = (create(), create());
    let turn = Frame::new([12., 3., 0.], [0., 1., 0.], [-1., 0., 0.]).unwrap();
    let rotated = k.occurrence(&part, turn).unwrap();
    let move_other = Frame::new([36., 0., 0.], [1., 0., 0.], [0., 1., 0.]).unwrap();
    let independent = k.occurrence(&other, move_other).unwrap();
    let compound = k
        .make(&Op::Compound, &[&part, &independent, &rotated], 0)
        .unwrap();
    let path = root.join("three.brep");
    k.write(&compound, &path, Format::Brep).unwrap();
    let read = |jobs| {
        run(
            root,
            &[
                "inspect",
                "three.brep",
                "--jobs",
                jobs,
                "--cad-cache",
                "cache",
            ],
            true,
        )
    };
    let first = read("1");
    let second = read("4");
    assert_eq!(first["members"], second["members"]);
    assert_eq!(second["profile"]["phases"]["aggregate_restores"], 1.);
    for report in [&first, &second] {
        assert_eq!(report["asset"]["solids"], 3);
        assert_eq!(report["profile"]["phases"]["deep_checks"], 2.);
        assert_eq!(report["profile"]["phases"]["validation_reuses"], 1.);
    }
    for (idx, item) in first["members"].as_array().unwrap().iter().enumerate() {
        let single = run(
            root,
            &["inspect", "three.brep", "--member", &(idx + 1).to_string()],
            true,
        );
        let world = &single["members"][0];
        assert_eq!(world["member"], item["member"]);
        assert_eq!(item["validation"]["self_intersection_checked"], true);
        for field in ["bbox", "size", "solids", "edges", "faces"] {
            assert_eq!(item["summary"][field], world["summary"][field]);
        }
        for axis in 0..3 {
            let position = |row: &Json| row["summary"]["centroid"][axis].as_f64().unwrap();
            assert!((position(item) - position(world)).abs() < 1e-9);
        }
        for field in ["area", "volume"] {
            assert!(
                (item["summary"][field].as_f64().unwrap()
                    - world["summary"][field].as_f64().unwrap())
                .abs()
                    < 1e-9
            );
        }
    }
    // A repeated, unlocated reference must still fail the aggregate gate.
    let repeated = k.make(&Op::Compound, &[&part, &part], 0).unwrap();
    k.write(&repeated, &path, Format::Brep).unwrap();
    let rejected = run(
        root,
        &["inspect", "three.brep", "--cad-cache", "cache"],
        false,
    );
    assert!(rejected["profile"]["phases"]["deep_checks"].is_null());
    assert!(
        rejected["error"]["reason"]
            .as_str()
            .unwrap()
            .contains("repeated solid reference")
    );
}

#[test]
fn large_aggregate_keeps_the_serial_gate_and_member_order() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let k = OcctKernel::new().unwrap();
    let a = k.make(&Op::Box([3., 5., 7.]), &[], 0).unwrap();
    let b = k.make(&Op::Cylinder(2., 6.), &[], 0).unwrap();
    let mut parts = (0..48)
        .map(|i| {
            let frame = Frame::new([i as f64 * 10., 0., 0.], [0., 1., 0.], [0., 0., 1.]).unwrap();
            k.occurrence(if i % 2 == 0 { &a } else { &b }, frame)
                .unwrap()
        })
        .collect::<Vec<_>>();
    let write = |parts: &[_]| {
        let body = k
            .make(&Op::Compound, &parts.iter().collect::<Vec<_>>(), 0)
            .unwrap();
        k.write(&body, &root.join("group.brep"), Format::Brep)
            .unwrap();
    };
    let check = |jobs, ok| run(root, &["inspect", "group.brep", "--jobs", jobs], ok);
    write(&parts);
    let serial = check("1", true);
    let parallel = check("4", true);
    assert_eq!(serial["asset"]["solids"], 48);
    assert_eq!(serial["members"], parallel["members"]);
    assert_eq!(serial["profile"]["phases"]["inner_parallel_checks"], 0.);
    assert_eq!(parallel["profile"]["phases"]["inner_parallel_checks"], 1.);
    assert_eq!(parallel["profile"]["phases"]["deep_checks"], 2.);
    parts.push(parts[0].clone());
    write(&parts);
    let rejected = check("4", false);
    assert_eq!(rejected["error"], check("1", false)["error"]);
    assert!(rejected["profile"]["phases"]["deep_checks"].is_null());
}

#[test]
fn rejected_topology_is_an_index_result_not_a_missing_geometry_block() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let k = OcctKernel::new().unwrap();
    let path = root.join("heavy.brep");
    let good = k.make(&Op::Box([1.; 3]), &[], 0).unwrap();
    k.write(&good, &path, Format::Brep).unwrap();
    let body = fs::read_to_string(&path).unwrap();
    fs::write(
        &path,
        body.replace("+2 0 *", &format!("{}*", "+2 0 ".repeat(1050))),
    )
    .unwrap();
    let page = || {
        run(
            root,
            &[
                "inspect",
                "heavy.brep",
                "--cad-cache",
                "cache",
                "--query",
                r#"{"kind":"reference","verify":false}"#,
            ],
            true,
        )
    };
    let cold = page();
    let hot = page();
    assert_eq!(cold["profile"]["phases"]["conversions"], 1.);
    assert_eq!(hot["members"], cold["members"]);
    assert_eq!(hot["members"][0]["error"]["code"], "E_BUDGET");
    assert!(hot["members"][0]["bbox"].is_null());
    assert!(hot["profile"]["phases"]["conversions"].is_null());
    let fail = super::agent::run(
        root,
        &[
            "parts",
            "subset",
            "heavy.brep",
            "--sha256",
            hot["asset"]["sha256"].as_str().unwrap(),
            "--members",
            "[1]",
            "--out",
            "no.iforge",
        ],
        3,
    );
    assert_eq!(fail["error"]["code"], "E_BUDGET");
    assert!(!root.join("no.iforge").exists());
}
