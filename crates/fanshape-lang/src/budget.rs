//! Explicit per-invocation policy. No machine probing, model-count ceiling or hidden session state.
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use std::cell::Cell;
#[derive(Copy, Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct ResourceBudget {
    pub memory_mb: usize,
    pub timeout_ms: u64,
}
impl Default for ResourceBudget {
    fn default() -> Self {
        Self {
            memory_mb: 16384,
            timeout_ms: 1_800_000,
        }
    }
}
thread_local! {static ACTIVE:Cell<ResourceBudget>=Cell::new(ResourceBudget::default());}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ResourceUsage {
    pub stage: String,
    pub resource: String,
    pub required_bytes: usize,
    pub budget_bytes: usize,
}
impl ResourceBudget {
    pub fn current() -> Self {
        ACTIVE.get()
    }
    pub fn scoped<T>(self, run: impl FnOnce() -> T) -> T {
        struct Restore(ResourceBudget);
        impl Drop for Restore {
            fn drop(&mut self) {
                ACTIVE.set(self.0)
            }
        }
        let _restore = Restore(ACTIVE.replace(self));
        run()
    }
    pub fn bytes(self) -> usize {
        self.memory_mb.saturating_mul(1 << 20)
    }
    pub fn source_bytes(self) -> usize {
        self.bytes() / 64
    }
    pub fn file_bytes(self) -> u64 {
        (self.bytes() / 4) as u64
    }
    pub fn check(
        self,
        stage: &str,
        resource: &str,
        required_bytes: usize,
        budget_bytes: usize,
    ) -> Result<()> {
        if required_bytes <= budget_bytes {
            return Ok(());
        }
        let mut e = Error::new(
            "E_BUDGET",
            format!("{stage}: {resource} needs {required_bytes} bytes, budget {budget_bytes}"),
        )
        .with_suggestion("reduce the workload or raise memory_mb in --budget");
        e.usage = Some(Box::new(ResourceUsage {
            stage: stage.into(),
            resource: resource.into(),
            required_bytes,
            budget_bytes,
        }));
        Err(e)
    }
    pub fn check_source(self, bytes: usize) -> Result<()> {
        self.check("parse", "source", bytes, self.source_bytes())
    }
}
