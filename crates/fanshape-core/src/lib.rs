mod acceptance;
mod analysis;
mod assembly;
mod assets;
mod datum;
mod diagnostic;
mod external;
mod layout;
mod numeric;
mod presentation;
pub use presentation::Preview;
mod profile;
mod proximity;
mod query;
use profile::Timer;
mod scene;
pub use query::{
    Alignment, AnalysisMode, Axis, Compare, CompareObject, DependencyDirection, Drive, ExportCheck,
    ExportComparison, ExportFormat, FaceQuery, FeatureType, InterfaceQuery, Motion, PathQuery,
    Query, Reach, Reference, RelationType, Trajectory,
};
use session::BuildReport;
mod sketch;
mod validation;
use validation::ValidatedSolid;
mod build;
mod compare;
mod path;
use fanshape_kernel::{Format, Kernel, KernelError, MESH_TOL, Op};
use fanshape_lang::{Error, Result, Value, compile, invalid};
use serde_json::{Value as Json, json};
use std::{collections::BTreeMap, path::Path, rc::Rc};

struct Definition<S> {
    bindings: Vec<fanshape_kernel::geometry::Frame>,
    expr: Value,
    cost: usize,
    features: Vec<build::cache::Node<S>>,
    alignments: Vec<fanshape_kernel::Point3>,
    sketches: sketch::Entries,
    local: Part<S>,
}
#[derive(Clone)]
struct Part<S> {
    solid: ValidatedSolid<S>,
    tags: BTreeMap<String, u32>,
    analysis: Rc<analysis::Cache>,
}

