//! Snapshot-scoped definition identities. A zero native ID means not safely
//! factorable (e.g. a reflected placement); keep that entire occurrence intact.
use super::*;
use crate::performance;
use fanshape_kernel::{Isometry, geometry::Frame};
use serde::Deserialize;

#[derive(Serialize, Deserialize)]
pub(crate) struct Index {
    pub members: u32,
    pub roots: u32,
    pub transferred: u32,
    pub entries: Vec<Entry>,
}
#[derive(Serialize, Deserialize, Clone)]
pub(crate) struct Entry {
    pub definition: u32,
    pub kind: String,
    pub location: Isometry,
    pub path: Vec<u32>,
    pub name: Option<String>,
    pub within_budget: bool,
}
impl Entry {
    pub fn key(&self, i: u32) -> u32 {
        if self.definition == 0 {
            i
        } else {
            self.definition
        }
    }
    pub fn pose(&self) -> Result<Frame> {
        pose(self.definition, self.location)
    }
}
pub(super) fn pose(definition: u32, m: Isometry) -> Result<Frame> {
    if definition == 0 {
        return Ok(crate::assets::identity());
    }
    let col = |j: usize| m.map(|row| row[j]);
    let f = Frame::new(col(3), col(0), col(1))
        .ok_or_else(|| asset_error("invalid occurrence transform"))?;
    for (a, b) in [f.u(), f.v(), f.normal()]
        .into_iter()
        .zip([col(0), col(1), col(2)])
    {
        if a.into_iter()
            .zip(b)
            .any(|(x, y)| !y.is_finite() || (x - y).abs() > 1e-12)
        {
            return Err(asset_error("non-rigid occurrence transform"));
        }
    }
    Ok(f)
}
fn convert<K: Kernel>(
    k: &K,
    path: &Path,
    format: Format,
    node: &[u32],
    readers: u32,
    digest: &str,
) -> Result<ReferenceFile<K::Shape>> {
    let _t = performance::span("conversion_ms");
    performance::add("conversions", 1.);
    if !node.is_empty() {
        return k.read_node(path, node).map_err(asset_error);
    }
    if readers > 1 {
        match parallel::read(k, path, readers, &cache::Cache::new(digest, "step")) {
            Ok(file) => return Ok(file),
            Err(_err) => {
                performance::add("step_serial_fallbacks", 1.);
                performance::add("conversions", 1.);
            }
        }
    }
    k.read_reference(path, format).map_err(asset_error)
}
/// The legacy `inspect --member` index is a deduplicated solid map. It is
/// not interchangeable with a reference occurrence ordinal. Preserve the
/// aggregate (including stray shells) and run the original gate on every read.
pub(super) fn strict_shape<K: Kernel>(k: &K, src: &Snapshot, format: Format) -> Result<K::Shape> {
    let store = cache::Cache::new(&src.digest, src.ext);
    let read = || {
        let data = store.load(
            "strict",
            fanshape_lang::ResourceBudget::current().bytes() / 4,
        )?;
        let mut tmp = tempfile::NamedTempFile::new().ok()?;
        tmp.write_all(&data).ok()?;
        let shape = k.read_binary(&tmp.into_temp_path()).ok()?;
        performance::add("aggregate_restores", 1.);
        Some(shape)
    };
    if let Some(shape) = read() {
        return Ok(shape);
    }
    let _lock = store.lock()?;
    if let Some(shape) = read() {
        return Ok(shape);
    }
    let shape = {
        let _timer = performance::span("conversion_ms");
        performance::add("conversions", 1.);
        k.read(&src.copy, format).map_err(asset_error)?
    };
    if store.enabled() {
        let tmp = tempfile::NamedTempFile::new()
            .map_err(asset_error)?
            .into_temp_path();
        k.write_binary(&shape, &tmp).map_err(asset_error)?;
        let len = std::fs::metadata(&tmp).map_err(asset_error)?.len();
        if len <= fanshape_lang::ResourceBudget::current().file_bytes() {
            store.store("strict", &std::fs::read(tmp).map_err(asset_error)?)?;
        }
    }
    Ok(shape)
}
fn kind(name: &str) -> Result<&'static str> {
    [
        "compound",
        "compsolid",
        "solid",
        "shell",
        "face",
        "wire",
        "edge",
        "vertex",
        "shape",
    ]
    .into_iter()
    .find(|s| *s == name)
    .ok_or_else(|| asset_error("invalid member type"))
}
// Keep the index lock through the last definition and publish the index last.
// Each worker owns the temporary file and OCCT serializer for its entire job.
fn publish_definitions(
    view: &dyn fanshape_kernel::CatalogView,
    store: &cache::Cache,
    ids: &[u32],
    jobs: usize,
) -> Result<()> {
    let budget = fanshape_lang::ResourceBudget::current();
    // OCCT opens the path itself. Avoid creating and immediately reopening
    // hundreds of shared %TEMP% files on Windows. TempDir lives past every
    // scoped writer; only the cache layer publishes the checksummed blocks.
    let scratch = tempfile::tempdir().map_err(asset_error)?;
    let queue = std::sync::Mutex::new(ids.iter());
    std::thread::scope(|scope| {
        let threads = (0..jobs.min(ids.len()))
            .map(|lane| {
                let tmp = scratch.path().join(format!("writer-{lane}.bin"));
                let queue = &queue;
                scope.spawn(move || -> Result<_> {
                    loop {
                        let Some(&id) = queue.lock().unwrap().next() else {
                            break;
                        };
                        view.write_binary(id, &tmp).map_err(asset_error)?;
                        store.store_file(
                            &format!("shape-{id}"),
                            &tmp,
                            budget.bytes() / 4 / jobs,
                        )?;
                        performance::add("definitions_written", 1.);
                    }
                    Ok(performance::take())
                })
            })
            .collect::<Vec<_>>();
        for thread in threads {
            for (key, value) in thread.join().unwrap()? {
                performance::add(&key, value);
            }
        }
        Ok(())
    })
}
impl<S: Clone> Catalog<S> {
    pub(super) fn browse<K: Kernel<Shape = S>>(
        k: &K,
        src: &Snapshot,
        format: Format,
        node: &[u32],
    ) -> Result<Self> {
        Self::load(
            k,
            &src.copy,
            src.digest.clone(),
            src.bytes,
            src.ext,
            format,
            (node, parallel::readers(src, node)),
        )
    }
    pub(super) fn load<K: Kernel<Shape = S>>(
        k: &K,
        path: &Path,
        digest: String,
        bytes: u64,
        ext: &'static str,
        format: Format,
        (node, readers): (&[u32], u32),
    ) -> Result<Self> {
        if !node.is_empty()
            && (!matches!(format, Format::Step) || node.len() > 33 || node.contains(&0))
        {
            return Err(invalid("node requires STEP and a source path from tree"));
        }
        let store = cache::Cache::new(&digest, ext)
            .node(node)
            .partitioned(readers);
        let load = || {
            store.json::<Index>("index").filter(|f| {
                f.entries.len() == f.members as usize
                    && f.transferred <= f.roots
                    && f.entries.iter().enumerate().all(|(i, e)| {
                        e.definition as usize <= i + 1
                            && e.path.len() <= 32
                            && kind(&e.kind).is_ok()
                            && e.pose().is_ok()
                    })
            })
        };
        let mut file = load();
        let _lock = if file.is_none() && store.enabled() {
            let lock = store.lock()?;
            file = load();
            lock
        } else {
            None
        };
        let (file, live) = if let Some(index) = file {
            (index, None)
        } else {
            let file = convert(k, path, format, node, readers, &digest)?;
            let mut index = Index {
                members: file.members,
                roots: file.roots,
                transferred: file.transferred,
                entries: Vec::new(),
            };
            if store.enabled() {
                let _timer = performance::span("index_build_ms");
                let budget = fanshape_lang::ResourceBudget::current();
                budget.check(
                    "cache",
                    "occurrence index",
                    file.members as usize * 1024,
                    budget.bytes() / 4,
                )?;
                let jobs = performance::jobs().min(budget.bytes() / (256 << 20));
                let view = if jobs > 1 && file.members >= 16 {
                    k.catalog_view(&file)
                } else {
                    None
                };
                let mut ids = Vec::new();
                for i in 1..=file.members {
                    let item = k.local_member(&file, i).map_err(asset_error)?;
                    if (item.definition == i || item.definition == 0) && item.within_budget {
                        if view.is_some() {
                            ids.push(i);
                        } else {
                            let tmp = tempfile::NamedTempFile::new()
                                .map_err(asset_error)?
                                .into_temp_path();
                            k.write_binary(&item.shape, &tmp).map_err(asset_error)?;
                            store.store_file(&format!("shape-{i}"), &tmp, budget.bytes() / 4)?;
                            performance::add("definitions_written", 1.);
                        }
                    }
                    index.entries.push(Entry {
                        definition: item.definition,
                        kind: item.kind.to_owned(),
                        location: item.location,
                        path: item.path,
                        name: item.name,
                        within_budget: item.within_budget,
                    });
                }
                if let Some(view) = view {
                    publish_definitions(view.as_ref(), &store, &ids, jobs)?;
                }
                // Last write is the commit point. Interrupted blocks are never
                // considered a complete catalog on the next run.
                store.store("index", &serde_json::to_vec(&index).map_err(asset_error)?)?;
            }
            (index, Some(file))
        };
        performance::add("occurrences", file.members as f64);
        Ok(Self {
            file,
            last_read: None,
            node: node.to_vec(),
            store,
            live,
            source: path.to_owned(),
            format,
            _snapshot: None,
            verified: BTreeMap::new(),
            locals: BTreeMap::new(),
            rejected: BTreeMap::new(),
            prepared: BTreeMap::new(),
            prepared_members: BTreeMap::new(),
            readers,
            analysis: BTreeMap::new(),
            digest,
            bytes,
            ext,
        })
    }
    pub(crate) fn entry<K: Kernel<Shape = S>>(&self, k: &K, i: u32) -> Result<Entry> {
        if let Some(meta) = self.file.entries.get(i as usize - 1) {
            return Ok(meta.clone());
        }
        let item = k
            .local_member(self.live.as_ref().unwrap(), i)
            .map_err(asset_error)?;
        Ok(Entry {
            definition: item.definition,
            kind: item.kind.to_owned(),
            location: item.location,
            path: item.path,
            name: item.name,
            within_budget: item.within_budget,
        })
    }
    pub(super) fn local<K: Kernel<Shape = S>>(&mut self, k: &K, id: u32) -> Result<S> {
        if self.live.is_none() {
            let budget = fanshape_lang::ResourceBudget::current();
            let read = || self.store.restore(k, id, budget.bytes() / 4);
            if let Some(shape) = read() {
                return Ok(shape);
            }
            let _lock = self.store.lock()?;
            if let Some(shape) = read() {
                return Ok(shape);
            }
            let file = convert(
                k,
                &self.source,
                self.format,
                &self.node,
                self.readers,
                &self.digest,
            )?;
            if file.members != self.file.members
                || file.roots != self.file.roots
                || file.transferred != self.file.transferred
            {
                return Err(asset_error("inconsistent catalog rebuild"));
            }
            let item = k.local_member(&file, id).map_err(asset_error)?;
            let tmp = tempfile::NamedTempFile::new()
                .map_err(asset_error)?
                .into_temp_path();
            k.write_binary(&item.shape, &tmp).map_err(asset_error)?;
            self.store.store(
                &format!("shape-{id}"),
                &std::fs::read(&tmp).map_err(asset_error)?,
            )?;
            self.live = Some(file);
            return Ok(item.shape);
        }
        k.local_member(self.live.as_ref().unwrap(), id)
            .map(|m| m.shape)
            .map_err(asset_error)
    }
    pub fn get<K: Kernel<Shape = S>>(&mut self, k: &K, i: u32) -> Result<ReferenceMember<S>> {
        if !(1..=self.file.members).contains(&i) {
            return Err(invalid(format!(
                "reference member must be in 1..={}",
                self.file.members
            )));
        }
        if let Some(item) = self.prepared_members.remove(&i) {
            return Ok(item);
        }
        if let Some(file) = &self.live {
            return k.reference_member(file, i).map_err(asset_error);
        }
        let item = self.entry(k, i)?;
        let id = item.key(i);
        if !item.within_budget {
            self.live = Some(convert(
                k,
                &self.source,
                self.format,
                &self.node,
                self.readers,
                &self.digest,
            )?);
            return self.get(k, i);
        }
        let base = if let Some(s) = self
            .locals
            .get(&id)
            .or_else(|| self.prepared.get(&id).and_then(|v| v.as_ref().ok()))
        {
            s.shape().clone()
        } else {
            self.local(k, id)?
        };
        self.last_read = Some((id, base.clone()));
        let shape = if item.definition == 0 {
            base
        } else {
            k.occurrence(&base, item.pose()?).map_err(asset_error)?
        };
        let bbox = k.reference_bounds(&shape).ok();
        Ok(ReferenceMember {
            shape,
            kind: kind(&item.kind)?,
            path: item.path,
            name: item.name,
            location: item.location,
            bbox,
            within_budget: item.within_budget,
            definition: item.definition,
        })
    }
    fn remember(&mut self, id: u32, checked: Result<ValidatedSolid<S>>) -> Result<()> {
        match checked {
            Ok(solid) => {
                self.locals.insert(id, solid);
                Ok(())
            }
            Err(e) => {
                if matches!(
                    e.code.as_str(),
                    "E_INVALID_SOLID" | "E_TOPOLOGY" | "E_MEASUREMENT"
                ) {
                    self.rejected.insert(id, e.clone());
                }
                Err(e)
            }
        }
    }
    /// Only warm eligible, requested definitions. Errors are reported later in caller order.
    pub(super) fn prepare<K: Kernel<Shape = S>>(
        &mut self,
        k: &K,
        indices: impl Iterator<Item = u32>,
    ) {
        let width = performance::jobs().min(16);
        if width < 2 {
            return;
        }
        let mut pending = BTreeMap::new();
        for i in indices.take(64) {
            let Ok(e) = self.entry(k, i) else { continue };
            let id = e.definition;
            if id == 0
                || self.locals.contains_key(&id)
                || self.rejected.contains_key(&id)
                || self.prepared.contains_key(&id)
                || pending.contains_key(&id)
                || e.kind != "solid"
                || !e.within_budget
            {
                continue;
            }
            if let Ok(item) = self.get(k, i)
                && eligible(&item).is_ok()
                && let Ok(shape) = self.base(k, id)
            {
                // Reuse this exact occurrence and its finite world bounds on
                // the page, including when validation rejects its definition.
                self.prepared_members.insert(i, item);
                pending.insert(id, shape);
            }
            if pending.len() == width {
                break;
            }
        }
        if pending.is_empty() {
            return;
        }
        let measured = k.measure_many(&pending.values().collect::<Vec<_>>());
        if measured.len() != pending.len() {
            for id in pending.into_keys() {
                self.prepared.insert(
                    id,
                    Err(Error::new(
                        "E_KERNEL",
                        "invalid reference measurement batch",
                    )),
                );
            }
            return;
        }
        for ((id, shape), result) in pending.into_iter().zip(measured) {
            self.prepared
                .insert(id, ValidatedSolid::checked(k, shape, 0, result));
        }
    }
    fn base<K: Kernel<Shape = S>>(&mut self, k: &K, id: u32) -> Result<S> {
        if let Some((_, s)) = self.last_read.take().filter(|p| p.0 == id) {
            Ok(s)
        } else {
            self.local(k, id)
        }
    }
    pub(super) fn timed<K: Kernel<Shape = S>>(
        &mut self,
        k: &K,
        member: u32,
        item: &ReferenceMember<S>,
        ms: u64,
        detail: Option<query::Query>,
    ) -> Result<Json> {
        let run =
            task_runner().ok_or_else(|| Error::new("E_KERNEL", "isolated check unavailable"))?;
        let mut budget = fanshape_lang::ResourceBudget::current();
        budget.memory_mb /= 2;
        if budget.memory_mb < 128 {
            return Err(Error::new(
                "E_BUDGET",
                "insufficient memory for a member process",
            ));
        }
        budget.timeout_ms = ms;
        let definition = item.definition;
        let base = if definition == 0 {
            item.shape.clone()
        } else {
            self.base(k, definition)?
        };
        let dir = tempfile::tempdir().map_err(asset_error)?;
        let source = dir.path().join("member.bin");
        k.write_binary(&base, &source).map_err(asset_error)?;
        performance::add("isolated_checks", 1.);
        let _timer = performance::span("isolated_check_ms");
        run(
            IsolatedTask::CheckMember {
                source,
                member,
                definition,
                location: item.location,
                detail: detail.map(Box::new),
            },
            budget,
        )
    }
    pub fn local_verified(&self, definition: u32) -> Option<&ValidatedSolid<S>> {
        self.locals.get(&definition)
    }
    pub fn verify_member<K: Kernel<Shape = S>>(
        &mut self,
        k: &K,
        i: u32,
        item: &ReferenceMember<S>,
    ) -> Result<ValidatedSolid<S>> {
        if let Some(solid) = self.verified.get(&i) {
            return Ok(solid.clone());
        }
        eligible(item)?;
        let id = item.definition;
        let solid = if id == 0 {
            ValidatedSolid::check(k, item.shape.clone(), 0)?
        } else {
            if let Some(e) = self.rejected.get(&id) {
                performance::add("validation_reuses", 1.);
                return Err(e.clone());
            }
            if !self.locals.contains_key(&id) {
                let checked = if let Some(result) = self.prepared.remove(&id) {
                    result
                } else {
                    let shape = self.base(k, id)?;
                    ValidatedSolid::check(k, shape, 0)
                };
                self.remember(id, checked)?;
            } else {
                performance::add("validation_reuses", 1.);
            }
            self.locals[&id].placed(k, item.shape.clone(), pose(id, item.location)?)?
        };
        self.verified.insert(i, solid.clone());
        Ok(solid)
    }
    pub(super) fn detail<K: Kernel<Shape = S>>(
        &mut self,
        k: &K,
        i: u32,
        solid: &ValidatedSolid<S>,
        q: query::Query,
    ) -> Result<Json> {
        let analysis = self.analysis.entry(i).or_default();
        let key = format!(
            "analysis-{i}-{:x}",
            Sha256::digest(serde_json::to_vec(&(&q, solid.summary())).map_err(asset_error)?)
        );
        if let Some(value) = self.store.json::<Json>(&key).filter(Json::is_object) {
            return Ok(value);
        }
        let _timer = performance::span("analysis_ms");
        let value = match q {
            query::Query::Features { .. }
            | query::Query::Adjacency { .. }
            | query::Query::Structure { .. }
            | query::Query::Relations { .. }
            | query::Query::Thickness { .. } => {
                analysis.query(k, solid, q, &format!("member/{i}"))?
            }
            _ => json!(query::shape(k, solid.shape(), q)?),
        };
        if self.store.enabled() {
            self.store
                .store(&key, &serde_json::to_vec(&value).map_err(asset_error)?)?;
        }
        Ok(value)
    }
}

