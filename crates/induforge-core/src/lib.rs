mod sketch;
mod validation;
use validation::ValidatedSolid;
mod build;
use induforge_kernel::{Format, Kernel, MESH_TOL, Op, ShapeSummary};
use induforge_lang::{Error, Result, Value, compile, invalid};
use serde_json::{Value as Json, json};
use std::{collections::BTreeMap, path::Path};

#[derive(Clone)]
struct Part<S> {
    expr: Value,
    solid: ValidatedSolid<S>,
    features: Vec<build::cache::Node<S>>,
    tags: BTreeMap<String, u32>,
}

pub mod session;
pub struct Engine<K: Kernel> {
    kernel: K,
    parts: BTreeMap<String, Part<K::Shape>>,
}
impl<K: Kernel> Engine<K> {
    pub fn new(kernel: K) -> Self {
        Self {
            kernel,
            parts: BTreeMap::new(),
        }
    }
    /// Verify the runtime and exchange libraries without touching the active design.
    fn probe(&self) -> Result<Json> {
        let fail = |reason: String| Error::new("E_KERNEL", reason);
        let k = &self.kernel;
        let blank = k.make(&Op::Box([5.; 3]), &[], 0).map_err(fail)?;
        let tool = k.make(&Op::Cylinder(1., 6.), &[], 0).map_err(fail)?;
        let solid = k
            .make(
                &Op::Boolean(induforge_kernel::Boolean::Cut),
                &[&blank, &tool],
                0,
            )
            .map_err(fail)?;
        let expected = 125. - 5. * std::f64::consts::PI;
        let verify = |s: &K::Shape| {
            let summary = k.analyze(s, true).map_err(fail)?;
            if summary.solids != 1
                || (summary.volume - expected).abs() > expected * 1e-6
                || summary.size.iter().any(|v| (v - 5.).abs() > 0.001)
            {
                return Err(fail("runtime probe: geometry mismatch".into()));
            }
            Ok(summary.volume)
        };
        let volume = verify(&solid)?;
        let temp = tempfile::tempdir().map_err(|e| fail(e.to_string()))?;
        for (extension, format) in [("step", Format::Step), ("brep", Format::Brep)] {
            let file = temp.path().join(format!("probe.{extension}"));
            k.write(&solid, &file, format).map_err(fail)?;
            verify(&k.read(&file, format).map_err(fail)?)?;
        }
        Ok(json!({"probe_volume":volume,"roundtrip":["step","brep"]}))
    }
    /// Parse, rebuild and validate a complete ForgeScript transactionally.
    pub fn rebuild(&mut self, source: String) -> Result<Json> {
        let d = compile(source)?;
        let mut next = BTreeMap::new();
        let mut rebuilt = vec![];
        let mut reused = BTreeMap::new();
        for (name, expr) in d.parts {
            let part = if let Some(p) = self.parts.get(&name).filter(|p| p.expr == expr) {
                p.clone()
            } else {
                let mut b = build::Builder {
                    kernel: &self.kernel,
                    tags: BTreeMap::new(),
                    cache: build::cache::FeatureCache::new(
                        self.parts.get(&name).map_or(&[], |p| p.features.as_slice()),
                    ),
                    budget: std::cell::Cell::new(32768),
                };
                let shape = b.solid(&expr).map_err(|mut e| {
                    if let Some(line) = d.source.lines().nth(e.line.saturating_sub(1)) {
                        e.feature = line.trim().chars().take(180).collect();
                    }
                    e
                })?;
                let line = expr.call()?.line;
                let solid = ValidatedSolid::check(&self.kernel, shape, b.cache.count)
                    .map_err(|e| e.at(line, &name))?;
                rebuilt.push(name.clone());
                reused.insert(name.clone(), b.cache.reused);
                Part {
                    expr,
                    solid,
                    features: b.cache.nodes,
                    tags: b.tags,
                }
            };
            next.insert(name, part);
        }
        self.parts = next;
        let validation = self
            .parts
            .iter()
            .map(|(name, p)| (name, p.solid.report()))
            .collect::<BTreeMap<_, _>>();
        Ok(
            json!({"valid":true,"params":d.params,"parts":self.summaries(),"rebuilt":rebuilt,"validation":validation,"reused_features":reused}),
        )
    }
    fn summaries(&self) -> BTreeMap<&str, &ShapeSummary> {
        self.parts
            .iter()
            .map(|(n, p)| (n.as_str(), p.solid.summary()))
            .collect()
    }
    fn part(&self, name: &str) -> Result<&Part<K::Shape>> {
        self.parts
            .get(name)
            .ok_or_else(|| invalid(format!("no such part: {name}")))
    }
    fn selected(&self, part: Option<&str>) -> Result<K::Shape> {
        if let Some(n) = part {
            return Ok(self.part(n)?.solid.shape().clone());
        }
        let all = self
            .parts
            .values()
            .map(|p| p.solid.shape())
            .collect::<Vec<_>>();
        match &all[..] {
            [] => Err(invalid("no active parts")),
            [s] => Ok((*s).clone()),
            _ => self.kernel.make(&Op::Compound, &all, 0).map_err(invalid),
        }
    }

