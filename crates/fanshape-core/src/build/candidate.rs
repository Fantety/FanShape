//! One candidate-local definition pass, resumable at a radius declaration.
//! Nothing below can observe solved instances or publish to the active engine.
use super::dependencies::{Links, Schedule, Step};
use crate::{
    Definition, Engine, Kernel, Part, Timer, ValidatedSolid, assets, build, datum, profile, sketch,
};
use fanshape_lang::{Design, Error, RadiusBinding, Ready, Result, Value};
use serde_json::{Value as Json, json};
use std::{collections::BTreeMap, rc::Rc};

pub(crate) struct Candidate<S> {
    pub assets: assets::Definitions<S>,
    pub asset_report: BTreeMap<String, Json>,
    pub timing: Option<profile::Build>,
    pub frames: datum::Reader,
    pub next: BTreeMap<String, Rc<Definition<S>>>,
    pub rebuilt: Vec<String>,
    pub reused: BTreeMap<String, usize>,
    pub sketch_solve: BTreeMap<String, sketch::Stats>,
    pub readings: BTreeMap<String, datum::binding::Reading>,
    bindings: datum::Bindings,
    links: Links<S>,
    schedule: Schedule,
}
// A draft is deliberately not a Definition. No dependency can observe it
// until its own full validation and the checks of all preceding drafts pass.
struct Draft<'a, S> {
    name: &'a String,
    call: &'a fanshape_lang::Call,
    shape: S,
    count: usize,
    sources: Vec<fanshape_kernel::FeatureWarning>,
    fits: Vec<fanshape_kernel::FitReport>,
    lighten: Vec<fanshape_kernel::LightenReport>,
    bindings: Vec<fanshape_kernel::geometry::Frame>,
    sketches: sketch::Entries,
    cost: usize,
    features: Vec<build::cache::Node<S>>,
    alignments: Vec<fanshape_kernel::Point3>,
    tags: BTreeMap<String, u32>,
    profile: Option<profile::Definition>,
}
fn validate<K: Kernel>(
    k: &K,
    queue: &mut Vec<Draft<'_, K::Shape>>,
    timing: &mut Option<profile::Build>,
    links: &mut Links<K::Shape>,
    next: &mut BTreeMap<String, Rc<Definition<K::Shape>>>,
) -> Result<()> {
    if queue.is_empty() {
        return Ok(());
    }
    let started = Timer::start(timing.is_some());
    let shapes = queue.iter().map(|d| &d.shape).collect::<Vec<_>>();
    let results = k.measure_many(&shapes);
    if results.len() != queue.len() {
        return Err(Error::new("E_KERNEL", "invalid measurement batch"));
    }
    let share = started.ms() / queue.len() as f64;
    for (d, measured) in queue.drain(..).zip(results) {
        let solid = ValidatedSolid::checked(k, d.shape, d.count, measured)
            .map_err(|e| e.at(d.call.line, d.name))?
            .with_features(d.fits, d.lighten, d.sources);
        if let (Some(t), Some(mut row)) = (timing.as_mut(), d.profile) {
            row.validation_ms = share;
            row.elapsed_ms += share;
            row.feature_count = d.count;
            t.record(d.name, row);
        }
        let def = Rc::new(Definition {
            bindings: d.bindings,
            sketches: d.sketches,
            cost: d.cost,
            features: d.features,
            alignments: d.alignments,
            local: Rc::new(Part {
                solid,
                tags: Rc::new(d.tags),
                analysis: Default::default(),
            }),
        });
        links.insert(std::ptr::from_ref(d.call), def.clone());
        next.insert(d.name.clone(), def);
    }
    Ok(())
}
impl<S: Clone> Candidate<S> {
    pub(super) fn new(profile: bool) -> Self {
        Self {
            assets: BTreeMap::new(),
            asset_report: BTreeMap::new(),
            timing: profile.then(|| profile::Build::new(0.)),
            frames: datum::Reader::default(),
            bindings: datum::Bindings::default(),
            next: BTreeMap::new(),
            rebuilt: vec![],
            reused: BTreeMap::new(),
            sketch_solve: BTreeMap::new(),
            readings: BTreeMap::new(),
            links: Links::new(),
            schedule: Schedule::default(),
        }
    }

