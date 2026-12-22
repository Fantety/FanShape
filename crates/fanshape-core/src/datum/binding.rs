//! Bind only against validated definition-local B-Reps in the current candidate.
//! A face number is evidence, never an input to the next revision.
use super::*;
use crate::{FaceQuery, Kernel, ValidatedSolid, build, diagnostic::query_error};
use fanshape_kernel::{
    Face, SurfaceKind,
    geometry::{canonical, cross, dot, unit},
};
use serde_json::{Value as Json, json};

struct Surfaces {
    faces: Vec<Face>,
    axes: BTreeMap<u32, Point3>,
}
impl Surfaces {
    fn load<K: Kernel>(kernel: &K, solid: &ValidatedSolid<K::Shape>) -> Result<Self> {
        let topology = kernel.topology(solid.shape()).map_err(query_error)?;
        let axes = topology
            .faces
            .iter()
            .filter_map(|f| f.axis_point.map(|p| (f.face.id, p)))
            .collect();
        let faces = topology.faces.into_iter().map(|f| f.face).collect();
        Ok(Self { faces, axes })
    }
    fn resolve(&self, c: &Call, name: &str) -> Result<(Frame, Json)> {
        let plane = c.name == "datum_plane";
        let kind = if plane {
            SurfaceKind::Plane
        } else {
            SurfaceKind::Cylinder
        };
        let selector = c.arg("selector")?.call()?;
        let (filter, axis) = FaceQuery::binding(selector, kind)?;
        let mut rule = json!(filter);
        rule["unique"] = json!(true);
        let path = format!("definitions/{name}/{}", c.name);
        let matches = filter.matching(&self.faces, &path)?;
        let [face] = matches.as_slice() else {
            let mut e = Error::selection(
                &path,
                matches.len(),
                matches.iter().map(|f| {
                    format!(
                        "face/{} centroid={:?} area={} radius={} wires={} axis={:?}",
                        f.id, f.centroid, f.area, f.radius, f.wires, f.axis
                    )
                }),
                "inspect kind=interfaces on the source definition; refine faces(...) in definition coordinates, never by face number",
            );
            e.reason
                .push_str(&format!("; definition-space selector: {rule}"));
            return Err(e);
        };
        let (origin, n) = if plane {
            (face.centroid, face.axis)
        } else {
            let point = self
                .axes
                .get(&face.id)
                .ok_or_else(|| Error::new("E_TOPOLOGY", "missing analytic cylinder axis point"))?;
            let n = match axis {
                Some(d) if dot(d, face.axis) < 0. => face.axis.map(|x| -x),
                Some(_) => face.axis,
                None => canonical(face.axis),
            };
            (*point, n)
        };
        let basis = match c.args.get("u") {
            None => Frame::from_normal(origin, n),
            Some(v) => {
                let u = match v {
                    Value::Symbol(s) => fanshape_inspect::axis(s).map_err(invalid)?,
                    _ => vector(c, "u", [0.; 3])?,
                };
                let u = unit(u).ok_or_else(|| error("datum u must be a nonzero direction"))?;
                if dot(u, n).abs() > fanshape_kernel::TOL.direction {
                    return Err(error("datum u must be perpendicular to the normal or axis"));
                }
                Frame::new(origin, u, cross(n, u))
            }
        }
        .ok_or_else(|| error("cannot construct interface frame"))?;
        Ok((
            basis,
            json!({"definition":name,"space":"part","selector":rule,"status":"unique","count":1,
            "basis":if c.args.contains_key("u"){"explicit_u"}else{"generated_u_not_design_intent"},
            "origin_kind":if plane{"surface_centroid"}else{"analytic_axis_point"},
            "topology_scope":"current_revision","evidence":face}),
        ))
    }
}

/// Topology is queried at most once per definition during this transaction.
#[derive(Default)]
pub(crate) struct Bindings {
    surfaces: BTreeMap<String, Surfaces>,
    face_visits: usize,
}
impl Bindings {
    pub fn prepare<K: Kernel>(
        &mut self,
        kernel: &K,
        frames: &mut Reader,
        c: &Call,
        links: Option<&build::dependencies::Links<K::Shape>>,
    ) -> Result<()> {
        if !matches!(c.name.as_str(), "datum_plane" | "datum_axis") {
            return frames.prepare(c);
        }
        self.bind(kernel, frames, c, links)
            .map_err(|e| e.at(c.line, &c.name))
    }
    fn bind<K: Kernel>(
        &mut self,
        kernel: &K,
        frames: &mut Reader,
        c: &Call,
        links: Option<&build::dependencies::Links<K::Shape>>,
    ) -> Result<()> {
        use std::collections::btree_map::Entry;
        let name = &c.references["part"];
        let source = c.arg("part")?;
        let surfaces = match self.surfaces.entry(name.clone()) {
            Entry::Occupied(e) => e.into_mut(),
            Entry::Vacant(e) => {
                let surfaces = if let Some(links) = links {
                    let definition =
                        links
                            .get(&std::ptr::from_ref(source.call()?))
                            .ok_or_else(|| {
                                Error::new(
                                    "E_DEPENDENCY",
                                    format!("unresolved source definition {name}"),
                                )
                            })?;
                    Surfaces::load(kernel, &definition.local.solid)?
                } else {
                    // Draft inspection has no committed model. Build just the
                    // reachable source, as for project_edge, using earlier frames.
                    let sketches = crate::sketch::Cache::default();
                    let mut builder = build::Builder::isolated(kernel, frames, &sketches, 32768, 0);
                    let shape = builder.solid(source)?;
                    let solid = ValidatedSolid::check(kernel, shape, builder.cache.count)?;
                    Surfaces::load(kernel, &solid)?
                };
                e.insert(surfaces)
            }
        };
        self.face_visits += surfaces.faces.len();
        if self.face_visits > 1_048_576 {
            return Err(Error::new("E_BUDGET", "datum selector face visit limit"));
        }
        let result = surfaces.resolve(c, name)?;
        frames.insert(c, Some(result))
    }
    /// Compare resolved results as well as structural expressions. If any
    /// binding moves, cached feature prefixes cannot mask that change.
    pub fn key(&self, expr: &Value, frames: &Reader) -> Result<Vec<Frame>> {
        if self.surfaces.is_empty() {
            return Ok(vec![]);
        }
        let mut key = vec![];
        for step in build::dependencies::order(&BTreeMap::new(), std::iter::once(expr))? {
            if let build::dependencies::Step::Datum(c) = step
                && frames.get(c)?.binding.is_some()
            {
                key.push(frames.required(c)?);
            }
        }
        Ok(key)
    }
}
