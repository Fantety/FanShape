use super::*;

/// Postorder nodes of the resolved expression DAG. The input and all tool
/// dependencies are part of `expr`. Tag bindings are also part of the key.
#[derive(Clone)]
pub(crate) struct Node<S> {
    expr: Value,
    shape: S,
    before: BTreeMap<String, u32>,
    after: BTreeMap<String, u32>,
    subtree: usize,
    cost: usize,
}
const LIMIT: usize = 64;
pub(crate) struct FeatureCache<'a, S> {
    old: &'a [Node<S>],
    pub nodes: Vec<Node<S>>,
    pub reused: usize,
    pub count: usize,
}
impl<'a, S> FeatureCache<'a, S> {
    pub fn new(old: &'a [Node<S>]) -> Self {
        Self {
            old,
            nodes: Vec::new(),
            reused: 0,
            count: 0,
        }
    }
}
impl<K: Kernel> Builder<'_, K> {
    pub fn solid(&mut self, v: &Value) -> Result<K::Shape> {
        let c = v.call()?;
        let start = self.cache.count;
        let budget = self.budget.get();
        if let Some((end, node)) = self
            .cache
            .old
            .iter()
            .enumerate()
            .rev()
            .find(|(_, n)| n.before == self.tags && dependencies::same(&n.expr, v))
        {
            // Charge the same logical cost so a committed model can always be
            // replayed by a fresh worker under the same budget.
            self.charge(node.cost)?;
            self.tags.clone_from(&node.after);
            self.cache.count += node.subtree;
            if self.cache.count > 4096 {
                return Err(Error::new("E_BUDGET", "geometry operation limit"));
            }
            self.cache.reused += node.subtree;
            let space = LIMIT - self.cache.nodes.len();
            self.cache.nodes.extend(
                self.cache.old[end + 1 - node.subtree..=end]
                    .iter()
                    .take(space)
                    .cloned(),
            );
            return Ok(node.shape.clone());
        }
        self.charge(1)?;
        let before = (start < LIMIT).then(|| self.tags.clone());
        let result = self.execute(c).map_err(|e| e.at(c.line, &c.name))?;
        self.cache.count += 1;
        if self.cache.count > 4096 {
            return Err(Error::new("E_BUDGET", "geometry operation limit"));
        }
        if self.cache.count <= LIMIT {
            self.cache.nodes.push(Node {
                expr: v.clone(),
                shape: result.clone(),
                before: before.unwrap_or_default(),
                after: self.tags.clone(),
                subtree: self.cache.count - start,
                cost: budget - self.budget.get(),
            });
        }
        Ok(result)
    }
}
