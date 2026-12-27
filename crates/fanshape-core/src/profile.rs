//! Opt-in worker timings. No clocks in cache keys, receipts used for replay or
//! shape validation. Feature rows are capped independently of geometry budgets.
use serde::Serialize;
use serde_json::{Value as Json, json};
use std::{collections::BTreeMap, time::Instant};

pub(crate) struct Timer(Option<Instant>);
impl Timer {
    pub fn start(enabled: bool) -> Self {
        Self(enabled.then(Instant::now))
    }
    pub fn ms(&self) -> f64 {
        self.0.map_or(0., |t| t.elapsed().as_secs_f64() * 1000.)
    }
}

#[derive(Default, Serialize)]
pub(crate) struct Build {
    pub compile_ms: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub assets: Option<Json>,
    pub geometry_ms: f64,
    pub sketch_solve_ms: f64,
    pub assembly_solve_ms: f64,
    pub validation_ms: f64,
    pub placement_ms: f64,
    pub definitions: BTreeMap<String, Definition>,
    pub omitted_feature_calls: usize,
    pub build_ms: f64,
    #[serde(skip)]
    pub remaining: usize,
}
impl Build {
    pub fn new(compile_ms: f64) -> Self {
        Self {
            compile_ms,
            remaining: 256,
            ..Self::default()
        }
    }
    pub fn record(&mut self, name: &str, row: Definition) {
        self.geometry_ms += row.geometry_ms;
        self.sketch_solve_ms += row.sketch_solve_ms;
        self.validation_ms += row.validation_ms;
        self.remaining -= row.features.rows.len();
        self.omitted_feature_calls += row.features.omitted;
        self.definitions.insert(name.to_owned(), row);
    }
}

#[derive(Default, Serialize)]
pub(crate) struct Definition {
    pub reason: &'static str,
    pub elapsed_ms: f64,
    pub geometry_ms: f64,
    pub sketch_solve_ms: f64,
    pub validation_ms: f64,
    pub feature_count: usize,
    pub reused_features: usize,
    pub features: Features,
}
#[derive(Default, Serialize)]
pub(crate) struct Features {
    rows: Vec<Json>,
    omitted: usize,
    #[serde(skip)]
    pub accounted_ms: f64,
    #[serde(skip)]
    pub limit: usize,
}
impl Features {
    pub(crate) fn len(&self) -> usize {
        self.rows.len()
    }
    pub fn record(
        &mut self,
        call: &fanshape_lang::Call,
        before: f64,
        elapsed: f64,
        subtree: usize,
        hit: bool,
    ) {
        // Descendants finish first. Replace their inclusive time by this
        // subtree's inclusive time, even after the diagnostic row cap.
        let own = (elapsed - (self.accounted_ms - before)).max(0.);
        self.accounted_ms = before + elapsed;
        if self.rows.len() < self.limit {
            self.rows
                .push(json!({"op":call.name,"line":call.line,"subtree":subtree,
                "reused":hit,"inclusive_ms":elapsed,"self_ms":own}));
        } else {
            self.omitted += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn feature_cap_is_shared_across_definitions_and_does_not_truncate_totals() {
        let design = fanshape_lang::compile("part p=box(2,3,4)".to_owned()).unwrap();
        let call = design.parts["p"].call().unwrap();
        let mut profile = Build::new(0.);
        for name in ["a", "b", "c"] {
            let mut row = Definition::default();
            row.features.limit = profile.remaining;
            for i in 0..130 {
                row.features.record(call, f64::from(i), 1., 1, false);
            }
            assert_eq!(row.features.accounted_ms, 130.);
            profile.record(name, row);
        }
        assert_eq!(profile.remaining, 0);
        assert_eq!(profile.omitted_feature_calls, 134);
        assert_eq!(profile.definitions["b"].features.rows.len(), 126);
        assert_eq!(profile.definitions["c"].features.omitted, 130);
    }
}
