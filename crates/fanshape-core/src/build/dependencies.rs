//! Resolved `Value`s share their source nodes. Walk each node once even when
//! several projections refer to a common layout, itself a projection of others.
use super::*;
use std::{collections::BTreeSet, sync::Arc};

// These addresses identify live nodes only during this compilation. Keep the
// resolved design alive until the last dependent definition has been built.
pub(crate) type Links<S> = BTreeMap<*const Call, std::rc::Rc<crate::Definition<S>>>;

pub(crate) enum Step<'a> {
    Part(&'a String),
    Datum(&'a Call),
}

pub(crate) fn order<'a>(
    parts: &'a BTreeMap<String, Value>,
    extra: impl Iterator<Item = &'a Value>,
) -> Result<Vec<Step<'a>>> {
    Schedule::default().extend(parts.iter(), extra)
}

/// Resume postorder across numeric boundaries. Earlier roots remain alive in
/// the compiler's ready part table, so these identities span exactly one build.
#[derive(Default)]
pub(super) struct Schedule {
    calls: BTreeSet<*const Call>,
    lists: BTreeSet<*const Vec<Value>>,
}
impl Schedule {
    pub(super) fn extend<'a>(
        &mut self,
        parts: impl Iterator<Item = (&'a String, &'a Value)>,
        extra: impl Iterator<Item = &'a Value>,
    ) -> Result<Vec<Step<'a>>> {
        let mut roots = BTreeMap::<_, Vec<_>>::new();
        let mut ordered = Vec::new();
        let mut pending = Vec::new();
        for (name, v) in parts {
            let key = std::ptr::from_ref(v.call()?);
            if self.calls.contains(&key) {
                // A new part can alias a previously visited (even anonymous) root.
                ordered.push(Step::Part(name));
            } else {
                roots.entry(key).or_default().push(name);
                pending.push((v, false));
            }
        }
        pending.reverse();
        pending.extend(extra.map(|v| (v, false)));
        while let Some((v, done)) = pending.pop() {
            match v {
                Value::List(items) if self.lists.insert(Arc::as_ptr(items)) => {
                    pending.extend(items.iter().map(|v| (v, false)));
                }
                Value::Call(c) => {
                    let key = Arc::as_ptr(c);
                    if done {
                        if c.is_datum() {
                            ordered.push(Step::Datum(c));
                        }
                        if let Some(names) = roots.remove(&key) {
                            ordered.extend(names.into_iter().map(Step::Part));
                        }
                    } else if self.calls.insert(key) {
                        pending.push((v, true));
                        pending.extend(c.input.iter().chain(c.args.values()).map(|v| (v, false)));
                    }
                }
                _ => (),
            }
        }
        Ok(ordered)
    }
}

/// Structural comparison across two compilations, without expanding a shared
/// subtree exponentially. Addresses avoid duplicate work; they never decide
/// equality between revisions. Source positions belong to the current expression
/// graph, never to the geometry returned by this comparison.
pub(crate) fn same_geometry(a: &Value, b: &Value) -> bool {
    let mut seen = BTreeSet::new();
    let mut lists = BTreeSet::new();
    let mut pairs = vec![(a, b)];
    while let Some((a, b)) = pairs.pop() {
        match (a, b) {
            (Value::Num(x), Value::Num(y)) if x.to_bits() == y.to_bits() => (),
            (Value::Function(x), Value::Function(y)) if x.same_program(y) => (),
            (Value::Text(x), Value::Text(y)) if x == y => (),
            (Value::Symbol(x), Value::Symbol(y)) if x == y => (),
            (Value::List(x), Value::List(y)) if x.len() == y.len() => {
                if lists.insert((Arc::as_ptr(x), Arc::as_ptr(y))) {
                    pairs.extend(x.iter().zip(y.iter()));
                }
            }
            (Value::Call(x), Value::Call(y)) => {
                if !seen.insert((Arc::as_ptr(x), Arc::as_ptr(y))) {
                    continue;
                }
                if x.name != y.name
                    || x.row_step() != y.row_step()
                    || (matches!(
                        x.name.as_str(),
                        "datum_plane" | "datum_axis" | "datum_child"
                    ) && x.references.get("part") != y.references.get("part"))
                    || x.input.is_some() != y.input.is_some()
                    || !x.args.keys().eq(y.args.keys())
                {
                    return false;
                }
                pairs.extend(x.input.iter().zip(y.input.iter()));
                if x.name == "asset" {
                    // File identity includes the format, but not the presenting path.
                    let format = |c: &Call| {
                        c.args["path"]
                            .text()
                            .unwrap()
                            .rsplit('.')
                            .next()
                            .unwrap()
                            .to_ascii_lowercase()
                            .replace("stp", "step")
                    };
                    if format(x) != format(y) {
                        return false;
                    }
                    pairs.extend(
                        x.args
                            .iter()
                            .filter(|(k, _)| k.as_str() != "path")
                            .map(|(k, v)| (v, &y.args[k])),
                    );
                } else {
                    pairs.extend(x.args.values().zip(y.args.values()));
                }
            }
            _ => return false,
        }
    }
    true
}
