mod acceptance;
pub use acceptance::{AcceptanceCheck, GaugeShape, Keepout};
mod analysis;
mod assembly;
mod assets;
mod datum;
mod diagnostic;
mod external;
mod layout;
mod mesh;
pub use mesh::MeshQuality;
mod numeric;
mod presentation;
pub use presentation::Preview;
mod profile;
mod proximity;
mod query;
use build::candidate::Candidate;
use profile::Timer;
mod scene;
mod spatial;
pub use query::{
    Alignment, AnalysisMode, Axis, Compare, CompareObject, Coupling, DependencyDirection, Drive,
    ExportCheck, ExportComparison, ExportFormat, ExportInterface, FaceQuery, FeatureType,
    InterfaceQuery, Measurement, MeasurementType, Motion, PathQuery, Query, QueryScope, QuerySpec,
    Reach, Reference, RelationType, Trajectory, TrialCandidate,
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

#[derive(Default)]
struct BuildOptions {
    profile: bool,
    placements: bool,
}

/// These roots always belong to the latest accepted compilation. Do not
/// use cached feature keys to resolve aliases, report locations or inspect paths.
#[derive(Default)]
struct Expressions {
    parts: BTreeMap<String, Value>,
    profiles: BTreeMap<String, Value>,
}

struct Definition<S> {
    bindings: Vec<fanshape_kernel::geometry::Frame>,
    cost: usize,
    features: Vec<build::cache::Node<S>>,
    alignments: Vec<fanshape_kernel::Point3>,
    sketches: sketch::Entries,
    local: Rc<Part<S>>,
}
#[derive(Clone)]
struct Part<S> {
    solid: ValidatedSolid<S>,
    tags: Rc<BTreeMap<String, u32>>,
    analysis: Rc<analysis::Cache>,
}

pub mod session;
pub struct Engine<K: Kernel> {
    spatial: std::cell::OnceCell<spatial::Index>,
    shaded: std::cell::RefCell<Option<mesh::Shaded>>,
    kernel: Rc<K>,
    assets: BTreeMap<String, Rc<assets::Resolved<K::Shape>>>,
    leaves: BTreeMap<String, assets::Leaf<K::Shape>>,
    asset_report: BTreeMap<String, Json>,
    definitions: BTreeMap<String, Rc<Definition<K::Shape>>>,
    assembly: Option<assembly::Assembly>,
    datums: datum::Named,
    paths: BTreeMap<String, Value>,
    sources: fanshape_lang::SourceGraph,
    expressions: Expressions,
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
            spatial: Default::default(),
            shaded: Default::default(),
            kernel,
            definitions: BTreeMap::new(),
            assembly: None,
            datums: BTreeMap::new(),
            paths: BTreeMap::new(),
            sources: Default::default(),
            expressions: Default::default(),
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
            BuildOptions::default(),
            &mut assets::Loader::new(&pins.files()),
            &session::Rules::default()
        )?))
    }
    fn project(
        &mut self,
        source: String,
        options: BuildOptions,
        loader: &mut assets::Loader<'_, K>,
        rules: &session::Rules,
    ) -> Result<BuildReport> {
        let profile = options.profile;
        let start = Timer::start(profile);
        let plan = acceptance::Plan::new(&rules.checks)?;
        let radii = &rules.radii;
        let staged = Candidate::build(self, loader, source, radii, &start, profile)?;
        self.finish_project(staged, loader, &start, options, plan, radii)
    }
    fn finish_project(
        &mut self,
        staged: (fanshape_lang::Design, Candidate<K::Shape>),
        loader: &assets::Loader<'_, K>,
        start: &Timer,
        options: BuildOptions,
        plan: acceptance::Plan<'_>,
        radii: &[fanshape_lang::RadiusBinding],
    ) -> Result<BuildReport> {
        let (d, mut staged) = staged;
        let datums = datum::named(&staged.frames, &d.datums, &d.graph)?;
        let (datum_warnings, uses) = datum::audit(&d, &staged.frames)?;
        let build::world::World {
            assembly,
            summary,
            leaves,
            parts: visible,
            placements,
        } = build::world::World::solve(self, &d, &mut staged, options.placements)?;
        let Candidate {
            assets,
            asset_report,
            timing,
            next,
            mut rebuilt,
            reused,
            sketch_solve,
            readings,
            ..
        } = staged;
        rebuilt.sort();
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
            placements,
            checks: passes,
            readings,
            assets: asset_report.clone().into(),
            profile: timing.map(|mut t| {
                t.build_ms = start.ms();
                if !d.assets.is_empty() {
                    t.assets = Some(loader.profile());
                }
                let mut data = json!(t);
                data["occurrences"] = json!(visible.len());
                data["reused_assembly_components"] =
                    json!(assembly.as_ref().map_or(0, |s| s.reused_components));
                data["definitions_built"] = json!(rebuilt.len());
                data["unique_geometry"] = json!(
                    leaves
                        .values()
                        .map(|l| &l.key)
                        .collect::<std::collections::BTreeSet<_>>()
                        .len()
                );
                data["placed_occurrences"] =
                    json!(summary.as_ref().map_or(0, |s| s.changed_instances.len()));
                data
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
        if !report.placements_match(options.placements)
            || ((!plan.is_empty() || !radii.is_empty())
                && !report.accepts(plan, radii, options.profile))
        {
            return Err(Error::new("E_KERNEL", "incomplete candidate receipt"));
        }
        // Use this compilation's identities even when definition geometry was reused.
        let expressions = Expressions {
            parts: d.parts,
            profiles: d.sketches,
        };
        let mut sources = d.graph;
        sources.edges.extend(uses);
        sources.edges.sort();
        sources.edges.dedup();
        // No fallible operation after this point. Move the candidate into place
        // in one step, retaining only the kernel and deliberately reused handles.
        *self = Self {
            spatial: Default::default(),
            shaded: Default::default(),
            kernel: self.kernel.clone(),
            assets,
            leaves,
            asset_report,
            definitions: next,
            assembly,
            parts: visible,
            datums,
            paths: d.paths,
            expressions,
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
        let shape = self
            .kernel
            .occurrence(local.shape(), pose)
            .map_err(diagnostic::query_error)?;
        if let Some(t) = &mut timing {
            t.placement_ms += start.ms();
        }
        let validate = Timer::start(timing.is_some());
        let result = local.placed(self.kernel.as_ref(), shape, pose);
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
                e.reason = format!("not a visible instance: {name}").into();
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
                        )?
                        .with_features(
                            p.solid.report().fits.clone(),
                            p.solid.report().lighten.clone(),
                            p.solid.report().warning_sources.clone(),
                        );
                        if verified.summary() != p.solid.summary()
                            && (self.assembly.is_none()
                                || !p.solid.agrees_after_placement(&verified))
                        {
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
            Query::Source { .. } => Err(invalid("source requires an active design session")),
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
            Query::Bom {
                hierarchical,
                offset,
                limit,
            } => {
                let names = self.selection(part, selection)?;
                let page = spatial::Page::new(names.len(), offset, limit);
                let slice = &names[page.range()];
                let mut result = if slice.is_empty() {
                    serde_json::json!({"schema":"fanshape.bom.v1","hierarchical":hierarchical,"items":[],"quantity":0})
                } else {
                    self.bom(slice, hierarchical)?
                };
                page.annotate(&mut result);
                Ok(result)
            }
            Query::Assets { file: None } => {
                Ok(json!({"assets":self.asset_report,"interfaces":self.datums}))
            }
            Query::Assets { .. } | Query::AssetDiff { .. } => {
                Err(invalid("use session for file comparisons"))
            }
            Query::Reference(_) | Query::Tree {} | Query::Node { .. } | Query::Batch { .. } => {
                Err(invalid("reference/tree/batch requires an external file"))
            }
            Query::Export(_) => Err(invalid("export checks require an external file")),
            Query::Study { .. } => Err(invalid("study requires a session with a committed design")),
            Query::Trial { .. } => Err(invalid("trial requires a session with a committed design")),
            Query::Acceptance { checks, keepouts } => {
                if part.is_some() {
                    return Err(invalid("acceptance uses checks[].a and b instead of part"));
                }
                self.acceptance_report(&checks, &keepouts)
            }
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
            Query::Assembly {
                measurements,
                expanded,
                offset,
                limit,
            } => {
                let scene = self
                    .assembly
                    .as_ref()
                    .ok_or_else(|| invalid("no assembly; declare instance name=place(part)"))?;
                if let Some(n) = part {
                    self.selection(Some(n), &[])?;
                }
                let root = part.map(|n| n.split('/').next().unwrap());
                let mut names = scene
                    .instances
                    .keys()
                    .filter(|n| {
                        root.is_none_or(|p| {
                            p == *n
                                || scene
                                    .arrays
                                    .get(p)
                                    .is_some_and(|a| a.binary_search(n).is_ok())
                        })
                    })
                    .cloned()
                    .collect::<Vec<_>>();
                let page = spatial::Page::new(names.len(), offset, limit);
                names = names[page.range()].to_vec();
                let selected = |name: &str| {
                    names
                        .binary_search_by(|s| s.as_str().cmp(name.split('/').next().unwrap()))
                        .is_ok()
                };
                let mut output = scene.inspect_subset(selected);
                if !measurements.is_empty() {
                    if part.is_some() || offset.is_some() || limit.is_some() {
                        return Err(invalid(
                            "assembly measurements require an unpaged query without part",
                        ));
                    }
                    scene.measure_pose(self, &measurements, &mut output)?;
                }
                page.annotate(&mut output);
                if self.parts.keys().any(|n| n.contains('/')) && expanded != Some(false) {
                    let mut groups = self.group_poses();
                    groups.retain(|name, _| {
                        selected(name)
                            && part.is_none_or(|p| {
                                scene.arrays.contains_key(p)
                                    || assets::matches(name, p)
                                    || assets::matches(p, name)
                            })
                    });
                    output["groups"] = json!(groups);
                    output["relationships"] = json!(
                        self.scoped_relationships(part.filter(|p| !scene.arrays.contains_key(*p)))
                            .into_iter()
                            .filter(|r| r["endpoints"]
                                .as_array()
                                .unwrap()
                                .iter()
                                .any(|n| selected(n.as_str().unwrap())))
                            .collect::<Vec<_>>()
                    );
                    output["leaves"] = json!(
                        self.leaves
                            .iter()
                            .filter(|(n, _)| selected(n)
                                && part.is_none_or(
                                    |p| scene.arrays.contains_key(p) || assets::matches(n, p)
                                ))
                            .map(|(n, l)| (
                                n,
                                json!({"definition":l.definition,"pose":l.pose,"source":l.source})
                            ))
                            .collect::<BTreeMap<_, _>>()
                    );
                }
                Ok(output)
            }
            Query::Scene {
                bounds,
                offset,
                limit,
                interference,
            } => {
                let mut names = self.selection(part, selection)?;
                if let Some(bounds) = bounds {
                    self.in_bounds(bounds, &mut names)?;
                }
                let page = spatial::Page::new(names.len(), offset, limit);
                let mut result = self.scene_inspect(part, &names[page.range()])?;
                page.annotate(&mut result);
                if interference {
                    result["interference"] = self.intersections(&names)?;
                }
                Ok(result)
            }
            Query::Fit { gap } => self.fit(&self.selection(part, selection)?, gap),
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
            q @ (Query::Lighten {}
            | Query::Features { .. }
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
                if matches!(q, Query::Lighten {}) {
                    let features = &p.solid.report().lighten;
                    return Ok(json!({"part": name, "count": features.len(), "lighten": features}));
                }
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
        let quality = self.export_timed(path, (part, &[]), view, size, None, None)?;
        let mut result = json!({"path":path,"format":session::ext(path)});
        if let Some(quality) = quality {
            result["mesh_quality"] = json!(quality);
        }
        Ok(result)
    }
    fn export_timed(
        &self,
        path: &Path,
        filter: (Option<&str>, &[String]),
        view: &str,
        size: usize,
        preview: Option<&Preview>,
        mesh_ms: Option<&mut f64>,
    ) -> Result<Option<MeshQuality>> {
        let (part, selection) = filter;
        let names = self.selection(part, selection)?;
        let ext = session::ext(path);
        if matches!(ext.as_str(), "png" | "fscene" | "stl")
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
                return self
                    .render_png(
                        path,
                        items,
                        view,
                        size,
                        preview.unwrap_or(&Preview::default()),
                        mesh_ms,
                    )
                    .map(Some);
            } else if ext == "fscene" {
                return self.write_scene(path, &items, mesh_ms).map(Some);
            } else if ext == "stl" {
                let timer = Timer::start(mesh_ms.is_some());
                let (meshes, quality) = self.meshes(&items, mesh::MeshTarget::Stl)?;
                if let Some(ms) = mesh_ms {
                    *ms = timer.ms();
                }
                fanshape_render::write_stl(
                    path,
                    quality.triangles,
                    meshes.iter().flat_map(|m| {
                        m.local
                            .triangles
                            .iter()
                            .map(move |t| t.map(|p| m.pose.transform(p)))
                    }),
                )
                .map_err(|e| Error::new("E_EXPORT", e.to_string()))?;
                return Ok(Some(quality));
            } else {
                if items.iter().any(|p| p.name.contains('/')) {
                    self.kernel
                        .write_step_tree(&items, &self.group_poses(), path)
                } else {
                    self.kernel.write_step_scene(&items, path)
                }
                .map_err(|e| Error::new("E_EXPORT", e.message))?;
            }
            return Ok(None);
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
            _ => {
                return Err(Error::new(
                    "E_EXPORT",
                    format!("unsupported output extension: .{ext}"),
                ));
            }
        }
        Ok(None)
    }
}

pub use fanshape_kernel::performance;
