//! Pixel oracle: the original single-pass CPU renderer before tiling, BVH,
//! depth culling and parallel dispatch. Deliberately independent of draw_view.
//! Only built for tests; keep the historical empty-view error as well.
use super::*;

pub(super) fn view(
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
