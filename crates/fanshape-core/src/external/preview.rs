//! Reference-only display. No validation receipt, mutation or repair can be
//! obtained via this route. Failures belong to occurrences, not to the scene.
mod recovery;
use super::*;
use crate::{
    mesh::{Candidate, MeshQuality, MeshTarget, PlacedMesh, triangle_budget},
    performance,
    session::CadPreview,
};
use fanshape_kernel::{MeshSample, StyledShape, geometry::Frame};
use std::{collections::BTreeSet, rc::Rc};

// Explicit little-endian coordinates and corner normals; do not serialize Rust
// layout, and do not quantize positions for display caching.
fn encode(m: &MeshSample, attempts: usize) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(24 + m.triangles.len() * 108);
    bytes.extend((attempts as u64).to_le_bytes());
    bytes.extend((m.fallback_corners as u64).to_le_bytes());
    bytes.extend(m.estimated_mm.unwrap_or(-1.).to_le_bytes());
    for (t, n) in m.triangles.iter().zip(&m.normals) {
        for v in t.iter().flatten() {
            bytes.extend(v.to_le_bytes());
        }
        for v in n.iter().flatten() {
            bytes.extend(v.to_le_bytes());
        }
    }
    bytes
}
fn decode(bytes: &[u8], limit: usize) -> Option<(MeshSample, usize)> {
    let (header, rows) = bytes.split_at_checked(24)?;
    let [a, f, e] = header.as_chunks::<8>().0 else {
        return None;
    };
    let attempts = u64::from_le_bytes(*a) as usize;
    let fallbacks = u64::from_le_bytes(*f) as usize;
    let error = f64::from_le_bytes(*e);
    let (rows, extra) = rows.as_chunks::<108>();
    if rows.is_empty()
        || !extra.is_empty()
        || rows.len() > limit
        || fallbacks > 3 * rows.len()
        || !(1..=3).contains(&attempts)
        || !(error == -1. || (error.is_finite() && error >= 0.))
    {
        return None;
    }
    let mut triangles = Vec::with_capacity(rows.len());
    let mut normals = Vec::with_capacity(rows.len());
    for row in rows {
        let xyz = row[..72].as_chunks::<8>().0;
        let ns = row[72..].as_chunks::<4>().0;
        let t =
            std::array::from_fn(|i| std::array::from_fn(|j| f64::from_le_bytes(xyz[3 * i + j])));
        let n = std::array::from_fn(|i| std::array::from_fn(|j| f32::from_le_bytes(ns[3 * i + j])));
        if t.iter().flatten().any(|x| !x.is_finite())
            || n.iter().any(|v: &[f32; 3]| {
                (v.iter().map(|x| x * x).sum::<f32>() - 1.).abs() > 1e-5
                    || v.iter().any(|x| !x.is_finite())
            })
        {
            return None;
        }
        triangles.push(t);
        normals.push(n);
    }
    Some((
        MeshSample {
            triangles,
            normals,
            estimated_mm: (error >= 0.).then_some(error),
            fallback_corners: fallbacks,
        },
        attempts,
    ))
}
struct Instance {
    name: String,
    id: u32,
    index: u32,
    path: Vec<u32>,
    pose: Frame,
}
#[derive(Default)]
struct Pending {
    candidate: Candidate,
    failure: Option<Error>,
    prefetched: Option<recovery::Outcome>,
    errors: Vec<String>,
    evidence: Option<recovery::Evidence>,
    rejected: Option<recovery::Evidence>,
    ordinary: Option<recovery::Evidence>,
    partial: bool,
    recovered: bool,
    improved: bool,
}

