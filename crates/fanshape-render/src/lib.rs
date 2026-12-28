//! Orthographic supersampled z-buffer. Creases are depth/normal discontinuities,
//! not individual tessellation edges. STL uses the same independent mesh copy.
#[cfg(test)]
mod reference;
mod visibility;
use fanshape_kernel::{CornerNormals, MeshSample, Point3 as P, Triangle, performance};
use std::{
    fs::File,
    io::{self, BufWriter, Write},
    path::Path,
};
fn sub(a: P, b: P) -> P {
    std::array::from_fn(|i| a[i] - b[i])
}
fn dot(a: P, b: P) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: P, b: P) -> P {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn unit(a: P) -> P {
    let l = dot(a, a).sqrt().max(1e-30);
    a.map(|x| x / l)
}
fn normal(t: &Triangle) -> P {
    unit(cross(sub(t[1], t[0]), sub(t[2], t[0])))
}
/// STL stores float32 coordinates. Use their actual plane, not a shading
/// normal, and reject triangles that collapse or flip during conversion.
pub fn stl_normal(t: &Triangle) -> Option<P> {
    let stored = t.map(|p| p.map(|v| f64::from(v as f32)));
    let n = normal(&stored);
    (dot(n, n) > 0.99999 && dot(n, normal(t)) > 0.).then_some(n)
}
pub fn stl(path: &Path, mesh: &[Triangle]) -> io::Result<()> {
    write_stl(path, mesh.len(), mesh.iter().copied())
}
pub fn stl_parts(path: &Path, parts: &[MeshSample]) -> io::Result<()> {
    write_stl(
        path,
        parts.iter().map(|p| p.triangles.len()).sum(),
        parts.iter().flat_map(|p| p.triangles.iter().copied()),
    )
}
pub fn write_stl(
    path: &Path,
    count: usize,
    mesh: impl Iterator<Item = Triangle>,
) -> io::Result<()> {
    let count = u32::try_from(count).map_err(io::Error::other)?;
    let mut w = BufWriter::new(File::create(path)?);
    w.write_all(&[0; 80])?;
    w.write_all(&count.to_le_bytes())?;
    for t in mesh {
        let n = stl_normal(&t).ok_or_else(|| io::Error::other("invalid float32 STL facet"))?;
        for v in n.into_iter().chain(t.iter().flatten().copied()) {
            w.write_all(&(v as f32).to_le_bytes())?
        }
        w.write_all(&[0, 0])?
    }
    w.flush()
}
#[derive(Clone, Copy)]
struct Sample {
    z: f32,
    n: [f32; 3],
    owner: u32,
}
const PAPER: [u8; 3] = [244, 247, 250];
pub type Layer<'a> = (&'a [Triangle], [u8; 3]);
/// Ordered by visible name in the complete scene, never by screen position.
pub fn color(index: usize) -> [u8; 3] {
    const PALETTE: [[u8; 3]; 10] = [
        [157, 191, 214],
        [244, 165, 78],
        [71, 190, 165],
        [208, 133, 192],
        [225, 107, 91],
        [142, 155, 225],
        [200, 192, 92],
        [87, 172, 211],
        [165, 202, 118],
        [195, 151, 124],
    ];
    if let Some(rgb) = PALETTE.get(index) {
        return *rgb;
    }
    // Spread larger sets around the hue wheel rather than repeating the first ten.
    let h = (index as f64 * 0.618033988749895).fract() * 6.;
    let x = (137. * (1. - (h % 2. - 1.).abs())).round() as u8 + 88;
    match h as u8 {
        0 => [225, x, 88],
        1 => [x, 225, 88],
        2 => [88, 225, x],
        3 => [88, x, 225],
        4 => [x, 88, 225],
        _ => [225, 88, x],
    }
}
/// Presentation only. Camera direction points from the scene to the viewer.
#[derive(Default)]
pub struct Display<'a> {
    pub poses: Vec<fanshape_kernel::geometry::Frame>,
    /// Independent per-corner surface normals. Empty layers use flat shading.
    pub normals: Vec<&'a [CornerNormals]>,
    pub camera: Option<(P, P)>,
    pub framing: Option<(P, f64)>,
    pub clip: Option<(P, f64)>,
    /// Empty for legacy global clipping. Caps and unrelated objects bypass it.
    pub clip_mask: Vec<bool>,
    pub cap_start: Option<usize>,
    pub hatch: bool,
    pub background: Option<[u8; 3]>,
    pub hide_labels: bool,
    pub markers: &'a [P],
    pub ghost: Vec<bool>,
}

