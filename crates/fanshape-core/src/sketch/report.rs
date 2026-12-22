//! Read-only draft inspection and agent-facing diagnostics.
use super::*;

impl Sketch {
    fn report(&self) -> Json {
        let s = &self.solution;
        let m = &self.model;
        let mut points = json!({});
        let mut curves = json!({});
        for (name, &(i, line)) in &m.points {
            let xy = [s.x[i], s.x[i + 1]];
            let definition = self
                .frame
                .as_ref()
                .map_or([xy[0], xy[1], 0.], |f| f.world(xy));
            points[name] = json!({"line":line,"xy":xy,"definition":definition,"world":definition,"free":[s.mobile[i],s.mobile[i+1]]});
            if m.projected.contains(name) {
                points[name]["projected"] = json!(true);
            }
        }
        for e in &m.entities {
            let mut info = match e.curve {
                Curve::Ellipse(ellipse) => ellipse.report(&s.x),
                Curve::Circle { r, .. } => json!({"kind":"circle", "radius":s.x[r]}),
                Curve::Arc {
                    a,
                    b,
                    center,
                    clockwise,
                } => {
                    let (r, angle) = solver::arc_measure(&s.x, a, b, center, clockwise);
                    json!({"kind":"arc", "radius":r, "clockwise":clockwise,
                        "sweep_deg":angle.to_degrees(), "length":r*angle})
                }
                Curve::Line(..) => json!({"kind":"line", "radius":null}),
            };
            if m.projected.contains(&e.id) {
                info["projected"] = json!(true);
            }
            info["line"] = json!(e.line);
            info["construction"] = json!(e.construction);
            curves[&e.id] = info;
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
        let redundant = if matches!(
            s.status,
            SolveStatus::FullyConstrained | SolveStatus::Underconstrained
        ) {
            s.dependent.as_slice()
        } else {
            &[]
        };
        let mut out = json!({
            "space":"definition", "deprecated_fields":{"points.*.world":"alias of definition; not a solved instance position"},
            "chains":self.chains(), "status":s.status, "dof":s.dof, "rank":s.x.len()-s.dof,
            "components":s.components, "iterations":s.iterations, "points":points, "curves":curves,
            "movable":self.movable(), "references":refs, "equations":equations,
            "max_residual_mm":max_mm, "max_residual_rad":max_rad,
            "conflict":s.conflicts, "dependent":s.dependent, "redundant":redundant
        });
        if !m.rigid_groups.is_empty() {
            out["rigid_groups"] = Json::Array(
                m.rigid_groups
                    .iter()
                    .enumerate()
                    .map(|(i, g)| {
                        json!({
                            "id":format!("rigid#{}",i+1), "line":g.line, "members":g.members,
                            "first_equation":g.equations.start, "equation_count":g.equations.len()
                        })
                    })
                    .collect(),
            );
        }
        out
    }
}

pub(crate) fn inspect<K: Kernel>(kernel: &K, source: &str, name: &str) -> Result<Json> {
    let draft = fanshape_lang::sketch_draft(source, name)?;
    let (c, id) = profile_args(draft.call()?)?;
    let cache = Cache::default();
    let mut frames = crate::datum::Reader::default();
    let mut bindings = crate::datum::Bindings::default();
    use crate::build::dependencies::{Step, order};
    for step in order(&Default::default(), std::iter::once(&draft))? {
        if let Step::Datum(call) = step {
            bindings.prepare(kernel, &mut frames, call, None)?;
        }
    }
    let builder = crate::build::Builder::isolated(kernel, &frames, &cache, 32768, 0);
    let sketch = Sketch::new(c, &builder).map_err(|e| e.at(c.line, name))?;
    let mut out = sketch.report();
    let contours = sketch.contours(
        kernel,
        |op, inputs| kernel.make(op, inputs, 0).map_err(|e| error(e.message)),
        |_| Ok(()),
    );
    out["name"] = json!(name);
    out["closed"] = json!(contours.is_ok());
    if let Some(id) = id {
        out["selected"] = json!(id);
    }
    let region = contours.and_then(|contours| {
        out["regions"] = contours.report();
        contours
            .boundaries(id)?
            .into_face(|op, inputs| kernel.make(&op, inputs, 0).map_err(|e| error(e.message)))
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
