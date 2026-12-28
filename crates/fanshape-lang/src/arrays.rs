//! Expand only after parameter evaluation. Member IDs are legal identifiers, not
//! offsets into a transient list. Mate references are checked after all expansions.
use super::*;
use std::collections::HashMap;
type Point = [f64; 3];
fn point(v: &Value) -> Result<Point> {
    match v.list()? {
        [x, y] => Ok([x.num()?, y.num()?, 0.]),
        [x, y, z] => Ok([x.num()?, y.num()?, z.num()?]),
        _ => Err(invalid("array position needs two or three coordinates")),
    }
}
fn count(c: &Call, k: &str) -> Result<usize> {
    let n = c.positive(k)?;
    if n.fract() != 0. || n >= usize::MAX as f64 {
        return Err(invalid("array count must be a positive integer"));
    }
    Ok(n as usize)
}
type Positions<'a> = (
    usize,
    Option<usize>,
    Box<dyn Fn(usize) -> Result<Point> + 'a>,
);
fn positions(v: &Value) -> Result<Positions<'_>> {
    let mut grid = None;
    let (n, f): (usize, Box<dyn Fn(usize) -> Result<Point> + '_>) = match v {
        Value::Call(c) if c.name == "linear" => {
            let d = point(c.arg("step")?)?;
            (
                count(c, "n")?,
                Box::new(move |i| Ok(d.map(|x| x * i as f64))),
            )
        }
        Value::Call(c) if c.name == "grid" => {
            let (nx, ny) = (count(c, "nx")?, count(c, "ny")?);
            let (dx, dy) = (c.num("dx")?, c.num("dy")?);
            grid = Some(nx);
            let pos = |i: usize, n: usize, d: f64| {
                if n == 1 {
                    0.
                } else {
                    (i as f64 / (n - 1) as f64 - 0.5) * d
                }
            };
            (
                nx.checked_mul(ny)
                    .ok_or_else(|| invalid("array size overflow"))?,
                Box::new(move |i| Ok([pos(i % nx, nx, dx), pos(i / nx, ny, dy), 0.])),
            )
        }
        Value::Call(c) if c.name == "radial" => {
            let n = count(c, "n")?;
            let r = c.positive("r")?;
            let angle = c.default_num("angle", 0.)?.to_radians();
            (
                n,
                Box::new(move |i| {
                    let t = angle + std::f64::consts::TAU * i as f64 / n as f64;
                    Ok([r * t.cos(), r * t.sin(), 0.])
                }),
            )
        }
        Value::List(xs) if !xs.is_empty() => (xs.len(), Box::new(move |i| point(&xs[i]))),
        _ => {
            return Err(invalid(
                "positions needs a nonempty point list, linear, grid or radial pattern",
            ));
        }
    };
    Ok((n, grid, f))
}
pub(super) fn expand(
    root: &str,
    c: &Call,
    out: &mut BTreeMap<String, Value>,
    defs: &BTreeMap<String, Def>,
    graph: &mut SourceGraph,
) -> Result<()> {
    let (n, grid, at) = positions(c.arg("positions")?)?;
    let b = ResourceBudget::current();
    b.check(
        "place_array",
        "expanded instances",
        out.len()
            .saturating_add(n)
            .saturating_mul(4096 + root.len() * 4),
        b.bytes() / 2,
    )?;
    let mut cells: HashMap<[i64; 3], Vec<Point>> = HashMap::new();
    for i in 0..n {
        let p = at(i)?;
        if p.iter().any(|x| !x.is_finite() || x.abs() > 1e9) {
            return Err(invalid("array position outside ±1e9 mm"));
        }
        // The largest position tolerance within ±1e9 mm is below 8e-6 mm.
        let cell = p.map(|x| (x / 8e-6).floor() as i64);
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    if let Some(qs) = cells.get(&[cell[0] + dx, cell[1] + dy, cell[2] + dz])
                        && qs.iter().any(|q| {
                            (0..3).all(|j| {
                                (q[j] - p[j]).abs() <= 1e-6f64.max(p[j].abs() * 32. * f64::EPSILON)
                            })
                        })
                    {
                        return Err(invalid("coincident array positions"));
                    }
                }
            }
        }
        cells.entry(cell).or_default().push(p);
        let id = match grid {
            Some(nx) => format!("{root}_{}_{}", i % nx + 1, i / nx + 1),
            None => format!("{root}_{}", i + 1),
        };
        if defs.contains_key(&id) || out.contains_key(&id) || graph.nodes.contains_key(&id) {
            return Err(Error::new(
                "E_DEPENDENCY",
                format!("duplicate array member {id}"),
            ));
        }
        let mut args = c.args.clone();
        args.remove("positions");
        args.insert("array".into(), Value::Symbol(root.into()));
        args.insert(
            "offset".into(),
            Value::List(Arc::new(p.map(Value::Num).to_vec())),
        );
        graph.nodes.insert(
            id.clone(),
            Declaration {
                kind: "instance".into(),
                line: c.line,
                operation: Some("place".into()),
            },
        );
        graph.edges.push(Reference {
            from: id.clone(),
            to: root.into(),
            kind: "depends_on",
            path: "place_array.member".into(),
            line: c.line,
        });
        out.insert(
            id,
            Value::Call(Arc::new(Call {
                expansion: None,
                line: c.line,
                name: "place".into(),
                args,
                input: None,
                datum_depth: 0,
                references: c.references.clone(),
            })),
        );
    }
    Ok(())
}
