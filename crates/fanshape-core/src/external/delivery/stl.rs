//! Binary STL is an independent artifact, not a serialization of B-Rep topology.
use fanshape_kernel::geometry::{cross, dot, norm, sub};
use serde_json::{Value as Json, json};

// Bound the sort and union-find independently of the snapshot byte limit. No
// allocation depends on an unverified header or on the valence of one edge.

const NORMAL_TOL: f64 = 1e-3;
type Vertex = [u32; 3];

#[derive(PartialOrd, Ord, PartialEq, Eq)]
struct Edge {
    ends: [Vertex; 2],
    triangle: u32,
    forward: bool,
}

// Negative roots store the component's triangle count.
fn root(sets: &mut [i32], mut i: usize) -> usize {
    while sets[i] >= 0 {
        let p = sets[i] as usize;
        if sets[p] >= 0 {
            sets[i] = sets[p];
        }
        i = p;
    }
    i
}

fn topology(report: &mut Json, mut edges: Vec<Edge>, count: usize) -> bool {
    edges.sort_unstable();
    let mut sets = vec![-1; count];
    let (mut boundary, mut nonmanifold, mut conflicts) = (0, 0, 0);
    for group in edges.chunk_by(|a, b| a.ends == b.ends) {
        let first = &group[0];
        match group.len() {
            1 => boundary += 1,
            2 => conflicts += usize::from(first.forward == group[1].forward),
            _ => nonmanifold += 1,
        }
        for other in &group[1..] {
            let mut a = root(&mut sets, first.triangle as usize);
            let mut b = root(&mut sets, other.triangle as usize);
            if a != b {
                if sets[a] > sets[b] {
                    std::mem::swap(&mut a, &mut b);
                }
                sets[a] += sets[b];
                sets[b] = a as i32;
            }
        }
    }
    let sizes = sets.iter().filter(|&&x| x < 0).map(|&x| -x);
    let components = sizes.clone().count();
    report["boundary_edges"] = json!(boundary);
    report["nonmanifold_edges"] = json!(nonmanifold);
    report["orientation_conflicts"] = json!(conflicts);
    report["connected_components"] = json!(components);
    report["smallest_component_triangles"] = json!(sizes.min());
    let ok = boundary == 0 && nonmanifold == 0 && conflicts == 0;
    report["checks"]["edge_topology"] = json!(ok);
    report["checks"]["single_component"] = json!(components == 1);
    report["mesh_class"] = json!(if !ok {
        "edge_defects"
    } else if components > 1 {
        "multiple_components"
    } else {
        "single_closed_component"
    });
    ok && components == 1
}

fn read_point(record: &[u8]) -> [f64; 3] {
    std::array::from_fn(|i| f32::from_le_bytes(record[4 * i..4 * i + 4].try_into().unwrap()) as f64)
}

