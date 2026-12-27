use super::*;
use fanshape_kernel::ProductLink;
use std::collections::BTreeSet;

pub(super) fn inspect<K: Kernel>(k: &K, src: &Snapshot, format: Format) -> Result<Json> {
    if !matches!(format, Format::Step) {
        return Err(invalid("product tree requires a STEP/STP file"));
    }
    let cache = cache::Cache::new(&src.digest, src.ext);
    let load = || cache.json::<Vec<ProductLink>>("tree");
    let links = if let Some(links) = load() {
        links
    } else {
        let _lock = cache.lock()?;
        if let Some(links) = load() {
            links
        } else {
            let _time = crate::performance::span("step_structure_ms");
            let links = k.product_tree(&src.copy).map_err(asset_error)?;
            cache.store("tree", &serde_json::to_vec(&links).map_err(asset_error)?)?;
            links
        }
    };
    let products = links
        .iter()
        .filter(|l| l.parent == 0)
        .map(|l| (l.id, &l.name))
        .collect::<BTreeMap<_, _>>();
    let mut children = BTreeMap::<u32, Vec<&ProductLink>>::new();
    let mut roots = products.keys().copied().collect::<BTreeSet<_>>();
    for l in links.iter().filter(|l| l.parent != 0) {
        if !products.contains_key(&l.child) || !products.contains_key(&l.parent) {
            return Err(asset_error("unresolved product link"));
        }
        roots.remove(&l.child);
        children.entry(l.parent).or_default().push(l);
    }
    if roots.is_empty() {
        return Err(asset_error(
            "no unambiguous STEP product roots; use reference",
        ));
    }
    let mut stack = roots
        .iter()
        .rev()
        .map(|&id| (id, vec![id], None))
        .collect::<Vec<_>>();
    let mut nodes = Vec::new();
    let mut visited = BTreeSet::new();
    let budget = fanshape_lang::ResourceBudget::current();
    while let Some((id, path, name)) = stack.pop() {
        if path.len() > 33 {
            return Err(asset_error("cyclic or over-depth STEP structure"));
        }
        budget.check(
            "tree",
            "expanded nodes",
            (nodes.len() + stack.len() + 1) * 2048,
            budget.bytes() / 4,
        )?;
        visited.insert(id);
        let kids = children.get(&id).map_or(&[][..], Vec::as_slice);
        nodes.push(json!({"path":path,"product":id,"name":products[&id],"occurrence_name":name,"children":kids.len()}));
        for l in kids.iter().rev() {
            let mut p = path.clone();
            p.push(l.id);
            stack.push((l.child, p, Some(&l.name)));
        }
    }
    if visited.len() != products.len() {
        return Err(asset_error("disconnected cycle in product links"));
    }
    Ok(
        json!({"mode":"tree","scope":"step_product_links","verified":false,"geometry_loaded":false,
        "asset":{"format":src.ext,"sha256":src.digest,"bytes":src.bytes},"products":products.len(),"roots":roots,"total":nodes.len(),"nodes":nodes}),
    )
}
