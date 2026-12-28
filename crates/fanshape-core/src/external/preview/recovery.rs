//! Display-only retries. Choose a single whole triangulation, never sew face
//! fragments from different passes. The ordinary export policies stay unchanged.
use super::*;
use fanshape_kernel::{MeshFace, RecoveryMesh};
use serde::Deserialize;

#[derive(Serialize, Deserialize)]
pub(super) struct Evidence {
    pub attempts: usize,
    pub pass: u32,
    pub faces: usize,
    pub flags: u32,
    pub edge_samples: u32,
    pub periodic_bands: u32,
    pub missing: Vec<MeshFace>,
    pub over_target: Vec<MeshFace>,
}
pub(super) struct Trial {
    evidence: Evidence,
    mesh: Option<MeshSample>,
}
impl Trial {
    fn new(value: RecoveryMesh, pass: u32) -> Self {
        let faces = value.faces.len();
        let mut missing = Vec::new();
        let mut over_target = Vec::new();
        for face in value.faces {
            if face.triangles == 0 {
                missing.push(face);
            } else if face.estimated_mm.is_none_or(|d| d > crate::MESH_TOL) {
                over_target.push(face);
            }
        }
        Self {
            evidence: Evidence {
                attempts: pass as usize,
                pass,
                faces,
                flags: value.flags,
                edge_samples: value.edge_samples,
                periodic_bands: value.periodic_bands,
                missing,
                over_target,
            },
            mesh: value.sample,
        }
    }
    fn complete(&self) -> bool {
        self.mesh.is_some() && self.evidence.missing.is_empty()
    }
    fn better(&self, old: &Self) -> bool {
        let missing = self.evidence.missing.len();
        let previous = old.evidence.missing.len();
        missing < previous
            || (missing == previous && improves(self.mesh.as_ref(), old.mesh.as_ref()))
    }
    pub(super) fn bytes(&self) -> usize {
        self.mesh.as_ref().map_or(0, |m| m.triangles.len() * 108)
            + (self.evidence.missing.len() + self.evidence.over_target.len()) * 128
    }
    fn encode(&self) -> Result<Vec<u8>> {
        let header = serde_json::to_vec(&self.evidence).map_err(asset_error)?;
        let mut bytes = (header.len() as u64).to_le_bytes().to_vec();
        bytes.extend(header);
        if let Some(m) = &self.mesh {
            bytes.extend(encode(m, self.evidence.pass as usize));
        }
        Ok(bytes)
    }
    fn decode(bytes: &[u8], limit: usize) -> Option<Self> {
        let (len, bytes) = bytes.split_first_chunk::<8>()?;
        let (header, body) = bytes.split_at_checked(u64::from_le_bytes(*len) as usize)?;
        let e: Evidence = serde_json::from_slice(header).ok()?;
        if !(1..=2).contains(&e.attempts)
            || e.pass == 0
            || e.pass as usize > e.attempts
            || !(1..=50000).contains(&e.faces)
            || e.edge_samples > 32768
            || e.periodic_bands as usize > e.faces
            || e.missing.len() + e.over_target.len() > e.faces
            || e.missing.iter().any(|f| f.triangles != 0)
            || e.over_target
                .iter()
                .any(|f| f.triangles == 0 || f.estimated_mm.is_some_and(|d| d <= crate::MESH_TOL))
            || e.missing
                .iter()
                .chain(&e.over_target)
                .any(|f| f.face == 0 || f.face as usize > e.faces || f.orientation > 3)
        {
            return None;
        }
        let mesh = if body.is_empty() && e.missing.len() == e.faces {
            None
        } else {
            let (sample, pass) = decode(body, limit)?;
            if pass != e.pass as usize || e.missing.len() == e.faces {
                return None;
            }
            Some(sample)
        };
        Some(Self { evidence: e, mesh })
    }
}
fn improves(new: Option<&MeshSample>, old: Option<&MeshSample>) -> bool {
    new.is_some_and(|m| {
        old.is_none()
            || m.estimated_mm
                .is_some_and(|d| old.and_then(|p| p.estimated_mm).is_none_or(|v| d < v))
    })
}
pub(super) struct Outcome {
    pub trial: Option<Trial>,
    pub errors: Vec<String>,
}

