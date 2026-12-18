//! Constraint-driven planar geometry. All names are local to a single sketch.
mod frame;
mod region;
mod solver;
pub(crate) use frame::Frame;
use induforge_kernel::{Kernel, Op, TOL};
use induforge_lang::{Call, Error, Result, Value, invalid};
use serde_json::{Value as Json, json};
use solver::{
    Equation, Solution,
    Term::{self, *},
    delta, length,
};
use std::collections::BTreeMap;

fn error(msg: impl Into<String>) -> Error {
    Error::new("E_SKETCH", msg)
}
fn symbol<'a>(c: &'a Call, k: &str) -> Result<&'a str> {
    c.arg(k)?.symbol()
}
#[derive(Clone, Copy)]
enum Curve {
    Line(usize, usize),
    Arc {
        a: usize,
        b: usize,
        center: usize,
        clockwise: bool,
    },
    Circle {
        center: usize,
        r: usize,
    },
}
impl Curve {
    fn line(self) -> Result<(usize, usize)> {
        match self {
            Self::Line(a, b) => Ok((a, b)),
            _ => Err(error("expected a segment")),
        }
    }
    fn circle(self) -> Result<(usize, Term)> {
        match self {
            Self::Circle { center, r } => Ok((center, Coordinate(r))),
            Self::Arc { a, center, .. } => Ok((center, length(a, center))),
            _ => Err(error("expected a circle or arc")),
        }
    }
}
struct Entity {
    line: usize,
    id: String,
    curve: Curve,
    construction: bool,
}
#[derive(Default)]
struct Model {
    points: BTreeMap<String, (usize, usize)>,
    entities: Vec<Entity>,
    seed: Vec<f64>,
    eqs: Vec<Equation>,
    incidences: Vec<(usize, usize, Curve)>,
    tangencies: Vec<(usize, Curve, Curve)>,
    references: Vec<(usize, usize, usize)>,
}
impl Model {
    fn point(&self, name: &str) -> Result<usize> {
        self.points
            .get(name)
            .map(|p| p.0)
            .ok_or_else(|| error(format!("unknown point {name}")))
    }
    fn curve(&self, name: &str) -> Result<Curve> {
        self.entities
            .iter()
            .find(|e| e.id == name)
            .map(|e| e.curve)
            .ok_or_else(|| error(format!("unknown curve {name}")))
    }
    fn equation(&mut self, c: &Call, terms: Vec<(Term, f64)>, target: f64) {
        let ids = ["a", "b", "id", "center", "axis"]
            .iter()
            .filter_map(|k| c.args.get(*k)?.symbol().ok())
            .collect::<Vec<_>>();
        self.eqs.push(Equation {
            line: c.line,
            label: format!("{}({})", c.name, ids.join(",")),
            terms,
            target,
            undirected: matches!(c.name.as_str(), "parallel" | "perpendicular"),
        });
    }
    fn add_entity(&mut self, c: &Call) -> Result<()> {
        let id = symbol(c, "id")?.to_owned();
        if self.points.contains_key(&id) || self.entities.iter().any(|e| e.id == id) {
            return Err(error(format!("duplicate sketch id {id}")));
        }
        let p = |k| self.point(symbol(c, k)?);
        let curve = match c.name.as_str() {
            "segment" => Curve::Line(p("a")?, p("b")?),
            "sarc" => {
                let (a, b, center) = (p("a")?, p("b")?, p("center")?);
                self.equation(
                    c,
                    vec![(length(a, center), 1.), (length(b, center), -1.)],
                    0.,
                );
                Curve::Arc {
                    a,
                    b,
                    center,
                    clockwise: c.symbol("clockwise", "false")? == "true",
                }
            }
            "scircle" => {
                let center = p("center")?;
                let r = self.seed.len();
                self.seed.push(c.positive("initial")?);
                Curve::Circle { center, r }
            }
            _ => return Err(error("expected segment, sarc or scircle")),
        };
        self.entities.push(Entity {
            id,
            line: c.line,
            curve,
            construction: c.symbol("construction", "false")? == "true",
        });
        Ok(())
    }
    fn tangent(&mut self, c: &Call) -> Result<()> {
        let (a, b) = (self.curve(symbol(c, "a")?)?, self.curve(symbol(c, "b")?)?);
        if symbol(c, "a")? == symbol(c, "b")? {
            return Err(error("tangency requires two distinct curves"));
        }
        self.tangencies.push((c.line, a, b));
        match (a, b) {
            (Curve::Line(i, j), round) | (round, Curve::Line(i, j)) => {
                if c.args.contains_key("internal") {
                    return Err(error("use side with a line"));
                }
                let (p, r) = round.circle()?;
                let side = match c.symbol("side", "left")? {
                    "left" => 1.,
                    "right" => -1.,
                    _ => return Err(invalid("tangent side must be left or right")),
                };
                self.equation(c, vec![(Offset(i, j, p), 1.), (r, -side)], 0.);
            }
            _ => {
                if c.args.contains_key("side") {
                    return Err(error("use internal with two circles"));
                }
                let ((p, r), (q, s)) = (a.circle()?, b.circle()?);
                let sign = if c.symbol("internal", "false")? == "true" {
                    1.
                } else {
                    -1.
                };
                self.equation(c, vec![(length(p, q), 1.), (r, -1.), (s, sign)], 0.);
            }
        }
        Ok(())
    }
    fn relate(&mut self, c: &Call) -> Result<()> {
        let (a, b) = (symbol(c, "a")?, symbol(c, "b")?);
        if a == b {
            return Err(error("expected two distinct curves"));
        }
        let (a, b) = (self.curve(a)?, self.curve(b)?);
        match c.name.as_str() {
            "equal_radius" | "concentric" => {
                let ((p, r), (q, s)) = (a.circle()?, b.circle()?);
                if c.name == "concentric" {
                    for k in 0..2 {
                        self.equation(
                            c,
                            vec![(Coordinate(p + k), 1.), (Coordinate(q + k), -1.)],
                            0.,
                        );
                    }
                } else {
                    self.equation(c, vec![(r, 1.), (s, -1.)], 0.);
                }
            }
            _ => {
                let ((i, j), (p, q)) = (a.line()?, b.line()?);
                match c.name.as_str() {
                    "equal_length" => {
                        self.equation(c, vec![(length(i, j), 1.), (length(p, q), -1.)], 0.)
                    }
                    "collinear" => {
                        for t in [p, q] {
                            self.equation(c, vec![(Offset(i, j, t), 1.)], 0.);
                        }
                    }
                    _ => {
                        let target = match c.name.as_str() {
                            "parallel" => 0.,
                            "perpendicular" => std::f64::consts::FRAC_PI_2,
                            "angle" => c.num("value")?.rem_euclid(360.).to_radians(),
                            _ => return Err(error("unknown segment relation")),
                        };
                        // Canonical argument order also detects reversed duplicate dimensions.
                        let (u, v) = (Direction(i, j), Direction(p, q));
                        let (u, v, target) = if u <= v {
                            (u, v, target)
                        } else {
                            (v, u, -target)
                        };
                        self.equation(c, vec![(u, -1.), (v, 1.)], target);
                    }
                }
            }
        }
        Ok(())
    }
    fn point_curve(&mut self, c: &Call) -> Result<()> {
        let p = self.point(symbol(c, "a")?)?;
        let curve = self.curve(symbol(c, "id")?)?;
        match c.name.as_str() {
            "midpoint" => {
                let (a, b) = curve.line()?;
                for k in 0..2 {
                    self.equation(
                        c,
                        vec![
                            (Coordinate(p + k), 1.),
                            (Coordinate(a + k), -0.5),
                            (Coordinate(b + k), -0.5),
                        ],
                        0.,
                    );
                }
            }
            "signed_distance" => {
                let (a, b) = curve.line()?;
                self.equation(c, vec![(Offset(a, b, p), 1.)], c.num("value")?);
            }
            _ => {
                let terms = match curve {
                    Curve::Line(a, b) => vec![(Offset(a, b, p), 1.)],
                    _ => {
                        let (o, r) = curve.circle()?;
                        vec![(length(o, p), 1.), (r, -1.)]
                    }
                };
                self.equation(c, terms, 0.);
                self.incidences.push((c.line, p, curve));
            }
        }
        Ok(())
    }
    fn constrain(&mut self, c: &Call) -> Result<()> {
        match c.name.as_str() {
            "tangent" => return self.tangent(c),
            "parallel" | "perpendicular" | "angle" | "collinear" | "equal_length"
            | "equal_radius" | "concentric" => return self.relate(c),
            "midpoint" | "signed_distance" | "on_curve" => return self.point_curve(c),
            "radius" | "diameter" => {
                let (_, r) = self.curve(symbol(c, "id")?)?.circle()?;
                let scale = if c.name == "diameter" { 2. } else { 1. };
                self.equation(c, vec![(r, scale)], c.positive("value")?);
                return Ok(());
            }
            _ => (),
        }
        let a = self.point(symbol(c, "a")?)?;
        if c.name == "fix" {
            self.equation(c, vec![(Coordinate(a), 1.)], c.num("x")?);
            self.equation(c, vec![(Coordinate(a + 1), 1.)], c.num("y")?);
            return Ok(());
        }
        let b = self.point(symbol(c, "b")?)?;
        if a == b {
            return Err(error("expected distinct point names"));
        }
        let diff = |k: usize| vec![(Coordinate(b + k), 1.), (Coordinate(a + k), -1.)];
        match c.name.as_str() {
            "symmetric" => {
                let (i, j) = self.curve(symbol(c, "axis")?)?.line()?;
                self.equation(c, vec![(Offset(i, j, a), 1.), (Offset(i, j, b), 1.)], 0.);
                self.equation(
                    c,
                    vec![(Projection(i, j, a), 1.), (Projection(i, j, b), -1.)],
                    0.,
                );
            }
            "horizontal" => self.equation(c, diff(1), 0.),
            "vertical" => self.equation(c, diff(0), 0.),
            "coincident" => {
                self.equation(c, diff(0), 0.);
                self.equation(c, diff(1), 0.)
            }
            "dx" => self.equation(c, diff(0), c.num("value")?),
            "dy" => self.equation(c, diff(1), c.num("value")?),
            "distance" => self.equation(c, vec![(length(a, b), 1.)], c.positive("value")?),
            "direction" => self.equation(
                c,
                vec![(Direction(a, b), 1.)],
                c.num("angle")?.rem_euclid(360.).to_radians(),
            ),
            "reference" => self.references.push((c.line, a, b)),
            _ => return Err(error("unknown sketch constraint")),
        }
        Ok(())
    }
    fn read(c: &Call) -> Result<Self> {
        let mut model = Self::default();
        let points = c.arg("points")?.list()?;
        let geometry = c.arg("geometry")?.list()?;
        let constraints = c
            .args
            .get("constraints")
            .map(Value::list)
            .transpose()?
            .unwrap_or_default();
        if points.len() > 64 || geometry.len() > 128 || constraints.len() > 256 {
            return Err(Error::new(
                "E_BUDGET",
                "sketch exceeds 64 points, 128 curves or 256 constraints",
            ));
        }
        if points.is_empty() {
            return Err(error("expected at least one sketch point"));
        }
        for p in points {
            let p = p.call()?;
            if p.name != "pt" {
                return Err(error("expected pt(id,x,y)").at(p.line, &p.name));
            }
            let id = symbol(p, "id")?;
            if model
                .points
                .insert(id.to_owned(), (model.seed.len(), p.line))
                .is_some()
            {
                return Err(error(format!("duplicate point {id}")).at(p.line, id));
            }
            model.seed.extend([p.num("x")?, p.num("y")?]);
        }
        for curve in geometry {
            let t = curve.call()?;
            model.add_entity(t).map_err(|e| e.at(t.line, &t.name))?;
        }
        for v in constraints {
            let t = v.call()?;
            model.constrain(t).map_err(|e| e.at(t.line, &t.name))?;
        }
        Ok(model)
    }
}