pub mod session;
pub struct Engine<K: Kernel> {
    kernel: Rc<K>,
    assets: BTreeMap<String, Rc<assets::Resolved<K::Shape>>>,
    leaves: BTreeMap<String, assets::Leaf<K::Shape>>,
    asset_report: BTreeMap<String, Json>,
    definitions: BTreeMap<String, Rc<Definition<K::Shape>>>,
    assembly: Option<assembly::Assembly>,
    datums: datum::Named,
    paths: BTreeMap<String, Value>,
    sources: fanshape_lang::SourceGraph,
    sketch_sources: sketch::Committed,
    datum_warnings: Vec<Json>,
    // The sole world-space selection table for query, interference and export.
    parts: BTreeMap<String, Part<K::Shape>>,
}
impl<K: Kernel> Engine<K> {
    pub fn new(kernel: K) -> Self {
        Self::shared(Rc::new(kernel))
    }
    fn shared(kernel: Rc<K>) -> Self {
        Self {
            assets: Default::default(),
            leaves: Default::default(),
            asset_report: Default::default(),
            kernel,
            definitions: BTreeMap::new(),
            assembly: None,
            datums: BTreeMap::new(),
            paths: BTreeMap::new(),
            sources: Default::default(),
            sketch_sources: Default::default(),
            datum_warnings: vec![],
            parts: BTreeMap::new(),
        }
    }
    /// Verify the runtime and exchange libraries without touching the active design.
    fn probe(&self) -> Result<Json> {
        let fail = |reason: KernelError| Error::new("E_KERNEL", reason.message);
        let k = self.kernel.as_ref();
        let blank = k.make(&Op::Box([5.; 3]), &[], 0).map_err(fail)?;
        let tool = k.make(&Op::Cylinder(1., 6.), &[], 0).map_err(fail)?;
        let solid = k
            .make(
                &Op::Boolean(fanshape_kernel::Boolean::Cut),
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
        let temp = tempfile::tempdir().map_err(|e| fail(e.to_string().into()))?;
        for (extension, format) in [("step", Format::Step), ("brep", Format::Brep)] {
            let file = temp.path().join(format!("probe.{extension}"));
            k.write(&solid, &file, format).map_err(fail)?;
            verify(&k.read(&file, format).map_err(fail)?)?;
        }
        Ok(json!({"probe_volume":volume,"roundtrip":["step","brep"]}))
    }
    /// Parse, rebuild and validate a complete ForgeScript transactionally.
    pub fn rebuild(&mut self, source: String) -> Result<Json> {
        let base = std::env::current_dir().map_err(external::asset_error)?;
        let pins = session::assets::Pins::load(&source, &base, None, None, None, None)?;
        Ok(json!(self.project(
            source,
            false,
            &mut assets::Loader::new(&pins.files()),
            &[]
        )?))
    }
    fn project(
        &mut self,
        source: String,
        profile: bool,
        loader: &mut assets::Loader<'_, K>,
        checks: &[acceptance::Clearance],
    ) -> Result<BuildReport> {
        let start = Timer::start(profile);
        let plan = acceptance::Plan::new(checks)?;
        let d = compile(source)?;
        let refs = if d.source.contains("external") {
            fanshape_lang::assets(&d.source)?
        } else {
            BTreeMap::new()
        };
        let mut assets = BTreeMap::new();
        let mut asset_report = BTreeMap::new();
        let mut leaves = BTreeMap::new();
        let mut timing = profile.then(|| profile::Build::new(start.ms()));
        let mut frames = datum::Reader::default();
        let mut bindings = datum::Bindings::default();
        let mut next = BTreeMap::new();
        let mut rebuilt = vec![];
        let mut reused = BTreeMap::new();
        let mut sketch_solve = BTreeMap::new();
        let mut links = build::dependencies::Links::new();
        use build::dependencies::Step;
        let roots = d
            .datums
            .values()
            .rev()
            .chain(d.instances.values())
            .chain(d.mates.iter().map(|(_, v)| v));
        for step in build::dependencies::order(&d.parts, roots)? {
            let name = match step {
                Step::Part(name) => name,
                Step::Datum(call) => {
                    bindings.prepare(
                        self.kernel.as_ref(),
                        &mut frames,
                        call,
                        Some(&links),
                        &assets,
                    )?;
                    continue;
                }
            };
            let began = Timer::start(profile);
            let expr = &d.parts[name];
            let key = std::ptr::from_ref(expr.call()?);
            if let Some(reference) = refs.get(name) {
                let previous = self.assets.get(name).filter(|r| r.id == reference.key());
                let data = if let Some(old) = previous {
                    old.clone()
                } else {
                    loader
                        .resolve(self.kernel.clone(), reference)
                        .map_err(|e| e.at(reference.line, name))?
                };
                let mut evidence = data.report.clone();
                evidence["reference"] = json!(reference);
                evidence["reused"] = json!(previous.is_some());
                asset_report.insert(name.clone(), evidence);
                if previous.is_none() {
                    rebuilt.push(name.clone());
                    reused.insert(name.clone(), 0);
                }
                if let Some(leaf) = data.leaves.get("") {
                    let def = assets::definition(expr, &leaf.local);
                    links.insert(key, def.clone());
                    next.insert(name.clone(), def);
                }
                assets.insert(name.clone(), data);
                continue;
            }
            let binding_key = bindings.key(expr, &frames)?;
            let previous = self
                .definitions
                .get(name)
                .filter(|p| p.bindings == binding_key);
            let mut row = timing.as_ref().map(|t| {
                let mut row = profile::Definition {
                    reason: match (self.definitions.contains_key(name), previous.is_some()) {
                        (false, _) => "new_definition",
                        (true, false) => "bindings_changed",
                        (true, true) => "expression_changed",
                    },
                    ..Default::default()
                };
                row.features.limit = t.remaining;
                row
            });
            let part = if let Some(p) =
                previous.filter(|p| build::dependencies::same(&p.expr, expr))
            {
                if let Some(r) = &mut row {
                    r.reason = "unchanged";
                    r.reused_features = p.local.solid.report().feature_count;
                }
                p.clone()
            } else {
                let mut sketches = sketch::Cache::from_previous(previous.map(|d| &d.sketches));
                sketches.solve_ms = profile.then(std::cell::Cell::default);
                let mut b = build::Builder {
                    frames: &frames,
                    sketches: &sketches,
                    projection_depth: 0,
                    links: Some(&links),
                    kernel: self.kernel.as_ref(),
                    tags: BTreeMap::new(),
                    cache: build::cache::FeatureCache::new(
                        previous.map_or(&[], |p| p.features.as_slice()),
                    ),
                    budget: std::cell::Cell::new(32768),
                };
                b.cache.profile = row.as_mut().map(|r| &mut r.features);
                let geometry = Timer::start(profile);
                let shape = b.solid(expr).map_err(|mut e| {
                    if let Some(line) = d.source.lines().nth(e.line.saturating_sub(1)) {
                        e.feature = line.trim().chars().take(180).collect();
                    }
                    e
                })?;
                let geometry_ms = geometry.ms();
                let validate = Timer::start(profile);
                let line = expr.call()?.line;
                let solid = ValidatedSolid::check(self.kernel.as_ref(), shape, b.cache.count)
                    .map_err(|e| e.at(line, name))?;
                let validation_ms = validate.ms();
                let hits = b.cache.reused;
                rebuilt.push(name.clone());
                reused.insert(name.clone(), hits);
                let cost = 32768 - b.budget.get();
                let (features, tags, alignments) = (b.cache.nodes, b.tags, b.cache.alignments);
                if let Some(r) = &mut row {
                    r.validation_ms = validation_ms;
                    r.sketch_solve_ms = sketches.solve_ms.as_ref().map_or(0., std::cell::Cell::get);
                    r.geometry_ms = (geometry_ms - r.sketch_solve_ms).max(0.);
                    r.reused_features = hits;
                }
                let (sketches, stats) = sketches.finish();
                if stats.solved_components + stats.reused_components > 0 {
                    sketch_solve.insert(name.clone(), stats);
                }
                Rc::new(Definition {
                    bindings: binding_key,
                    sketches,
                    cost,
                    expr: expr.clone(),
                    features,
                    alignments,
                    local: Part {
                        solid,
                        tags,
                        analysis: Default::default(),
                    },
                })
            };
            if let (Some(t), Some(mut row)) = (&mut timing, row) {
                row.elapsed_ms = began.ms();
                row.feature_count = part.local.solid.report().feature_count;
                t.record(name, row);
            }
            links.insert(key, part.clone());
            next.insert(name.clone(), part);
        }
        let datums = datum::named(&frames, &d.datums, &d.graph)?;
        let (datum_warnings, uses) = datum::audit(&d, &frames)?;
        let solve = Timer::start(profile);
        let assembly = assembly::Assembly::solve(&d, &frames)?;
        if let Some(t) = &mut timing {
            t.assembly_solve_ms = solve.ms();
        }
        rebuilt.sort();
        let mut visible = BTreeMap::new();
        let summary = if let Some(scene) = &assembly {
            let mut changed = vec![];
            for (name, instance) in &scene.instances {
                let unchanged = self
                    .assembly
                    .as_ref()
                    .and_then(|a| a.instances.get(name))
                    .is_some_and(|old| {
                        old.definition == instance.definition && old.pose == instance.pose
                    })
                    && !reused.contains_key(&instance.definition);
                if let Some(group) = assets
                    .get(&instance.definition)
                    .filter(|a| !a.leaves.contains_key(""))
                {
                    if visible.len() + group.leaves.len() > 256 {
                        return Err(Error::new("E_BUDGET", "maximum 256 visible leaves"));
                    }
                    for (child, local) in &group.leaves {
                        let path = format!("{name}/{child}");
                        let mut leaf = local.clone();
                        leaf.pose = instance.pose.compose(local.pose);
                        let part = if unchanged {
                            self.parts[&path].clone()
                        } else {
                            changed.push(path.clone());
                            Part {
                                solid: self.place_timed(
                                    &leaf.local.solid,
                                    leaf.pose,
                                    timing.as_mut(),
                                )?,
                                tags: leaf.local.tags.clone(),
                                analysis: Default::default(),
                            }
                        };
                        leaves.insert(path.clone(), leaf);
                        visible.insert(path, part);
                    }
                    continue;
                }
                let definition = &next[&instance.definition];
                let mut leaf = assets
                    .get(&instance.definition)
                    .map(|a| a.leaves[""].clone())
                    .unwrap_or_else(|| {
                        assets::Leaf::native(&instance.definition, &definition.local)
                    });
                leaf.pose = instance.pose;
                leaf.definition = instance.definition.clone();
                leaves.insert(name.clone(), leaf);
                let part = if unchanged {
                    self.parts[name].clone()
                } else {
                    changed.push(name.clone());
                    let local = &definition.local;
                    let line = d.instances[name].call()?.line;
                    let solid = self
                        .place_timed(&local.solid, instance.pose, timing.as_mut())
                        .map_err(|e| e.at(line, name))?;
                    Part {
                        solid,
                        tags: local.tags.clone(),
                        analysis: Default::default(),
                    }
                };
                visible.insert(name.clone(), part);
            }
            changed.sort();
            Some(Box::new(
                scene.summary(d.parts.keys().cloned().collect(), changed),
            ))
        } else {
            for (name, def) in &next {
                if !refs.contains_key(name) {
                    visible.insert(name.clone(), def.local.clone());
                    leaves.insert(name.clone(), assets::Leaf::native(name, &def.local));
                }
            }

            None
        };
        if visible.len() > 256 && !assets.is_empty() {
            return Err(Error::new("E_BUDGET", "maximum 256 visible leaves"));
        }
        // Only candidate world geometry participates, even when no definition
        // was rebuilt. An empty plan invokes neither closure.
        let passes = plan.evaluate(
            |name| {
                assembly
                    .as_ref()
                    .is_some_and(|s| s.instances.contains_key(name))
                    && visible.contains_key(name)
            },
            |a, b| proximity::measure(self.kernel.as_ref(), &visible[a].solid, &visible[b].solid),
        )?;
        let report = BuildReport {
            checks: passes,
            assets: asset_report.clone().into(),
            profile: timing.map(|mut t| {
                t.build_ms = start.ms();
                if !refs.is_empty() {
                    t.assets = Some(loader.profile());
                }
                json!(t)
            }),
            datum_warnings: datum_warnings.clone(),
            valid: true,
            assembly: summary,
            params: d.params,
            rebuilt,
            reused_features: reused,
            sketch_solve,
            parts: visible
                .iter()
                .map(|(name, p)| (name.clone(), p.solid.summary().clone()))
                .collect(),
            validation: visible
                .iter()
                .map(|(name, p)| (name.clone(), p.solid.report().clone()))
                .collect(),
        };
        if !checks.is_empty() && !report.accepts(plan, profile) {
            return Err(Error::new("E_KERNEL", "incomplete candidate receipt"));
        }
        // Use this compilation's identities even when definition geometry was reused.
        let sketch_sources = if d.sketches.is_empty() {
            Default::default()
        } else {
            sketch::Committed {
                profiles: d.sketches,
                parts: d.parts,
            }
        };
        let mut sources = d.graph;
        sources.edges.extend(uses);
        sources.edges.sort();
        sources.edges.dedup();
        // No fallible operation after this point. Move the candidate into place
        // in one step, retaining only the kernel and deliberately reused handles.
        *self = Self {
            kernel: self.kernel.clone(),
            assets,
            leaves,
            asset_report,
            definitions: next,
            assembly,
            parts: visible,
            datums,
            paths: d.paths,
            sketch_sources,
            sources,
            datum_warnings,
        };
        Ok(report)
    }
    fn place(
        &self,
        local: &ValidatedSolid<K::Shape>,
        pose: fanshape_kernel::geometry::Frame,
    ) -> Result<ValidatedSolid<K::Shape>> {
        self.place_timed(local, pose, None)
    }
    fn place_timed(
        &self,
        local: &ValidatedSolid<K::Shape>,
        pose: fanshape_kernel::geometry::Frame,
        mut timing: Option<&mut profile::Build>,
    ) -> Result<ValidatedSolid<K::Shape>> {
        let start = Timer::start(timing.is_some());
        let op = Op::Place {
            origin: pose.origin(),
            u: pose.u(),
            v: pose.v(),
        };
        let shape = self
            .kernel
            .make(&op, &[local.shape()], 0)
            .map_err(diagnostic::query_error)?;
        if let Some(t) = &mut timing {
            t.placement_ms += start.ms();
        }
        let validate = Timer::start(timing.is_some());
        let result =
            ValidatedSolid::check(self.kernel.as_ref(), shape, local.report().feature_count);
        if let Some(t) = timing {
            t.validation_ms += validate.ms();
        }
        result
    }
    fn part(&self, name: &str) -> Result<&Part<K::Shape>> {
        self.parts.get(name).ok_or_else(|| {
            if let Some(scene) = &self.assembly {
                let matches = scene
                    .instances
                    .iter()
                    .filter(|(_, i)| i.definition == name)
                    .map(|(n, _)| n.clone())
                    .collect::<Vec<_>>();
                let mut e = Error::selection(
                    &format!("assembly/instances/{name}"),
                    matches.len(),
                    matches.into_iter(),
                    "inspect kind=assembly and select an instance name, not a part definition",
                );
                e.reason = format!("not a visible instance: {name}");
                e
            } else {
                invalid(format!("no such part: {name}"))
            }
        })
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
            _ => self
                .kernel
                .make(&Op::Compound, &all, 0)
                .map_err(diagnostic::query_error),
        }
    }

