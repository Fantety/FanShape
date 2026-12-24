//! A definition owns its last validated component results. Only a candidate builder
//! writes to its own copy; a failed build cannot affect the published generation.
use super::{Equation, Term};
use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet, VecDeque},
    rc::Rc,
};

#[derive(Default, Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct Stats {
    pub solved_components: usize,
    pub reused_components: usize,
    pub iterations: usize,
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Row {
    terms: Vec<(Term, u64)>,
    target: u64,
    undirected: bool,
}
#[derive(PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Key {
    // Exact seed bits distinguish even signed zero at angular branch cuts.
    variables: Vec<(usize, u64, bool)>,
    rows: Vec<Row>,
}
impl Key {
    pub(super) fn new(
        x: &[f64],
        eqs: &[Equation],
        locked: &BTreeSet<usize>,
        cols: &[usize],
        rows: &[usize],
    ) -> Self {
        Self {
            variables: cols
                .iter()
                .map(|&i| (i, x[i].to_bits(), locked.contains(&i)))
                .collect(),
            rows: rows
                .iter()
                .map(|&i| {
                    let e = &eqs[i];
                    Row {
                        terms: e.terms.iter().map(|&(t, w)| (t, w.to_bits())).collect(),
                        target: e.target.to_bits(),
                        undirected: e.undirected,
                    }
                })
                .collect(),
        }
    }
}
#[derive(Default, Clone)]
pub(crate) struct Entries {
    values: BTreeMap<Rc<Key>, Rc<[f64]>>,
    order: VecDeque<Rc<Key>>,
    rows: usize,
}
#[derive(Default)]
pub(crate) struct Cache {
    entries: RefCell<Entries>,
    stats: RefCell<Stats>,
    pub solve_ms: Option<std::cell::Cell<f64>>,
}
impl Cache {
    pub fn from_previous(old: Option<&Entries>) -> Self {
        Self {
            entries: RefCell::new(old.cloned().unwrap_or_default()),
            ..Self::default()
        }
    }
    pub fn finish(self) -> (Entries, Stats) {
        (self.entries.into_inner(), self.stats.into_inner())
    }
    pub(super) fn restore(&self, key: &Key, x: &mut [f64]) -> bool {
        let data = self.entries.borrow();
        let Some(values) = data.values.get(key) else {
            return false;
        };
        for (&(i, _, _), &v) in key.variables.iter().zip(values.iter()) {
            x[i] = v;
        }
        true
    }
    pub(super) fn record(&self, x: &[f64], new: Vec<Key>, total: usize, iterations: usize) {
        let mut stats = self.stats.borrow_mut();
        stats.reused_components += total - new.len();
        stats.solved_components += new.len();
        stats.iterations += iterations;
        let mut data = self.entries.borrow_mut();
        for key in new {
            let values = key.variables.iter().map(|&(i, _, _)| x[i]).collect();
            let key = Rc::new(key);
            data.rows += key.rows.len();
            data.order.push_back(key.clone());
            data.values.insert(key, values);
            while data.rows > 1024 || data.values.len() > 512 {
                let Some(old) = data.order.pop_front() else {
                    break;
                };
                data.rows -= old.rows.len();
                data.values.remove(&old);
            }
        }
    }
}
