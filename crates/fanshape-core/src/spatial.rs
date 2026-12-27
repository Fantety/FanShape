//! Read-only world-space BVH, built lazily for a committed revision. Only the
//! narrow phase can classify a pair as touching or interfering.
use crate::{Engine, Kernel, proximity};
use fanshape_kernel::{Point3, TOL};
use fanshape_lang::{ResourceBudget, Result, invalid};
use serde_json::{Value as Json, json};
type Bounds = [Point3; 2];
pub(super) struct Page {
    offset: usize,
    end: usize,
    total: usize,
    enabled: bool,
}
impl Page {
    pub fn new(total: usize, offset: Option<usize>, limit: Option<usize>) -> Self {
        let enabled = offset.is_some() || limit.is_some();
        let offset = offset.unwrap_or(0).min(total);
        let end = offset
            .saturating_add(limit.unwrap_or(if enabled { 32 } else { total }))
            .min(total);
        Self {
            offset,
            end,
            total,
            enabled,
        }
    }
    pub fn range(&self) -> std::ops::Range<usize> {
        self.offset..self.end
    }
    pub fn annotate(&self, out: &mut Json) {
        if self.enabled {
            out["total"] = json!(self.total);
            out["offset"] = json!(self.offset);
            out["next_offset"] = json!((self.end < self.total).then_some(self.end));
        }
    }
}
struct Entry {
    bounds: Bounds,
    name: String,
}
struct Node {
    bounds: Bounds,
    children: Option<Box<[Node; 2]>>,
    range: std::ops::Range<usize>,
}
fn overlaps(a: Bounds, b: Bounds, tol: f64) -> bool {
    (0..3).all(|k| a[0][k] <= b[1][k] + tol && b[0][k] <= a[1][k] + tol)
}
impl Node {
    fn build(items: &mut [Entry], start: usize) -> Self {
        let mut bounds = [[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]];
        for e in items.iter() {
            for (k, _) in e.bounds[0].iter().enumerate() {
                bounds[0][k] = bounds[0][k].min(e.bounds[0][k]);
                bounds[1][k] = bounds[1][k].max(e.bounds[1][k]);
            }
        }
        let range = start..start + items.len();
        let children = if items.len() > 8 {
            let span = |i: usize| bounds[1][i] - bounds[0][i];
            let axis = (0..3).max_by(|&i, &j| span(i).total_cmp(&span(j))).unwrap();
            let mid = items.len() / 2;
            let center = |e: &Entry| e.bounds[0][axis] + e.bounds[1][axis];
            items.select_nth_unstable_by(mid, |a, b| {
                center(a)
                    .total_cmp(&center(b))
                    .then_with(|| a.name.cmp(&b.name))
            });
            let (l, r) = items.split_at_mut(mid);
            Some(Box::new([
                Self::build(l, start),
                Self::build(r, start + mid),
            ]))
        } else {
            None
        };
        Self {
            bounds,
            range,
            children,
        }
    }
    fn visit<'a>(&self, items: &'a [Entry], q: Bounds, tol: f64, out: &mut Vec<&'a str>) {
        if !overlaps(self.bounds, q, tol) {
            return;
        }
        if let Some(nodes) = &self.children {
            for n in nodes.iter() {
                n.visit(items, q, tol, out);
            }
        } else {
            for e in &items[self.range.clone()] {
                if overlaps(e.bounds, q, tol) {
                    out.push(&e.name);
                }
            }
        }
    }
}
pub(super) struct Index {
    items: Vec<Entry>,
    root: Node,
}
// Scene interference reports scalar facts, never witness points. A common
// translation leaves these facts invariant. Keep both exact rotations and
// the exact difference (high and low words); do not quantize small gaps.
#[derive(Eq, PartialEq, Hash)]
struct PairKey<'a> {
    definitions: [&'a str; 2],
    rotations: [[[u64; 3]; 3]; 2],
    delta: [[u64; 2]; 3],
}
fn difference(a: f64, b: f64) -> [u64; 2] {
    let d = a - b;
    let v = a - d;
    let low = (a - (d + v)) + (v - b);
    [d.to_bits(), low.to_bits()]
}
impl<K: Kernel> Engine<K> {
    fn spatial_index(&self) -> &Index {
        self.spatial.get_or_init(|| {
            let mut items = self
                .parts
                .iter()
                .map(|(name, p)| Entry {
                    name: name.clone(),
                    bounds: p.solid.summary().bbox,
                })
                .collect::<Vec<_>>();
            let root = Node::build(&mut items, 0);
            Index { items, root }
        })
    }
    pub(super) fn in_bounds(&self, bounds: Bounds, names: &mut Vec<String>) -> Result<()> {
        if (0..3).any(|i| bounds[0][i] > bounds[1][i]) {
            return Err(invalid("scene bounds require min <= max"));
        }
        let index = self.spatial_index();
        let mut found = vec![];
        index.root.visit(&index.items, bounds, 0., &mut found);
        found.sort_unstable();
        names.retain(|s| found.binary_search(&s.as_str()).is_ok());
        Ok(())
    }
    fn pair_key(&self, a: &str, b: &str) -> Option<PairKey<'_>> {
        let (x, y) = (self.leaves.get(a)?, self.leaves.get(b)?);
        Some(PairKey {
            definitions: [&x.key, &y.key],
            rotations: [x.pose, y.pose]
                .map(|p| [p.u(), p.v(), p.normal()].map(|axis| axis.map(f64::to_bits))),
            delta: std::array::from_fn(|i| difference(x.pose.origin()[i], y.pose.origin()[i])),
        })
    }
    fn narrow_phase(&self, candidates: &[(&str, &str)]) -> Result<Vec<Json>> {
        let _time = crate::performance::span("interference_ms");
        let jobs = crate::performance::jobs();
        let k = self.kernel.as_ref();
        let mut pairs = Vec::with_capacity(candidates.len());
        let mut results = Vec::new();
        let mut unique = Vec::new();
        let mut lookup = std::collections::HashMap::new();
        let mut order = Vec::with_capacity(candidates.len());
        for &(a, b) in candidates {
            let key = (jobs > 1).then(|| self.pair_key(a, b)).flatten();
            let slot = key.map_or(unique.len(), |key| {
                *lookup.entry(key).or_insert(unique.len())
            });
            if slot == unique.len() {
                unique.push((a, b));
            }
            order.push(slot);
        }
        crate::performance::add("pair_candidates", candidates.len() as f64);
        let mut batches = unique.chunks((jobs * 2).min(64));
        for (&(a, b), i) in candidates.iter().zip(order) {
            if results.len() <= i {
                let group = batches.next().unwrap();
                let shapes = group
                    .iter()
                    .map(|&(a, b)| (self.parts[a].solid.shape(), self.parts[b].solid.shape()))
                    .collect::<Vec<_>>();
                let rows = k.interference_many(&shapes);
                for (j, &(a, b)) in group.iter().enumerate() {
                    let (x, y) = (&self.parts[a].solid, &self.parts[b].solid);
                    let facts = if let Some(&Some([d, v, e])) = rows.get(j) {
                        proximity::Facts::classify(
                            d,
                            v,
                            e,
                            false,
                            x.summary().volume.min(y.summary().volume),
                        )
                    } else {
                        proximity::interference(k, x, y)
                    };
                    results.push(facts);
                }
            }
            let mut facts = *results[i].as_ref().map_err(Clone::clone)?;
            if unique[i] != (a, b) {
                if facts.state == proximity::State::Uncertain {
                    // Never propagate an unresolved numerical check to a new pair.
                    facts = proximity::interference(k, &self.parts[a].solid, &self.parts[b].solid)?;
                } else {
                    crate::performance::add("pair_reuses", 1.);
                }
            }
            pairs.push(facts.report((a, b)));
        }
        Ok(pairs)
    }
    pub(super) fn intersections(&self, names: &[String]) -> Result<Json> {
        let index = self.spatial_index();
        let mut candidates = vec![];
        let mut found = vec![];
        let b = ResourceBudget::current();
        for a in names {
            found.clear();
            let solid = &self.parts[a].solid;
            index
                .root
                .visit(&index.items, solid.summary().bbox, TOL.length, &mut found);
            found.sort_unstable();
            for &n in &found {
                if n <= a.as_str() || names.binary_search_by(|s| s.as_str().cmp(n)).is_err() {
                    continue;
                }
                b.check(
                    "scene",
                    "pair evidence",
                    (candidates.len() + 1).saturating_mul(2048),
                    b.bytes() / 4,
                )?;
                candidates.push((a.as_str(), n));
            }
        }
        let pairs = self.narrow_phase(&candidates)?;
        Ok(
            json!({"complete":true,"selected":names.len(),"candidate_count":pairs.len(),"pairs":pairs,"scope":"full filtered selection; omitted pairs have disjoint bounds"}),
        )
    }
}