// Only reached when every regular sample missed. Clip the actual polygon to
// the camera, user plane and unit strips; don't turn an empty view into ink.
fn recover_thin(
    tri: [P; 3],
    clip: Option<P>,
    w: usize,
    y0: usize,
    y1: usize,
    mut emit: impl FnMut(usize, usize, f32),
) {
    type V = [f64; 4];
    fn cut(p: &[V], axis: usize, d: f64, sign: f64) -> Vec<V> {
        let mut out = Vec::with_capacity(p.len() + 1);
        let Some(&mut_a) = p.last() else {
            return out;
        };
        let mut a = mut_a;
        for &b in p {
            let (s, t) = ((a[axis] - d) * sign, (b[axis] - d) * sign);
            if (s < 0.) != (t < 0.) {
                out.push(std::array::from_fn(|i| a[i] + s / (s - t) * (b[i] - a[i])));
            }
            if t >= 0. {
                out.push(b);
            }
            a = b;
        }
        out
    }
    let mut p: Vec<V> = tri
        .iter()
        .enumerate()
        .map(|(i, &[x, y, z])| [x, y, z, clip.map_or(0., |c| c[i])])
        .collect();
    for (axis, d, sign) in [
        (3, 0., -1.),
        (0, 0., 1.),
        (0, w as f64, -1.),
        (1, y0 as f64, 1.),
        (1, y1 as f64, -1.),
    ] {
        p = cut(&p, axis, d, sign);
        if p.len() < 3 {
            return;
        }
    }
    let range = |i: usize| {
        p.iter().map(|v| v[i]).fold(f64::INFINITY, f64::min).floor() as usize
            ..p.iter()
                .map(|v| v[i])
                .fold(f64::NEG_INFINITY, f64::max)
                .ceil() as usize
    };
    let axis = usize::from(range(1).len() > range(0).len());
    for j in range(axis) {
        let part = cut(&cut(&p, axis, j as f64, 1.), axis, (j + 1) as f64, -1.);
        if part.len() < 3 {
            continue;
        }
        let a = part[0];
        if !part[1..].windows(2).any(|ab| {
            let (b, c) = (ab[0], ab[1]);
            (b[0] - a[0]) * (c[1] - a[1]) != (b[1] - a[1]) * (c[0] - a[0])
        }) {
            continue;
        }
        let [x, y, z]: P =
            std::array::from_fn(|i| part.iter().map(|v| v[i]).sum::<f64>() / part.len() as f64);
        if x >= 0. && x < w as f64 && y >= y0 as f64 && y < y1 as f64 {
            emit(x as usize, y as usize, z as f32);
        }
    }
}
type Block = (usize, usize, P, P);
#[derive(Default)]
struct Scratch {
    index: Option<visibility::Index>,
    block_size: usize,
    // Lives for one immutable display only. Orthographic views permute the
    // exact projected extrema; arbitrary camera axes require a fresh scan.
    blocks: Vec<Block>,
    previous: Option<&'static str>,
    opaque: Vec<Sample>,
    ghosts: Option<Vec<Sample>>,
}
#[cfg(test)]
fn view(
    layers: &[Layer<'_>],
    label: &str,
    size: usize,
    display: &Display<'_>,
) -> io::Result<Vec<[u8; 3]>> {
    draw_view(layers, label, size, display, &mut Scratch::default(), 1)
}
fn draw_view(
    layers: &[Layer<'_>],
    label: &str,
    size: usize,
    display: &Display<'_>,
    scratch: &mut Scratch,
    jobs: usize,
) -> io::Result<Vec<[u8; 3]>> {
    let dir = unit(match label {
        "custom" => {
            display
                .camera
                .ok_or_else(|| io::Error::other("missing camera"))?
                .0
        }
        "front" => [0., -1., 0.],
        "back" => [0., 1., 0.],
        "left" => [-1., 0., 0.],
        "right" => [1., 0., 0.],
        "top" => [0., 0., 1.],
        "iso" => [1., -1., 0.85],
        _ => return Err(io::Error::other("invalid view")),
    });
    let right = if let Some((_, up)) = display.camera {
        unit(cross(up, dir))
    } else if label == "top" {
        [1., 0., 0.]
    } else {
        unit(cross([0., 0., 1.], dir))
    };
    let down = cross(right, dir);
    let project = |p: P| [dot(p, right), dot(p, down), dot(p, dir)];
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    let world = |i: usize, p: P| display.poses.get(i).map_or(p, |pose| pose.transform(p));
    let projection = performance::span("projection_ms");
    // Chunk extremely large meshes so a band never needs to transform the
    // rest of a large part just because its overall box overlaps the band.
    let block_size = scratch.block_size.max(64);
    let mask = if display.framing.is_some() || display.clip.is_some() {
        let _cull = performance::span("scene_cull_ms");
        let index = scratch
            .index
            .get_or_insert_with(|| visibility::Index::new(layers, display));
        let mask = index.candidates(display, right, down);
        performance::add(
            "culled_instances",
            mask.iter().filter(|&&v| !v).count() as f64,
        );
        Some(mask)
    } else {
        None
    };
    let rejected = |i: usize| mask.as_ref().is_some_and(|m| !m[i]);
    let blocks = &mut scratch.blocks;
    let reuse = match (scratch.previous, label) {
        (Some("front"), "right") => {
            for (_, _, lo, hi) in blocks.iter_mut() {
                (*lo, *hi) = ([-hi[2], lo[1], lo[0]], [-lo[2], hi[1], hi[0]]);
            }
            true
        }
        (Some("right"), "top") => {
            for (_, _, lo, hi) in blocks.iter_mut() {
                (*lo, *hi) = ([lo[2], -hi[0], -hi[1]], [hi[2], -lo[0], -lo[1]]);
            }
            true
        }
        _ => false,
    };
    // With a pinned frame the visible subset can change between views.
    scratch.previous = match label {
        _ if display.framing.is_some() => None,
        "front" => Some("front"),
        "right" => Some("right"),
        _ => None,
    };
    if !reuse {
        blocks.clear();
        let required = layers
            .iter()
            .enumerate()
            .filter(|(i, _)| display.framing.is_none() || !rejected(*i))
            .map(|(_, (m, _))| m.len().div_ceil(block_size))
            .sum();
        blocks
            .try_reserve_exact(required)
            .map_err(io::Error::other)?;
        for (owner, (mesh, _)) in layers.iter().enumerate() {
            let normals = display.normals.get(owner).copied().unwrap_or_default();
            if !normals.is_empty() && normals.len() != mesh.len() {
                return Err(io::Error::other("mesh and normal counts differ"));
            }
            if display.framing.is_some() && rejected(owner) {
                continue;
            }
            for first in (0..mesh.len()).step_by(block_size) {
                blocks.push((owner, first, [f64::INFINITY; 3], [f64::NEG_INFINITY; 3]));
            }
        }
        let project_blocks = |blocks: &mut [(usize, usize, P, P)]| {
            for (owner, first, min, max) in blocks {
                let mesh = layers[*owner].0;
                for p in mesh[*first..(*first + block_size).min(mesh.len())]
                    .iter()
                    .flatten()
                {
                    let p = project(world(*owner, *p));
                    for i in 0..3 {
                        min[i] = min[i].min(p[i]);
                        max[i] = max[i].max(p[i]);
                    }
                }
            }
        };
        let workers = jobs.min(blocks.len() / 512);
        if workers < 2 {
            project_blocks(blocks);
        } else {
            let per_worker = blocks.len().div_ceil(workers);
            std::thread::scope(|s| {
                for group in blocks.chunks_mut(per_worker) {
                    s.spawn(move || project_blocks(group));
                }
            });
        }
    } else {
        performance::add("projection_reuses", 1.);
    }
    for (_, _, min, max) in blocks.iter() {
        for i in 0..3 {
            lo[i] = lo[i].min(min[i]);
            hi[i] = hi[i].max(max[i]);
        }
    }
    drop(projection);
    let w = size * 2;
    let (center, span) = display.framing.map_or_else(
        || {
            (
                std::array::from_fn(|i| (lo[i] + hi[i]) / 2.),
                (hi[0] - lo[0]).max(hi[1] - lo[1]) / 0.82,
            )
        },
        |(point, span)| (project(point), span),
    );
    if !span.is_finite() || span <= 0. {
        return Err(io::Error::other("invalid projected span"));
    }
    let scale = w as f64 / span;
    let screen = |p: P| {
        let p = project(p);
        std::array::from_fn(|i| (p[i] - center[i]) * scale + size as f64)
    };
    let blank = Sample {
        z: f32::NEG_INFINITY,
        n: [0.; 3],
        owner: u32::MAX,
    };
    let buf = &mut scratch.opaque;
    buf.clear();
    buf.resize(w * w, blank);
    // A separate nearest ghost surface avoids draw-order dependence. It is
    // an inspection overlay, not multi-layer optical transparency.
    let ghost = &mut scratch.ghosts;
    if display.ghost.contains(&true) {
        let overlay = ghost.get_or_insert_with(Vec::new);
        overlay.clear();
        overlay.resize(w * w, blank);
    }
    const TILE: usize = 32;
    let timer = performance::span("raster_ms");
    let jobs = jobs.min(w.div_ceil(TILE));
    let reverse = jobs > 1 && layers.len() >= 64;
    // Bound references independently from triangle count. Bins are per group
    // of rows, tile-local z floors are monotone and never shared by workers.
    let band = if jobs == 1 {
        w
    } else {
        TILE.max(w.div_ceil(64))
    };
    let mut bins = vec![Vec::<u32>::new(); w.div_ceil(band)];
    for (i, &(owner, _, min, max)) in blocks.iter().enumerate() {
        if rejected(owner) {
            continue;
        }
        if (0..2).any(|j| min[j] > center[j] + span * 0.5 || max[j] < center[j] - span * 0.5) {
            continue;
        }
        let rows = |v: f64| ((v - center[1]) * scale + size as f64).max(0.) as usize / band;
        for bin in &mut bins[rows(min[1]).min((w - 1) / band)..=rows(max[1]).min((w - 1) / band)] {
            bin.push(i as u32);
        }
    }
    if performance::enabled() {
        performance::add("raster_blocks", blocks.len() as f64);
        performance::add(
            "block_visits",
            bins.iter().map(Vec::len).sum::<usize>() as f64,
        );
    }
    // Reverse submission uses >= rather than >, so the first original
    // triangle still wins ties, including ties after f32 depth rounding.
    if reverse {
        for bin in &mut bins {
            bin.reverse();
        }
    }
    let culled = std::sync::atomic::AtomicUsize::new(0);
    let raster = |bin: usize,
                  opaque: &mut [Sample],
                  mut transparent: Option<&mut [Sample]>,
                  recover: bool| {
        let y0 = bin * band;
        let y1 = y0 + opaque.len() / w;
        let mut floors = vec![(f32::NEG_INFINITY, 0u8); w.div_ceil(TILE) * 2];
        let mut skipped = 0;
        for &block in &bins[bin] {
            let (owner, first, min, max) = blocks[block as usize];
            let mesh = layers[owner].0;
            let ghost_layer = display.ghost.get(owner) == Some(&true);
            let target = if ghost_layer {
                transparent.as_deref_mut().unwrap()
            } else {
                &mut *opaque
            };
            let normals = display.normals.get(owner).copied().unwrap_or_default();
            let end = (first + block_size).min(mesh.len());
            // Dense meshes often put a whole block behind just a handful of
            // samples. Check that exact footprint before transforming any of
            // its vertices. Keep ties, holes, ghost layers and thin recovery
            // independent. Large rectangles use the regular tile path.
            if jobs > 1 && !recover && end - first >= 16 {
                let coord = |x: f64, i: usize| (x - center[i]) * scale + size as f64;
                let left = (coord(min[0], 0).floor() as usize).min(w);
                let right = (coord(max[0], 0).ceil() as usize).min(w);
                let top = (coord(min[1], 1).floor() as usize).max(y0);
                let bottom = (coord(max[1], 1).ceil() as usize).min(y1);
                if left >= right || top >= bottom {
                    continue;
                }
                if (right - left) * (bottom - top) <= 1024 {
                    let lo = coord(min[2], 2);
                    let hi = coord(max[2], 2);
                    // The three barycentric weights are >= -1e-9. Inflate
                    // past that slack and round to depth-buffer precision.
                    let upper = (hi + 1e-7 * hi.abs().max(lo.abs()).max(1.)) as f32;
                    if (top..bottom).all(|y| {
                        let row = (y - y0) * w;
                        target[row + left..row + right]
                            .iter()
                            .all(|sample| sample.z > upper)
                    }) {
                        skipped += 1;
                        continue;
                    }
                }
            }
            for pos in first..end {
                let index = if reverse {
                    end - 1 - (pos - first)
                } else {
                    pos
                };
                let tri = &mesh[index];
                let tri = &tri.map(|p| world(owner, p));
                let clip = display
                    .clip
                    .filter(|_| display.clip_mask.get(owner) != Some(&false))
                    .map(|(normal, d)| tri.map(|p| dot(normal, p) - d));
                if clip.is_some_and(|dist| dist.iter().all(|v| *v > 0.)) {
                    continue;
                }
                let [a, b, c] = tri.map(screen);
                let u = sub(b, a);
                let v = sub(c, a);
                let det = u[0] * v[1] - u[1] * v[0];
                if det.abs() < 1e-10 {
                    continue;
                }
                let range = |i: usize| {
                    a[i].min(b[i]).min(c[i]).floor() as usize
                        ..(a[i].max(b[i]).max(c[i]).ceil() as usize).min(w)
                };
                let yr = range(1);
                let ys = yr.start.max(y0)..yr.end.min(y1);
                let xs = range(0);
                if ys.is_empty() || xs.is_empty() {
                    continue;
                }
                // Most projected triangles on dense assemblies contribute no
                // samples. Do not transform any normals before a depth win.
                let flat = || project(normal(tri));
                let mut shading = None;
                if recover {
                    // Use the same strip intersections even for the single
                    // full-height serial job: polygon centroids must not vary
                    // with worker count for a wholly subpixel silhouette.
                    let strip = TILE.max(w.div_ceil(64));
                    for start in (ys.start / strip * strip..ys.end).step_by(strip) {
                        recover_thin(
                            [a, b, c],
                            clip,
                            w,
                            start,
                            (start + strip).min(y1),
                            |x, y, z| {
                                let dst = &mut target[(y - y0) * w + x];
                                if z > dst.z || (reverse && z == dst.z) {
                                    *dst = Sample {
                                        z,
                                        n: flat().map(|v| v as f32),
                                        owner: owner as u32,
                                    };
                                }
                            },
                        );
                    }
                    continue;
                }
                // Include the barycentric tolerance and rounding in the upper
                // bound. A partially covered tile has floor -infinity.
                let max_z = (a[2].max(b[2]).max(c[2])
                    + 1e-8 * (a[2].abs() + u[2].abs() + v[2].abs()))
                    as f32;
                let tile = if jobs == 1 { w } else { TILE };
                for tx in xs.start / tile..=(xs.end - 1) / tile {
                    let (left, right) = (tx * tile, ((tx + 1) * tile).min(w));
                    let (floor, writes) = &mut floors[2 * tx + usize::from(ghost_layer)];
                    if max_z < *floor {
                        continue;
                    }
                    let xx = xs.start.max(left)..xs.end.min(right);
                    for y in ys.clone() {
                        let dy = y as f64 + 0.5 - a[1];
                        for x in xx.clone() {
                            let dx = x as f64 + 0.5 - a[0];
                            let s = (dx * v[1] - dy * v[0]) / det;
                            let t = (dy * u[0] - dx * u[1]) / det;
                            if s >= -1e-9 && t >= -1e-9 && s + t <= 1. + 1e-9 {
                                if clip.is_some_and(|[a, b, c]| a + s * (b - a) + t * (c - a) > 0.)
                                {
                                    continue;
                                }
                                let z = (a[2] + u[2] * s + v[2] * t) as f32;
                                let dst = &mut target[(y - y0) * w + x];
                                if z > dst.z || (reverse && z == dst.z && z.is_finite()) {
                                    // Orthographic projection preserves barycentric weights. Use
                                    // the same continuous normal for lighting and crease detection.
                                    let &(flat, corners) = &*shading.get_or_insert_with(|| {
                                        let corners = normals.get(index).map(|ns| {
                                            ns.map(|n| {
                                                let n = n.map(f64::from);
                                                project(
                                                    display
                                                        .poses
                                                        .get(owner)
                                                        .map_or(n, |pose| pose.direction(n)),
                                                )
                                            })
                                        });
                                        (flat(), corners)
                                    });
                                    let n = corners
                                        .map_or(flat, |[a, b, c]| {
                                            let n = std::array::from_fn(|i| {
                                                a[i] + s * (b[i] - a[i]) + t * (c[i] - a[i])
                                            });
                                            if dot(n, n) > 1e-20 { unit(n) } else { flat }
                                        })
                                        .map(|v| v as f32);
                                    *dst = Sample {
                                        z,
                                        n,
                                        owner: owner as u32,
                                    }
                                }
                            }
                        }
                    }
                    if jobs > 1 && ys.len() == y1 - y0 && xx.len() == right - left {
                        *writes += 1;
                        if *writes == 4 {
                            *writes = 0;
                            *floor = target
                                .chunks_exact(w)
                                .flat_map(|r| &r[left..right])
                                .map(|p| p.z)
                                .fold(f32::INFINITY, f32::min);
                        }
                    }
                }
            }
        }
        culled.fetch_add(skipped, std::sync::atomic::Ordering::Relaxed);
    };
    if jobs == 1 {
        raster(0, buf, ghost.as_deref_mut(), false);
    } else {
        let mut tasks = buf
            .chunks_mut(w * band)
            .zip(
                ghost
                    .iter_mut()
                    .flat_map(|g| g.chunks_mut(w * band))
                    .map(Some)
                    .chain(std::iter::repeat_with(|| None)),
            )
            .enumerate()
            .collect::<Vec<_>>();
        // Start the densest bands first; no change to fragment order in a band.
        tasks.sort_unstable_by_key(|(i, _)| std::cmp::Reverse(bins[*i].len()));
        let tasks = std::sync::Mutex::new(tasks.into_iter());
        std::thread::scope(|scope| {
            for _ in 0..jobs {
                scope.spawn(|| {
                    loop {
                        let task = tasks.lock().unwrap().next();
                        let Some((i, (buf, ghost))) = task else { break };
                        raster(i, buf, ghost, false);
                    }
                });
            }
        });
    }
    performance::add(
        "occluded_blocks",
        culled.load(std::sync::atomic::Ordering::Relaxed) as f64,
    );
    let empty = |buf: &[Sample], ghost: Option<&[Sample]>| {
        !buf.iter().any(|s| s.z.is_finite())
            && !ghost.is_some_and(|g| g.iter().any(|s| s.z.is_finite()))
    };
    if empty(buf, ghost.as_deref()) {
        performance::add("thin_resamples", 1.);
        for (i, rows) in buf.chunks_mut(w * band).enumerate() {
            raster(
                i,
                rows,
                ghost
                    .as_mut()
                    .map(|g| &mut g[i * w * band..i * w * band + rows.len()]),
                true,
            );
        }
        if empty(buf, ghost.as_deref()) {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "empty preview: check clip, camera and framing",
            ));
        }
    }
    drop(timer);
    let _shading = performance::span("shade_ms");
    let shade = |buf: &[Sample], i: usize| {
        let p = buf[i];
        if !p.z.is_finite() {
            return display.background.unwrap_or(PAPER);
        }
        let [x, y, z] = p.n;
        if i.is_multiple_of(w)
            || (i + 1).is_multiple_of(w)
            || [i.wrapping_sub(w), i + w, i.wrapping_sub(1), i + 1]
                .iter()
                .any(|&j| {
                    let Some(q) = buf.get(j) else { return true };
                    let [a, b, c] = q.n;
                    p.owner != q.owner
                        || !q.z.is_finite()
                        || x * a + y * b + z * c < 0.76
                        || (p.z - q.z).abs() > 5.0 / z.abs().max(0.15)
                })
        {
            return [30, 52, 71];
        }
        if display
            .cap_start
            .is_some_and(|first| p.owner as usize >= first)
        {
            let fill = layers[p.owner as usize].1;
            return if display.hatch && (i % w + i / w) % 18 < 3 {
                fill.map(|c| c / 3)
            } else {
                fill
            };
        }
        let light = 0.51 + 0.46 * (-0.37 * x - 0.6 * y + 0.69 * z).max(0.) + 0.08 * y.abs();
        layers[p.owner as usize].1.map(|v| (v as f32 * light) as u8)
    };
    let pixel = |i: usize| {
        let base = shade(buf, i);
        if let Some(g) = ghost.as_deref()
            && g[i].z > buf[i].z
        {
            let overlay = shade(g, i);
            return std::array::from_fn(|c| {
                ((u16::from(base[c]) * 3 + u16::from(overlay[c]) * 2) / 5) as u8
            });
        }
        base
    };
    let mut img = vec![display.background.unwrap_or(PAPER); size * size];
    for y in 0..size {
        for x in 0..size {
            let i = (y * w + x) * 2;
            let samples = [pixel(i), pixel(i + 1), pixel(i + w), pixel(i + w + 1)];
            img[y * size + x] = std::array::from_fn(|c| {
                (samples.iter().map(|p| p[c] as u16).sum::<u16>() / 4) as u8
            })
        }
    }
    // Mark supplied world points above the depth image, including occluded ones.
    for &point in display.markers {
        let [x, y, _] = screen(point).map(|v| v / 2.);
        if !(0.0..size as f64).contains(&x) || !(0.0..size as f64).contains(&y) {
            continue;
        }
        let (x, y) = (x as i32, y as i32);
        let radius = (size as i32 / 55).max(4);
        for j in -radius..=radius {
            for k in -radius..=radius {
                let (a, b) = (x + j, y + k);
                if !(0..size as i32).contains(&a) || !(0..size as i32).contains(&b) {
                    continue;
                }
                let d = j.abs().min(k.abs());
                if d <= 1 {
                    img[b as usize * size + a as usize] =
                        if d == 0 { [223, 32, 52] } else { [255; 3] };
                }
            }
        }
    }
    if display.hide_labels {
        return Ok(img);
    }
    // Small built-in 5x7 lettering, no system fonts required.
    let k = (size / 300).clamp(1, 5);
    for (j, ch) in label.bytes().enumerate() {
        let bits = match ch {
            b'u' => [63, 64, 64, 64, 63],
            b'm' => [127, 2, 12, 2, 127],
            b'f' => [127, 9, 9, 9, 1],
            b'r' => [127, 9, 25, 41, 70],
            b'o' => [62, 65, 65, 65, 62],
            b'n' => [127, 2, 4, 8, 127],
            b't' => [1, 1, 127, 1, 1],
            b'i' => [0, 65, 127, 65, 0],
            b'g' => [62, 65, 73, 73, 121],
            b'h' => [127, 8, 8, 8, 127],
            b'p' => [127, 9, 9, 9, 6],
            b's' => [38, 73, 73, 73, 50],
            b'l' => [127, 64, 64, 64, 64],
            b'e' => [127, 73, 73, 73, 65],
            b'b' => [127, 73, 73, 73, 54],
            b'a' => [126, 9, 9, 9, 126],
            b'c' => [62, 65, 65, 65, 34],
            _ => [127, 8, 20, 34, 65],
        };
        for y in 0..7 * k {
            for x in 0..5 * k {
                if bits[x / k] & (1 << (y / k)) != 0 {
                    img[(size / 23 + y) * size + size / 23 + j * 7 * k + x] = [64, 89, 116]
                }
            }
        }
    }
    Ok(img)
}
pub fn png(path: &Path, mesh: &[Triangle], mode: &str, size: usize) -> io::Result<()> {
    png_scene(path, &[(mesh, color(0))], mode, size)
}
pub fn png_scene(path: &Path, layers: &[Layer<'_>], mode: &str, size: usize) -> io::Result<()> {
    png_display(path, layers, mode, size, &Display::default())
}

pub fn png_display(
    path: &Path,
    layers: &[Layer<'_>],
    mode: &str,
    size: usize,
    display: &Display<'_>,
) -> io::Result<()> {
    png_display_bounded(path, layers, mode, size, display, 512 << 20)
}

/// Reserve at most `index_bytes` for the instance tree, block extrema and
/// row-bin references, including vector growth. Enlarging a work block does
/// not change any triangle, sample location, depth rule or draw order.
pub fn png_display_bounded(
    path: &Path,
    layers: &[Layer<'_>],
    mode: &str,
    size: usize,
    display: &Display<'_>,
    index_bytes: usize,
) -> io::Result<()> {
    let mode = if display.camera.is_some() {
        "custom"
    } else {
        mode
    };
    if !(128..=2048).contains(&size)
        || layers.is_empty()
        || layers.iter().any(|(mesh, _)| mesh.is_empty())
    {
        return Err(io::Error::other("size must be 128..2048 and mesh nonempty"));
    }
    let mut img = vec![display.background.unwrap_or([198, 211, 221]); size * size];
    let quad = mode == "quad";
    let side = if quad { (size - 1) / 2 } else { size };
    let tree_bytes = if display.framing.is_some() || display.clip.is_some() {
        layers.len().saturating_mul(512)
    } else {
        0
    };
    let per_block = std::mem::size_of::<Block>() + 64 * 2 * std::mem::size_of::<u32>();
    let max_blocks = (index_bytes.saturating_sub(tree_bytes) / per_block).min(u32::MAX as usize);
    if layers.len() > max_blocks {
        return Err(io::Error::other("display index exceeds the memory budget"));
    }
    let mut block_size = 64;
    while layers
        .iter()
        .map(|(m, _)| m.len().div_ceil(block_size))
        .fold(0usize, usize::saturating_add)
        > max_blocks
    {
        block_size = block_size
            .checked_mul(2)
            .ok_or_else(|| io::Error::other("display index overflow"))?;
    }
    let mut scratch = Scratch {
        block_size,
        ..Default::default()
    };
    let mut drawn = 0;
    for (i, label) in (if quad {
        vec!["front", "right", "top", "iso"]
    } else {
        vec![mode]
    })
    .into_iter()
    .enumerate()
    {
        let cell = match draw_view(
            layers,
            label,
            side,
            display,
            &mut scratch,
            performance::jobs(),
        ) {
            Ok(cell) => {
                drawn += 1;
                cell
            }
            // A standalone planar shell can be exactly edge-on. Keep its
            // genuinely empty cell blank, but never publish an all-empty image.
            Err(e) if quad && e.kind() == io::ErrorKind::UnexpectedEof => {
                vec![display.background.unwrap_or(PAPER); side * side]
            }
            Err(e) => return Err(e),
        };
        for y in 0..side {
            let idx = (y + i / 2 * (size - side)) * size + i % 2 * (size - side);
            img[idx..idx + side].copy_from_slice(&cell[y * side..][..side]);
        }
    }
    if drawn == 0 {
        return Err(io::Error::other(
            "empty preview: check clip, camera and framing",
        ));
    }
    let _encode = performance::span("png_encode_ms");
    let mut enc = png::Encoder::new(
        BufWriter::new(File::create(path)?),
        size as u32,
        size as u32,
    );
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc.write_header()?;
    writer.write_image_data(img.as_flattened())?;
    writer.finish()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn panel(x0: f64, x1: f64, z: f64) -> [Triangle; 2] {
        let (a, b, c, d) = ([x0, -1., z], [x1, -1., z], [x1, 1., z], [x0, 1., z]);
        [[a, b, c], [a, c, d]]
    }
    #[test]
    fn framed_visibility_is_conservative_and_does_not_reorder_layers() {
        use fanshape_kernel::geometry::Frame;
        let panel = panel(-1., 1., 0.);
        let layers = (0..48).map(|i| (&panel[..], color(i))).collect::<Vec<_>>();
        let poses = (0..48)
            .map(|i| Frame::new([10. * f64::from(i), 0., 0.], [0., 1., 0.], [-1., 0., 0.]).unwrap())
            .collect();
        let mut display = Display {
            poses,
            framing: Some(([230., 0., 0.], 3.)),
            ..Default::default()
        };
        let mut scratch = Scratch::default();
        let image = draw_view(&layers, "top", 160, &display, &mut scratch, 4).unwrap();
        assert_eq!(scratch.blocks.len(), 1);
        let selected = Display {
            poses: vec![display.poses[23]],
            framing: display.framing,
            ..Default::default()
        };
        assert_eq!(image, view(&layers[23..24], "top", 160, &selected).unwrap());
        display.clip = Some(([1., 0., 0.], 228.));
        assert!(view(&layers, "top", 160, &display).is_err());
        display.clip = Some(([0., 0., 1.], 0.));
        assert_eq!(image, view(&layers, "top", 160, &display).unwrap());
    }
    #[test]
    fn tiled_depth_ties_and_view_reuse_match_original_pixels() {
        use fanshape_kernel::geometry::Frame;
        // Oblique triangles, exact ties, more than one block per layer,
        // repeated transforms, ghost fragments and an odd final row band.
        let tri = [[-1., -1., -0.75], [1., -0.8, 0.45], [0., 1., 0.6]];
        let repeated = vec![tri; 65];
        let layers = (0..68)
            .map(|i| {
                let mesh = if i == 0 {
                    &repeated[..]
                } else {
                    &repeated[..1]
                };
                (mesh, color(i))
            })
            .collect::<Vec<_>>();
        let normals = vec![[[-0.6, 0., 0.8], [0.6, 0., 0.8], [0., 0., 1.]]; 65];
        let mut display = Display {
            poses: (0..68)
                .map(|i| {
                    Frame::new(
                        [0., 0., (i % 5) as f64 * 0.08],
                        [0.8, 0.6, 0.],
                        [-0.6, 0.8, 0.],
                    )
                    .unwrap()
                })
                .collect(),
            normals: vec![&normals],
            markers: &[[0., 0., 0.]],
            ghost: (0..68).map(|i| i % 4 == 0).collect(),
            ..Default::default()
        };
        for pinned in [false, true] {
            if pinned {
                display.clip = Some(([1., 0., 0.], 0.27));
                display.framing = Some(([0.15, -0.1, 0.], 1.8));
            }
            let mut scratch = Scratch::default();
            for label in ["front", "right", "top", "iso"] {
                let expected = reference::view(&layers, label, 71, &display).unwrap();
                let image = draw_view(&layers, label, 71, &display, &mut scratch, 4).unwrap();
                let mismatch = expected.iter().zip(image.iter()).position(|(a, b)| a != b);
                assert_eq!(mismatch, None, "{label} pinned={pinned}");
            }
        }
    }
    #[test]
    fn dense_blocks_keep_visible_slivers_ghosts_and_rounded_depth_ties() {
        let back = panel(-0.20, 0.20, -0.01).repeat(65);
        let tied = panel(-0.15, 0.15, -1e-12).repeat(36);
        let front = panel(-0.22, 0.14, 0.0);
        let layers = [
            (&back[..], color(0)),
            (&tied[..], color(1)),
            (&front[..], color(2)),
        ];
        for ghost in [false, true] {
            let display = Display {
                ghost: vec![false, ghost, ghost],
                ..Default::default()
            };
            let expected = reference::view(&layers, "top", 53, &display).unwrap();
            let output =
                draw_view(&layers, "top", 53, &display, &mut Scratch::default(), 4).unwrap();
            assert_eq!(output, expected);
        }
    }
    #[test]
    fn entirely_subpixel_silhouettes_are_deterministic_and_do_not_resurrect_clipped_geometry() {
        let thin = panel(-0.00001, 0.00001, 0.);
        let layers = [(&thin[..], color(0))];
        let mut display = Display::default();
        assert!(reference::view(&layers, "top", 143, &display).is_err());
        let expected = view(&layers, "top", 143, &display).unwrap();
        let image = draw_view(&layers, "top", 143, &display, &mut Scratch::default(), 4).unwrap();
        assert_eq!(image, expected);
        display.clip = Some(([0., 0., 1.], -1.));
        assert!(view(&layers, "top", 143, &display).is_err());
    }
    #[test]
    fn stl_uses_the_stored_plane_and_rejects_collapsed_facets() {
        let a = [1e7, 0., 0.];
        let b = [1e7 + 0.1, 0., 0.];
        let c = [1e7, 1., 0.];
        assert!(stl_normal(&[a, b, c]).is_none());
        assert_eq!(stl_normal(&[a, c, [1e7 + 0.1, 0., 1.]]), Some([1., 0., 0.]));
    }
    #[test]
    fn corner_normals_interpolate_across_diagonals_but_keep_crease_outlines() {
        let square = panel(-1., 1., 0.);
        let layers = [(&square[..], color(0))];
        let a = [-0.6, 0., 0.8];
        let b = [0.6, 0., 0.8];
        let continuous = [[a, b, b], [a, b, a]];
        let sharp = [[a; 3], [b; 3]];
        let row = |normals: &[CornerNormals]| {
            let display = Display {
                normals: vec![normals],
                ..Default::default()
            };
            let img = view(&layers, "top", 160, &display).unwrap();
            img[80 * 160..81 * 160].to_vec()
        };
        let smooth = row(&continuous);
        assert_ne!(smooth[40], smooth[120]);
        assert!(
            smooth[25..135]
                .windows(2)
                .all(|p| p[0][0].abs_diff(p[1][0]) <= 3)
        );
        let flat = row(&[]);
        assert!(flat[25..135].iter().all(|&p| p == flat[80]));
        let crease = row(&sharp);
        assert!(crease[78..82].iter().any(|p| p[0] < 80));
    }
    #[test]
    fn clip_is_interpolated_and_ghosts_are_depth_ordered() {
        let front = panel(-1., 1., 1.);
        let back = panel(-1., 1., 0.);
        let layers = [(&front[..], [255, 0, 0]), (&back[..], [0, 0, 255])];
        let mut display = Display {
            ghost: vec![true, false],
            clip: Some(([1., 0., 0.], 0.)),
            ..Default::default()
        };
        let img = view(&layers, "top", 160, &display).unwrap();
        let px = img[80 * 160 + 40];
        assert!(px[2] > px[0] && px[0] > 0 && px[1] == 0);
        assert_eq!(img[80 * 160 + 120], PAPER);
        display.ghost.reverse();
        display.markers = &[[0., 0., 0.]];
        let img = view(&layers, "top", 160, &display).unwrap();
        assert_eq!(img[80 * 160 + 40][2], 0);
        assert_eq!(img[80 * 160 + 80], [223, 32, 52]);
        display.clip = Some(([0., 0., 1.], -1.));
        assert!(view(&layers, "top", 160, &display).is_err());
    }
    #[test]
    fn distinct_colors_and_contact_outlines_share_one_depth_buffer() {
        let palette = (0..128)
            .map(color)
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(palette.len(), 128);
        let left = panel(-1., 0., 0.);
        let right = panel(0., 1., 0.);
        let img = view(
            &[(&left, color(0)), (&right, color(1))],
            "top",
            160,
            &Display::default(),
        )
        .unwrap();
        let row = &img[80 * 160..81 * 160];
        assert!(row[40][2] > row[40][0] && row[120][0] > row[120][2]);
        assert!(row[79][0] < row[40][0] && row[80][0] < row[120][0]);
        let front = panel(-0.5, 0.5, 0.1);
        let back = panel(-1., 1., 0.);
        for layers in [
            [(&front[..], color(2)), (&back[..], color(0))],
            [(&back[..], color(0)), (&front[..], color(2))],
        ] {
            let img = view(&layers, "top", 160, &Display::default()).unwrap();
            let center = img[80 * 160 + 80];
            assert!(center[1] > center[2] && center[2] > center[0]);
            assert_eq!(img[80 * 160 + 25], row[40]);
        }
    }
}
