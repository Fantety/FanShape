//! Only export copies pass through this policy. Reserve every occurrence's
//! first mesh before spending the scene's remaining budget on refinements.
use crate::{Engine, Kernel, MESH_TOL};
use fanshape_kernel::{KernelErrorKind, MeshSample, MeshSettings, StyledShape};
use fanshape_lang::{Error, Result};
use serde::{Deserialize, Serialize};

pub(crate) const LIMIT: usize = 1_000_000;
pub(crate) const COARSE: f64 = 0.5;
// Keep the established first-pass boundary sampling on mating circular rims.
const BOUNDARY: f64 = 0.25_f64.to_degrees();
const LEVELS: [(f64, f64, f64); 3] = [
    (MESH_TOL, BOUNDARY, 18.),
    (0.02, 10., 14.),
    (0.0125, 9., 13.),
];

#[derive(Clone, Copy)]
pub(crate) enum MeshTarget {
    Png,
    Scene,
    Stl,
    FineCache,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MeshQuality {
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
struct Candidate {
    best: Option<MeshSample>,
    attempts: usize,
}

impl Candidate {
    // First stop at any usable mesh, then (with all occurrences reserved) at the
    // first measured success. A failed retry must never discard a usable mesh.
    fn advance(
        &mut self,
        name: &str,
        limit: usize,
        target: MeshTarget,
        report: &mut MeshQuality,
        mut sample: impl FnMut(MeshSettings) -> fanshape_kernel::Result<MeshSample>,
    ) -> Result<()> {
        let initial = self.best.is_none();
        while let Some(&level) = LEVELS.get(self.attempts) {
            if let Some(best) = &self.best {
                if best.estimated_mm.is_some_and(|d| d <= MESH_TOL) {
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
            let options = settings(
                level,
                matches!(target, MeshTarget::Png | MeshTarget::Scene),
                limit,
            );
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
                        self.best = Some(next);
                    }
                    if initial {
                        break;
                    }
                }
                Err(e) => {
                    let budget = e.kind == KernelErrorKind::Budget;
                    if self.best.is_none() && (budget || self.attempts == LEVELS.len()) {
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
    ) -> Result<(Vec<MeshSample>, MeshQuality)> {
        let mut quality = MeshQuality::new(MESH_TOL);
        let mut candidates = Vec::with_capacity(items.len());
        let mut total = 0;
        let hard_limit = matches!(target, MeshTarget::Scene | MeshTarget::FineCache);
        for p in items {
            let limit = if hard_limit { LIMIT } else { u32::MAX as usize } - total;
            if limit == 0 {
                return Err(Error::new("E_BUDGET", "mesh triangle budget exceeded"));
            }
            let mut candidate = Candidate::default();
            candidate.advance(p.name, limit, target, &mut quality, |s| {
                self.kernel.mesh_sample(p.shape, s)
            })?;
            total += candidate.best.as_ref().unwrap().triangles.len();
            candidates.push(candidate);
        }
        let mut meshes = Vec::with_capacity(items.len());
        for (p, mut candidate) in items.iter().zip(candidates) {
            total -= candidate.best.as_ref().unwrap().triangles.len();
            candidate.advance(
                p.name,
                LIMIT.saturating_sub(total),
                target,
                &mut quality,
                |s| self.kernel.mesh_sample(p.shape, s),
            )?;
            let mesh = candidate.best.unwrap();
            total += mesh.triangles.len();
            quality.record(p.name, &mesh, candidate.attempts);
            meshes.push(mesh);
        }
        Ok((meshes, quality))
    }

    pub(crate) fn coarse_mesh(&self, shape: &K::Shape) -> fanshape_kernel::Result<MeshSample> {
        let options = settings((COARSE, BOUNDARY, 0.5_f64.to_degrees()), true, LIMIT);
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
