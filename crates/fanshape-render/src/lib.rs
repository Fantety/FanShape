//! Orthographic supersampled z-buffer. Creases are depth/normal discontinuities,
//! not individual tessellation edges. STL uses the same independent mesh copy.
use fanshape_kernel::{CornerNormals, MeshSample, Point3 as P, Triangle};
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
    pub markers: &'a [P],
    pub ghost: Vec<bool>,
}

fn view(
    layers: &[Layer<'_>],
    label: &str,
    size: usize,
    display: &Display<'_>,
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
    let mut bounds = Vec::with_capacity(layers.len());
    for (owner, (mesh, _)) in layers.iter().enumerate() {
        let mut min = [f64::INFINITY; 3];
        let mut max = [f64::NEG_INFINITY; 3];
        for p in mesh.iter().flatten() {
            let p = project(world(owner, *p));
            for i in 0..3 {
                min[i] = min[i].min(p[i]);
                max[i] = max[i].max(p[i]);
            }
        }
        for i in 0..3 {
            lo[i] = lo[i].min(min[i]);
            hi[i] = hi[i].max(max[i]);
        }
        bounds.push((min, max));
    }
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
    let mut buf = vec![
        Sample {
            z: f32::NEG_INFINITY,
            n: [0.; 3],
            owner: u32::MAX
        };
        w * w
    ];
    // A separate nearest ghost surface avoids draw-order dependence. It is
    // an inspection overlay, not multi-layer optical transparency.
    let mut ghost = display.ghost.contains(&true).then(|| buf.clone());
    for (owner, (mesh, _)) in layers.iter().enumerate() {
        let (min, max) = bounds[owner];
        if (0..2).any(|i| min[i] > center[i] + span * 0.5 || max[i] < center[i] - span * 0.5) {
            continue;
        }
        let target = if display.ghost.get(owner) == Some(&true) {
            ghost.as_mut().unwrap()
        } else {
            &mut buf
        };
        let normals = display.normals.get(owner).copied().unwrap_or_default();
        if !normals.is_empty() && normals.len() != mesh.len() {
            return Err(io::Error::other("mesh and normal counts differ"));
        }
        for (index, tri) in mesh.iter().enumerate() {
            let tri = &tri.map(|p| world(owner, p));
            let clip = display
                .clip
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
            let flat = project(normal(tri));
            let corners = normals.get(index).map(|ns| {
                ns.map(|n| {
                    project(
                        display
                            .poses
                            .get(owner)
                            .map_or(n.map(f64::from), |pose| pose.direction(n.map(f64::from))),
                    )
                })
            });
            let range = |i: usize| {
                a[i].min(b[i]).min(c[i]).floor() as usize
                    ..(a[i].max(b[i]).max(c[i]).ceil() as usize).min(w)
            };
            for y in range(1) {
                let dy = y as f64 + 0.5 - a[1];
                for x in range(0) {
                    let dx = x as f64 + 0.5 - a[0];
                    let s = (dx * v[1] - dy * v[0]) / det;
                    let t = (dy * u[0] - dx * u[1]) / det;
                    if s >= -1e-9 && t >= -1e-9 && s + t <= 1. + 1e-9 {
                        if clip.is_some_and(|[a, b, c]| a + s * (b - a) + t * (c - a) > 0.) {
                            continue;
                        }
                        let z = (a[2] + u[2] * s + v[2] * t) as f32;
                        let dst = &mut target[y * w + x];
                        if z > dst.z {
                            // Orthographic projection preserves barycentric weights. Use
                            // the same continuous normal for lighting and crease detection.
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
        }
    }
    if !buf.iter().any(|s| s.z.is_finite())
        && !ghost
            .as_ref()
            .is_some_and(|g| g.iter().any(|s| s.z.is_finite()))
    {
        return Err(io::Error::other(
            "empty preview: check clip, camera and framing",
        ));
    }
    let shade = |buf: &[Sample], i: usize| {
        let p = buf[i];
        if !p.z.is_finite() {
            return PAPER;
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
        let light = 0.51 + 0.46 * (-0.37 * x - 0.6 * y + 0.69 * z).max(0.) + 0.08 * y.abs();
        layers[p.owner as usize].1.map(|v| (v as f32 * light) as u8)
    };
    let pixel = |i: usize| {
        let base = shade(&buf, i);
        if let Some(g) = &ghost
            && g[i].z > buf[i].z
        {
            let overlay = shade(g, i);
            return std::array::from_fn(|c| {
                ((u16::from(base[c]) * 3 + u16::from(overlay[c]) * 2) / 5) as u8
            });
        }
        base
    };
    let mut img = vec![PAPER; size * size];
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
    let mut img = vec![[198, 211, 221]; size * size];
    let quad = mode == "quad";
    let side = if quad { (size - 1) / 2 } else { size };
    for (i, label) in (if quad {
        vec!["front", "right", "top", "iso"]
    } else {
        vec![mode]
    })
    .into_iter()
    .enumerate()
    {
        let cell = view(layers, label, side, display)?;
        for y in 0..side {
            let idx = (y + i / 2 * (size - side)) * size + i % 2 * (size - side);
            img[idx..idx + side].copy_from_slice(&cell[y * side..][..side]);
        }
    }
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
