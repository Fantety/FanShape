//! One immutable execution policy for the isolated CLI process. No filesystem
//! state is used unless the caller explicitly supplies a project cache.
use std::{cell::RefCell, collections::BTreeMap, path::PathBuf, sync::OnceLock, time::Instant};
#[derive(Default)]
pub struct Options {
    pub cache: Option<PathBuf>,
    pub jobs: usize,
    pub profile: bool,
}
static OPTIONS: OnceLock<Options> = OnceLock::new();
pub fn configure(options: Options) {
    let _ = OPTIONS.set(options);
}
thread_local! { static IN_BATCH:std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
pub fn jobs() -> usize {
    if IN_BATCH.get() {
        return 1;
    }
    OPTIONS.get().map_or(1, |o| o.jobs.max(1))
}
/// Only used inside a fresh, scoped job thread. Do not nest native pools.
pub fn enter_batch_worker() {
    IN_BATCH.set(true);
}
pub fn cache() -> Option<&'static std::path::Path> {
    OPTIONS.get()?.cache.as_deref()
}
pub fn enabled() -> bool {
    OPTIONS.get().is_some_and(|o| o.profile)
}
pub type Metrics = BTreeMap<String, f64>;
thread_local! { static METRICS:RefCell<Metrics>=const {RefCell::new(BTreeMap::new())}; }
pub fn add(name: &str, n: f64) {
    if enabled() {
        METRICS.with_borrow_mut(|m| {
            if let Some(v) = m.get_mut(name) {
                *v += n;
            } else {
                m.insert(name.to_owned(), n);
            }
        });
    }
}
pub fn value(key: &str) -> f64 {
    METRICS.with_borrow(|m| m.get(key).copied().unwrap_or_default())
}
pub fn take() -> Metrics {
    METRICS.take()
}
pub struct Span(&'static str, Option<Instant>);
pub fn span(name: &'static str) -> Span {
    Span(name, enabled().then(Instant::now))
}
impl Drop for Span {
    fn drop(&mut self) {
        if let Some(start) = self.1 {
            add(self.0, start.elapsed().as_secs_f64() * 1000.);
        }
    }
}
pub fn peak(key: &str, n: f64) {
    METRICS.with_borrow_mut(|m| {
        let v = m.entry(key.to_owned()).or_default();
        *v = v.max(n);
    });
}
