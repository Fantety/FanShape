//! Read-only draft inspection and agent-facing diagnostics.
use super::*;

impl Sketch {
    fn report(&self, pose: Option<Frame>) -> Json {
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
            if let Some(pose) = pose {
                points[name]["solved_world"] = json!(pose.transform(definition));
            }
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

pub(crate) fn inspect<K: Kernel>(
    kernel: std::rc::Rc<K>,
    source: &str,
    name: &str,
    files: &BTreeMap<String, std::path::PathBuf>,
) -> Result<Json> {
    let (draft, used) = fanshape_lang::sketch_inputs(source, name)?;
    let mut links = crate::build::dependencies::Links::new();
    let mut loader = crate::assets::Loader::new(files);
    let mut groups = BTreeMap::new();
    if !used.is_empty() {
        let refs = fanshape_lang::assets(source)?;
        for (key, v) in &used {
            let asset = loader.resolve(kernel.clone(), &refs[key])?;
            if let Some(leaf) = asset.leaves.get("") {
                links.insert(
                    std::ptr::from_ref(v.call()?),
                    crate::assets::definition(v, &leaf.local),
                );
            }
            groups.insert(key.clone(), asset);
        }
    }
    inspect_profile(
        kernel.as_ref(),
        &draft,
        name,
        None,
        (!links.is_empty()).then_some(&links),
        None,
        &groups,
    )
}

/// Keep names and part roots from the same source graph. Cached geometry may
/// come from another graph, so comparing its expression addresses is unsound.
#[derive(Default)]
pub(crate) struct Committed {
    pub profiles: BTreeMap<String, Value>,
    pub parts: BTreeMap<String, Value>,
}
impl<K: Kernel> crate::Engine<K> {
    pub(crate) fn project_sketch(&self, name: &str, instance: &str) -> Result<Json> {
        let solved = self.solved_instance(instance)?;
        let source = &self.sketch_sources;
        let profile = source.profiles.get(name).ok_or_else(|| {
            Error::new(
                "E_DEPENDENCY",
                format!("expected named sketch or region: {name}"),
            )
        })?;
        let mut links = crate::build::dependencies::Links::new();
        for (id, expr) in &source.parts {
            if !self.definitions.contains_key(id) {
                continue;
            }
            links.insert(
                std::ptr::from_ref(expr.call()?),
                self.definitions[id].clone(),
            );
        }
        let root = &source.parts[&solved.definition];
        let owned = uses_profile(root, profile, &links);
        let cache = owned.then(|| &self.definitions[&solved.definition].sketches);
        let mut out = inspect_profile(
            self.kernel.as_ref(),
            profile,
            name,
            owned.then_some(solved.pose),
            Some(&links),
            cache,
            &self.assets,
        )?;
        out["projection"] = json!({
            "status":if owned {"solved_pose_times_local"} else {"owner_mismatch"},
            "definition":solved.definition, "instance":instance,"read_only":true,
        });
        Ok(out)
    }
}

/// Follow real feature/profile consumers (including aliases, lists and regions).
/// Projecting a reference from another sketch or part does not transfer ownership.
fn uses_profile<S>(
    root: &Value,
    profile: &Value,
    links: &crate::build::dependencies::Links<S>,
) -> bool {
    use std::{collections::BTreeSet, sync::Arc};
    let mut pending = vec![root];
    let mut calls = BTreeSet::new();
    let mut lists = BTreeSet::new();
    while let Some(v) = pending.pop() {
        match v {
            Value::Call(c) if calls.insert(Arc::as_ptr(c)) => {
                if matches!(profile,Value::Call(p) if Arc::ptr_eq(c,p)) {
                    return true;
                }
                if c.is_datum()
                    || c.name == "sketch"
                    || (!std::ptr::eq(v, root) && links.contains_key(&Arc::as_ptr(c)))
                {
                    continue;
                }
                pending.extend(c.input.iter().chain(c.args.values()));
            }
            Value::List(items) if lists.insert(Arc::as_ptr(items)) => pending.extend(items.iter()),
            _ => (),
        }
    }
    false
}

fn inspect_profile<K: Kernel>(
    kernel: &K,
    draft: &Value,
    name: &str,
    pose: Option<Frame>,
    links: Option<&crate::build::dependencies::Links<K::Shape>>,
    previous: Option<&Entries>,
    groups: &crate::assets::Definitions<K::Shape>,
) -> Result<Json> {
    let (c, id) = profile_args(draft.call()?)?;
    let cache = Cache::from_previous(previous);
    let mut frames = crate::datum::Reader::default();
    let mut bindings = crate::datum::Bindings::default();
    use crate::build::dependencies::{Step, order};
    for step in order(&Default::default(), std::iter::once(draft))? {
        if let Step::Datum(call) = step
            && !crate::assets::bind_group(kernel, &mut frames, call, groups)?
        {
            bindings.prepare(kernel, &mut frames, call, links)?;
        }
    }
    let mut builder = crate::build::Builder::isolated(kernel, &frames, &cache, 32768, 0);
    builder.links = links;
    let sketch = Sketch::new(c, &builder).map_err(|e| e.at(c.line, name))?;
    let mut out = sketch.report(pose);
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
