use crate::build::classified;
use induforge_kernel::{Kernel, ShapeSummary, ValidationReport};
use induforge_lang::{Error, Result};

/// Only the commit gate can construct one. No unchecked kernel shape can be
/// inserted into the part table, including on worker replay or undo.
#[derive(Clone)]
pub(crate) struct ValidatedSolid<S> {
    shape: S,
    summary: ShapeSummary,
    report: ValidationReport,
}
impl<S> ValidatedSolid<S> {
    pub fn check<K: Kernel<Shape = S>>(k: &K, shape: S, feature_count: usize) -> Result<Self> {
        let (summary, measurement) = k
            .measure(&shape, true)
            .map_err(|s| classified("E_INVALID_SOLID", s))?;
        induforge_inspect::validate(&summary).map_err(|s| classified("E_INVALID_SOLID", s))?;
        induforge_inspect::check_measurement(&summary, &measurement)
            .map_err(|s| Error::new("E_MEASUREMENT", s))?;
        let report = ValidationReport {
            measurement,
            self_intersection_checked: true,
            feature_count,
            warnings: k.warnings(&shape),
        };
        Ok(Self {
            shape,
            summary,
            report,
        })
    }
    pub fn shape(&self) -> &S {
        &self.shape
    }
    pub fn summary(&self) -> &ShapeSummary {
        &self.summary
    }
    pub fn report(&self) -> &ValidationReport {
        &self.report
    }
}
