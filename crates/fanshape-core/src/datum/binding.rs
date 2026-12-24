//! Bind only against validated definition-local B-Reps in the current candidate.
//! A face number is evidence, never an input to the next revision.
use super::*;
use crate::{
    FaceQuery, Kernel, ValidatedSolid, assets, build, diagnostic::query_error,
    external::asset_error,
};
use fanshape_kernel::{
    Face, SurfaceKind,
    geometry::{canonical, cross, dot, unit},
};
use fanshape_lang::RadiusBinding;
use serde_json::{Value as Json, json};

struct Selected<'a> {
    face: &'a Face,
    rule: FaceQuery,
    axis: Option<Point3>,
}

/// Evidence belongs to this candidate, never to the reusable definition.
/// The sole numeric value is the kernel's analytic face radius, in mm.
#[derive(Debug, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Reading {
    pub binding: RadiusBinding,
    pub asset: Option<String>,
    pub rule: FaceQuery,
    pub face: Face,
}
impl Reading {
    pub(crate) fn valid(&self) -> bool {
        let f = &self.face;
        f.kind == SurfaceKind::Cylinder
            && RadiusBinding::valid(f.radius)
            && f.area.is_finite()
            && f.area > 0.
            && f.wires > 0
            && f.centroid.iter().all(|n| n.is_finite())
            && unit(f.axis).is_some()
            && self
                .rule
                .clone()
                .matching(std::slice::from_ref(f), "radius")
                .is_ok_and(|v| v.len() == 1)
    }
}

/// Charge the scan, not the topology load. Cached layouts follow the same rule.
#[derive(Default)]
pub(crate) struct FaceBudget {
    visits: usize,
}
const MAX_FACE_VISITS: usize = 1_048_576;