pub(crate) struct Sketch {
    model: Model,
    solution: Solution,
    pub frame: Option<Frame>,
    line: usize,
}
impl Sketch {
    pub fn new(c: &Call) -> Result<Self> {
        let frame = Frame::read(c)?;
        let mut model = Model::read(c)?;
        let solution = solver::solve(std::mem::take(&mut model.seed), &model.eqs)?;
        Ok(Self {
            model,
            solution,
            frame,
            line: c.line,
        })
    }
    fn movable(&self) -> Vec<&str> {
        let s = &self.solution;
        let mut names: Vec<_> = self
            .model
            .points
            .iter()
            .filter_map(|(name, &(i, _))| (s.mobile[i] || s.mobile[i + 1]).then_some(name.as_str()))
            .collect();
        for e in &self.model.entities {
            if let Curve::Circle { r, .. } = e.curve
                && s.mobile[r]
            {
                names.push(&e.id)
            }
        }
        names
    }
    pub fn require_solution(&self) -> Result<()> {
        let s = &self.solution;
        let worst = s
            .residuals
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
            .map(|(i, _)| &self.model.eqs[i]);
        let msg = match s.status {
            "conflict" => {
                let list = s
                    .conflicts
                    .iter()
                    .map(|&i| {
                        let e = &self.model.eqs[i];
                        format!("{} line {}", e.label, e.line)
                    })
                    .collect::<Vec<_>>();
                let last = &self.model.eqs[*s.conflicts.last().unwrap()];
                return Err(
                    Error::new("E_SKETCH_CONFLICT", list.join(", ")).at(last.line, &last.label)
                );
            }
            "not_converged" => {
                let e = worst.unwrap();
                return Err(Error::new(
                    "E_SKETCH_CONVERGENCE",
                    format!("largest unresolved constraint: {}", e.label),
                )
                .at(e.line, &e.label));
            }
            "singular" => Error::new(
                "E_SKETCH_SINGULAR",
                "local rank drops at this configuration; check alignments and tangencies",
            ),
            "underconstrained" => Error::new(
                "E_SKETCH_DOF",
                format!("{} free DOF: {}", s.dof, self.movable().join(", ")),
            ),
            _ => return Ok(()),
        };
        Err(msg.at(self.line, "sketch"))
    }
    fn report(&self) -> Json {
        let s = &self.solution;
        let m = &self.model;
        let mut points = json!({});
        let mut curves = json!({});
        for (name, &(i, line)) in &m.points {
            let xy = [s.x[i], s.x[i + 1]];
            let world = self
                .frame
                .as_ref()
                .map_or([xy[0], xy[1], 0.], |f| f.world(xy));
            points[name] =
                json!({"line":line,"xy":xy,"world":world,"free":[s.mobile[i],s.mobile[i+1]]});
        }
        for e in &m.entities {
            let (kind, radius) = match e.curve {
                Curve::Circle { r, .. } => ("circle", Some(s.x[r])),
                Curve::Arc { a, center, .. } => {
                    let (u, v) = delta(&s.x, center, a);
                    ("arc", Some(u.hypot(v)))
                }
                Curve::Line(..) => ("line", None),
            };
            curves[&e.id] =
                json!({"kind":kind,"line":e.line,"radius":radius,"construction":e.construction});
        }
        let mut max_mm = 0_f64;
        let mut max_rad = 0_f64;
        let equations = m
            .eqs
            .iter()
            .enumerate()
            .map(|(i, e)| {
                let r = s.residuals[i];
                let unit = if e.angular() {
                    max_rad = max_rad.max(r.abs());
                    "rad"
                } else {
                    max_mm = max_mm.max(r.abs());
                    "mm"
                };
                json!({
                    "index":i,"constraint":e.label,"line":e.line,"target":e.target,"residual":r,"unit":unit,
                    "dependent":s.dependent.contains(&i),"conflict":s.conflicts.contains(&i)
                })
            })
            .collect::<Vec<_>>();
        let refs = m
            .references
            .iter()
            .map(|&(line, a, b)| {
                let (dx, dy) = delta(&s.x, a, b);
                json!({"line":line,"distance":dx.hypot(dy)})
            })
            .collect::<Vec<_>>();
        let redundant = if matches!(s.status, "fully_constrained" | "underconstrained") {
            s.dependent.as_slice()
        } else {
            &[]
        };
        json!({
            "chains":self.chains(), "status":s.status, "dof":s.dof, "rank":s.x.len()-s.dof,
            "components":s.components, "iterations":s.iterations, "points":points, "curves":curves,
            "movable":self.movable(), "references":refs, "equations":equations,
            "max_residual_mm":max_mm, "max_residual_rad":max_rad,
            "conflict":s.conflicts, "dependent":s.dependent, "redundant":redundant
        })
    }
}