/// Only definition-local geometry can share blocks between direct display
/// and a verified design. A world-space single asset is not interchangeable.
#[derive(Clone)]
pub(crate) struct DisplayBlocks {
    store: cache::Cache,
    id: u32,
}
impl DisplayBlocks {
    pub fn new(digest: &str, ext: &str, id: u32) -> Option<Self> {
        let store = cache::Cache::new(digest, ext);
        store.enabled().then_some(Self { store, id })
    }
    /// A native or nested definition already passed the strict build gate.
    /// Hash its actual local B-Rep (including topology, trim and orientation),
    /// not its name, world pose, feature count or bounding box. This also
    /// captures changes in downstream geometry driven by external inputs.
    pub fn for_shape<K: Kernel>(k: &K, shape: &K::Shape) -> Result<Option<Self>> {
        if performance::cache().is_none() {
            return Ok(None);
        }
        let _t = performance::span("definition_digest_ms");
        let tmp = tempfile::NamedTempFile::new()
            .map_err(asset_error)?
            .into_temp_path();
        k.write_binary(shape, &tmp).map_err(asset_error)?;
        let (hash, _) = snapshot(
            &tmp,
            None,
            fanshape_lang::ResourceBudget::current().file_bytes(),
            None,
        )?;
        Ok(Self::new(&hash, "local", 1))
    }
    pub fn has(&self, level: usize) -> bool {
        self.store
            .payload_bytes(&format!("mesh-{}-{level}", self.id))
            .is_some()
    }
    pub fn load(&self, level: usize, limit: usize) -> Option<MeshSample> {
        cached(&self.store, self.id, level, 24 + limit * 108)?.ok()
    }
    pub fn publish(&self, level: usize, mesh: &MeshSample) -> Result<()> {
        if mesh.normals.len() == mesh.triangles.len() {
            let _lock = self.store.mesh_lock()?;
            self.store.store(
                &format!("mesh-{}-{level}", self.id),
                &encode(mesh, level + 1),
            )?;
        }
        Ok(())
    }
}

type Sample = fanshape_kernel::Result<MeshSample>;
struct Prefetch {
    result: Sample,
    from_cache: bool,
}
fn cached(store: &cache::Cache, id: u32, level: usize, max_bytes: usize) -> Option<Sample> {
    let data = store.load(&format!("mesh-{id}-{level}"), max_bytes)?;
    // Do not persist or reuse OOM, timeout, bridge, or other transient failures.
    if data == b"unmeshed" {
        performance::add("unmeshed_hits", 1.);
        return Some(Err("unmeshed face (mesh_sample)".into()));
    }
    let (mesh, attempts) = decode(&data, max_bytes / 108)?;
    if attempts != level + 1 {
        return None;
    }
    performance::add("mesh_hits", 1.);
    Some(Ok(mesh))
}