    pub(crate) fn build<K: Kernel<Shape = S>>(
        engine: &Engine<K>,
        loader: &mut assets::Loader<'_, K>,
        source: String,
        radii: &[RadiusBinding],
        start: &Timer,
        profile: bool,
    ) -> Result<(Design, Self)> {
        let mut staged = Self::new(profile);
        let mut geometry_ms = 0.;
        let d = fanshape_lang::compile_with_radii(source, radii, |binding, selector, ready| {
            let began = Timer::start(profile);
            staged.extend(engine, loader, ready, std::iter::empty())?;
            // No draft fallback or look-up in the previous revision, even on a
            // cache hit. Only a checked local solid may supply a dimension.
            let name = &binding.part;
            let definition = staged.next.get(name).ok_or_else(|| {
                Error::new(
                    "E_DEPENDENCY",
                    "radius source is not a validated definition",
                )
            })?;
            let asset = staged.assets.get(name).map(|a| a.id.clone());
            let reading = staged.bindings.radius(
                engine.kernel.as_ref(),
                &definition.local.solid,
                binding,
                selector,
                asset,
            )?;
            let radius = reading.face.radius;
            staged.readings.insert(binding.name.clone(), reading);
            geometry_ms += began.ms();
            Ok(radius)
        })?;
        if let Some(t) = &mut staged.timing {
            t.compile_ms = (start.ms() - geometry_ms).max(0.);
        }
        staged.finish(engine, loader, d)
    }

    /// Complete the definition graph from this compilation's bound expressions.
    pub(super) fn finish<K: Kernel<Shape = S>>(
        mut self,
        engine: &Engine<K>,
        loader: &mut assets::Loader<'_, K>,
        d: Design,
    ) -> Result<(Design, Self)> {
        let roots = d
            .datums
            .values()
            .rev()
            .chain(d.instances.values())
            .chain(d.mates.iter().map(|(_, v)| v));
        self.extend(engine, loader, d.ready(), roots)?;
        Ok((d, self))
    }

