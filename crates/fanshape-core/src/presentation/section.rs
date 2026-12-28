//! Optional display caps. Intersect the already placed *display* triangles;
//! never make another mesh or send these triangles back to the kernel.
use super::{P, Triangle};
use fanshape_kernel::geometry::{along, cross, dot, sub, unit};
use std::collections::{BTreeMap, BTreeSet};

type Point = [i64; 2];
type Segment = [Point; 2];
const SNAP: f64 = 1e-7; // mm; a weld grid for display vertices only
const AMBIGUOUS: &str = "open, intersecting or ambiguous section contours";
const BUDGET: &str = "display section exceeds the work or memory budget";

pub(super) fn cap(
    mesh: impl Iterator<Item = Triangle>,
    n: P,
    offset: f64,
    left: &mut usize,
) -> Result<Vec<Triangle>, &'static str> {
    let seed = if n[0].abs() < 0.8 {
        [1., 0., 0.]
    } else {
        [0., 1., 0.]
    };
    let v = unit(cross(n, seed)).ok_or(AMBIGUOUS)?;
    let u = cross(v, n);
    let mut origin = None;
    let mut edges = Vec::new();
    let (mut above, mut below, mut coplanar) = (false, false, false);
    let max_edges = fanshape_lang::ResourceBudget::current().bytes() / 16 / 512;
    for tri in mesh {
        let dist = tri.map(|p| {
            let d = dot(p, n) - offset;
            if d.abs() < SNAP * 0.25 { 0. } else { d }
        });
        above |= dist.iter().any(|&d| d > 0.);
        below |= dist.iter().any(|&d| d < 0.);
        coplanar |= dist == [0.; 3];
        // Half-open ownership: an edge on the plane is taken from the
        // discarded side only. A point contact emits no segment.
        let mut hits = [[0.; 3]; 2];
        let mut count = 0;
        for i in 0..3 {
            let j = (i + 1) % 3;
            if (dist[i] > 0.) != (dist[j] > 0.) {
                let (a, b) = if dist[i] > 0. { (i, j) } else { (j, i) };
                hits[count] = along(tri[b], sub(tri[a], tri[b]), dist[b] / (dist[b] - dist[a]));
                count += 1;
            }
        }
        if count == 0 || hits[0] == hits[1] {
            continue;
        }
        let o = *origin.get_or_insert_with(|| along(hits[0], n, offset - dot(hits[0], n)));
        let edge = hits.map(|p| [u, v].map(|axis| (dot(sub(p, o), axis) / SNAP).round() as i64));
        if edge[0] == edge[1] {
            continue;
        }
        if edges.len() >= max_edges {
            return Err(BUDGET);
        }
        edges.push(edge);
    }
    if !above || !below {
        return Ok(vec![]);
    }
    if coplanar {
        return Err("clip coincides with mesh faces");
    }
    let origin = origin.ok_or(AMBIGUOUS)?;
    fill(
        edges,
        |x, y| along(along(origin, u, x * SNAP), v, y * SNAP),
        left,
    )
}