// The bound per definition must be independent of --jobs, which cache
// blocks are present and the length of the final worker group. The same
// reservation is used by cold and restored definitions. Ordinary fine
// passes retain their original, separate scene budget.
pub(super) fn lanes(budget: fanshape_lang::ResourceBudget) -> usize {
    (budget.memory_mb / 512).clamp(1, 16)
}
fn triangle_limit(budget: fanshape_lang::ResourceBudget) -> usize {
    budget.bytes() / 2 / lanes(budget) / 640
}
fn attempt(
    limit: usize,
    mut sample: impl FnMut(fanshape_kernel::MeshSettings, u32) -> fanshape_kernel::Result<RecoveryMesh>,
) -> Outcome {
    let mut best: Option<Trial> = None;
    let mut errors = vec![];
    // Change algorithm and edge/interior controls, not just angular density.
    for (pass, deflection, boundary, interior) in [(1, 0.02, 10., 14.), (2, 0.01, 12., 14.)] {
        let settings = fanshape_kernel::MeshSettings {
            deflection,
            boundary_angle: boundary,
            interior_angle: interior,
            shading: true,
            triangle_limit: limit as u32,
        };
        let value = match sample(settings, pass) {
            Ok(v) => v,
            Err(e) => {
                errors.push(format!("pass {pass}: {e}"));
                if let Some(winner) = &mut best {
                    winner.evidence.attempts = pass as usize;
                }
                performance::add("recovery_errors", 1.);
                continue;
            }
        };
        let trial = Trial::new(value, pass);
        if best.as_ref().is_none_or(|old| trial.better(old)) {
            best = Some(trial);
        }
        let winner = best.as_mut().unwrap();
        winner.evidence.attempts = pass as usize;
        if winner.complete()
            && winner
                .mesh
                .as_ref()
                .is_some_and(|m| MeshTarget::Png.accepts(m))
        {
            break;
        }
    }
    Outcome {
        trial: best,
        errors,
    }
}

pub(super) fn block(id: u32) -> String {
    format!("recovery-v3-{id}")
}

