//! Conservative display-only broad phase. Geometry queries must never use
//! these boxes. The exact projection pass still determines automatic framing.
use super::{Display, Layer, P, dot};
use std::collections::HashMap;

#[derive(Clone, Copy)]
struct Bounds([P; 2]);
impl Bounds {
    fn empty() -> Self {
        Self([[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]])
    }
    fn include(&mut self, p: P) {
        for (i, v) in p.into_iter().enumerate() {
            self.0[0][i] = self.0[0][i].min(v);
            self.0[1][i] = self.0[1][i].max(v);
        }
    }
    // Outward slack accounts for rounding even when large terms cancel.
    fn interval(self, axis: P) -> [f64; 2] {
        let mut extent = [0.; 2];
        let mut scale = 1.;
        for (i, d) in axis.into_iter().enumerate() {
            let a = d * self.0[0][i];
            let b = d * self.0[1][i];
            extent[0] += a.min(b);
            extent[1] += a.max(b);
            scale += a.abs().max(b.abs());
        }
        let pad = 64. * f64::EPSILON * scale;
        [extent[0] - pad, extent[1] + pad]
    }
}
struct Node {
    bounds: Bounds,
    children: Option<Box<[Node; 2]>>,
    start: usize,
    end: usize,
}
impl Node {
    fn build(items: &mut [(usize, Bounds)], start: usize) -> Self {
        let mut bounds = Bounds::empty();
        for (_, b) in items.iter() {
            bounds.include(b.0[0]);
            bounds.include(b.0[1]);
        }
        let end = start + items.len();
        let children = (items.len() > 8).then(|| {
            let span = |i: usize| bounds.0[1][i] - bounds.0[0][i];
            let axis = (0..3).max_by(|&a, &b| span(a).total_cmp(&span(b))).unwrap();
            let mid = items.len() / 2;
            let key = |b: Bounds| b.0[0][axis] + b.0[1][axis];
            items.select_nth_unstable_by(mid, |a, b| key(a.1).total_cmp(&key(b.1)));
            let (a, b) = items.split_at_mut(mid);
            Box::new([Self::build(a, start), Self::build(b, start + mid)])
        });
        Self {
            bounds,
            children,
            start,
            end,
        }
    }
    fn visit(
        &self,
        items: &[(usize, Bounds)],
        visible: &impl Fn(Bounds) -> bool,
        mask: &mut [bool],
    ) {
        if !visible(self.bounds) {
            return;
        }
        if let Some(children) = &self.children {
            for child in children.iter() {
                child.visit(items, visible, mask);
            }
        } else {
            for &(i, b) in &items[self.start..self.end] {
                mask[i] = visible(b);
            }
        }
    }
}
pub(super) struct Index {
    root: Node,
    items: Vec<(usize, Bounds)>,
}
impl Index {
    pub fn new(layers: &[Layer<'_>], display: &Display<'_>) -> Self {
        // All slices live for the entire call. Identity here saves a scan only,
        // and is never used as a persistent geometry or validation identity.
        let mut local = HashMap::new();
        let mut items = Vec::with_capacity(layers.len());
        for (i, &(mesh, _)) in layers.iter().enumerate() {
            let b = *local.entry((mesh.as_ptr(), mesh.len())).or_insert_with(|| {
                let mut b = Bounds::empty();
                for &p in mesh.iter().flatten() {
                    b.include(p);
                }
                b
            });
            let mut world = Bounds::empty();
            for bits in 0..8 {
                let p = std::array::from_fn(|j| b.0[(bits >> j) & 1usize][j]);
                world.include(display.poses.get(i).map_or(p, |pose| pose.transform(p)));
            }
            items.push((i, world));
        }
        let root = Node::build(&mut items, 0);
        Self { root, items }
    }
    pub fn candidates(&self, display: &Display<'_>, right: P, down: P) -> Vec<bool> {
        let visible = |b: Bounds| {
            // A tree node can contain both clipped and intact objects.
            // Never reject it on the plane alone in selective mode.
            if display.clip_mask.is_empty()
                && display.clip.is_some_and(|(n, d)| b.interval(n)[0] > d)
            {
                return false;
            }
            if let Some((center, span)) = display.framing {
                for axis in [right, down] {
                    let [lo, hi] = b.interval(axis);
                    let c = dot(center, axis);
                    if lo > c + span * 0.5 || hi < c - span * 0.5 {
                        return false;
                    }
                }
            }
            true
        };
        let mut mask = vec![false; self.items.len()];
        self.root.visit(&self.items, &visible, &mut mask);
        mask
    }
}
