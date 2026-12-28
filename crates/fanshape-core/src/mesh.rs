//! Only export copies pass through this policy. Reserve every definition's
//! first mesh before spending the scene's remaining budget on refinements.
use crate::{Engine, Kernel, MESH_TOL};
use fanshape_kernel::{KernelErrorKind, MeshSample, MeshSettings, StyledShape};
use fanshape_lang::{Error, Result};
use serde::{Deserialize, Serialize};

use fanshape_kernel::geometry::Frame;
use std::rc::Rc;
pub(crate) fn triangle_budget() -> usize {
    (fanshape_lang::ResourceBudget::current().bytes() / 4 / 128).min(u32::MAX as usize)
}
#[cfg(test)]
const LIMIT: usize = 1_000_000;
// One immutable shaded selection per revision; the cache cannot outlive its geometry.
// Only first-pass geometry passing independent float32 checks is compatible with STL.
pub(crate) struct Shaded {
    names: Vec<String>,
    budget: usize,
    meshes: Vec<PlacedMesh>,
    quality: MeshQuality,
}
#[derive(Clone)]
pub(crate) struct PlacedMesh {
    pub local: Rc<MeshSample>,
    pub pose: Frame,
}
impl PlacedMesh {
    pub fn world(&self) -> MeshSample {
        let mut m = (*self.local).clone();
        for p in m.triangles.iter_mut().flatten() {
            *p = self.pose.transform(*p);
        }
        for n in m.normals.iter_mut().flatten() {
            *n = self.pose.direction(n.map(f64::from)).map(|v| v as f32);
        }
        m
    }
}
pub(crate) const COARSE: f64 = 0.5;
// Keep the established first-pass boundary sampling on mating circular rims.
const BOUNDARY: f64 = 0.25_f64.to_degrees();
const QUICK: [(f64, f64, f64); 1] = [(COARSE, BOUNDARY, 0.5_f64.to_degrees())];
const LEVELS: [(f64, f64, f64); 3] = [
    (MESH_TOL, BOUNDARY, 18.),
    (0.02, 10., 14.),
    (0.0125, 9., 13.),
];

#[derive(Clone, Copy)]
pub(crate) enum MeshTarget {
    Quick,
    Png,
    Scene,
    Stl,
    FineCache,
}