/// Precompute only after all ordinary passes were actually tried and missed.
/// The same bounded cold queue schedules ordinary and pathological parts, so
/// the most expensive recovery does not start after every other part finishes.
pub(super) fn warm(
    view: &dyn fanshape_kernel::CatalogView,
    store: &cache::Cache,
    id: u32,
) -> Result<Option<Outcome>> {
    if store.payload_bytes(&block(id)).is_some() {
        return Ok(None);
    }
    let limit = triangle_limit(fanshape_lang::ResourceBudget::current());
    let outcome = attempt(limit, |s, pass| view.recovery(id, s, pass));
    if outcome.errors.is_empty()
        && let Some(result) = &outcome.trial
    {
        store.store(&block(id), &result.encode()?)?;
        return Ok(None);
    }
    // Do not retry a transient failed pass or persist it as a geometric fact.
    Ok(Some(outcome))
}
/// Restrict each concurrent worker to an immutable restored definition. No
/// cached validation or native handles cross a thread or process boundary.
pub(super) fn recover<K: Kernel>(
    k: &K,
    cat: &mut Catalog<K::Shape>,
    work: &mut BTreeMap<u32, Pending>,
    mut resident: usize,
    show_partial: bool,
) -> Result<bool> {
    let mut ids = work
        .iter()
        .filter_map(|(&id, t)| {
            (t.candidate.attempts == 3
                && !t
                    .candidate
                    .best
                    .as_ref()
                    .is_some_and(|m| MeshTarget::Png.accepts(m)))
            .then_some(id)
        })
        .collect::<Vec<_>>();
    if ids.is_empty() {
        return Ok(true);
    }
    let _t = performance::span("recovery_ms");
    let budget = fanshape_lang::ResourceBudget::current();
    let width = if k.mesh_worker().is_some() {
        performance::jobs().min(lanes(budget))
    } else {
        1
    };
    ids.sort_by_key(|id| std::cmp::Reverse(cat.store.payload_bytes(&format!("shape-{id}"))));
    let mut stable = true;
    let limit = triangle_limit(budget);
    for group in ids.chunks(width) {
        let mut results = BTreeMap::new();
        let mut todo = vec![];
        for &id in group {
            if let Some(outcome) = work.get_mut(&id).unwrap().prefetched.take() {
                results.insert(id, (outcome, false));
            } else {
                todo.push(id);
            }
        }
        let store = &cat.store;
        let read = |id| {
            let trial = store
                .load(&block(id), limit * 108 + budget.bytes() / 128)
                .and_then(|bytes| Trial::decode(&bytes, limit))?;
            performance::add("recovery_hits", 1.);
            Some((
                Outcome {
                    trial: Some(trial),
                    errors: vec![],
                },
                true,
            ))
        };
        if todo.len() > 1
            && let Some(create) = k.mesh_worker()
        {
            let live = cat.live.as_ref().and_then(|file| k.catalog_view(file));
            let view = live.as_deref();
            std::thread::scope(|scope| {
                let handles = todo
                    .into_iter()
                    .map(|id| {
                        scope.spawn(move || {
                            budget.scoped(|| {
                                performance::enter_batch_worker();
                                let result = read(id).or_else(|| {
                                    let outcome = if let Some(view) = view {
                                        attempt(limit, |s, p| view.recovery(id, s, p))
                                    } else {
                                        let worker = create().ok()?;
                                        let shape = store.restore(
                                            &worker,
                                            id,
                                            budget.bytes() / group.len() / 16,
                                        )?;
                                        attempt(limit, |s, p| worker.recovery_mesh(&shape, s, p))
                                    };
                                    Some((outcome, false))
                                });
                                (id, result, performance::take())
                            })
                        })
                    })
                    .collect::<Vec<_>>();
                for h in handles {
                    let (id, trial, metrics) = h.join().unwrap();
                    if let Some(row) = trial {
                        results.insert(id, row);
                    }
                    for (key, value) in metrics {
                        performance::add(&key, value);
                    }
                }
            });
        } else {
            for id in todo {
                if let Some(row) = read(id) {
                    results.insert(id, row);
                }
            }
        }
        for &id in group {
            let (outcome, hit) = if let Some(r) = results.remove(&id) {
                r
            } else {
                let shape = cat.local(k, id)?;
                (attempt(limit, |s, p| k.recovery_mesh(&shape, s, p)), false)
            };
            let task = work.get_mut(&id).unwrap();
            task.errors = outcome.errors;
            let ok = task.errors.is_empty();
            stable &= ok;
            let Some(trial) = outcome.trial else {
                continue;
            };
            if !hit && ok && cat.store.enabled() {
                cat.store.store(&block(id), &trial.encode()?)?;
            }
            let previous = task.candidate.best.as_ref();
            let complete = trial.complete();
            let choose = if complete {
                improves(trial.mesh.as_ref(), previous)
            } else {
                previous.is_none() && show_partial && trial.mesh.is_some()
            };
            let retained = resident - previous.map_or(0, |m| m.triangles.len());
            if choose
                && trial
                    .mesh
                    .as_ref()
                    .is_some_and(|m| m.triangles.len() > triangle_budget().saturating_sub(retained))
            {
                task.errors.push("resident mesh budget exceeded".into());
                task.evidence = Some(trial.evidence);
                stable = false;
                continue;
            }
            if choose {
                resident = retained + trial.mesh.as_ref().unwrap().triangles.len();
                task.partial = !complete;
                task.recovered = complete && previous.is_none();
                task.improved = complete && previous.is_some();
                task.candidate.best = trial.mesh;
            }
            task.evidence = Some(trial.evidence);
        }
    }
    Ok(stable)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn trial(complete: bool, error: f64) -> Trial {
        let face = |face, triangles| MeshFace {
            face,
            surface: "cone".into(),
            orientation: 0,
            wires: 1,
            uv: true,
            triangles,
            degenerate: 0,
            fallback_corners: 0,
            estimated_mm: Some(error),
        };
        let mut faces = vec![face(1, 1)];
        if !complete {
            faces.push(face(2, 0));
        }
        Trial::new(
            RecoveryMesh {
                edge_samples: 0,
                periodic_bands: 0,
                flags: 0,
                faces,
                sample: Some(MeshSample {
                    triangles: vec![[[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]]],
                    normals: vec![[[0., 0., 1.]; 3]],
                    fallback_corners: 0,
                    estimated_mm: Some(error),
                }),
            },
            1,
        )
    }
    #[test]
    fn failed_pass_is_neither_retried_nor_a_cacheable_geometric_fact() {
        let mut calls = 0;
        let outcome = attempt(100, |_, pass| {
            calls += 1;
            assert_eq!(pass, calls);
            Err("injected error".into())
        });
        assert_eq!(calls, 2);
        assert!(outcome.trial.is_none());
        assert_eq!(outcome.errors.len(), 2);
    }
    #[test]
    fn incomplete_candidates_never_win_by_hiding_difficult_faces() {
        let missing = trial(false, 0.0001);
        let coarse = trial(true, 0.08);
        assert!(coarse.better(&missing));
        assert!(!missing.better(&coarse));
        assert!(trial(true, 0.02).better(&coarse));
        let bytes = missing.encode().unwrap();
        let restored = Trial::decode(&bytes, 1).unwrap();
        assert!(!restored.complete());
        assert_eq!(restored.evidence.missing[0].face, 2);
        assert!(Trial::decode(&bytes[..bytes.len() - 1], 1).is_none());
        assert!(Trial::decode(&bytes, 0).is_none());
    }
}