    fn extend<'a, K: Kernel<Shape = S>>(
        &mut self,
        engine: &Engine<K>,
        loader: &mut assets::Loader<'_, K>,
        d: Ready<'a>,
        extra: impl Iterator<Item = &'a Value>,
    ) -> Result<()> {
        let Self {
            assets,
            asset_report,
            timing,
            frames,
            bindings,
            next,
            rebuilt,
            reused,
            sketch_solve,
            links,
            schedule,
            ..
        } = self;
        let profile = timing.is_some();
        let pending = d
            .parts
            .iter()
            .filter(|(name, _)| !next.contains_key(*name) && !assets.contains_key(*name));
        let mut queue = Vec::new();
        let jobs = crate::performance::jobs();
        let batch = if jobs == 1 { 1 } else { (jobs * 8).min(128) };
        let mut reserved = 0;
        let steps = schedule.extend(pending, extra)?;
        let build_result = (|| -> Result<()> {
            for step in steps {
                // A resolved call/list or a datum can refer to any earlier root.
                // Flush at such barriers. Scalar-only roots cannot share topology.
                let independent = match &step {
                    Step::Part(name)
                        if !d.assets.contains_key(*name)
                            && !engine.definitions.contains_key(*name) =>
                    {
                        let call = d.parts[*name].call()?;
                        call.input.is_none()
                            && call
                                .args
                                .values()
                                .all(|x| !matches!(x, Value::Call(_) | Value::List(_)))
                    }
                    _ => false,
                };
                if !independent || queue.len() >= batch {
                    validate(engine.kernel.as_ref(), &mut queue, timing, links, next)?;
                    reserved = 0;
                }
                let name = match step {
                    Step::Part(name) => name,
                    Step::Datum(call) => {
                        bindings.prepare(
                            engine.kernel.as_ref(),
                            frames,
                            call,
                            Some(links),
                            assets,
                        )?;
                        continue;
                    }
                };
                let began = Timer::start(profile);
                let expr = &d.parts[name];
                let key = std::ptr::from_ref(expr.call()?);
                if let Some(reference) = d.assets.get(name) {
                    let previous = engine.assets.get(name).filter(|r| r.id == reference.key());
                    let data = if let Some(old) = previous {
                        old.clone()
                    } else {
                        loader
                            .resolve(engine.kernel.clone(), reference)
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
                        let def = assets::definition(&leaf.local);
                        links.insert(key, def.clone());
                        next.insert(name.clone(), def);
                    }
                    assets.insert(name.clone(), data);
                    continue;
                }
                let binding_key = bindings.key(expr, frames)?;
                let previous = engine
                    .definitions
                    .get(name)
                    // Line numbers are not geometry keys. Re-evaluate warned
                    // definitions so moved source lines cannot inherit stale sites.
                    .filter(|p| {
                        p.bindings == binding_key
                            && p.local.solid.report().warning_sources.is_empty()
                    });
                let mut row = timing.as_ref().map(|t| {
                    let mut row = profile::Definition {
                        reason: match (engine.definitions.contains_key(name), previous.is_some()) {
                            (false, _) => "new_definition",
                            (true, false) => "bindings_changed",
                            (true, true) => "expression_changed",
                        },
                        ..Default::default()
                    };
                    row.features.limit = t.remaining - reserved;
                    row
                });
                let part = if let Some(p) = previous.filter(|_| {
                    engine
                        .expressions
                        .parts
                        .get(name)
                        .is_some_and(|old| build::dependencies::same_geometry(old, expr))
                }) {
                    if let Some(r) = &mut row {
                        r.reason = "unchanged";
                        r.reused_features = p.local.solid.report().feature_count;
                    }
                    p.clone()
                } else {
                    let mut sketches = sketch::Cache::from_previous(previous.map(|d| &d.sketches));
                    sketches.solve_ms = profile.then(std::cell::Cell::default);
                    let mut b = build::Builder {
                        frames,
                        sketches: &sketches,
                        projection_depth: 0,
                        links: Some(links),
                        kernel: engine.kernel.as_ref(),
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
                    let count = b.cache.count;
                    let mut sources = b.cache.sources;
                    for w in &mut sources {
                        w.definition.clone_from(name);
                    }
                    let fits = b.cache.fits.into_inner();
                    let lighten = b.cache.lighten;
                    let hits = b.cache.reused;
                    rebuilt.push(name.clone());
                    reused.insert(name.clone(), hits);
                    let cost = 32768 - b.budget.get();
                    let (features, tags, alignments) = (b.cache.nodes, b.tags, b.cache.alignments);
                    if let Some(r) = &mut row {
                        r.elapsed_ms = began.ms();
                        reserved += r.features.len();
                        r.sketch_solve_ms =
                            sketches.solve_ms.as_ref().map_or(0., std::cell::Cell::get);
                        r.geometry_ms = (geometry_ms - r.sketch_solve_ms).max(0.);
                        r.reused_features = hits;
                    }
                    let (sketches, stats) = sketches.finish();
                    if stats.solved_components + stats.reused_components > 0 {
                        sketch_solve.insert(name.clone(), stats);
                    }
                    queue.push(Draft {
                        name,
                        call: expr.call()?,
                        shape,
                        count,
                        sources,
                        fits,
                        lighten,
                        bindings: binding_key,
                        sketches,
                        cost,
                        features,
                        alignments,
                        tags,
                        profile: row,
                    });
                    if !independent || batch == 1 {
                        validate(engine.kernel.as_ref(), &mut queue, timing, links, next)?;
                        reserved = 0;
                    }
                    continue;
                };
                if let (Some(t), Some(mut row)) = (timing.as_mut(), row) {
                    row.elapsed_ms = began.ms();
                    row.feature_count = part.local.solid.report().feature_count;
                    t.record(name, row);
                }
                links.insert(key, part.clone());
                next.insert(name.clone(), part);
            }
            Ok(())
        })();
        // A later build error must never mask an earlier validation error.
        validate(engine.kernel.as_ref(), &mut queue, timing, links, next)?;
        build_result
    }
}
