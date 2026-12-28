use super::*;

/// Postorder nodes of the resolved expression DAG. The input and all tool
/// dependencies are part of `expr`. Tag bindings are also part of the key.
#[derive(Clone)]
pub(crate) struct Node<S> {
    // Comparison only. Locations and references for inspection live on Engine.
    key: Value,
    shape: S,
    alignment: Option<Point3>,
    lighten: Option<k::LightenReport>,
    before: BTreeMap<String, u32>,
    after: BTreeMap<String, u32>,
    subtree: usize,
    cost: usize,
    fits: Vec<k::FitReport>,
}
const LIMIT: usize = 64;
pub(crate) struct FeatureCache<'a, S> {
    old: &'a [Node<S>],
    pub profile: Option<&'a mut crate::profile::Features>,
    pub nodes: Vec<Node<S>>,
    pub reused: usize,
    pub fits: std::cell::RefCell<Vec<k::FitReport>>,
    pub count: usize,
    pub sources: Vec<k::FeatureWarning>,
    seen_warnings: std::collections::BTreeSet<u64>,
    pub lighten: Vec<k::LightenReport>,
    // Actual support-based translations in execution order, including reused
    // operations. Never infer these shifts from the final, possibly rotated box.
    pub alignments: Vec<Point3>,
    pub(super) pending_alignment: Option<Point3>,
}
impl<'a, S> FeatureCache<'a, S> {
    fn record_warnings(&mut self, op: &str, line: usize, events: &[k::WarningEvent]) {
        // Children finish first. Inherited identities have already been
        // recorded, even when a later operation emits exactly the same text.
        for event in events {
            if self.seen_warnings.insert(event.id) {
                self.sources.push(k::FeatureWarning {
                    definition: String::new(),
                    operation: op.into(),
                    line,
                    feature_index: self.count,
                    kernel_message: event.message.clone(),
                });
            }
        }
    }
    pub fn new(old: &'a [Node<S>]) -> Self {
        Self {
            old,
            profile: None,
            nodes: Vec::new(),
            reused: 0,
            fits: Default::default(),
            count: 0,
            sources: vec![],
            seen_warnings: Default::default(),
            lighten: vec![],
            alignments: vec![],
            pending_alignment: None,
        }
    }
}
impl<K: Kernel> Builder<'_, K> {
    pub fn solid(&mut self, v: &Value) -> Result<K::Shape> {
        let Some(profile) = self.cache.profile.as_ref() else {
            return self.build_solid(v);
        };
        let (before, count, reused) = (profile.accounted_ms, self.cache.count, self.cache.reused);
        let start = std::time::Instant::now();
        let s = self.build_solid(v)?;
        let elapsed = start.elapsed().as_secs_f64() * 1000.;
        let subtree = self.cache.count - count;
        if let Some(p) = &mut self.cache.profile {
            p.record(
                v.call()?,
                before,
                elapsed,
                subtree,
                self.cache.reused - reused == subtree,
            );
        }
        Ok(s)
    }
    fn build_solid(&mut self, v: &Value) -> Result<K::Shape> {
        let c = v.call()?;
        let start = self.cache.count;
        let budget = self.budget.get();
        if let Some((end, node)) = self
            .cache
            .old
            .iter()
            .enumerate()
            .rev()
            .find(|(_, n)| n.before == self.tags && dependencies::same_geometry(&n.key, v))
        {
            // Charge the same logical cost so a committed model can always be
            // replayed by a fresh worker under the same budget.
            self.charge(node.cost)?;
            self.cache.fits.borrow_mut().extend_from_slice(&node.fits);
            self.tags.clone_from(&node.after);
            self.cache.count += node.subtree;
            if self.cache.count > 4096 {
                return Err(Error::new("E_BUDGET", "geometry operation limit"));
            }
            self.cache.reused += node.subtree;
            let subtree = &self.cache.old[end + 1 - node.subtree..=end];
            self.cache
                .alignments
                .extend(subtree.iter().filter_map(|n| n.alignment));
            self.cache
                .lighten
                .extend(subtree.iter().filter_map(|n| n.lighten.clone()));
            let space = LIMIT - self.cache.nodes.len();
            self.cache.nodes.extend(subtree.iter().take(space).cloned());
            return Ok(node.shape.clone());
        }
        self.charge(1)?;
        let before = (start < LIMIT).then(|| self.tags.clone());
        let fit_start = self.cache.fits.borrow().len();
        let result = self
            .execute(c)
            .and_then(|shape| {
                if c.row_step() == Some(fanshape_lang::RowStep::Member)
                    && self.info(&shape)?.solids != 1
                {
                    return Err(Error::new(
                        "E_TOPOLOGY",
                        "fuse_rows expects one solid per row",
                    ));
                }
                Ok(shape)
            })
            .map_err(|mut e| {
                if e.line == 0
                    && let Some(site) = &c.expansion
                {
                    site.context(&mut e);
                }
                e.at(c.line, &c.name)
            })?;
        let alignment = self.cache.pending_alignment.take();
        self.cache.alignments.extend(alignment);
        self.cache.count += 1;
        self.cache
            .record_warnings(&c.name, c.line, self.kernel.warning_events(&result));
        if self.cache.count > 4096 {
            return Err(Error::new("E_BUDGET", "geometry operation limit"));
        }
        if self.cache.count <= LIMIT {
            self.cache.nodes.push(Node {
                key: v.clone(),
                shape: result.clone(),
                alignment,
                lighten: if c.name == "lighten" {
                    self.cache.lighten.last().cloned()
                } else {
                    None
                },
                before: before.unwrap_or_default(),
                after: self.tags.clone(),
                subtree: self.cache.count - start,
                cost: budget - self.budget.get(),
                fits: self.cache.fits.borrow()[fit_start..].to_vec(),
            });
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn same_boolean_message_is_attributed_to_each_emitting_feature_only() {
        let mut c = FeatureCache::<()>::new(&[]);
        let events = [12, 15].map(|id| k::WarningEvent {
            id,
            message: "cut: test warning".into(),
        });
        c.count = 3;
        c.record_warnings("cut", 2, &events[..1]);
        c.count = 5;
        c.record_warnings("cut", 3, &events);
        c.count = 6;
        c.record_warnings("move", 4, &events);
        assert_eq!(
            c.sources
                .iter()
                .map(|w| (w.feature_index, w.line, w.operation.as_str()))
                .collect::<Vec<_>>(),
            [(3, 2, "cut"), (5, 3, "cut")]
        );
    }
}