// A fast display never publishes into the fine cache or vice versa. Both
// modes can still read the exact same validated index and B-Rep definitions.
struct DisplayPolicy {
    target: MeshTarget,
    store: cache::Cache,
}
// A dynamic cold queue avoids barriers between large and small definitions,
// including the very expensive case of a face failing all three passes. Each
// worker uses a private meshing copy from the frozen live catalog, or its own
// reader of a checksummed binary definition. The caller still applies the
// original Candidate selection, failure order and scene-wide budget below.
fn warm_missing<K: Kernel>(
    k: &K,
    catalog: &Catalog<K::Shape>,
    work: &mut BTreeMap<u32, Pending>,
    policy: &DisplayPolicy,
    first_pass: &mut BTreeMap<u32, MeshSample>,
) -> Result<()> {
    let store = &policy.store;
    let budget = fanshape_lang::ResourceBudget::current();
    let jobs = performance::jobs().min(recovery::lanes(budget));
    if jobs < 2 || !store.enabled() || work.len() < jobs * 2 {
        return Ok(());
    }
    let Some(create) = k.mesh_worker() else {
        return Ok(());
    };
    let reservation = budget.bytes() / 2 / jobs;
    let limit = reservation / 640;
    let mut ids = work
        .keys()
        .filter_map(|&id| {
            if store.payload_bytes(&format!("mesh-{id}-0")).is_some() {
                return None;
            }
            let bytes = catalog.store.payload_bytes(&format!("shape-{id}"))?;
            (bytes <= reservation / 8).then_some((bytes, id))
        })
        .collect::<Vec<_>>();
    if ids.len() < jobs * 2 {
        return Ok(());
    }
    let live = catalog.live.as_ref().and_then(|file| k.catalog_view(file));
    let exact = &catalog.store;
    let _clock = performance::span("mesh_queue_ms");
    // Approximate cost for scheduling only; never a test of shape identity.
    ids.sort_unstable();
    let queue = std::sync::Mutex::new(ids);
    // Transfer ownership of already decoded first passes directly to the
    // consumer. This is a subset of the existing resident mesh allowance,
    // not another triangle budget. Never hold it while performing OCCT/I/O.
    let handoff = std::sync::Mutex::new((budget.bytes() / 8, first_pass, work));
    std::thread::scope(|scope| {
        let handles = (0..jobs)
            .map(|_| {
                scope.spawn(|| {
                    budget.scoped(|| -> Result<_> {
                        performance::enter_batch_worker();
                        let worker = create().map_err(asset_error)?;
                        loop {
                            let Some((_, id)) = queue.lock().unwrap().pop() else {
                                break;
                            };
                            let shape = if live.is_none() {
                                let Some(s) = exact.restore(&worker, id, reservation / 8) else {
                                    continue;
                                };
                                Some(s)
                            } else {
                                None
                            };
                            let mut exhausted = false;
                            let mut ordinary: Option<(usize, f64)> = None;
                            let mut hint = 0;
                            for level in 0..policy.target.pass_count() {
                                let key = format!("mesh-{id}-{level}");
                                let settings = policy.target.pass(level, limit);
                                let sample = cached(store, id, level, 24 + limit * 108);
                                let hit = sample.is_some();
                                let result = sample.unwrap_or_else(|| match &live {
                                    Some(view) if matches!(policy.target, MeshTarget::Png) => {
                                        view.sample_ordered(id, settings, &mut hint)
                                    }
                                    Some(view) => view.sample(id, settings),
                                    None => worker.mesh_sample(shape.as_ref().unwrap(), settings),
                                });
                                match result {
                                    Ok(m) if m.normals.len() == m.triangles.len() => {
                                        if !hit {
                                            store.store(&key, &encode(&m, level + 1))?;
                                        }
                                        if let Some(d) = m.estimated_mm
                                            && ordinary.is_none_or(|(_, e)| d < e)
                                        {
                                            ordinary = Some((level, d));
                                        }
                                        let met = policy.target.accepts(&m);
                                        if level == 0 {
                                            let bytes = m.triangles.capacity() * 72
                                                + m.normals.capacity() * 36;
                                            let mut state = handoff.lock().unwrap();
                                            if bytes <= state.0 {
                                                state.0 -= bytes;
                                                state.1.insert(id, m);
                                                performance::add(
                                                    "mesh_handoff_bytes",
                                                    bytes as f64,
                                                );
                                            }
                                        }
                                        if met {
                                            break;
                                        }
                                    }
                                    Err(e) if e.message == "unmeshed face (mesh_sample)" => {
                                        if !hit {
                                            store.store(&key, b"unmeshed")?;
                                        }
                                    }
                                    // Oversized work, corruption and transient failures
                                    // fall back to the regular path with its full budget.
                                    _ => break,
                                }
                                exhausted = level == 2;
                            }
                            if exhausted
                                && let Some(view) = &live
                                && let Some(mut outcome) =
                                    recovery::warm(view.as_ref(), store, id, ordinary)?
                            {
                                let mut state = handoff.lock().unwrap();
                                let bytes =
                                    outcome.trial.as_ref().map_or(0, recovery::Trial::bytes);
                                if bytes <= state.0 {
                                    state.0 -= bytes;
                                } else {
                                    outcome.trial = None;
                                    outcome.errors.push("mesh handoff budget exceeded".into());
                                }
                                state.2.get_mut(&id).unwrap().prefetched = Some(outcome);
                            }
                        }
                        Ok(performance::take())
                    })
                })
            })
            .collect::<Vec<_>>();
        for h in handles {
            for (key, value) in h.join().unwrap()? {
                let name = if key == "mesh_ms" {
                    "mesh_task_ms"
                } else {
                    &key
                };
                performance::add(name, value);
            }
        }
        Ok(())
    })
}