/// A closed intersection has degree two at every vertex. Sweep each strip
/// between vertex events by even/odd parity, so nested voids and islands do
/// not need a guessed orientation or a bridge between polygon rings.
fn fill(
    mut edges: Vec<Segment>,
    world: impl Fn(f64, f64) -> P,
    left: &mut usize,
) -> Result<Vec<Triangle>, &'static str> {
    if edges.is_empty() {
        return Err(AMBIGUOUS);
    }
    // Shear the scan axis so no edge lies along a strip boundary. Integer
    // endpoints avoid inconsistent event ordering for shared vertices.
    if edges
        .iter()
        .flatten()
        .flatten()
        .any(|p| p.unsigned_abs() > 1 << 48)
    {
        return Err("section extent too large for reliable capping");
    }
    let shear = (0..=15)
        .find(|k| {
            edges
                .iter()
                .all(|[a, b]| a[1] + k * a[0] != b[1] + k * b[0])
        })
        .ok_or(AMBIGUOUS)?;
    let mut degree = BTreeMap::<Point, u8>::new();
    let mut events = BTreeMap::<i64, Vec<usize>>::new();
    for (i, seg) in edges.iter_mut().enumerate() {
        for p in seg.iter_mut() {
            p[1] += shear * p[0];
            let d = degree.entry(*p).or_default();
            *d += 1;
            if *d > 2 {
                return Err(AMBIGUOUS);
            }
            events.entry(p[1]).or_default().push(i);
        }
        if seg[0][1] > seg[1][1] {
            seg.swap(0, 1);
        }
    }
    if degree.values().any(|&d| d != 2) {
        return Err(AMBIGUOUS);
    }
    let mut active = BTreeSet::new();
    let mut triangles = Vec::new();
    let mut scan = events.into_iter().peekable();
    while let Some((y, ids)) = scan.next() {
        for i in ids {
            if edges[i][0][1] == y {
                active.insert(i);
            } else {
                active.remove(&i);
            }
        }
        let Some(&(next, _)) = scan.peek() else {
            break;
        };
        if !active.len().is_multiple_of(2) {
            return Err(AMBIGUOUS);
        }
        *left = left.checked_sub(active.len()).ok_or(BUDGET)?;
        let mut cuts = active
            .iter()
            .map(|&i| {
                let [a, b] = edges[i];
                [y, next].map(|s| {
                    if s == b[1] {
                        b[0] as f64
                    } else {
                        a[0] as f64
                            + (b[0] - a[0]) as f64 * ((s - a[1]) as f64 / (b[1] - a[1]) as f64)
                    }
                })
            })
            .collect::<Vec<_>>();
        cuts.sort_unstable_by(|a, b| (a[0] + a[1]).total_cmp(&(b[0] + b[1])));
        for pair in cuts.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            if a == b || a[0] > b[0] || a[1] > b[1] {
                return Err(AMBIGUOUS);
            }
        }
        let point = |x: f64, s: i64| world(x, s as f64 - shear as f64 * x);
        for pair in cuts.as_chunks::<2>().0 {
            let ([a, d], [b, c]) = (pair[0], pair[1]);
            if a < b {
                triangles.push([point(a, y), point(b, y), point(c, next)]);
            }
            if d < c {
                triangles.push([point(a, y), point(c, next), point(d, next)]);
            }
        }
    }
    if triangles.is_empty() || !active.is_empty() {
        return Err(AMBIGUOUS);
    }
    Ok(triangles)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn rect(x: i64, y: i64, s: i64) -> [Segment; 4] {
        let p = [[x, y], [x + s, y], [x + s, y + s], [x, y + s]];
        std::array::from_fn(|i| [p[i], p[(i + 1) % 4]])
    }
    fn check(e: Vec<Segment>) -> Result<Vec<Triangle>, &'static str> {
        fill(e, |x, y| [x, y, 0.], &mut 1000)
    }
    #[test]
    fn parity_keeps_holes_nested_islands_and_separate_rings() {
        let tris =
            check([rect(0, 0, 10), rect(2, 2, 6), rect(4, 4, 2), rect(12, 0, 3)].concat()).unwrap();
        let area = tris
            .iter()
            .map(|[a, b, c]| cross(sub(*b, *a), sub(*c, *a))[2] * 0.5)
            .sum::<f64>();
        assert!((area - 77.).abs() < 1e-8);
    }
    #[test]
    fn refuses_open_nonmanifold_and_crossing_rings() {
        assert!(check(rect(0, 0, 8)[..3].to_vec()).is_err());
        assert!(check([rect(0, 0, 8), rect(8, 8, 3)].concat()).is_err());
        assert!(check([rect(0, 0, 8), rect(3, 2, 8)].concat()).is_err());
    }
}
