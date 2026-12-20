//! Shared, complete-slot validation for arrays of arbitrary feature anchors.
use super::*;
use std::f64::consts::TAU;

pub(super) fn mean(points: &[Point3]) -> Point3 {
    let first = points[0];
    points.iter().fold(first, |a, &p| {
        along(a, sub(p, first), 1. / points.len() as f64)
    })
}
pub(super) struct Layout {
    pub indices: Vec<usize>,
    pub data: Json,
    pub error: f64,
}
fn check(points: &[Point3], axis: Vector3, indices: Vec<usize>) -> Option<Layout> {
    if indices.len() < 3 {
        return None;
    }
    let p: Vec<_> = indices.iter().map(|&i| points[i]).collect();
    let (mut data, error) = patterns::layout(&p, axis)?;
    data["count"] = json!(indices.len());
    data["axis"] = json!(axis);
    Some(Layout {
        indices,
        data,
        error,
    })
}
// Quantization is a lookup accelerator only. Never accept a bucket match
// without checking the world-space distance, including adjacent cells.
pub(super) struct Index<'a> {
    points: &'a [Point3],
    bins: BTreeMap<[i64; 3], Vec<usize>>,
    cell: f64,
}
impl<'a> Index<'a> {
    pub fn new(points: &'a [Point3]) -> Self {
        let cell = points
            .iter()
            .map(|&p| TOL.position(norm(p)))
            .fold(TOL.length, f64::max)
            * 4.;
        let mut bins = BTreeMap::<_, Vec<_>>::new();
        for (i, p) in points.iter().enumerate() {
            bins.entry(p.map(|x| (x / cell).floor() as i64))
                .or_default()
                .push(i);
        }
        Self { points, bins, cell }
    }
    pub fn lookup(&self, p: Point3) -> Option<usize> {
        let base = p.map(|x| (x / self.cell).floor() as i64);
        let mut found = None;
        for x in -1..=1 {
            for y in -1..=1 {
                for z in -1..=1 {
                    if let Some(bin) = self.bins.get(&[base[0] + x, base[1] + y, base[2] + z]) {
                        for &i in bin {
                            if near(self.points[i], p) && found.replace(i).is_some() {
                                return None;
                            }
                        }
                    }
                }
            }
        }
        found
    }
}
fn run(index: &Index<'_>, p: Point3, delta: Vector3, b: &mut Budget) -> Result<Vec<usize>> {
    let mut line = vec![];
    for i in 0..index.points.len() {
        b.spend(1)?;
        let Some(j) = index.lookup(along(p, delta, i as f64)) else {
            break;
        };
        line.push(j);
    }
    Ok(line)
}

pub(super) fn find(
    points: &[Point3],
    axis: Vector3,
    b: &mut Budget,
) -> Result<(Vec<Layout>, bool)> {
    let n = points.len();
    if n < 3 {
        return Ok((vec![], false));
    }
    if let Some(all) = check(points, axis, (0..n).collect()) {
        return Ok((vec![all], false));
    }
    let index = Index::new(points);
    let mut sets = BTreeSet::new();
    // From a corner and two orthogonal steps, trace complete rows. A circular
    // candidate needs consecutive equal chords, including its closing chord.
    for (i, &p) in points.iter().enumerate() {
        for (j, &q) in points.iter().enumerate() {
            if i == j || near(p, q) {
                continue;
            }
            b.spend(n)?;
            let d = sub(q, p);
            let len = norm(d);
            let line = run(&index, p, d, b)?;
            if line.len() >= 3 && index.lookup(along(p, d, -1.)).is_none() {
                sets.insert(line.clone());
            }
            for (k, &r) in points.iter().enumerate() {
                if i == k || j == k {
                    continue;
                }
                let e = sub(r, p);
                let len2 = norm(e);
                if len2 < TOL.length {
                    continue;
                }
                let cosine = dot(d, e) / (len * len2);
                if cosine.abs() <= TOL.direction && j < k {
                    let mut grid = vec![];
                    for h in 0..n {
                        let row = run(&index, along(p, e, h as f64), d, b)?;
                        if row.len() < line.len() {
                            break;
                        }
                        grid.extend_from_slice(&row[..line.len()]);
                    }
                    if grid.len() >= 2 * line.len() {
                        sets.insert(grid);
                    }
                }
                if j > k || (len - len2).abs() > 2. * TOL.length {
                    continue;
                }
                let angle = std::f64::consts::PI - cosine.clamp(-1., 1.).acos();
                let count = (TAU / angle).round() as usize;
                if !(3..=n).contains(&count)
                    || (angle - TAU / count as f64).abs() * len > 4. * TOL.length
                {
                    continue;
                }
                let center = along(along(p, d, 0.5 / (1. + cosine)), e, 0.5 / (1. + cosine));
                let u = sub(p, center);
                let v = cross(axis, u);
                let mut ring = vec![];
                for h in 0..count {
                    b.spend(1)?;
                    let (sin, cos) = (TAU * h as f64 / count as f64).sin_cos();
                    let Some(m) = index.lookup(along(along(center, u, cos), v, sin)) else {
                        break;
                    };
                    ring.push(m);
                }
                if ring.len() == count {
                    sets.insert(ring);
                }
            }
        }
    }
    let mut distinct = BTreeSet::new();
    let mut pool = vec![];
    for mut ids in sets {
        let size = ids.len();
        ids.sort_unstable();
        ids.dedup();
        if ids.len() == size
            && distinct.insert(ids.clone())
            && let Some(v) = check(points, axis, ids)
        {
            pool.push(v);
        }
    }
    pool.sort_by_key(|r| std::cmp::Reverse(r.indices.len()));
    let mut used = BTreeSet::new();
    let mut ambiguous = false;
    let mut result = vec![];
    // Do not arbitrarily choose between conflicting equal-size explanations.
    for layer in pool.chunk_by(|a, b| a.indices.len() == b.indices.len()) {
        let choices: Vec<_> = layer
            .iter()
            .filter(|l| l.indices.iter().all(|i| !used.contains(i)))
            .collect();
        let mut freq = vec![0; n];
        for l in &choices {
            for &i in &l.indices {
                freq[i] += 1;
            }
        }
        for l in choices {
            used.extend(l.indices.iter().copied());
            if l.indices.iter().any(|&i| freq[i] > 1) {
                ambiguous = true;
                continue;
            }
            result.push(Layout {
                indices: l.indices.clone(),
                data: l.data.clone(),
                error: l.error,
            });
        }
    }
    Ok((result, ambiguous))
}
