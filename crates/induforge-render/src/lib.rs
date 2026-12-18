//! Orthographic supersampled z-buffer. Creases are depth/normal discontinuities,
//! not individual tessellation edges. STL uses the same independent mesh copy.
use induforge_kernel::{Point3 as P, Triangle};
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
pub fn stl(path: &Path, mesh: &[Triangle]) -> io::Result<()> {
    let mut w = BufWriter::new(File::create(path)?);
    w.write_all(&[0; 80])?;
    w.write_all(&(mesh.len() as u32).to_le_bytes())?;
    for t in mesh {
        for v in normal(t).into_iter().chain(t.iter().flatten().copied()) {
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
}
const PAPER: [u8; 3] = [244, 247, 250];
fn view(mesh: &[Triangle], label: &str, size: usize) -> io::Result<Vec<[u8; 3]>> {
    let dir = unit(match label {
        "front" => [0., -1., 0.],
        "back" => [0., 1., 0.],
        "left" => [-1., 0., 0.],
        "right" => [1., 0., 0.],
        "top" => [0., 0., 1.],
        "iso" => [1., -1., 0.85],
        _ => return Err(io::Error::other("invalid view")),
    });
    let right = if label == "top" {
        [1., 0., 0.]
    } else {
        unit(cross([0., 0., 1.], dir))
    };
    let down = cross(right, dir);
    let project = |p: P| [dot(p, right), dot(p, down), dot(p, dir)];
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for p in mesh.iter().flatten() {
        let p = project(*p);
        for i in 0..3 {
            lo[i] = lo[i].min(p[i]);
            hi[i] = hi[i].max(p[i]);
        }
    }
    let w = size * 2;
    let scale = w as f64 * 0.82 / (hi[0] - lo[0]).max(hi[1] - lo[1]);
    let screen = |p: P| {
        let p = project(p);
        std::array::from_fn(|i| (p[i] - (lo[i] + hi[i]) / 2.) * scale + size as f64)
    };
    let mut buf = vec![
        Sample {
            z: f32::NEG_INFINITY,
            n: [0.; 3]
        };
        w * w
    ];
    for tri in mesh {
        let [a, b, c] = tri.map(screen);
        let u = sub(b, a);
        let v = sub(c, a);
        let det = u[0] * v[1] - u[1] * v[0];
        if det.abs() < 1e-10 {
            continue;
        }
        let n = project(normal(tri)).map(|x| x as f32);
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
                    let z = (a[2] + u[2] * s + v[2] * t) as f32;
                    let dst = &mut buf[y * w + x];
                    if z > dst.z {
                        *dst = Sample { z, n }
                    }
                }
            }
        }
    }
    let pixel = |i: usize| {
        let p = buf[i];
        if !p.z.is_finite() {
            return PAPER;
        }
        let [x, y, z] = p.n;
        if [i.wrapping_sub(w), i + w, i.wrapping_sub(1), i + 1]
            .iter()
            .any(|&j| {
                let Some(q) = buf.get(j) else { return true };
                let [a, b, c] = q.n;
                !q.z.is_finite()
                    || x * a + y * b + z * c < 0.76
                    || (p.z - q.z).abs() > 5.0 / z.abs().max(0.15)
            })
        {
            return [30, 52, 71];
        }
        let light = 0.51 + 0.46 * (-0.37 * x - 0.6 * y + 0.69 * z).max(0.) + 0.08 * y.abs();
        [157., 191., 214.].map(|v| (v * light) as u8)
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
    // Small built-in 5x7 lettering, no system fonts required.
    let k = (size / 300).clamp(1, 5);
    for (j, ch) in label.bytes().enumerate() {
        let bits = match ch {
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
    if !(128..=2048).contains(&size) || mesh.is_empty() {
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
        let cell = view(mesh, label, side)?;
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