#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct Surfaces {
    faces: Vec<Face>,
    axes: BTreeMap<u32, Point3>,
}
impl Surfaces {
    pub(crate) fn load<K: Kernel>(kernel: &K, solid: &ValidatedSolid<K::Shape>) -> Result<Self> {
        let topology = kernel.topology(solid.shape()).map_err(query_error)?;
        let axes = topology
            .faces
            .iter()
            .filter_map(|f| f.axis_point.map(|p| (f.face.id, p)))
            .collect();
        let faces = topology.faces.into_iter().map(|f| f.face).collect();
        Ok(Self { faces, axes })
    }
    fn unique(
        &self,
        selector: &Call,
        kind: SurfaceKind,
        path: &str,
        budget: &mut FaceBudget,
    ) -> Result<Selected<'_>> {
        if self.faces.len() > MAX_FACE_VISITS - budget.visits {
            return Err(Error::new("E_BUDGET", "datum selector face visit limit"));
        }
        budget.visits += self.faces.len();
        let (rule, axis) = FaceQuery::binding(selector, kind)?;
        let plane = kind == SurfaceKind::Plane;
        let matches = rule.candidates(&self.faces, path)?;
        let [face] = matches.as_slice() else {
            let hint = match (matches.is_empty(), plane) {
                (true, true) => {
                    "check local outward normal; relax faces filters, then inspect kind=interfaces"
                }
                (true, false) => {
                    "check local axis and radius (not diameter); inspect kind=interfaces"
                }
                (false, true) => {
                    "refine faces by local normal, area or centroid x/y/z, never ID; inspect kind=interfaces"
                }
                (false, false) => {
                    "refine faces by radius or local centroid x/y/z, never ID; inspect kind=interfaces"
                }
            };
            let mut e = Error::selection(
                path,
                matches.len(),
                matches.iter().map(|f| {
                    format!(
                        "face/{} centroid={:?} area={} radius={} wires={} axis={:?}",
                        f.id, f.centroid, f.area, f.radius, f.wires, f.axis
                    )
                }),
                hint,
            );
            e.reason
                .push_str(&format!("; definition-space selector: {}", json!(rule)));
            return Err(e);
        };
        Ok(Selected { face, rule, axis })
    }
    pub(crate) fn resolve(
        &self,
        c: &Call,
        name: &str,
        budget: &mut FaceBudget,
    ) -> Result<(Frame, Json)> {
        let plane = c.name == "datum_plane";
        let kind = if plane {
            SurfaceKind::Plane
        } else {
            SurfaceKind::Cylinder
        };
        let path = match c.args.get("child") {
            Some(key) => format!("definitions/{name}/{}/{}", key.text()?, c.name),
            None => format!("definitions/{name}/{}", c.name),
        };
        let Selected { face, rule, axis } =
            self.unique(c.arg("selector")?.call()?, kind, &path, budget)?;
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
            Some(_) => {
                let u = direction(c, "u", [0.; 3])?;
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

/// Candidate-local; a child path is meaningful only within its definition.
#[derive(Default)]
pub(crate) struct Bindings {
    surfaces: BTreeMap<(String, Option<String>), Surfaces>,
    budget: FaceBudget,
}
impl Bindings {
    pub fn prepare<K: Kernel>(
        &mut self,
        kernel: &K,
        frames: &mut Reader,
        c: &Call,
        links: Option<&build::dependencies::Links<K::Shape>>,
        groups: &assets::Definitions<K::Shape>,
    ) -> Result<()> {
        if !matches!(
            c.name.as_str(),
            "datum_plane" | "datum_axis" | "datum_child"
        ) {
            return frames.prepare(c);
        }
        let binding = self
            .bind(kernel, frames, c, links, groups)
            .map_err(|e| e.at(c.line, &c.name))?;
        frames.insert(c, Some(binding))
    }
    fn resolve_cached(
        &mut self,
        name: &str,
        child: Option<&str>,
        c: &Call,
        load: impl FnOnce() -> Result<Surfaces>,
    ) -> Result<(Frame, Json)> {
        let (surfaces, budget) = self.cached(name, child, load)?;
        surfaces.resolve(c, name, budget)
    }
    pub(crate) fn radius<K: Kernel>(
        &mut self,
        kernel: &K,
        solid: &ValidatedSolid<K::Shape>,
        binding: &RadiusBinding,
        selector: &Call,
        asset: Option<String>,
    ) -> Result<Reading> {
        let name = &binding.part;
        let (surfaces, budget) = self.cached(name, None, || Surfaces::load(kernel, solid))?;
        let path = format!("definitions/{name}/radius/{}", binding.name);
        let Selected { face, rule, .. } =
            surfaces.unique(selector, SurfaceKind::Cylinder, &path, budget)?;
        let reading = Reading {
            binding: binding.clone(),
            asset,
            rule,
            face: face.clone(),
        };
        if !reading.valid() {
            return Err(Error::new(
                "E_MEASUREMENT",
                "invalid analytic cylinder evidence",
            ));
        }
        Ok(reading)
    }
    fn cached(
        &mut self,
        name: &str,
        child: Option<&str>,
        load: impl FnOnce() -> Result<Surfaces>,
    ) -> Result<(&Surfaces, &mut FaceBudget)> {
        use std::collections::btree_map::Entry;
        let key = (name.to_owned(), child.map(str::to_owned));
        let surfaces = match self.surfaces.entry(key) {
            Entry::Occupied(e) => e.into_mut(),
            Entry::Vacant(e) => e.insert(load()?),
        };
        Ok((surfaces, &mut self.budget))
    }
    fn bind<K: Kernel>(
        &mut self,
        kernel: &K,
        frames: &Reader,
        c: &Call,
        links: Option<&build::dependencies::Links<K::Shape>>,
        groups: &assets::Definitions<K::Shape>,
    ) -> Result<(Frame, Json)> {
        let name = &c.references["part"];
        if c.name == "datum_child" || c.args.contains_key("child") {
            let group = groups
                .get(name)
                .ok_or_else(|| invalid("expected external definition"))?;
            if c.name == "datum_child" {
                let key = c.arg("name")?.text()?;
                let frame = group
                    .datums
                    .get(key)
                    .ok_or_else(|| asset_error(format!("unknown project datum: {key}")))?;
                return Ok((*frame, json!({"name":key,"definition":name})));
            }
            let key = c.arg("child")?.text()?;
            let leaf = group
                .leaves
                .get(key)
                .ok_or_else(|| asset_error(format!("unknown child: {key}")))?;
            let (local, mut info) = self.resolve_cached(name, Some(key), c, || {
                Surfaces::load(kernel, &leaf.local.solid)
            })?;
            info["child"] = json!(key);
            return Ok((leaf.pose.compose(local), info));
        }
        self.resolve_cached(name, None, c, || {
            let source = c.arg("part")?;
            let key = std::ptr::from_ref(source.call()?);
            if let Some(definition) = links.and_then(|l| l.get(&key)) {
                return Surfaces::load(kernel, &definition.local.solid);
            }
            // A draft has no committed model. Only build the reachable source on a miss.
            if source.call()?.name == "asset" {
                return Err(invalid("use child=... for an assembly interface"));
            }
            let sketches = crate::sketch::Cache::default();
            let mut builder = build::Builder::isolated(kernel, frames, &sketches, 32768, 0);
            builder.links = links;
            let shape = builder.solid(source)?;
            let solid = ValidatedSolid::check(kernel, shape, builder.cache.count)?;
            Surfaces::load(kernel, &solid)
        })
    }
    /// Compare resolved results as well as structural expressions. If any
    /// binding moves, cached feature prefixes cannot mask that change.
    pub fn key(&self, expr: &Value, frames: &Reader) -> Result<Vec<Frame>> {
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn load_once_per_owner_and_leaf_but_charge_each_scan() {
        let design = fanshape_lang::compile(
            "part p=box(4,4,4);let top=datum_plane(p,faces(normal=z))".into(),
        )
        .unwrap();
        let call = design.datums["top"].call().unwrap();
        let mut loads = 0;
        let mut load = || {
            loads += 1;
            Ok(Surfaces {
                faces: vec![Face {
                    id: 1,
                    kind: SurfaceKind::Plane,
                    area: 16.,
                    centroid: [0., 0., 2.],
                    axis: [0., 0., 1.],
                    radius: 0.,
                    wires: 1,
                }],
                axes: BTreeMap::new(),
            })
        };
        let mut bindings = Bindings::default();
        for key in [
            ("p", None),
            ("p", Some("a/b")),
            ("p", Some("b")),
            ("q", Some("a/b")),
        ] {
            bindings
                .resolve_cached(key.0, key.1, call, &mut load)
                .unwrap();
            bindings
                .resolve_cached(key.0, key.1, call, || panic!("cache miss"))
                .unwrap();
        }
        assert_eq!(bindings.budget.visits, 8);
        bindings.budget.visits = MAX_FACE_VISITS - 1;
        bindings.resolve_cached("p", None, call, &mut load).unwrap();
        let err = bindings
            .resolve_cached("p", Some("b"), call, &mut load)
            .unwrap_err();
        assert_eq!(err.code, "E_BUDGET");
        let mut next = Bindings::default();
        next.resolve_cached("p", Some("b"), call, &mut load)
            .unwrap();
        assert_eq!(next.budget.visits, 1);
        assert_eq!(loads, 5);
    }

    #[test]
    fn frames_and_radii_share_one_budget_but_only_a_frame_needs_an_axis_point() {
        let kernel = fanshape_occt::OcctKernel::new().unwrap();
        let shape = kernel
            .make(&fanshape_kernel::Op::Cylinder(4., 8.), &[], 0)
            .unwrap();
        let solid = ValidatedSolid::check(&kernel, shape, 1).unwrap();
        let d =
            fanshape_lang::compile("part p=cyl(4,8);let axis=datum_axis(p,faces(axis=z))".into())
                .unwrap();
        let c = d.datums["axis"].call().unwrap();
        let selector = c.arg("selector").unwrap().call().unwrap();
        let b = RadiusBinding {
            name: "r".into(),
            part: "p".into(),
            selector: "wall".into(),
            line: 2,
        };
        let mut bindings = Bindings::default();
        let read = |cache: &mut Bindings| cache.radius(&kernel, &solid, &b, selector, None);
        assert_eq!(read(&mut bindings).unwrap().face.radius, 4.);
        let count = bindings.budget.visits;
        assert!(count > 0);
        bindings
            .resolve_cached("p", None, c, || panic!("second load"))
            .unwrap();
        assert_eq!(bindings.budget.visits, 2 * count);
        bindings
            .surfaces
            .get_mut(&("p".into(), None))
            .unwrap()
            .axes
            .clear();
        bindings.budget.visits = MAX_FACE_VISITS - count;
        assert_eq!(read(&mut bindings).unwrap().face.radius, 4.);
        assert_eq!(bindings.budget.visits, MAX_FACE_VISITS);
        assert_eq!(read(&mut bindings).unwrap_err().code, "E_BUDGET");
        assert_eq!(read(&mut Bindings::default()).unwrap().face.radius, 4.);
    }
}
