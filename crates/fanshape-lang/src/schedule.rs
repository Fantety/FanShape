//! Resolve declaration references before evaluating expressions. Name chains do
//! not consume the expression stack; draft queries visit only reachable names.
use super::*;
use std::collections::BTreeSet;

fn inputs<'a>(root: &'a Expr, defs: &BTreeMap<String, Def>) -> Vec<&'a str> {
    let mut pending = vec![root];
    let mut names = vec![];
    while let Some(e) = pending.pop() {
        match &e.kind {
            Kind::Number(_) => (),
            Kind::Name(n) => {
                if defs.contains_key(n) {
                    names.push(n.as_str())
                }
            }
            Kind::List(items) => pending.extend(items),
            Kind::Binary(_, a, b) => pending.extend([a.as_ref(), b.as_ref()]),
            Kind::Call(n, args) => {
                let op = registry::lookup(n);
                for (i, (k, value)) in args.iter().enumerate() {
                    let p = op.and_then(|op| {
                        if k.is_empty() {
                            op.params.get(i)
                        } else {
                            op.parameter(k).ok()
                        }
                    });
                    if let Some(p) = p {
                        if p.literal_list() || matches!(&value.kind, Kind::Name(s) if p.literal(s))
                        {
                            continue;
                        }
                        if p.opening_list()
                            && let Kind::List(items) = &value.kind
                        {
                            pending.extend(
                                items
                                    .iter()
                                    .filter(|e| !matches!(&e.kind, Kind::Name(s) if p.literal(s))),
                            );
                            continue;
                        }
                    }
                    pending.push(value);
                }
            }
        }
    }
    names
}

pub(super) fn order<'a>(
    defs: &'a BTreeMap<String, Def>,
    only: Option<&str>,
) -> Result<Vec<&'a String>> {
    let mut done = BTreeSet::new();
    let mut active = BTreeSet::new();
    let mut path = vec![];
    let mut result = vec![];
    for root in defs.keys().filter(|k| only.is_none_or(|n| n == *k)) {
        let mut stack = vec![(root, false)];
        while let Some((name, exit)) = stack.pop() {
            if exit {
                active.remove(name);
                path.pop();
                done.insert(name);
                result.push(name);
                continue;
            }
            if done.contains(name) {
                continue;
            }
            if !active.insert(name) {
                let start = path.iter().position(|n| n == name).unwrap_or(0);
                path.push(name.as_str());
                return Err(Error::new(
                    "E_DEPENDENCY",
                    format!("circular dependency: {}", path[start..].join(" -> ")),
                )
                .at(defs[name].expr.line, name));
            }
            path.push(name.as_str());
            stack.push((name, true));
            for dep in inputs(&defs[name].expr, defs) {
                stack.push((defs.get_key_value(dep).unwrap().0, false));
            }
        }
    }
    Ok(result)
}