// A reservation covers both encoded/decoded cache blocks and native scratch.
// Read-only workers never touch kernel handles, and results are consumed only
// on the owner thread in the serial candidate/budget/diagnostic order.
fn prefetch<K: Kernel>(
    k: &K,
    cat: &mut Catalog<K::Shape>,
    policy: &DisplayPolicy,
    ids: &[u32],
    level: usize,
    mut capacity: usize,
    out: &mut BTreeMap<(u32, usize), Prefetch>,
) {
    if ids.len() < 2 || capacity == 0 {
        return;
    }
    let store = &policy.store;
    let mut requests = Vec::new();
    let mut misses = Vec::new();
    for &id in ids {
        if let Some(bytes) = store.payload_bytes(&format!("mesh-{id}-{level}")) {
            let slots = bytes.div_ceil(108);
            if slots <= capacity {
                capacity -= slots;
                requests.push((id, bytes));
            }
        } else {
            misses.push(id);
        }
    }
    if !requests.is_empty() {
        let _time = performance::span("mesh_restore_ms");
        requests.sort_unstable_by_key(|(_, size)| std::cmp::Reverse(*size));
        let jobs = performance::jobs().min(requests.len()).min(12);
        let tasks = std::sync::Mutex::new(requests.into_iter());
        std::thread::scope(|scope| {
            let handles = (0..jobs)
                .map(|_| {
                    scope.spawn(|| {
                        let mut results = Vec::new();
                        loop {
                            let Some((id, bytes)) = tasks.lock().unwrap().next() else {
                                break;
                            };
                            if let Some(result) = cached(store, id, level, bytes) {
                                results.push((
                                    (id, level),
                                    Prefetch {
                                        result,
                                        from_cache: true,
                                    },
                                ));
                            }
                        }
                        (results, performance::take())
                    })
                })
                .collect::<Vec<_>>();
            for h in handles {
                let (results, metrics) = h.join().unwrap();
                out.extend(results);
                for (key, n) in metrics {
                    performance::add(&key, n);
                }
            }
        });
    }
    if misses.len() < 2 || capacity < misses.len() {
        return;
    }
    let shapes = misses
        .into_iter()
        .filter_map(|id| cat.local(k, id).ok().map(|s| (id, s)))
        .collect::<Vec<_>>();
    if shapes.len() < 2 {
        return;
    }
    let refs = shapes.iter().map(|(_, s)| s).collect::<Vec<_>>();
    let opts = policy.target.pass(level, capacity / refs.len());
    let results = k.mesh_many(&refs, opts);
    for ((id, _), result) in shapes.into_iter().zip(results) {
        if matches!(&result, Err(e) if e.kind==fanshape_kernel::KernelErrorKind::Budget) {
            // A skewed group can be too large. Retry that item with the full
            // serial limit rather than changing its refinement policy.
            performance::add("mesh_reservation_retries", 1.);
        } else {
            out.insert(
                (id, level),
                Prefetch {
                    result,
                    from_cache: false,
                },
            );
        }
    }
}