    pub fn inspect(&self, part: Option<&str>, lint: bool, query: Option<&Json>) -> Result<Json> {
        self.inspect_query(
            part,
            &[],
            lint,
            query.cloned().map(Query::parse).transpose()?,
        )
    }
    fn inspect_query(
        &self,
        part: Option<&str>,
        selection: &[String],
        lint: bool,
        query: Option<Query>,
    ) -> Result<Json> {
        let k = self.kernel.as_ref();
        let Some(q) = query else {
            let mut data = BTreeMap::new();
            let mut reports = BTreeMap::new();
            let names = self.selection(part, selection)?;
            for (n, p) in &self.parts {
                if names.binary_search(n).is_ok() {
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
            let mut report = json!({"parts": data,"validation":reports, "lint": lint});
            if !self.datum_warnings.is_empty() {
                report["datum_warnings"] = json!(self.datum_warnings);
            }
            return Ok(report);
        };
        if lint {
            return Err(invalid("use lint and query in separate requests"));
        }
        match q {
            Query::Definition {
                name,
                child,
                detail,
            } => {
                if part.is_some() {
                    return Err(invalid("definition queries exclude world part filters"));
                }
                let q = Query::parse(detail)?;
                if !q.is_shape() {
                    return Err(invalid("expected a single-solid geometry query in detail"));
                }
                let p = self.definition_part(&name, child.as_deref())?;
                let data = match q {
                    Query::Features { .. }
                    | Query::Adjacency { .. }
                    | Query::Structure { .. }
                    | Query::Relations { .. }
                    | Query::Thickness { .. } => p.analysis.query(k, &p.solid, q, &name)?,
                    _ => json!(query::shape(k, p.solid.shape(), q)?),
                };
                Ok(
                    json!({"space":"part","definition":name,"child":child,"detail":data,"summary":p.solid.summary()}),
                )
            }
            Query::Bom { hierarchical } => {
                self.bom(&self.selection(part, selection)?, hierarchical)
            }
            Query::Assets { file: None } => {
                Ok(json!({"assets":self.asset_report,"interfaces":self.datums}))
            }
            Query::Assets { .. } | Query::AssetDiff { .. } => {
                Err(invalid("use session for file comparisons"))
            }
            Query::Reference(_) => Err(invalid("reference requires an external file")),
            Query::Export(_) => Err(invalid("export checks require an external file")),
            Query::Path(request) => self.path_report(part, request),
            Query::Reach(request) => {
                if part.is_some() {
                    return Err(invalid("reach uses objects instead of part"));
                }
                self.reach(request)
            }
            Query::Compare(request) => {
                if part.is_some() {
                    return Err(invalid("compare uses objects instead of part"));
                }
                self.compare(request)
            }
            Query::Interfaces(_) | Query::Datums { .. } | Query::Dependencies { .. }
                if part.is_some() =>
            {
                Err(invalid(
                    "use interfaces.definition, or query.name and optional datums.instance instead of part",
                ))
            }
            Query::Interfaces(request) => self.interface_inspect(request),
            Query::Datums {
                name,
                instance,
                offset,
                limit,
            } => self.datum_inspect(name.as_deref(), instance.as_deref(), offset, limit),
            Query::Dependencies {
                name,
                direction,
                offset,
                limit,
            } => self.dependency_inspect(&name, direction, offset, limit),
            Query::Motion(request) => {
                if part.is_some() {
                    return Err(invalid("motion uses instances instead of part"));
                }
                self.assembly
                    .as_ref()
                    .ok_or_else(|| invalid("motion requires an active assembly"))?
                    .motion(self, request)
            }
            Query::Assembly { expanded } => {
                let scene = self
                    .assembly
                    .as_ref()
                    .ok_or_else(|| invalid("no assembly; declare instance name=place(part)"))?;
                if let Some(n) = part {
                    self.selection(Some(n), &[])?;
                }
                let mut output = scene.inspect(part.map(|n| n.split('/').next().unwrap()));
                if self.parts.keys().any(|n| n.contains('/')) && expanded != Some(false) {
                    let mut groups = self.group_poses();
                    groups.retain(|name, _| {
                        part.is_none_or(|p| assets::matches(name, p) || assets::matches(p, name))
                    });
                    output["groups"] = json!(groups);
                    output["relationships"] = json!(self.scoped_relationships(part));
                    output["leaves"] = json!(
                        self.leaves
                            .iter()
                            .filter(|(n, _)| part.is_none_or(|p| assets::matches(n, p)))
                            .map(|(n, l)| (
                                n,
                                json!({"definition":l.definition,"pose":l.pose,"source":l.source})
                            ))
                            .collect::<BTreeMap<_, _>>()
                    );
                }
                Ok(output)
            }
            Query::Scene {} => self.scene_inspect(part, &self.selection(part, selection)?),
            Query::Distance { a, b } => {
                if let Some(name) = part {
                    self.part(name)?;
                }
                let distance = k
                    .distance(self.part(&a)?.solid.shape(), self.part(&b)?.solid.shape())
                    .map_err(diagnostic::query_error)?;
                Ok(json!({"distance":distance}))
            }
            Query::Interference { a, b } => {
                if part.is_some() || a == b {
                    return Err(invalid(
                        "interference requires two distinct part names a,b and no part filter",
                    ));
                }
                proximity::interference(k, &self.part(&a)?.solid, &self.part(&b)?.solid)
                    .map(|facts| facts.report((&a, &b)))
            }
            Query::Sketch {
                name,
                instance: Some(instance),
                code: None,
                file: None,
            } if part.is_none() => self.project_sketch(&name, &instance),
            Query::Sketch { .. } => Err(invalid(
                "use a session for sketch inspection; omit part and draft code/file for instance projection",
            )),
            q @ (Query::Features { .. }
            | Query::Adjacency { .. }
            | Query::Structure { .. }
            | Query::Relations { .. }
            | Query::Thickness { .. }) => {
                let name = match part {
                    Some(name) => name,
                    None if self.parts.len() == 1 => self.parts.first_key_value().unwrap().0,
                    None => {
                        return Err(Error::selection(
                            "parts",
                            self.parts.len(),
                            self.parts.keys().cloned(),
                            "inspect the summary and pass one part name",
                        ));
                    }
                };
                let p = self.part(name)?;
                let mut out = p.analysis.query(k, &p.solid, q, &format!("part/{name}"))?;
                out["part"] = json!(name);
                Ok(out)
            }
            shape_query => {
                let report = query::shape(k, &self.selected(part)?, shape_query)?;
                let mut out = json!(report);
                if matches!(report, query::ShapeReport::Edges { .. }) {
                    out["tags"] = json!(part.and_then(|n| self.parts.get(n)).map(|p| &p.tags));
                }
                Ok(out)
            }
        }
    }

    pub fn export(&self, path: &Path, part: Option<&str>, view: &str, size: usize) -> Result<Json> {
        self.export_timed(path, (part, &[]), view, size, None, None)
    }
    fn export_timed(
        &self,
        path: &Path,
        filter: (Option<&str>, &[String]),
        view: &str,
        size: usize,
        preview: Option<&Preview>,
        mesh_ms: Option<&mut f64>,
    ) -> Result<Json> {
        let (part, selection) = filter;
        let names = self.selection(part, selection)?;
        let ext = path
            .extension()
            .and_then(|x| x.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if matches!(ext.as_str(), "png" | "fscene")
            || (matches!(ext.as_str(), "step" | "stp")
                && (self.parts.len() > 1 || self.assembly.is_some()))
        {
            let items = self
                .parts
                .iter()
                .enumerate()
                .filter(|(_, (name, _))| names.binary_search(name).is_ok())
                .map(|(i, (name, p))| fanshape_kernel::StyledShape {
                    name,
                    shape: p.solid.shape(),
                    rgb: fanshape_render::color(i),
                })
                .collect::<Vec<_>>();
            if items.is_empty() {
                return Err(invalid("no active parts"));
            }
            if ext == "png" {
                self.render_png(
                    path,
                    items,
                    view,
                    size,
                    preview.unwrap_or(&Preview::default()),
                    mesh_ms,
                )?;
            } else if ext == "fscene" {
                self.write_scene(path, &items, part, mesh_ms)?;
            } else {
                if items.iter().any(|p| p.name.contains('/')) {
                    self.kernel
                        .write_step_tree(&items, &self.group_poses(), path)
                } else {
                    self.kernel.write_step_scene(&items, path)
                }
                .map_err(|e| Error::new("E_EXPORT", e.message))?;
            }
            return Ok(json!({"path":path,"format":ext}));
        }
        let shape = if names.len() == 1 {
            self.selected(Some(&names[0]))?
        } else {
            let selected = names
                .iter()
                .map(|n| self.parts[n].solid.shape())
                .collect::<Vec<_>>();
            self.kernel
                .make(&Op::Compound, &selected, 0)
                .map_err(diagnostic::query_error)?
        };
        match ext.as_str() {
            "step" | "stp" => self
                .kernel
                .write(&shape, path, Format::Step)
                .map_err(|e| Error::new("E_EXPORT", e.message))?,
            "brep" => self
                .kernel
                .write(&shape, path, Format::Brep)
                .map_err(|e| Error::new("E_EXPORT", e.message))?,
            "stl" => {
                let timer = Timer::start(mesh_ms.is_some());
                let mesh = self
                    .kernel
                    .mesh(&shape, MESH_TOL)
                    .map_err(|e| Error::new("E_EXPORT", e.message))?;
                if let Some(ms) = mesh_ms {
                    *ms = timer.ms();
                }
                fanshape_render::stl(path, &mesh)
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
