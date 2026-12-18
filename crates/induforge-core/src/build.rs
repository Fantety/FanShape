use induforge_inspect as inspect;
use induforge_kernel::{self as k, Boolean, Edge, GeometryKind, Kernel, Op, Point3, Segment};
use induforge_lang::{Call, Error, Result, Value, invalid};
use std::collections::BTreeMap;
fn err(s: String) -> Error {
    Error::new("E_FEATURE_FAILED", s)
}
fn sel(s: impl Into<String>) -> Error {
    Error::new("E_SELECTION", s)
}
fn point(v: &Value) -> Result<Point3> {
    let a = v.list()?;
    match a {
        [x, y] => Ok([x.num()?, y.num()?, 0.]),
        [x, y, z] => Ok([x.num()?, y.num()?, z.num()?]),
        _ => Err(invalid("expected (x,y) or (x,y,z)")),
    }
}
fn radius(c: &Call) -> Result<f64> {
    match (c.args.get("r"), c.args.get("d")) {
        (Some(_), None) => c.positive("r"),
        (None, Some(_)) => Ok(c.positive("d")? / 2.),
        _ => Err(invalid("provide exactly one of r or d")),
    }
}
fn count(c: &Call, key: &str) -> Result<usize> {
    let x = c.positive(key)?;
    if x.fract() != 0. || x > 1024. {
        return Err(invalid("pattern count must be integer 1..1024"));
    }
    Ok(x as usize)
}
fn pattern(v: Option<&Value>) -> Result<Vec<Point3>> {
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
    Ok(a)
}
fn predicate(e: &Edge, c: &Call, tags: &BTreeMap<String, u32>) -> Result<bool> {
    for (key, v) in &c.args {
        let k = key.trim_end_matches(['<', '>', '=']);
        let cmp = &key[k.len()..];
        let ok = match k {
            "unique" => true,
            "axis" | "normal" => {
                let a = inspect::axis(v.symbol()?).map_err(sel)?;
                if k == "normal" {
                    a.iter()
                        .zip(e.planar_axes)
                        .any(|(axis, adjacent)| *axis != 0. && adjacent)
                } else {
                    a.iter().zip(e.axis).map(|(x, y)| x * y).sum::<f64>().abs() > 1. - k::DESIGN_TOL
                }
            }
            "type" => match v.symbol()? {
                "line" => e.kind == GeometryKind::Line,
                "circle" => e.kind == GeometryKind::Circle,
                _ => return Err(sel("expected line or circle")),
            },
            "adjacent" => match v.symbol()? {
                "plane" => e.planar,
                "cylinder" => e.cylindrical,
                _ => return Err(sel("expected plane or cylinder")),
            },
            "rim" => e.rim == inspect::rim(v.symbol()?).map_err(sel)?,
            "from" => {
                e.origin
                    == *tags
                        .get(v.symbol()?)
                        .ok_or_else(|| sel("unknown feature tag"))?
            }
            _ => {
                let x = match k {
                    "length" => e.length,
                    "radius" => e.radius,
                    "x" => e.center[0],
                    "y" => e.center[1],
                    "z" => e.center[2],
                    _ => return Err(sel("unknown filter")),
                };
                let y = v.num()?;
                match cmp {
                    "<" => x < y,
                    ">" => x > y,
                    "<=" => x <= y,
                    ">=" => x >= y,
                    _ => (x - y).abs() <= k::DESIGN_TOL,
                }
            }
        };
        if !ok {
            return Ok(false);
        }
    }
    Ok(true)
}
fn select(edges: &[Edge], v: &Value, tags: &BTreeMap<String, u32>) -> Result<Vec<u32>> {
    let mut ids = vec![];
    let mut unique = false;
    for e in edges {
        let yes = match v {
            Value::Symbol(s) => inspect::named(e, s).map_err(sel)?,
            Value::Call(c) if c.name == "edges" => {
                unique = match c.symbol("unique", "false")? {
                    "true" => true,
                    "false" => false,
                    _ => return Err(sel("unique must be true or false")),
                };
                predicate(e, c, tags)?
            }
            _ => return Err(sel("expected edges(...) or named selector")),
        };
        if yes {
            ids.push(e.id)
        }
    }
    if ids.is_empty() || unique && ids.len() != 1 {
        return Err(sel(format!(
            "{} matches; candidates: {:?}",
            ids.len(),
            edges
                .iter()
                .filter(|e| ids.is_empty() || ids.contains(&e.id))
                .take(8)
                .map(|e| (e.id, e.kind, e.center))
                .collect::<Vec<_>>()
        )));
    }
    Ok(ids)
}
pub struct Builder<'a, K: Kernel> {
    pub kernel: &'a K,
    pub tags: BTreeMap<String, u32>,
    pub budget: usize,
}
impl<K: Kernel> Builder<'_, K> {
    fn op(&self, op: Op, inputs: &[&K::Shape], tag: u32) -> Result<K::Shape> {
        self.kernel.make(&op, inputs, tag).map_err(err)
    }
    fn translate(&self, s: &K::Shape, d: Point3) -> Result<K::Shape> {
        if d == [0.; 3] {
            Ok(s.clone())
        } else {
            self.op(Op::Move(d), &[s], 0)
        }
    }
    fn rotate(&self, s: &K::Shape, axis: &str, angle: f64) -> Result<K::Shape> {
        self.op(
            Op::Rotate(inspect::axis(axis).map_err(invalid)?, angle),
            &[s],
            0,
        )
    }
    fn info(&self, s: &K::Shape) -> Result<k::ShapeSummary> {
        self.kernel
            .analyze(s, false)
            .map_err(|s| Error::new("E_INVALID_SOLID", s))
    }
    fn boolean(&self, s: &K::Shape, t: &K::Shape, b: Boolean, tag: u32) -> Result<K::Shape> {
        let fail = |s: String| Error::new("E_BOOLEAN_FAILED", s);
        let result = self
            .kernel
            .make(&Op::Boolean(b), &[s, t], tag)
            .map_err(fail)?;
        let after = self.kernel.analyze(&result, false).map_err(fail)?;
        inspect::changed(self.info(s)?.volume, after.volume, b).map_err(fail)?;
        Ok(result)
    }
    fn profile(&self, v: &Value) -> Result<K::Shape> {
        let c = v.call()?;
        let (p, segs) = match c.name.as_str() {
            "circle" => return self.op(Op::Circle(radius(c)?), &[], 0),
            "rect" => {
                let w = c.positive("w")? / 2.;
                let l = c.positive("l")? / 2.;
                (
                    [-w, -l, 0.],
                    vec![
                        Segment::Line([w, -l, 0.]),
                        Segment::Line([w, l, 0.]),
                        Segment::Line([-w, l, 0.]),
                    ],
                )
            }
            "profile" | "polygon" => {
                let points = c.arg("points")?.list()?;
                if points.len() < 3 {
                    return Err(invalid("profile needs start and at least two segments"));
                }
                let mut segments = vec![];
                for p in &points[1..] {
                    segments.push(match p {
                        Value::Call(a) if a.name == "arc" => {
                            Segment::Arc(point(a.arg("mid")?)?, point(a.arg("end")?)?)
                        }
                        Value::Call(a) if a.name == "line" => Segment::Line(point(a.arg("end")?)?),
                        _ => Segment::Line(point(p)?),
                    })
                }
                (point(&points[0])?, segments)
            }
            _ => return Err(invalid("expected closed profile")),
        };
        self.op(Op::Profile(p, segs), &[], 0)
    }
    fn orient(&self, s: &K::Shape, face: &str) -> Result<K::Shape> {
        match face {
            "top" => Ok(s.clone()),
            "bottom" => self.rotate(s, "x", 180.),
            "left" => self.rotate(s, "y", -90.),
            "right" => self.rotate(s, "y", 90.),
            "front" => self.rotate(s, "x", 90.),
            "back" => self.rotate(s, "x", -90.),
            _ => Err(invalid("unknown workplane")),
        }
    }
    fn tool(&self, c: &Call, depth: f64) -> Result<K::Shape> {
        let extra = 0.01;
        let height = depth + extra;
        let cyl = |r: f64, h: f64| -> Result<K::Shape> {
            let b = self.op(Op::Cylinder(r, h + extra), &[], 0)?;
            self.translate(&b, [0., 0., (extra - h) / 2.])
        };
        if c.name == "hole" {
            if c.args.contains_key("angle") && !c.args.contains_key("csink") {
                return Err(invalid("angle requires csink"));
            }
            let r = c.positive("d")? / 2.;
            let drill = cyl(r, depth)?;
            if c.args.contains_key("cbore") || c.args.contains_key("cbdepth") {
                let rb = c.positive("cbore")? / 2.;
                let h = c.positive("cbdepth")?;
                if rb <= r || h >= depth || c.args.contains_key("csink") {
                    return Err(invalid("invalid counterbore"));
                }
                return self.boolean(&drill, &cyl(rb, h)?, Boolean::Add, 0);
            }
            if c.args.contains_key("csink") {
                let rs = c.positive("csink")? / 2.;
                let angle = c.default_num("angle", 90.)?;
                if rs <= r || !(1.0..180.).contains(&angle) {
                    return Err(invalid("invalid countersink"));
                }
                let slope = (angle / 2.).to_radians().tan();
                let h = (rs - r) / slope;
                if h >= depth {
                    return Err(invalid("countersink deeper than hole"));
                }
                let sink = self.op(Op::Cone(r, rs + extra * slope, h + extra), &[], 0)?;
                return self.boolean(
                    &drill,
                    &self.translate(&sink, [0., 0., (extra - h) / 2.])?,
                    Boolean::Add,
                    0,
                );
            }
            return Ok(drill);
        }
        let face = if c.name == "slot" {
            let r = c.positive("width")? / 2.;
            let x = c.positive("length")? / 2. - r;
            if x <= 0. {
                return Err(invalid("slot length must exceed width"));
            }
            self.op(
                Op::Profile(
                    [-x, -r, 0.],
                    vec![
                        Segment::Line([x, -r, 0.]),
                        Segment::Arc([x + r, 0., 0.], [x, r, 0.]),
                        Segment::Line([-x, r, 0.]),
                        Segment::Arc([-x - r, 0., 0.], [-x, -r, 0.]),
                    ],
                ),
                &[],
                0,
            )?
        } else {
            self.profile(c.arg("profile")?)?
        };
        let solid = self.op(Op::Extrude([0., 0., -height]), &[&face], 0)?;
        self.translate(&solid, [0., 0., extra])
    }
    fn machine(&self, c: &Call, mut s: K::Shape, tag: u32) -> Result<K::Shape> {
        let face = c.symbol("face", "top")?;
        let a = self.info(&s)?;
        let (i, side) = match face {
            "top" => (2, 1),
            "bottom" => (2, 0),
            "front" => (1, 0),
            "back" => (1, 1),
            "left" => (0, 0),
            "right" => (0, 1),
            _ => return Err(invalid("unknown face")),
        };
        let through = matches!(c.args.get("depth"), None | Some(Value::Symbol(_)))
            && c.symbol("depth", "through")? == "through";
        let depth = if through {
            a.size[i] + 0.01
        } else {
            c.positive("depth")?
        };
        if !through && depth >= a.size[i] {
            return Err(invalid("blind depth exceeds stock, use through"));
        }
        let tool = self.orient(&self.tool(c, depth)?, face)?;
        let mut offset = [0.; 3];
        offset[i] = a.bbox[side][i];
        for p in pattern(c.args.get("at"))? {
            if p[2] != 0. {
                return Err(invalid("machining positions are 2D workplane coordinates"));
            }
            let d = match face {
                "top" => p,
                "bottom" => [p[0], -p[1], 0.],
                "front" => [p[0], 0., p[1]],
                "back" => [p[0], 0., -p[1]],
                "left" => [0., p[1], p[0]],
                _ => [0., p[1], -p[0]],
            };
            let t = self.translate(&tool, std::array::from_fn(|i| offset[i] + d[i]))?;
            let b = self.info(&t)?;
            for j in 0..3 {
                if j != i
                    && (b.bbox[0][j] < a.bbox[0][j] - 0.011 || b.bbox[1][j] > a.bbox[1][j] + 0.011)
                {
                    return Err(invalid(
                        "feature extends outside stock; use cut for an open notch",
                    ));
                }
            }
            let mut normal = [0.; 3];
            normal[i] = 1.;
            let (full, covered) = self
                .kernel
                .footprint(
                    &t,
                    &s,
                    k::Plane {
                        point: offset,
                        normal,
                    },
                )
                .map_err(err)?;
            if !(full > 0. && (full - covered).abs() <= (full * 1e-7).max(k::DESIGN_TOL.powi(2))) {
                return Err(invalid(
                    "feature crosses the workplane boundary or another opening; use cut for an open notch",
                ));
            }
            s = self.boolean(&s, &t, Boolean::Cut, tag)?;
        }
        Ok(s)
    }
    pub fn solid(&mut self, v: &Value) -> Result<K::Shape> {
        let c = v.call()?;
        self.budget = self
            .budget
            .checked_sub(1)
            .ok_or_else(|| invalid("geometry operation limit"))?;
        self.execute(c).map_err(|e| e.at(c.line, &c.name))
    }
    fn execute(&mut self, c: &Call) -> Result<K::Shape> {
        let name = c.name.as_str();
        if let Some(src) = &c.input {
            let mut s = self.solid(src)?;
            let tag = if let Some(t) = c.args.get("tag") {
                let id = self.tags.len() as u32 + 1;
                if self.tags.insert(t.symbol()?.into(), id).is_some() {
                    return Err(invalid("duplicate feature tag"));
                }
                id
            } else {
                0
            };
            return match name {
                "move" => self.translate(&s, [c.num("x")?, c.num("y")?, c.num("z")?]),
                "rotate" => self.rotate(&s, c.symbol("axis", "z")?, c.num("angle")?),
                "mirror" => self.op(
                    Op::Mirror(inspect::axis(c.symbol("axis", "x")?).map_err(invalid)?),
                    &[&s],
                    0,
                ),
                "align" => {
                    let a = self.info(&s)?;
                    let f = match c.symbol("side", "center")? {
                        "min" => 0.,
                        "max" => 1.,
                        "center" => 0.5,
                        _ => return Err(invalid("align side")),
                    };
                    let dir = inspect::axis(c.symbol("axis", "z")?).map_err(invalid)?;
                    let target = c.num("value")?;
                    self.translate(
                        &s,
                        std::array::from_fn(|i| (target - a.bbox[0][i] - f * a.size[i]) * dir[i]),
                    )
                }
                "fillet" | "chamfer" => {
                    let ids = select(
                        &self.kernel.edges(&s).map_err(sel)?,
                        c.arg("edges")?,
                        &self.tags,
                    )?;
                    let (op, code) = if name == "fillet" {
                        (Op::Fillet(c.positive("r")?, ids), "E_FILLET_FAILED")
                    } else {
                        (Op::Chamfer(c.positive("w")?, ids), "E_CHAMFER_FAILED")
                    };
                    self.kernel
                        .make(&op, &[&s], tag)
                        .map_err(|e| Error::new(code, e))
                }
                "hole" | "pocket" | "slot" => self.machine(c, s, tag),
                "add" | "cut" | "intersect" => {
                    let t = self.solid(c.arg("tool")?)?;
                    let b = match name {
                        "add" => Boolean::Add,
                        "cut" => Boolean::Cut,
                        _ => Boolean::Intersect,
                    };
                    for d in pattern(c.args.get("at"))? {
                        s = self.boolean(&s, &self.translate(&t, d)?, b, tag)?
                    }
                    Ok(s)
                }
                _ => Err(invalid("not a feature")),
            };
        }
        let basic = |op| self.op(op, &[], 0);
        let mut s = match name {
            "box" => basic(Op::Box([
                c.positive("w")?,
                c.positive("l")?,
                c.positive("h")?,
            ]))?,
            "cyl" => basic(Op::Cylinder(radius(c)?, c.positive("h")?))?,
            "cone" => {
                let a = c.num("r1")?;
                let b = c.num("r2")?;
                if a < 0. || b < 0. || a == b {
                    return Err(invalid("invalid cone radii"));
                }
                basic(Op::Cone(a, b, c.positive("h")?))?
            }
            "sphere" => basic(Op::Sphere(c.positive("r")?))?,
            "torus" => {
                let r = c.positive("r")?;
                let t = c.positive("tube")?;
                if t >= r {
                    return Err(invalid("major radius must exceed tube radius"));
                }
                basic(Op::Torus(r, t))?
            }
            "pipe" => {
                let ro = c.positive("ro")?;
                let ri = c.positive("ri")?;
                let h = c.positive("h")?;
                if ri >= ro {
                    return Err(invalid("pipe radii"));
                }
                self.boolean(
                    &basic(Op::Cylinder(ro, h))?,
                    &basic(Op::Cylinder(ri, h + 0.02))?,
                    Boolean::Cut,
                    0,
                )?
            }
            "extrude" => {
                let f = self.profile(c.arg("profile")?)?;
                let h = c.positive("h")?;
                let out = self.op(Op::Extrude([0., 0., h]), &[&f], 0)?;
                self.orient(
                    &out,
                    match c.symbol("axis", "z")? {
                        "x" => "right",
                        "y" => "back",
                        "z" => "top",
                        _ => return Err(invalid("invalid axis")),
                    },
                )?
            }
            "revolve" => {
                let p = self.profile(c.arg("profile")?)?;
                let p = self.rotate(&p, "x", 90.)?;
                let a = c.default_num("angle", 360.)?;
                if a <= 0. || a > 360. {
                    return Err(invalid("angle must be in (0,360]"));
                }
                let out = self.op(Op::Revolve([0., 0., 1.], a), &[&p], 0)?;
                self.orient(
                    &out,
                    match c.symbol("axis", "z")? {
                        "x" => "right",
                        "y" => "back",
                        "z" => "top",
                        _ => return Err(invalid("invalid axis")),
                    },
                )?
            }
            _ => return Err(invalid(format!("{name} is not a solid"))),
        };
        if let Some(z) = c.args.get("z0") {
            if c.args.contains_key("at") {
                return Err(invalid("use at or z0"));
            }
            s = self.translate(&s, [0., 0., z.num()? - self.info(&s)?.bbox[0][2]])?
        }
        if let Some(at) = c.args.get("at") {
            let copies = pattern(Some(at))?
                .into_iter()
                .map(|p| self.translate(&s, p))
                .collect::<Result<Vec<_>>>()?;
            if copies.len() == 1 {
                return Ok(copies[0].clone());
            }
            return self.op(Op::Compound, &copies.iter().collect::<Vec<_>>(), 0);
        }
        Ok(s)
    }
}