pub(crate) fn preview<K: Kernel>(k: &K, args: CadPreview) -> Result<Json> {
    let mut preview = args.preview.unwrap_or_default();
    preview.validate(&args.view)?;
    let budget = fanshape_lang::ResourceBudget::current();
    let side = if args.view == "quad" && !preview.custom_camera() {
        args.size.div_ceil(2)
    } else {
        args.size
    };
    budget.check(
        "preview",
        "sample buffers",
        side * side * 4 * 22,
        budget.bytes() / 2,
    )?;
    let (src, format) = open(&args.file, args.sha256.as_deref(), budget.file_bytes())?;
    if args.node.len() > 33
        || args.node.contains(&0)
        || (!args.node.is_empty() && !matches!(format, Format::Step))
    {
        return Err(invalid("expected a STEP product path from tree"));
    }
    let store = cache::Cache::new(&src.digest, src.ext)
        .node(&args.node)
        .partitioned(parallel::readers(&src, &args.node));
    let policy = if args.quick {
        DisplayPolicy {
            target: MeshTarget::Quick,
            store: store.quick(),
        }
    } else {
        DisplayPolicy {
            target: MeshTarget::Png,
            store,
        }
    };
    let store = &policy.store;
    let camera_key = format!(
        "raster-v9-{:x}",
        Sha256::digest(
            serde_json::to_vec(&(
                &args.view,
                args.size,
                args.show_partial,
                &preview,
                &args.selection,
                budget.memory_mb,
                performance::jobs() == 1
            ))
            .map_err(asset_error)?
        )
    );
    // Final pixels are a separate display-only layer. They never answer
    // inspection queries; a changed camera still shares the local meshes.
    if !args.redraw
        && let Some(data) = store.load(&camera_key, budget.bytes() / 4)
        && let Some((len, data)) = data.split_first_chunk::<8>()
        && let Some((receipt, png)) = data.split_at_checked(u64::from_le_bytes(*len) as usize)
        && png.starts_with(b"\x89PNG\r\n\x1a\n")
        && let Ok(report) = serde_json::from_slice::<Json>(receipt)
        && report["verified"] == false
        && report["asset"]["sha256"] == src.digest
        && (report["meshed"].as_u64().is_some_and(|n| n > 0)
            || args.show_partial && report["partial"].as_u64().is_some_and(|n| n > 0))
    {
        performance::add("raster_hits", 1.);
        std::fs::write(&args.out, png).map_err(asset_error)?;
        return Ok(report);
    }
    let mut cat = Catalog::browse(k, &src, format, &args.node)?;
    let total = cat.file.members;
    budget.check(
        "preview",
        "occurrence table",
        total as usize * 1024,
        budget.bytes() / 8,
    )?;
    let selected = args.selection.iter().collect::<BTreeSet<_>>();
    let names = (1..=total)
        .map(|i| format!("member_{i}"))
        .collect::<Vec<_>>();
    let mut visible = names
        .iter()
        .enumerate()
        .filter(|(_, name)| selected.is_empty() || selected.contains(name))
        .map(|(i, name)| StyledShape {
            name,
            shape: &names[i],
            rgb: fanshape_render::color(i),
        })
        .collect::<Vec<_>>();
    if !selected.is_empty() && visible.len() != selected.len() {
        return Err(invalid("unknown selection; use member_N from reference"));
    }
    let selection_warnings = preview.select(&mut visible, None, |name| {
        let i = name.strip_prefix("member_")?.parse::<usize>().ok()?;
        let id = cat.file.entries.get(i - 1)?.definition;
        (id != 0).then(|| format!("definition_{id}"))
    })?;
    let mut instances = Vec::new();
    let mut work = BTreeMap::<u32, Pending>::new();
    let mut failures = Vec::new();
    for obj in &visible {
        let i = obj.name[7..].parse::<u32>().unwrap();
        let entry = match cat.entry(k, i) {
            Ok(m) => m,
            Err(e) => {
                failures.push(json!({"member":i,"error":e}));
                continue;
            }
        };
        if preview.capping(obj.name) && entry.kind != "solid" {
            return Err(invalid(format!(
                "clip.cap requires a solid display mesh: {}",
                obj.name
            )));
        }
        if !entry.within_budget || !matches!(entry.kind.as_str(), "solid" | "shell" | "face") {
            let reason = if !entry.within_budget {
                "topology budget exceeded"
            } else {
                "no renderable surface"
            };
            failures.push(json!({"member":i,"path":entry.path,"kind":entry.kind,"error":reason}));
            continue;
        }
        let id = entry.key(i);
        let pose = entry.pose()?;
        instances.push(Instance {
            name: obj.name.to_owned(),
            id,
            index: i,
            path: entry.path,
            pose,
        });
        work.entry(id).or_default();
    }
    // Serialize competing producers for this source after the metadata lock
    // has been released. Shape recovery takes only the separate index lock.
    let _mesh_lock = store.mesh_lock()?;
    let timer = performance::span("mesh_pipeline_ms");
    let mut first_pass = BTreeMap::new();
    warm_missing(k, &cat, &mut work, &policy, &mut first_pass)?;
    let mut quality = MeshQuality::new(policy.target.pass(0, 1).deflection);
    quality.warnings.extend(selection_warnings);
    let mut resident = 0;
    let jobs = performance::jobs();
    for pass in 0..policy.target.pass_count().min(2) {
        let ids = work
            .iter()
            .filter(|(_, t)| t.failure.is_none() && t.candidate.needs_sample(policy.target))
            .map(|(&id, _)| id)
            .collect::<Vec<_>>();
        let width = if pass == 0 {
            (jobs * 4).min(128)
        } else {
            jobs.min(24)
        };
        for group in ids.chunks(width) {
            let mut initial = BTreeMap::new();
            if jobs > 1 && group.len() > 1 {
                let cap = crate::mesh::batch_limit(triangle_budget().saturating_sub(resident), 1);
                if pass == 0 {
                    let missing = group
                        .iter()
                        .copied()
                        .filter(|id| !first_pass.contains_key(id))
                        .collect::<Vec<_>>();
                    prefetch(k, &mut cat, &policy, &missing, 0, cap, &mut initial);
                } else {
                    let second = group
                        .iter()
                        .copied()
                        .filter(|id| work[id].candidate.attempts == 1)
                        .collect::<Vec<_>>();
                    prefetch(k, &mut cat, &policy, &second, 1, cap, &mut initial);
                    // Prefetch a third candidate only where the second was
                    // actually required and didn't meet the unchanged target.
                    let used: usize = initial
                        .values()
                        .filter_map(|p| p.result.as_ref().ok())
                        .map(|m| m.triangles.len())
                        .sum();
                    let third = group
                        .iter()
                        .copied()
                        .filter(|id| {
                            work[id].candidate.attempts == 2
                                || initial.get(&(*id, 1)).is_some_and(|r| {
                                    !r.result.as_ref().is_ok_and(|m| policy.target.accepts(m))
                                })
                        })
                        .collect::<Vec<_>>();
                    prefetch(
                        k,
                        &mut cat,
                        &policy,
                        &third,
                        2,
                        cap.saturating_sub(used),
                        &mut initial,
                    );
                }
            }
            for &id in group {
                let task = work.get_mut(&id).unwrap();
                if task.failure.is_some() {
                    continue;
                }
                resident -= task
                    .candidate
                    .best
                    .as_ref()
                    .map_or(0, |m| m.triangles.len());
                let limit = triangle_budget().saturating_sub(resident);
                if limit == 0 {
                    return Err(Error::new("E_BUDGET", "resident mesh budget exceeded"));
                }
                let mut storage_error = None;
                let mut shape = None;
                let mut level = task.candidate.attempts;
                let result = task.candidate.advance(
                    &format!("member_{id}"),
                    limit,
                    policy.target,
                    &mut quality,
                    |settings| {
                        let current = level;
                        let key = format!("mesh-{id}-{current}");
                        level += 1;
                        if current == 0
                            && let Some(m) = first_pass.remove(&id)
                        {
                            return Ok(m);
                        }
                        let result = if let Some(item) = initial.remove(&(id, current)) {
                            if item.from_cache {
                                return item.result;
                            }
                            item.result
                        } else {
                            if let Some(sample) = cached(store, id, current, 24 + limit * 108) {
                                return sample;
                            }
                            if shape.is_none() {
                                shape = Some(cat.local(k, id).map_err(|e| {
                                    storage_error = Some(e);
                                    fanshape_kernel::KernelError::from("definition recovery failed")
                                })?);
                            }
                            k.mesh_sample(shape.as_ref().unwrap(), settings)
                        };
                        if result
                            .as_ref()
                            .is_err_and(|e| e.message == "unmeshed face (mesh_sample)")
                            && let Err(e) = store.store(&key, b"unmeshed")
                        {
                            storage_error = Some(e);
                        }
                        let mesh = result?;
                        if store.enabled()
                            && mesh.normals.len() == mesh.triangles.len()
                            && let Err(e) = store.store(&key, &encode(&mesh, level))
                        {
                            storage_error = Some(e);
                        }
                        Ok(mesh)
                    },
                );
                // A full disk or failed recovery is not a missing face. Do not
                // publish a partial image or cache a geometric failure for it.
                if let Some(e) = storage_error {
                    return Err(e);
                }
                if let Err(e) = result {
                    if e.code == "E_BUDGET" {
                        return Err(e);
                    }
                    task.failure = Some(e);
                    continue;
                }
                resident += task.candidate.best.as_ref().unwrap().triangles.len();
            }
        }
    }
    let stable =
        args.quick || recovery::recover(k, &mut cat, &mut work, resident, args.show_partial)?;
    drop(timer);
    drop(_mesh_lock);
    let mut ready = BTreeMap::new();
    let mut diagnostics = Vec::new();
    let mut recovery_attempts = 0;
    for (&id, task) in &mut work {
        if task.evidence.is_some() || !task.errors.is_empty() {
            // If both passes threw there is deliberately no face evidence.
            let recovery = task.rejected.as_ref().or(task.evidence.as_ref());
            recovery_attempts += recovery.map_or(2, |e| e.attempts);
            let selected = task.improved || task.partial || task.recovered;
            let chosen = if selected {
                task.evidence.as_ref()
            } else {
                task.ordinary.as_ref()
            };
            let source = if task.candidate.best.is_none() {
                "none"
            } else if selected && task.rejected.is_some() {
                "ordinary_local"
            } else if selected {
                "recovery"
            } else {
                "ordinary"
            };
            let mut row = json!({"definition":id,"selected":selected && task.rejected.is_none(),"recovery":recovery,
               "final_mesh":{"source":source,"estimated_mm":task.candidate.best.as_ref().and_then(|m|m.estimated_mm),"evidence":chosen}});
            if !task.errors.is_empty() {
                row["errors"] = json!(task.errors);
            }
            diagnostics.push(row);
        }
        if let Some(mesh) = task.candidate.best.take() {
            ready.insert(id, Rc::new(mesh));
        }
    }
    let mut meshes = Vec::new();
    let mut labels = Vec::new();
    let mut partial = 0;
    let mut recovered = 0;
    let mut improved = 0;
    let mut unmet = Vec::new();
    for inst in &instances {
        let task = &work[&inst.id];
        let mesh = ready.get(&inst.id);
        if mesh.is_none() || task.partial {
            failures.push(json!({"member":inst.index,"definition":inst.id,"path":inst.path,"error":task.failure,"partial":task.partial,"missing_faces":task.evidence.as_ref().map(|e|e.missing.len())}));
        }
        let Some(mesh) = mesh else {
            continue;
        };
        if task.partial {
            if preview.capping(&inst.name) {
                return Err(invalid(format!(
                    "clip.cap cannot seal partial mesh {}",
                    inst.name
                )));
            }
            partial += 1;
            preview.mark_incomplete(&inst.name);
        } else {
            recovered += usize::from(task.recovered);
            improved += usize::from(task.improved);
            if !policy.target.accepts(mesh) {
                unmet.push(inst.index);
            }
        }
        quality.record(&inst.name, mesh, task.candidate.attempts);
        let center = if preview.exploded() {
            let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
            for p in mesh.triangles.iter().flatten() {
                for i in 0..3 {
                    lo[i] = lo[i].min(p[i]);
                    hi[i] = hi[i].max(p[i]);
                }
            }
            inst.pose
                .transform(std::array::from_fn(|i| (lo[i] + hi[i]) * 0.5))
        } else {
            inst.pose.origin()
        };
        labels.push((
            inst.name.as_str(),
            fanshape_render::color(inst.index as usize - 1),
            center,
        ));
        meshes.push(PlacedMesh {
            local: mesh.clone(),
            pose: inst.pose,
        });
    }
    quality.unique_meshes = ready.len();
    if meshes.is_empty() {
        return Err(Error::new(
            "E_EXPORT",
            format!(
                "no drawable occurrences: {}",
                json!({"failures":failures,"mesh_diagnostics":diagnostics})
            ),
        ));
    }
    preview.displace(&labels, &mut meshes);
    preview.draw(&args.out, &labels, &meshes, &args.view, args.size)?;
    let complete = failures.is_empty() && cat.file.roots == cat.file.transferred;
    quality.met_target &= complete;
    let mut quality = json!(quality);
    quality["recovery_attempts"] = json!(recovery_attempts);
    quality["unmet_members"] = json!(unmet);
    let report = json!({"mode":"preview","source_path":args.node,"verified":false,"complete":complete,"total":total,"selected":visible.len(),
        "meshed":meshes.len()-partial,"partial":partial,"undrawable":visible.len()-meshes.len(),"recovered":recovered,"improved":improved,
        "unverified":visible.len(),"failures":failures,"mesh_diagnostics":diagnostics,"quality":quality,
        "asset":{"sha256":cat.digest,"bytes":cat.bytes,"roots":cat.file.roots,"transferred":cat.file.transferred}});
    if !args.redraw
        && stable
        && store.enabled()
        && failures.iter().all(|f| {
            f["error"].is_string()
                || f["error"]["reason"].as_str().is_some_and(|r| {
                    r.starts_with("unmeshed face") || r.starts_with("degenerate mesh face")
                })
        })
    {
        let receipt = serde_json::to_vec(&report).map_err(asset_error)?;
        let mut bytes = (receipt.len() as u64).to_le_bytes().to_vec();
        bytes.extend(receipt);
        File::open(&args.out)
            .and_then(|mut f| f.read_to_end(&mut bytes))
            .map_err(asset_error)?;
        store.store(&camera_key, &bytes)?;
    }
    Ok(report)
}
