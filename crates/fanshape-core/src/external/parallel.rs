//! Only reference browsing and display may use partitioned transfer. A corrupt
//! handoff or unsupported graph is discarded before a single serial retry.
use super::*;
use fanshape_lang::ResourceBudget;

pub(super) fn readers(src: &Snapshot, node: &[u32]) -> u32 {
    if !node.is_empty() || src.ext != "step" || src.bytes < 16 * MIB || task_runner().is_none() {
        return 1;
    }
    // Reserve per-reader memory for the parsed graph, transfer and binary
    // handoff, and keep a separate allowance for the primary catalog.
    let per = 512 + src.bytes.div_ceil(MIB) as usize * 12;
    let available = ResourceBudget::current().memory_mb.saturating_sub(768);
    (available / per).min(performance::jobs()).clamp(1, 3) as u32
}
// Do not deserialize a truncated, replaced or oversized worker file. Hash
// streaming in both processes without counting it as a second source input.
pub(super) fn handoff(path: &Path, budget: ResourceBudget) -> Result<(String, u64)> {
    let _time = performance::span("partition_digest_ms");
    let file = File::open(path).map_err(asset_error)?;
    let metadata = file.metadata().map_err(asset_error)?;
    let limit = (budget.bytes() / 4) as u64;
    if !metadata.is_file() || metadata.len() == 0 || metadata.len() > limit {
        return Err(asset_error("invalid STEP handoff size"));
    }
    let mut hash = Sha256::new();
    let count = std::io::copy(&mut file.take(limit + 1), &mut hash).map_err(asset_error)?;
    if count != metadata.len() {
        return Err(asset_error("changing STEP handoff"));
    }
    Ok((format!("{:x}", hash.finalize()), count))
}

pub(super) fn read<K: Kernel>(k: &K, path: &Path, readers: u32) -> Result<ReferenceFile<K::Shape>> {
    let run = task_runner().ok_or_else(|| asset_error("no reader isolation"))?;
    let mut budget = ResourceBudget::current();
    budget.memory_mb = (budget.memory_mb - 768) / readers as usize;
    let temp = tempfile::tempdir().map_err(asset_error)?;
    let _timer = performance::span("partitioned_transfer_ms");
    performance::add("step_readers", readers as f64);
    std::thread::scope(|scope| {
        let mut tasks = vec![];
        for rank in 1..readers {
            let output = temp.path().join(format!("part-{rank}.bin"));
            let task = IsolatedTask::StepPartition {
                source: path.to_owned(),
                output: output.clone(),
                rank,
                readers,
            };
            tasks.push((
                output,
                scope.spawn(move || {
                    let result = run(task, budget);
                    (result, performance::take())
                }),
            ));
        }
        let primary = {
            let _timer = performance::span("primary_partition_ms");
            k.step_partition(path, 0, readers).map_err(asset_error)
        };
        let mut children = Vec::new();
        for (output, task) in tasks {
            let (reply, metrics) = task
                .join()
                .map_err(|_| asset_error("partition worker failed"))?;
            if let Some(&ms) = metrics.get("child_worker_ms") {
                performance::peak("longest_child_partition_ms", ms);
            }
            for (key, value) in metrics {
                if key == "child_peak_rss_bytes" {
                    performance::peak(&key, value);
                } else {
                    performance::add(&key, value);
                }
            }
            let mut reply = reply?;
            let labels: Vec<u32> =
                serde_json::from_value(reply["labels"].take()).map_err(asset_error)?;
            let (hash, bytes) = handoff(&output, budget)?;
            if reply["sha256"] != hash || reply["bytes"] != bytes {
                return Err(asset_error("corrupted STEP handoff"));
            }
            performance::add("partition_bytes", bytes as f64);
            children.push((k.read_binary(&output).map_err(asset_error)?, labels));
        }
        let (session, _) = primary?;
        let _t = performance::span("step_join_ms");
        let file = k.step_join(&session, &children).map_err(asset_error)?;
        performance::add("step_parallel_joins", 1.);
        Ok(file)
    })
}
