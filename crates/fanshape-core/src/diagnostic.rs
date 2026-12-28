use fanshape_kernel::{KernelError, KernelErrorKind};
use fanshape_lang::Error;

/// Preserve a specific kernel failure; only unclassified failures need context.
pub(crate) fn classified(default: &str, err: KernelError) -> Error {
    let code = match err.kind {
        KernelErrorKind::Backend => default,
        KernelErrorKind::Indeterminate => "E_KERNEL",
        KernelErrorKind::Topology => "E_TOPOLOGY",
        KernelErrorKind::Measurement => "E_MEASUREMENT",
        KernelErrorKind::Budget => "E_BUDGET",
        KernelErrorKind::Feature => "E_FEATURE_FAILED",
        KernelErrorKind::Boolean => "E_BOOLEAN_FAILED",
    };
    Error::new(code, err.message)
}
pub(crate) fn query_error(err: KernelError) -> Error {
    classified("E_KERNEL", err)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn category_never_depends_on_diagnostic_wording() {
        for (kind, code) in [
            (KernelErrorKind::Backend, "E_KERNEL"),
            (KernelErrorKind::Topology, "E_TOPOLOGY"),
            (KernelErrorKind::Measurement, "E_MEASUREMENT"),
            (KernelErrorKind::Boolean, "E_BOOLEAN_FAILED"),
            (KernelErrorKind::Feature, "E_FEATURE_FAILED"),
        ] {
            assert_eq!(
                query_error(KernelError::new(kind, "boolean: arbitrary text")).code,
                code
            );
        }
        assert_eq!(
            classified("E_FILLET_FAILED", "topology: plain text".into()).code,
            "E_FILLET_FAILED"
        );
    }
}
