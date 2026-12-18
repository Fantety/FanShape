mod boolean;
pub(crate) mod cache;
mod machining;
mod pattern;
mod primitive;
mod profile;
mod selection;
mod workplane;
use induforge_inspect as inspect;
use induforge_kernel::{self as k, Boolean, Edge, GeometryKind, Kernel, Op, Point3, Segment};
use induforge_lang::{Call, Error, Result, Value, invalid};
use pattern::pattern;
use selection::select;
use std::collections::BTreeMap;
fn err(s: String) -> Error {
    classified("E_FEATURE_FAILED", s)
}
pub(super) fn classified(default: &str, s: String) -> Error {
    let code = match s.split_once(':').map(|p| p.0) {
        Some("topology") => "E_TOPOLOGY",
        Some("measurement") => "E_MEASUREMENT",
        Some("feature") => "E_FEATURE_FAILED",
        Some("boolean") => "E_BOOLEAN_FAILED",
        _ => default,
    };
    Error::new(code, s)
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
    pub kernel: &'a K,
    pub tags: BTreeMap<String, u32>,
    pub cache: cache::FeatureCache<'a, K::Shape>,
    pub budget: std::cell::Cell<usize>,
}
impl<K: Kernel> Builder<'_, K> {
    fn charge(&self, amount: usize) -> Result<()> {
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
        self.charge(1 + (a.faces as usize + a.edges as usize) / 128)?;
        inspect::check_measurement(&a, &m).map_err(|s| Error::new("E_MEASUREMENT", s))?;
        Ok((a, m))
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
                "fillet" | "chamfer" => {
                    let edges = self.kernel.edges(&s).map_err(sel)?;
                    self.charge(2 + edges.len() / 32)?;
                    let ids = select(&edges, c.arg("edges")?, &self.tags)?;
                    let (op, code) = if name == "fillet" {
                        (Op::Fillet(c.positive("r")?, ids), "E_FILLET_FAILED")
                    } else {
                        (Op::Chamfer(c.positive("w")?, ids), "E_CHAMFER_FAILED")
                    };
                    let result = self
                        .kernel
                        .make(&op, &[&s], tag)
                        .map_err(|e| classified(code, e))?;
                    let (before, mb) = self.measured(&s)?;
                    let (after, ma) = self.measured(&result)?;
                    if (before.area - after.area).abs()
                        <= mb.area_error + ma.area_error + k::TOL.area
                        && (before.volume - after.volume).abs()
                            <= mb.volume_error + ma.volume_error + k::TOL.volume
                    {
                        return Err(Error::new(code, "edge treatment had no measurable effect"));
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
