mod boolean;
pub(crate) mod cache;
pub(crate) mod candidate;
pub(crate) mod dependencies;
mod fit;
mod loft;
mod machining;
mod pattern;
mod primitive;
pub(crate) mod profile;
mod selection;
mod shell;
mod workplane;
pub(crate) mod world;
mod wrap;
use crate::diagnostic::classified;
use fanshape_inspect as inspect;
use fanshape_kernel::{self as k, Boolean, Edge, GeometryKind, Kernel, Op, Point3, Segment};
use fanshape_lang::{Call, Error, Result, Value, invalid};
use pattern::pattern;
use selection::select;
use std::collections::BTreeMap;
fn err(s: k::KernelError) -> Error {
    classified("E_FEATURE_FAILED", s)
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
pub struct Builder<'a, K: Kernel> {
    pub frames: &'a crate::datum::Reader,
    pub kernel: &'a K,
    pub sketches: &'a crate::sketch::Cache,
    pub tags: BTreeMap<String, u32>,
    pub cache: cache::FeatureCache<'a, K::Shape>,
    pub budget: std::cell::Cell<usize>,
    pub projection_depth: usize,
    pub links: Option<&'a dependencies::Links<K::Shape>>,
}
impl<K: Kernel> Builder<'_, K> {
    pub(crate) fn charge(&self, amount: usize) -> Result<()> {
        let left = self
            .budget
            .get()
            .checked_sub(amount)
            .ok_or_else(|| Error::new("E_BUDGET", "geometry cost limit"))?;
        self.budget.set(left);
        Ok(())
    }
    fn op(&self, op: Op, inputs: &[&K::Shape], tag: u32) -> Result<K::Shape> {
        self.charge(1 + inputs.len())?;
        self.kernel.make(&op, inputs, tag).map_err(err)
    }
    fn info(&self, s: &K::Shape) -> Result<k::ShapeSummary> {
        self.measured(s).map(|x| x.0)
    }
    fn measured(&self, s: &K::Shape) -> Result<(k::ShapeSummary, k::MeasurementReport)> {
        let (a, m) = self
            .kernel
            .measure(s, false)
            .map_err(|s| classified("E_INVALID_SOLID", s))?;
        self.charge_measurement(&a)?;
        inspect::check_measurement(&a, &m).map_err(|s| classified("E_MEASUREMENT", s))?;
        Ok((a, m))
    }
    fn charge_measurement(&self, a: &k::ShapeSummary) -> Result<()> {
        self.charge(1 + (a.faces as usize + a.edges as usize) / 128)
    }
    fn execute(&mut self, c: &Call) -> Result<K::Shape> {
        let name = c.name.as_str();
        if let Some(src) = &c.input {
            let s = self.solid(src)?;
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
                    let f = match c.symbol("side", "center")? {
                        "min" => 0.,
                        "max" => 1.,
                        "center" => 0.5,
                        _ => return Err(invalid("align side")),
                    };
                    let dir = inspect::axis(c.symbol("axis", "z")?).map_err(invalid)?;
                    let target = c.num("value")?;
                    let i = dir.iter().position(|x| *x != 0.).unwrap();
                    self.aligned(&s, i, f, target)
                }
                "shell" => self.shell(c, &s, tag),
                "lighten" => self.lighten(c, &s, tag),
                "fillet" | "chamfer" => {
                    let edges = self
                        .kernel
                        .edges(&s)
                        .map_err(|e| classified("E_SELECTION", e))?;
                    self.charge(2 + edges.len() / 32)?;
                    let ids = select(&edges, c.arg("edges")?, &self.tags)?;
                    let (op, code) = if name == "fillet" {
                        (Op::Fillet(c.positive("r")?, ids), "E_FILLET_FAILED")
                    } else {
                        (Op::Chamfer(c.positive("w")?, ids), "E_CHAMFER_FAILED")
                    };
                    let explain = |e| {
                        selection::treatment_error(e, c, &op, &edges, || {
                            self.kernel.exact_bounds(&s).ok()
                        })
                    };
                    let result = self
                        .kernel
                        .make(&op, &[&s], tag)
                        .map_err(|e| explain(classified(code, e)))?;
                    let (before, mb) = self.measured(&s)?;
                    let (after, ma) = self.measured(&result).map_err(explain)?;
                    if (before.area - after.area).abs()
                        <= mb.area_error + ma.area_error + k::TOL.area
                        && (before.volume - after.volume).abs()
                            <= mb.volume_error + ma.volume_error + k::TOL.volume
                    {
                        return Err(explain(Error::new(
                            code,
                            "edge treatment had no measurable effect",
                        )));
                    }
                    Ok(result)
                }
                "hole" | "pocket" | "slot" => self.machine(c, s, tag),
                "add" | "cut" | "intersect" => self.boolean_feature(s, c, tag),
                _ => Err(invalid("not a feature")),
            };
        }
        self.primitive(c)
    }
}

/// A projection evaluates a source in its own tag namespace. No source shape or
/// topology index is embedded in the destination's feature history.
pub(crate) struct ProjectionSource {
    tags: BTreeMap<String, u32>,
    edges: Vec<Edge>,
    topology: k::Topology,
}
impl ProjectionSource {
    pub fn edge(&self, reference: &str, selector: &Value) -> Result<&k::TopologyEdge> {
        let ids = selection::matching(&self.edges, selector, &self.tags, Some(reference))?;
        let id = &ids[0];
        self.topology
            .edges
            .iter()
            .find(|e| e.id == *id)
            .ok_or_else(|| sel("missing edge in source topology"))
    }
}
impl<'a, K: Kernel> Builder<'a, K> {
    pub(crate) fn isolated(
        kernel: &'a K,
        frames: &'a crate::datum::Reader,
        sketches: &'a crate::sketch::Cache,
        budget: usize,
        projection_depth: usize,
    ) -> Self {
        Self {
            kernel,
            frames,
            sketches,
            tags: BTreeMap::new(),
            cache: cache::FeatureCache::new(&[]),
            budget: std::cell::Cell::new(budget),
            projection_depth,
            links: None,
        }
    }
    pub(crate) fn projection_source(
        &self,
        source: &Value,
        depth: usize,
    ) -> Result<ProjectionSource> {
        let key = std::ptr::from_ref(source.call()?);
        let (solid, tags) = if let Some(def) = self.links.and_then(|table| table.get(&key)) {
            // A declared part has already passed validation in this candidate.
            // Use definition coordinates, not any instance's placement.
            self.charge(def.cost)?;
            (def.local.solid.clone(), (*def.local.tags).clone())
        } else {
            if source.call()?.name == "asset" {
                return Err(invalid(
                    "project_edge needs a single solid, not a rigid group",
                ));
            }
            let mut child = Self::isolated(
                self.kernel,
                self.frames,
                self.sketches,
                self.budget.get(),
                depth,
            );
            child.links = self.links;
            let shape = child.solid(source)?;
            let solid = crate::ValidatedSolid::check(self.kernel, shape, child.cache.count)?;
            self.budget.set(child.budget.get());
            (solid, child.tags)
        };
        self.charge(8 + solid.summary().edges as usize)?;
        let fail = |e| classified("E_SELECTION", e);
        let edges = self.kernel.edges(solid.shape()).map_err(fail)?;
        let topology = self.kernel.topology(solid.shape()).map_err(fail)?;
        Ok(ProjectionSource {
            tags,
            edges,
            topology,
        })
    }
}
