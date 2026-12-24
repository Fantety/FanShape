//! Constraint-driven planar geometry. All names are local to a single sketch.
mod cache;
pub(crate) use cache::{Cache, Entries, Stats};
mod constraints;
mod ellipse;
use ellipse::{Ellipse, Trim};
mod projection;
mod report;
pub(crate) use report::{Committed, inspect};
mod region;
pub(crate) use region::Boundaries;
mod rigid;
mod solver;

use fanshape_kernel::geometry::Frame;
use fanshape_kernel::{Kernel, Op, TOL};
use fanshape_lang::{Call, Error, Result, Value, invalid};
use serde_json::{Value as Json, json};
use solver::{
    Equation, Solution, SolveStatus,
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
    Ellipse(Ellipse),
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
    locked: std::collections::BTreeSet<usize>,
    projected: std::collections::BTreeSet<String>,
    eqs: Vec<Equation>,
    incidences: Vec<(usize, usize, Curve)>,
    tangencies: Vec<(usize, Curve, Curve)>,
    references: Vec<(usize, usize, usize)>,
    rigid_groups: Vec<rigid::Group>,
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
            label: if c.name == "rigid" {
                format!("rigid#{}", self.rigid_groups.len() + 1)
            } else {
                format!("{}({})", c.name, ids.join(","))
            },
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
            "sellipse" | "selliptic_arc" => {
                let (center, axis) = (p("center")?, p("axis")?);
                let (dx, dy) = delta(&self.seed, center, axis);
                if dx.hypot(dy) <= TOL.fuzzy {
                    return Err(Error::new(
                        "E_SKETCH_DEGENERATE",
                        "ellipse needs a distinct major-axis point",
                    ));
                }
                let trim = if c.name == "selliptic_arc" {
                    let (a, b) = (p("a")?, p("b")?);
                    if a == b || a == center || b == center {
                        return Err(Error::new(
                            "E_SKETCH_DEGENERATE",
                            "elliptic arc endpoints must differ from each other and the center",
                        ));
                    }
                    Some(Trim {
                        a,
                        b,
                        clockwise: c.symbol("clockwise", "false")? == "true",
                    })
                } else {
                    None
                };
                let ellipse = Ellipse {
                    center,
                    axis,
                    minor: self.seed.len(),
                    trim,
                };
                self.seed.push(c.positive("initial")?);
                if let Some(t) = trim {
                    for end in [t.a, t.b] {
                        if end != axis {
                            self.equation(c, vec![(ellipse.incidence(end), 1.)], 0.);
                        }
                    }
                }
                Curve::Ellipse(ellipse)
            }
            "scircle" => {
                let center = p("center")?;
                let r = self.seed.len();
                self.seed.push(c.positive("initial")?);
                Curve::Circle { center, r }
            }
            _ => {
                return Err(error(
                    "expected segment, sarc, scircle, sellipse or selliptic_arc",
                ));
            }
        };
        self.entities.push(Entity {
            id,
            line: c.line,
            curve,
            construction: c.symbol("construction", "false")? == "true",
        });
        Ok(())
    }
    fn read<K: Kernel>(
        c: &Call,
        frame: Option<Frame>,
        sources: &mut projection::Sources<K>,
        depth: usize,
    ) -> Result<Self> {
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
        if let Some(refs) = c.args.get("references") {
            let refs = refs.list()?;
            if refs.len() > 128 {
                return Err(Error::new("E_BUDGET", "at most 128 projections"));
            }
            for item in refs {
                let r = item.call()?;
                sources
                    .project(&mut model, frame, r, depth)
                    .map_err(|e| e.at(r.line, &r.name))?;
            }
        }
        if model.points.is_empty() {
            return Err(error("expected at least one sketch point"));
        }
        if model.entities.len() + geometry.len() > 128 {
            return Err(Error::new(
                "E_BUDGET",
                "sketch exceeds 128 curves including projections",
            ));
        }
        for curve in geometry {
            let t = curve.call()?;
            model.add_entity(t).map_err(|e| e.at(t.line, &t.name))?;
        }
        for v in constraints {
            let t = v.call()?;
            model.constrain(t).map_err(|e| e.at(t.line, &t.name))?;
            if model.eqs.len() > solver::MAX_EQUATIONS {
                return Err(
                    Error::new("E_BUDGET", "sketch exceeds 256 scalar equations")
                        .at(t.line, &t.name),
                );
            }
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
    pub fn new<K: Kernel>(c: &Call, builder: &crate::build::Builder<K>) -> Result<Self> {
        Self::resolve(
            c,
            &mut projection::Sources::new(builder),
            builder.projection_depth,
        )
    }
    fn resolve<K: Kernel>(
        c: &Call,
        sources: &mut projection::Sources<K>,
        depth: usize,
    ) -> Result<Self> {
        if depth > 16 {
            return Err(Error::new("E_BUDGET", "projection depth exceeds 16"));
        }
        let frame = sources.builder.frames.read(c)?;
        let mut model = Model::read(c, frame, sources, depth)?;
        sources
            .builder
            .charge(8 + model.points.len().pow(2) + model.entities.len())?;
        let elapsed = &sources.builder.sketches.solve_ms;
        let timer = crate::profile::Timer::start(elapsed.is_some());
        let solution = solver::solve(
            std::mem::take(&mut model.seed),
            &model.eqs,
            &model.rigid_groups,
            &model.locked,
            sources.builder.sketches,
        )?;
        if let Some(ms) = elapsed {
            ms.set(ms.get() + timer.ms());
        }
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
            if let Curve::Circle { r, .. } | Curve::Ellipse(Ellipse { minor: r, .. }) = e.curve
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
            SolveStatus::Conflict => {
                let mut list = s
                    .conflicts
                    .iter()
                    .map(|&i| {
                        let e = &self.model.eqs[i];
                        format!("{} line {}", e.label, e.line)
                    })
                    .collect::<Vec<_>>();
                list.dedup();
                if let Some(reason) = &s.conflict_reason {
                    list.push(reason.clone());
                }
                let last = s
                    .conflicts
                    .last()
                    .and_then(|&i| self.model.eqs.get(i))
                    .ok_or_else(|| error("missing conflict equation"))?;
                return Err(
                    Error::new("E_SKETCH_CONFLICT", list.join(", ")).at(last.line, &last.label)
                );
            }
            SolveStatus::NotConverged => {
                let e = worst.ok_or_else(|| error("missing unresolved equation"))?;
                return Err(Error::new(
                    "E_SKETCH_CONVERGENCE",
                    format!("largest unresolved constraint: {}", e.label),
                )
                .at(e.line, &e.label));
            }
            SolveStatus::Singular => Error::new(
                "E_SKETCH_SINGULAR",
                "local rank drops at this configuration; check alignments and tangencies",
            ),
            SolveStatus::Underconstrained => Error::new(
                "E_SKETCH_DOF",
                format!("{} free DOF: {}", s.dof, self.movable().join(", ")),
            ),
            SolveStatus::FullyConstrained => {
                for entity in &self.model.entities {
                    if let Curve::Ellipse(ellipse) = entity.curve {
                        ellipse
                            .validate(&s.x)
                            .map_err(|e| e.at(entity.line, &entity.id))?;
                    }
                }
                return Ok(());
            }
        };
        Err(msg.at(self.line, "sketch"))
    }
}

pub(crate) fn profile_args(c: &Call) -> Result<(&Call, Option<&str>)> {
    if c.name == "region" {
        Ok((c.arg("sketch")?.call()?, Some(symbol(c, "id")?)))
    } else {
        Ok((c, None))
    }
}