impl MeshTarget {
    fn levels(self) -> &'static [(f64, f64, f64)] {
        if matches!(self, Self::Quick) {
            &QUICK
        } else {
            &LEVELS
        }
    }
    pub(crate) fn pass_count(self) -> usize {
        self.levels().len()
    }
    pub(crate) fn accepts(self, mesh: &MeshSample) -> bool {
        mesh.estimated_mm.is_some_and(|d| d <= self.levels()[0].0)
    }
    pub(crate) fn pass(self, level: usize, limit: usize) -> MeshSettings {
        settings(self.levels()[level], !matches!(self, Self::Stl), limit)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MeshQuality {
    #[serde(default)]
    pub unique_meshes: usize,
    pub target_mm: f64,
    pub estimated_mm: Option<f64>,
    pub triangles: usize,
    /// Highest pass attempted by any selected occurrence.
    pub attempts: usize,
    pub met_target: bool,
    pub fallback_corners: usize,
    pub warnings: Vec<String>,
}

impl MeshQuality {
    pub(crate) fn new(target_mm: f64) -> Self {
        Self {
            unique_meshes: 0,
            target_mm,
            estimated_mm: Some(0.),
            triangles: 0,
            attempts: 0,
            met_target: true,
            fallback_corners: 0,
            warnings: vec![],
        }
    }
    pub(crate) fn record(&mut self, name: &str, mesh: &MeshSample, attempts: usize) {
        self.triangles += mesh.triangles.len();
        self.attempts = self.attempts.max(attempts);
        self.fallback_corners += mesh.fallback_corners;
        self.estimated_mm = self
            .estimated_mm
            .zip(mesh.estimated_mm)
            .map(|(a, b)| a.max(b));
        match mesh.estimated_mm {
            Some(d) if d <= self.target_mm => (),
            Some(d) => self.warnings.push(format!(
                "{name}: estimated mesh deviation {d:.6} mm exceeds {} mm",
                self.target_mm
            )),
            None => self
                .warnings
                .push(format!("{name}: mesh deviation unavailable")),
        }
        self.met_target = self.estimated_mm.is_some_and(|d| d <= self.target_mm);
        if mesh.fallback_corners > 0 {
            self.warnings.push(format!(
                "{name}: flat normals at {} corners",
                mesh.fallback_corners
            ));
        }
    }
}

fn settings(
    (deflection, boundary_angle, interior_angle): (f64, f64, f64),
    shading: bool,
    limit: usize,
) -> MeshSettings {
    MeshSettings {
        deflection,
        boundary_angle,
        interior_angle,
        shading,
        triangle_limit: limit as u32,
    }
}

pub(crate) fn shaded_pass(level: usize, limit: usize) -> MeshSettings {
    settings(LEVELS[level], true, limit)
}
pub(crate) fn first_pass(shading: bool, limit: usize) -> MeshSettings {
    settings(LEVELS[0], shading, limit)
}
// Reserve native output, bridge and decoded arrays together; a larger item
// takes the normal serial path with the full remaining budget, not a coarser mesh.
pub(crate) fn batch_limit(remaining: usize, n: usize) -> usize {
    (remaining / n).min(fanshape_lang::ResourceBudget::current().bytes() / 8 / 640 / n)
}
fn checked(mesh: MeshSample, settings: MeshSettings) -> fanshape_kernel::Result<MeshSample> {
    let count = mesh.triangles.len();
    if count > settings.triangle_limit as usize {
        return Err(fanshape_kernel::KernelError::new(
            KernelErrorKind::Budget,
            "mesh triangle budget exceeded",
        ));
    }
    if count == 0
        || mesh
            .triangles
            .iter()
            .flatten()
            .flatten()
            .any(|x| !x.is_finite())
        || mesh.estimated_mm.is_some_and(|d| !d.is_finite() || d < 0.)
        || mesh.fallback_corners > 3 * count
        || (!mesh.normals.is_empty() && mesh.normals.len() != count)
    {
        return Err("invalid mesh sample".into());
    }
    Ok(mesh)
}

#[derive(Default)]
pub(crate) struct Candidate {
    pub chosen_level: usize,
    pub best: Option<MeshSample>,
    pub attempts: usize,
}

impl Candidate {
    pub(crate) fn needs_sample(&self, target: MeshTarget) -> bool {
        self.attempts < target.pass_count()
            && !self.best.as_ref().is_some_and(|m| target.accepts(m))
    }
    // First stop at any usable mesh, then (with all occurrences reserved) at the
    // first measured success. A failed retry must never discard a usable mesh.
    pub(crate) fn advance(
        &mut self,
        name: &str,
        limit: usize,
        target: MeshTarget,
        report: &mut MeshQuality,
        mut sample: impl FnMut(MeshSettings) -> fanshape_kernel::Result<MeshSample>,
    ) -> Result<()> {
        let initial = self.best.is_none();
        while self.attempts < target.pass_count() {
            if let Some(best) = &self.best {
                if target.accepts(best) {
                    break;
                }
                if limit <= best.triangles.len() {
                    report
                        .warnings
                        .push(format!("{name}: mesh refinement budget exhausted"));
                    break;
                }
            }
            self.attempts += 1;
            let options = target.pass(self.attempts - 1, limit);
            let result = sample(options).and_then(|mesh| {
                let mesh = checked(mesh, options)?;
                if matches!(target, MeshTarget::Stl)
                    && mesh
                        .triangles
                        .iter()
                        .any(|t| fanshape_render::stl_normal(t).is_none())
                {
                    return Err("invalid float32 STL facet".into());
                }
                Ok(mesh)
            });
            match result {
                Ok(next) => {
                    // Tighter meshing parameters do not guarantee a smaller sampled error.
                    let previous = self.best.as_ref().and_then(|m| m.estimated_mm);
                    if self.best.is_none()
                        || next
                            .estimated_mm
                            .is_some_and(|d| previous.is_none_or(|old| d < old))
                    {
                        self.chosen_level = self.attempts - 1;
                        self.best = Some(next);
                    }
                    if initial {
                        break;
                    }
                }
                Err(e) => {
                    let budget = e.kind == KernelErrorKind::Budget;
                    if self.best.is_none() && (budget || self.attempts == target.pass_count()) {
                        return Err(Error::new(
                            if budget { "E_BUDGET" } else { "E_EXPORT" },
                            e.message,
                        ));
                    }
                    report
                        .warnings
                        .push(format!("{name}: mesh pass {} failed: {e}", self.attempts));
                    if budget {
                        break;
                    }
                }
            }
        }
        Ok(())
    }
}

impl<K: Kernel> Engine<K> {
    pub(crate) fn meshes(
        &self,
        items: &[StyledShape<'_, K::Shape>],
        target: MeshTarget,
    ) -> Result<(Vec<PlacedMesh>, MeshQuality)> {
        let shaded = matches!(target, MeshTarget::Png | MeshTarget::Scene);
        let budget = triangle_budget();
        if shaded || matches!(target, MeshTarget::Stl) {
            if let Some(cache) = self.shaded.borrow().as_ref()
                && cache.budget == budget
                && cache
                    .names
                    .iter()
                    .map(String::as_str)
                    .eq(items.iter().map(|p| p.name))
            {
                // Do not substitute disk display data for an STL delivery.
                // Reuse only a compatible in-memory first pass; always run the
                // float32 checks here AND on world-space facets in write_stl.
                if shaded
                    || (crate::performance::cache().is_none()
                        && cache.quality.attempts == 1
                        && cache.quality.met_target
                        && cache.quality.fallback_corners == 0
                        && cache.meshes.iter().all(|m| {
                            m.local
                                .triangles
                                .iter()
                                .all(|t| fanshape_render::stl_normal(t).is_some())
                        }))
                {
                    crate::performance::add("shaded_reuses", 1.);
                    return Ok((cache.meshes.clone(), cache.quality.clone()));
                }
            }
            if shaded {
                self.shaded.take();
            }
        }
        let mut quality = MeshQuality::new(MESH_TOL);
        let mut lookup = std::collections::BTreeMap::new();
        let mut unique = Vec::new();
        let mut instances = Vec::with_capacity(items.len());
        for p in items {
            // Cache generation passes definition-local shapes, never world placements.
            let leaf = if matches!(target, MeshTarget::FineCache) {
                None
            } else {
                self.leaves.get(p.name)
            };
            let key = leaf.map_or(p.name, |l| l.key.as_str());
            let index = match lookup.entry(key) {
                std::collections::btree_map::Entry::Occupied(e) => *e.get(),
                std::collections::btree_map::Entry::Vacant(e) => {
                    let shape = leaf.map_or(p.shape, |l| l.local.solid.shape());
                    let disk = if !shaded {
                        None
                    } else if let Some(d) = leaf.and_then(|l| l.display.clone()) {
                        Some(d)
                    } else {
                        crate::external::DisplayBlocks::for_shape(self.kernel.as_ref(), shape)?
                    };
                    unique.push((p.name, shape, Candidate::default(), disk));
                    *e.insert(unique.len() - 1)
                }
            };
            instances.push((index, leaf.map_or_else(crate::assets::identity, |l| l.pose)));
        }
        let mut resident = 0usize;
        let jobs = crate::performance::jobs();
        let mut pipeline = None;
        if let [(_, shape, _, disk)] = unique.as_slice()
            && jobs > 1
            && shaded
            && !disk.as_ref().is_some_and(|d| d.has(0) || d.has(1))
        {
            let cap = batch_limit(budget, 2);
            if cap > 0 {
                pipeline = self
                    .kernel
                    .mesh_pair(shape, [shaded_pass(0, cap), shaded_pass(1, cap)])
                    .map(|rows| rows.map(Some));
            }
        }
        for pass in 0..2 {
            for group in unique.chunks_mut((jobs * 2).min(128)) {
                let cap = batch_limit(budget.saturating_sub(resident), group.len());
                let mut prefetched = std::collections::BTreeMap::new();
                if pass == 0 && group.len() > 1 && jobs > 1 && cap > 0 {
                    let cold = group
                        .iter()
                        .enumerate()
                        .filter(|(_, (_, _, _, disk))| !disk.as_ref().is_some_and(|d| d.has(0)))
                        .map(|(i, (_, s, _, _))| (i, *s))
                        .collect::<Vec<_>>();
                    if cold.len() > 1 {
                        let shapes = cold.iter().map(|(_, s)| *s).collect::<Vec<_>>();
                        let results = self.kernel.mesh_many(
                            &shapes,
                            first_pass(!matches!(target, MeshTarget::Stl), cap),
                        );
                        prefetched.extend(cold.into_iter().map(|(i, _)| i).zip(results));
                    }
                }
                for (i, (name, shape, candidate, disk)) in group.iter_mut().enumerate() {
                    resident -= candidate.best.as_ref().map_or(0, |m| m.triangles.len());
                    let limit = budget.saturating_sub(resident);
                    if limit == 0 {
                        return Err(Error::new(
                            "E_BUDGET",
                            "mesh resident triangle budget exceeded",
                        ));
                    }
                    let mut initial = prefetched.remove(&i);
                    let mut level = candidate.attempts;
                    let mut storage_error = None;
                    let sampled = candidate.advance(name, limit, target, &mut quality, |s| {
                        let pass = level;
                        level += 1;
                        if let Some(hit) = disk.as_ref().and_then(|d| d.load(pass, limit)) {
                            return Ok(hit);
                        }
                        let result = match pipeline.as_mut().and_then(|rows| rows.get_mut(pass))
                            .and_then(Option::take).map(Ok).or_else(|| initial.take()) {
                            Some(v) if !matches!(&v, Err(e) if e.kind == KernelErrorKind::Budget) => v,
                            _ => self.kernel.mesh_sample(shape, s),
                        }?;
                        if let Some(d) = disk && let Err(e) = d.publish(pass, &result) {
                            storage_error = Some(e);
                        }
                        Ok(result)
                    });
                    if let Some(e) = storage_error {
                        return Err(e);
                    }
                    sampled?;
                    resident += candidate.best.as_ref().unwrap().triangles.len();
                }
            }
        }
        let samples = unique
            .into_iter()
            .map(|(_, _, c, _)| (Rc::new(c.best.unwrap()), c.attempts))
            .collect::<Vec<_>>();
        let mut meshes = Vec::with_capacity(items.len());
        for (p, (index, pose)) in items.iter().zip(instances) {
            let (mesh, attempts) = &samples[index];
            quality.record(p.name, mesh, *attempts);
            meshes.push(PlacedMesh {
                local: mesh.clone(),
                pose,
            });
        }
        quality.unique_meshes = samples.len();
        if shaded {
            self.shaded.replace(Some(Shaded {
                names: items.iter().map(|p| p.name.to_owned()).collect(),
                budget,
                meshes: meshes.clone(),
                quality: quality.clone(),
            }));
        }
        Ok((meshes, quality))
    }

    pub(crate) fn coarse_mesh(&self, shape: &K::Shape) -> fanshape_kernel::Result<MeshSample> {
        let options = MeshTarget::Quick.pass(0, triangle_budget());
        checked(self.kernel.mesh_sample(shape, options)?, options)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn run(errors: &[Option<f64>], limit: usize) -> Result<MeshQuality> {
        let mut report = MeshQuality::new(MESH_TOL);
        let mut c = Candidate::default();
        let mut errors = errors.iter();
        for budget in [LIMIT, limit] {
            c.advance("part", budget, MeshTarget::Png, &mut report, |s| {
                assert_eq!(s.triangle_limit as usize, budget);
                Ok(MeshSample {
                    estimated_mm: *errors.next().expect("unexpected retry"),
                    triangles: vec![[[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]]],
                    ..Default::default()
                })
            })?;
        }
        report.record("part", &c.best.unwrap(), c.attempts);
        Ok(report)
    }

    #[test]
    fn keeps_best_measured_candidate_and_stops_at_target_or_budget() {
        let r = run(&[Some(0.2), Some(0.08), Some(0.1)], LIMIT).unwrap();
        assert_eq!((r.estimated_mm, r.attempts), (Some(0.08), 3));
        assert!(!r.met_target && !r.warnings.is_empty());
        let r = run(&[None, Some(0.04)], LIMIT).unwrap();
        assert!(r.met_target && r.warnings.is_empty());
        assert_eq!(r.attempts, 2);
        let r = run(&[Some(0.09)], 1).unwrap();
        assert!(!r.met_target && r.warnings.iter().any(|w| w.contains("budget")));
        assert_eq!((r.triangles, r.attempts), (1, 1));
        let r = run(&[None, None, None], LIMIT).unwrap();
        assert!(!r.met_target && r.estimated_mm.is_none());
        assert!(r.warnings[0].contains("unavailable"));
        assert_eq!(run(&[Some(-1.); 3], LIMIT).unwrap_err().code, "E_EXPORT");
    }
    #[test]
    fn failed_refinement_keeps_the_coarser_mesh_but_first_pass_limits_are_hard() {
        let mut report = MeshQuality::new(MESH_TOL);
        let mut c = Candidate::default();
        let over = |_| {
            Err(fanshape_kernel::KernelError::new(
                KernelErrorKind::Budget,
                "too many triangles",
            ))
        };
        assert_eq!(
            c.advance("p", 1, MeshTarget::Scene, &mut report, over)
                .unwrap_err()
                .code,
            "E_BUDGET"
        );
        let mut c = Candidate::default();
        c.advance("p", LIMIT, MeshTarget::Stl, &mut report, |_| {
            Ok(MeshSample {
                triangles: vec![[[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]]],
                estimated_mm: Some(0.12),
                ..Default::default()
            })
        })
        .unwrap();
        c.advance("p", 2, MeshTarget::Stl, &mut report, over)
            .unwrap();
        assert_eq!(c.best.unwrap().estimated_mm, Some(0.12));
        assert_eq!(c.attempts, 2);
        assert!(report.warnings[0].contains("too many triangles"));
    }
}
