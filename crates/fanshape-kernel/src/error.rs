//! Error categories are independent of the backend ABI and human-readable text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KernelErrorKind {
    Backend,
    Indeterminate,
    Measurement,
    Topology,
    Boolean,
    Feature,
    Budget,
}

#[derive(Debug, Clone)]
pub struct KernelError {
    pub kind: KernelErrorKind,
    pub message: String,
}
impl KernelError {
    pub fn new(kind: KernelErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }
}
impl std::fmt::Display for KernelError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}
impl std::error::Error for KernelError {}
impl From<String> for KernelError {
    fn from(message: String) -> Self {
        Self::new(KernelErrorKind::Backend, message)
    }
}
impl From<&str> for KernelError {
    fn from(message: &str) -> Self {
        Self::new(KernelErrorKind::Backend, message)
    }
}
pub type Result<T> = std::result::Result<T, KernelError>;