pub(super) fn check_stl(bytes: &[u8]) -> Json {
    let mut report = json!({
        "status":"failed", "bytes": bytes.len(), "mesh_class":"unchecked",
        "checks":{"file_length":false,"triangle_data":null,"finite_coordinates":null,
            "nondegenerate":null,"normals":null,"edge_topology":null,"single_component":null},
        "edge_matching":"exact_float32", "normal_tolerance":NORMAL_TOL,
        "limitations":["Binary STL only; units assumed mm. Edges match identical stored endpoints (signed zero normalized); no welding.",
            "Seams, cavities or coincident assembly edges can cause warnings. No vertex-link, self-intersection, B-Rep or manufacturing certification."]
    });
    if bytes.len() < 84 {
        report["reason"] = json!("short binary STL header");
        return report;
    }
    let count = u32::from_le_bytes(bytes[80..84].try_into().unwrap());
    report["declared_triangles"] = json!(count);
    let expected = 84 + 50 * u64::from(count);
    if expected != bytes.len() as u64 {
        report["reason"] = json!(format!(
            "binary STL length mismatch: expected {expected} bytes"
        ));
        return report;
    }
    report["checks"]["file_length"] = json!(true);
    let count = count as usize;
    if count == 0 {
        report["checks"]["triangle_data"] = json!(false);
        report["reason"] = json!("STL contains no triangles");
        return report;
    }
    let max_triangles =
        (fanshape_lang::ResourceBudget::current().bytes() / 2 / (3 * size_of::<Edge>() + 4))
            .min(i32::MAX as usize);
    if count > max_triangles {
        report["status"] = json!("unchecked");
        report["reason"] = json!(format!("STL analysis budget: {max_triangles} triangles"));
        return report;
    }
    let mut edges = Vec::with_capacity(3 * count);
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    let (mut nonfinite, mut degenerate, mut normals) = (0usize, 0usize, 0usize);
    let mut first_invalid = None;
    let mut signed_volume = 0.;
    let origin = read_point(&bytes[96..]);
    for (i, record) in bytes[84..].as_chunks::<50>().0.iter().enumerate() {
        let normal = read_point(record);
        let points = [12, 24, 36].map(|start| read_point(&record[start..]));
        let invalid = points.iter().flatten().filter(|x| !x.is_finite()).count();
        let len = norm(normal);
        let mut bad_normal = !len.is_finite() || (len - 1.).abs() > NORMAL_TOL;
        if invalid > 0 {
            nonfinite += invalid;
            first_invalid.get_or_insert(i);
        } else {
            for p in points {
                for a in 0..3 {
                    lo[a] = lo[a].min(p[a]);
                    hi[a] = hi[a].max(p[a]);
                }
            }
            let [a, b, c] = points;
            let face = cross(sub(b, a), sub(c, a));
            let twice_area = norm(face);
            if twice_area == 0. {
                degenerate += 1;
                first_invalid.get_or_insert(i);
            } else {
                bad_normal |= dot(normal, face) < (1. - NORMAL_TOL) * len * twice_area;
                signed_volume += dot(sub(a, origin), face) / 6.;
                let [x, y, z] =
                    points.map(|p| p.map(|v| if v == 0. { 0 } else { (v as f32).to_bits() }));
                for (x, y) in [(x, y), (y, z), (z, x)] {
                    edges.push(Edge {
                        ends: [x.min(y), x.max(y)],
                        triangle: i as u32,
                        forward: x < y,
                    });
                }
            }
        }
        if bad_normal {
            normals += 1;
            first_invalid.get_or_insert(i);
        }
    }
    report["triangles"] = json!(count);
    report["first_invalid_triangle"] = json!(first_invalid);
    report["nonfinite_coordinates"] = json!(nonfinite);
    report["degenerate_triangles"] = json!(degenerate);
    report["normal_anomalies"] = json!(normals);
    report["checks"]["triangle_data"] = json!(true);
    report["checks"]["finite_coordinates"] = json!(nonfinite == 0);
    report["checks"]["normals"] = json!(normals == 0);
    if nonfinite == 0 {
        report["bbox"] = json!([lo, hi]);
        report["size"] = json!(sub(hi, lo));
        report["checks"]["nondegenerate"] = json!(degenerate == 0);
    }
    if nonfinite > 0 || degenerate > 0 {
        report["reason"] =
            json!("non-finite coordinates or zero-area triangles; topology unchecked");
        return report;
    }
    let closed = topology(&mut report, edges, count);
    if closed {
        report["signed_volume"] = json!(signed_volume);
        report["checks"]["positive_signed_volume"] = json!(signed_volume > 0.);
    }
    if normals != 0 {
        report["reason"] = json!("non-unit, non-finite or inconsistent stored normals");
    } else if !closed || signed_volume <= 0. {
        report["status"] = json!("warning");
        report["reason"] =
            json!("review edge counts, winding and components; check individual solids separately");
    } else {
        report["status"] = json!("verified");
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stl(triangles: &[[[f32; 3]; 3]]) -> Vec<u8> {
        let mut out = vec![0; 84 + triangles.len() * 50];
        out[80..84].copy_from_slice(&(triangles.len() as u32).to_le_bytes());
        for (i, tri) in triangles.iter().enumerate() {
            let base = 84 + i * 50;
            let a = [
                tri[1][0] - tri[0][0],
                tri[1][1] - tri[0][1],
                tri[1][2] - tri[0][2],
            ];
            let b = [
                tri[2][0] - tri[0][0],
                tri[2][1] - tri[0][1],
                tri[2][2] - tri[0][2],
            ];
            let cross = [
                a[1] * b[2] - a[2] * b[1],
                a[2] * b[0] - a[0] * b[2],
                a[0] * b[1] - a[1] * b[0],
            ];
            let length = (cross[0] * cross[0] + cross[1] * cross[1] + cross[2] * cross[2]).sqrt();
            for (axis, value) in cross.into_iter().enumerate() {
                out[base + axis * 4..base + axis * 4 + 4]
                    .copy_from_slice(&(value / length.max(1e-20)).to_le_bytes());
            }
            for (j, p) in tri.iter().enumerate() {
                for (axis, x) in p.iter().enumerate() {
                    out[base + 12 + j * 12 + axis * 4..base + 16 + j * 12 + axis * 4]
                        .copy_from_slice(&x.to_le_bytes());
                }
            }
        }
        out
    }

    #[test]
    fn rejects_truncated_and_degenerate_stl() {
        assert_eq!(check_stl(&[0; 83])["status"], "failed");
        let bytes = stl(&[[[0., 0., 0.], [1., 0., 0.], [2., 0., 0.]]]);
        assert_eq!(check_stl(&bytes)["degenerate_triangles"], 1);
        assert_eq!(check_stl(&bytes)["status"], "failed");
    }

    #[test]
    fn reports_nonmanifold_edges_as_warning_evidence() {
        let bytes = stl(&[
            [[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]],
            [[1., 0., 0.], [0., 0., 0.], [1., -1., 0.]],
            [[0., 0., 0.], [1., 0., 0.], [0., 0., 1.]],
        ]);
        let report = check_stl(&bytes);
        assert_eq!(report["nonmanifold_edges"], 1);
        assert_eq!(report["mesh_class"], "edge_defects");
        assert_eq!(report["status"], "warning");
        assert_eq!(report["checks"]["edge_topology"], false);
    }

    #[test]
    fn inconsistent_winding_is_separate_from_normal_and_boundary_failures() {
        let bytes = stl(&[
            [[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]],
            [[-0., 0., 0.], [1., 0., 0.], [1., -1., 0.]],
        ]);
        let r = check_stl(&bytes);
        assert_eq!(r["orientation_conflicts"], 1);
        assert_eq!(r["normal_anomalies"], 0);
        assert_eq!(r["boundary_edges"], 4);
        assert_eq!(r["status"], "warning");
    }
    #[test]
    fn reports_open_mesh_without_certifying_it() {
        let bytes = stl(&[[[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]]]);
        let report = check_stl(&bytes);
        assert_eq!(report["triangles"], 1);
        assert_eq!(report["boundary_edges"], 3);
        assert_eq!(report["status"], "warning");
        assert_eq!(report["checks"]["edge_topology"], false);
    }
}
