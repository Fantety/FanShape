use fanshape_core::{Engine, session::Session};
use fanshape_kernel::geometry::{cross, dot, norm, sub};
use fanshape_occt::OcctKernel;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, fs};

fn check_scene_normals(engine: &Engine<OcctKernel>, path: &std::path::Path, part: &str) {
    let report = engine.export(path, Some(part), "iso", 128).unwrap();
    assert_eq!(report["mesh_quality"]["fallback_corners"], 0);
    let scene: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    let object = &scene["objects"][0];
    let points: Vec<[[f64; 3]; 3]> = serde_json::from_value(object["triangles"].clone()).unwrap();
    let normals: Vec<[[f64; 3]; 3]> = serde_json::from_value(object["normals"].clone()).unwrap();
    let mut vertices = BTreeMap::<[i64; 3], Vec<[f64; 3]>>::new();
    let mut analytic = 0;
    for (triangle, ns) in points.into_iter().zip(normals) {
        // Ignore the edge walls and the offset face of the thickened saddle.
        let on_saddle = part == "saddle"
            && triangle
                .iter()
                .all(|[x, y, z]| (z - x * x / 108. + y * y / 48.).abs() < 1e-7);
        for (p, n) in triangle.into_iter().zip(ns) {
            if on_saddle {
                let expected = [p[0] / 54., -p[1] / 24., -1.];
                assert!(dot(expected, n) > 0.99999 * norm(expected));
                analytic += 1;
            }
            vertices
                .entry(p.map(|x| (x * 1e6).round() as i64))
                .or_default()
                .push(n);
        }
    }
    if part == "saddle" {
        assert!(analytic > 0);
    } else {
        // A gentle but real tangent break at the spine join must not be welded
        // away by a smoothing-angle threshold.
        assert!(vertices.values().any(|ns| {
            ns.iter()
                .any(|&a| ns.iter().any(|&b| (0.005..0.02).contains(&norm(sub(a, b)))))
        }));
    }
}

#[test]
fn formal_mesh_quality_and_binary_facets_on_analytic_and_freeform_parts() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("part.stl");
    for (name, source) in [
        ("box", "part p=box(5,4,3)"),
        ("shaft", include_str!("../../../examples/shaft.iforge")),
        (
            "saddle",
            include_str!("../../../examples/function-saddle.iforge"),
        ),
        ("elbow", include_str!("../../../examples/elbow.iforge")),
        (
            "taper",
            include_str!("../../../examples/tapered-elbow.iforge"),
        ),
        ("reducer", include_str!("../../../examples/reducer.iforge")),
        (
            "ring",
            include_str!("../../../examples/function-ring.iforge"),
        ),
        (
            "spring",
            include_str!("../../../examples/function-spring.iforge"),
        ),
        (
            "rotor",
            include_str!("../../../examples/guided-rotor.iforge"),
        ),
    ] {
        let mut engine = Engine::new(OcctKernel::new().unwrap());
        engine.rebuild(source.into()).unwrap();
        let result = engine.export(&path, None, "iso", 128).unwrap();
        let q = &result["mesh_quality"];
        assert_eq!(q["met_target"], true, "{name}: {q}");
        assert!(q["estimated_mm"].as_f64().unwrap() <= 0.05);
        assert_eq!(q["warnings"], json!([]));
        if matches!(name, "rotor" | "saddle") {
            check_scene_normals(
                &engine,
                &dir.path().join("part.fscene"),
                if name == "rotor" { "vane_a" } else { "saddle" },
            );
        }
        if name == "box" {
            assert_eq!(q["attempts"], 1);
            assert_eq!(q["triangles"], 12);
        }
        let bytes = fs::read(&path).unwrap();
        let count = u32::from_le_bytes(bytes[80..84].try_into().unwrap());
        assert_eq!(q["triangles"], count);
        assert_eq!(bytes.len(), 84 + count as usize * 50);
        if name != "ring" {
            continue;
        }
        assert!(q["attempts"].as_u64().unwrap() > 1);
        for facet in bytes[84..].as_chunks::<50>().0 {
            let xyz = |offset: usize| {
                std::array::from_fn(|i| {
                    let k = offset + 4 * i;
                    f32::from_le_bytes(facet[k..k + 4].try_into().unwrap()) as f64
                })
            };
            let (stored, a, b, c) = (xyz(0), xyz(12), xyz(24), xyz(36));
            let face = cross(sub(b, a), sub(c, a));
            assert!((norm(stored) - 1.).abs() < 1e-5 && dot(face, stored) > 0.999 * norm(face));
            // Independent upper bound at each chord midpoint: compare to a point
            // on the analytic surface at matching polar angles, not to the mesher.
            for (p, t) in [(a, b), (b, c), (c, a)] {
                let [x, y, z]: [f64; 3] = std::array::from_fn(|i| (p[i] + t[i]) / 2.);
                let radial = x.hypot(y) - 30.;
                let r = 6. + 2. * (5. * y.atan2(x)).cos() * (3. * z.atan2(radial)).cos();
                assert!((radial.hypot(z) - r).abs() < 0.06);
            }
        }
    }
}

#[test]
fn old_layout_cache_without_normal_metadata_is_readable_but_explicitly_flat() {
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("lod");
    let mut session = Session::new(Engine::new(OcctKernel::new().unwrap()));
    let code = "part p=cyl(6,12)";
    let built = session.call("eval", json!({"code":code,"cache":cache}));
    assert_eq!(built["valid"], true, "{built}");
    let file = cache.join("index.json");
    let mut index: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    let item = index["geometry"][0].as_object_mut().unwrap();
    for key in [
        "normals_sha256",
        "preview_estimated_mm",
        "preview_fallback_corners",
    ] {
        assert!(item.remove(key).is_some());
    }
    let bytes = serde_json::to_vec(&index).unwrap();
    fs::write(&file, &bytes).unwrap();
    fs::write(
        cache.join("index.sha256"),
        format!("{:x}", Sha256::digest(bytes)),
    )
    .unwrap();
    fs::remove_file(cache.join("0.normals.json")).unwrap();
    let result = session.call("eval", json!({"code":code,"cache":cache,"mode":"layout","size":128,"out":[dir.path().join("preview.png")]}));
    assert_eq!(result["profile"]["cad_transfers"], 0, "{result}");
    let q = &result["mesh_quality"][0];
    assert_eq!(q["met_target"], false);
    assert_eq!(q["fallback_corners"], 3 * q["triangles"].as_u64().unwrap());
    assert!(
        q["warnings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|w| w.as_str().unwrap().contains("flat normals"))
    );
}