    pub fn inspect(&self, part: Option<&str>, lint: bool, query: Option<&Json>) -> Result<Json> {
        let k = &self.kernel;
        let Some(q) = query else {
            let mut data = BTreeMap::new();
            let mut reports = BTreeMap::new();
            if let Some(n) = part {
                self.part(n)?;
            }
            for (n, p) in &self.parts {
                if part.is_none_or(|x| x == n) {
                    let verified;
                    let solid = if lint {
                        verified = ValidatedSolid::check(
                            k,
                            p.solid.shape().clone(),
                            p.solid.report().feature_count,
                        )?;
                        if verified.summary() != p.solid.summary() {
                            return Err(Error::new(
                                "E_MEASUREMENT",
                                "measurement changed since commit",
                            ));
                        }
                        &verified
                    } else {
                        &p.solid
                    };
                    data.insert(n, solid.summary().clone());
                    reports.insert(n, solid.report().clone());
                }
            }
            return Ok(json!({"parts": data,"validation":reports, "lint": lint}));
        };
        if lint {
            return Err(invalid("use lint and query in separate requests"));
        }
        let shape = self.selected(part)?;
        match q["kind"].as_str().or_else(|| q.as_str()) {
            Some("edges") => Ok(
                json!({"edges": k.edges(&shape).map_err(invalid)?,"history":k.history(&shape).map_err(invalid)?, "tags": part.and_then(|n| self.parts.get(n)).map(|p| &p.tags)}),
            ),
            Some("distance") => {
                let a = self.part(q["a"].as_str().unwrap_or_default())?;
                let b = self.part(q["b"].as_str().unwrap_or_default())?;
                Ok(
                    json!({"distance": k.distance(a.solid.shape(), b.solid.shape()).map_err(invalid)?}),
                )
            }
            Some("section") => {
                let axis_name = match q.get("axis") {
                    Some(v) => v
                        .as_str()
                        .ok_or_else(|| invalid("axis must be x, y or z"))?,
                    None => "z",
                };
                let axis = induforge_inspect::axis(axis_name).map_err(invalid)?;
                let offset = match q.get("offset") {
                    Some(v) => v
                        .as_f64()
                        .ok_or_else(|| invalid("offset must be numeric"))?,
                    None => 0.,
                };
                let (edges, length) = k
                    .section(&shape, axis.map(|x| x * offset), axis)
                    .map_err(invalid)?;
                Ok(json!({"edges": edges, "length": length}))
            }
            _ => Err(invalid("query.kind must be edges, distance or section")),
        }
    }

    pub fn export(&self, path: &Path, part: Option<&str>, view: &str, size: usize) -> Result<Json> {
        let ext = path
            .extension()
            .and_then(|x| x.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let shape = self.selected(part)?;
        match ext.as_str() {
            "step" | "stp" => self
                .kernel
                .write(&shape, path, Format::Step)
                .map_err(|e| Error::new("E_EXPORT", e))?,
            "brep" => self
                .kernel
                .write(&shape, path, Format::Brep)
                .map_err(|e| Error::new("E_EXPORT", e))?,
            "stl" => {
                let mesh = self
                    .kernel
                    .mesh(&shape, MESH_TOL)
                    .map_err(|e| Error::new("E_EXPORT", e))?;
                induforge_render::stl(path, &mesh)
                    .map_err(|e| Error::new("E_EXPORT", e.to_string()))?;
            }
            "png" => {
                let mesh = self
                    .kernel
                    .mesh(&shape, MESH_TOL)
                    .map_err(|e| Error::new("E_EXPORT", e))?;
                induforge_render::png(path, &mesh, view, size)
                    .map_err(|e| Error::new("E_EXPORT", e.to_string()))?;
            }
            _ => {
                return Err(Error::new(
                    "E_EXPORT",
                    format!("unsupported output extension: .{ext}"),
                ));
            }
        }
        Ok(json!({"path": path, "format": ext}))
    }
}
