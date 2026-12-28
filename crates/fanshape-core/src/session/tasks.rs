//! A worker may delegate only these two read-only operations. No user command,
//! mutable engine, cache handle, or native pointer crosses this boundary.
use super::*;
use std::sync::OnceLock;

#[derive(Debug, serde::Serialize, Deserialize)]
pub enum IsolatedTask {
    StepPartition {
        source: PathBuf,
        output: PathBuf,
        rank: u32,
        readers: u32,
        subset: Option<(String, u32, Vec<u32>)>,
    },
    CheckMember {
        source: PathBuf,
        member: u32,
        definition: u32,
        location: fanshape_kernel::Isometry,
        detail: Option<Box<crate::Query>>,
    },
}
type Runner = fn(IsolatedTask, ResourceBudget) -> Result<Json>;
static RUNNER: OnceLock<Runner> = OnceLock::new();
pub fn install_task_runner(run: Runner) {
    let _ = RUNNER.set(run);
}
pub(crate) fn task_runner() -> Option<Runner> {
    RUNNER.get().copied()
}