enum Table {
    Delivery,
    Strict,
}

// Only identities from this delivery's live transfer may share checks. Work
// in bounded windows, keeping the original per-occurrence diagnostic order.
// Never fetch a validation flag, a B-Rep or a measurement from a design cache.
pub(super) fn verify_delivery<K: Kernel>(
    k: &K,
    file: &ReferenceFile<K::Shape>,
    mut emit: impl FnMut(u32, Result<ValidatedSolid<K::Shape>>),
) -> Result<()> {
    verify_table(k, file, Table::Delivery, |i, result| {
        emit(i, result);
        Ok(())
    })
}

pub(super) fn verify_strict<K: Kernel>(
    k: &K,
    file: &ReferenceFile<K::Shape>,
    members: &mut Vec<Member>,
) -> Result<()> {
    // A strict list is not a paged reference. Its old contract has no
    // reference-page complexity limit. Unfactorable rows still receive the
    // original world-space validation; fail at the first bad member in order.
    verify_table(k, file, Table::Strict, |member, result| {
        let checked = result.map_err(|e| e.at(0, &format!("member {member}")))?;
        members.push(Member {
            member,
            summary: checked.summary().clone(),
            validation: checked.report().clone(),
        });
        Ok(())
    })
}

fn verify_table<K: Kernel>(
    k: &K,
    file: &ReferenceFile<K::Shape>,
    table: Table,
    mut emit: impl FnMut(u32, Result<ValidatedSolid<K::Shape>>) -> Result<()>,
) -> Result<()> {
    let mut locals = BTreeMap::new();
    let jobs = performance::jobs();
    let width = if jobs == 1 { 1 } else { (jobs * 4).min(128) };
    for start in (1..=file.members).step_by(width) {
        let end = start.saturating_add(width as u32 - 1).min(file.members);
        let mut pending = BTreeMap::new();
        let rows = (start..=end)
            .map(|member| {
                let mut item = k.reference_member(file, member).map_err(asset_error)?;
                let mut batched_world = false;
                match table {
                    Table::Delivery => eligible(&item)?,
                    Table::Strict => {
                        if item.kind != "solid" || item.definition > member {
                            return Err(asset_error("invalid strict solid index"));
                        }
                        if item.definition == 0 && item.within_budget {
                            // World-space singleton. This index cannot be the
                            // definition of any other solid in the table.
                            pending.insert(member, item.shape.clone());
                            batched_world = true;
                        } else if !item.within_budget
                            || item.bbox.is_none()
                            || pose(item.definition, item.location).is_err()
                        {
                            item.definition = 0;
                        }
                    }
                }
                let id = item.definition;
                if id != 0 {
                    if locals.contains_key(&id) || pending.contains_key(&id) {
                        performance::add("validation_reuses", 1.);
                    } else {
                        let local = k.local_member(file, id).map_err(asset_error)?;
                        pending.insert(id, local.shape);
                    }
                }
                Ok((item, batched_world))
            })
            .collect::<Vec<Result<_>>>();
        if !pending.is_empty() {
            let shapes = pending.values().collect::<Vec<_>>();
            let measured = k.measure_many(&shapes);
            if measured.len() != pending.len() {
                return Err(Error::new("E_KERNEL", "invalid solid measurement batch"));
            }
            for ((id, shape), result) in pending.into_iter().zip(measured) {
                locals.insert(id, ValidatedSolid::checked(k, shape, 0, result));
            }
        }
        for (member, item) in (start..=end).zip(rows) {
            emit(
                member,
                item.and_then(|(item, batched_world)| {
                    if batched_world {
                        return locals
                            .remove(&member)
                            .ok_or_else(|| asset_error("missing solid result"))?;
                    }
                    let id = item.definition;
                    if id == 0 {
                        return ValidatedSolid::check(k, item.shape, 0);
                    }
                    let checked = locals
                        .get(&id)
                        .ok_or_else(|| asset_error("missing definition result"))?
                        .as_ref()
                        .map_err(Clone::clone)?;
                    checked.placed(k, item.shape, pose(id, item.location)?)
                }),
            )?;
        }
    }
    Ok(())
}
