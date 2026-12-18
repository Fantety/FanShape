use super::*;
fn count(c: &Call, key: &str) -> Result<usize> {
    let x = c.positive(key)?;
    if x.fract() != 0. || x > 1024. {
        return Err(invalid("pattern count must be integer 1..1024"));
    }
    Ok(x as usize)
}
pub(super) fn pattern(v: Option<&Value>) -> Result<Vec<Point3>> {
    let Some(v) = v else { return Ok(vec![[0.; 3]]) };
    let a = if let Value::Call(c) = v {
        match c.name.as_str() {
            "linear" => {
                let step = point(c.arg("step")?)?;
                (0..count(c, "n")?)
                    .map(|i| step.map(|x| x * i as f64))
                    .collect()
            }
            "grid" => {
                let nx = count(c, "nx")?;
                let ny = count(c, "ny")?;
                let dx = c.num("dx")?;
                let dy = c.num("dy")?;
                if nx * ny > 1024 {
                    return Err(invalid("grid too large"));
                }
                let pos = |i: usize, n: usize, d: f64| {
                    if n == 1 {
                        0.
                    } else {
                        (i as f64 / (n - 1) as f64 - 0.5) * d
                    }
                };
                (0..nx * ny)
                    .map(|i| [pos(i % nx, nx, dx), pos(i / nx, ny, dy), 0.])
                    .collect()
            }
            "radial" => {
                let n = count(c, "n")?;
                let r = c.positive("r")?;
                let a = c.default_num("angle", 0.)?.to_radians();
                (0..n)
                    .map(|i| {
                        let t = a + std::f64::consts::TAU * i as f64 / n as f64;
                        [r * t.cos(), r * t.sin(), 0.]
                    })
                    .collect()
            }
            _ => return Err(invalid("expected position pattern")),
        }
    } else if matches!(v.list()?.first(), Some(Value::List(_))) {
        v.list()?.iter().map(point).collect::<Result<_>>()?
    } else {
        vec![point(v)?]
    };
    if a.is_empty() || a.len() > 1024 {
        return Err(invalid("expected 1..1024 positions"));
    }
    for (i, p) in a.iter().enumerate() {
        if p.iter().any(|x| !x.is_finite())
            || a[..i]
                .iter()
                .any(|q| (0..3).all(|j| (p[j] - q[j]).abs() <= k::TOL.position(p[j])))
        {
            return Err(invalid("pattern has coincident or nonfinite positions"));
        }
    }
    Ok(a)
}