pub(crate) fn profile_args(c: &Call) -> Result<(&Call, Option<&str>)> {
    if c.name == "region" {
        Ok((c.arg("sketch")?.call()?, Some(symbol(c, "id")?)))
    } else {
        Ok((c, None))
    }
}

pub(crate) fn inspect<K: Kernel>(kernel: &K, source: &str, name: &str) -> Result<Json> {
    let draft = induforge_lang::sketch_draft(source, name)?;
    let (c, id) = profile_args(draft.call()?)?;
    let sketch = Sketch::new(c).map_err(|e| e.at(c.line, name))?;
    let mut out = sketch.report();
    let contours = sketch.contours(
        kernel,
        |op, inputs| kernel.make(op, inputs, 0).map_err(error),
        |_| Ok(()),
    );
    out["name"] = json!(name);
    out["closed"] = json!(contours.is_ok());
    if let Some(id) = id {
        out["selected"] = json!(id);
    }
    let region = contours.and_then(|contours| {
        out["regions"] = contours.report();
        contours.select(id, |op, inputs| kernel.make(&op, inputs, 0).map_err(error))
    });
    let problem = sketch
        .require_solution()
        .err()
        .or_else(|| region.as_ref().err().cloned());
    if let Err(e) = region {
        out["profile_error"] = json!(e.at(c.line, name))
    }
    out["ready"] = json!(problem.is_none());
    if let Some(e) = problem {
        out["diagnostic"] = json!(e.at(c.line, name))
    }
    Ok(out)
}
