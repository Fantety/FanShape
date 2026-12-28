//! Source relationships are recorded before numeric folding or Arc sharing.
//! Scheduling uses only value dependencies, never ownership metadata.
use super::*;
use std::collections::BTreeSet;

#[derive(Debug, Default, Serialize)]
pub struct SourceGraph {
    pub nodes: BTreeMap<String, Declaration>,
    pub edges: Vec<Reference>,
}
#[derive(Debug, Serialize)]
pub struct Declaration {
    pub kind: String,
    pub line: usize,
    pub operation: Option<String>,
}
#[derive(Debug, Serialize, PartialEq, Eq, PartialOrd, Ord)]
pub struct Reference {
    pub from: String,
    pub to: String,
    pub kind: &'static str,
    pub path: String,
    pub line: usize,
}
impl SourceGraph {
    pub(super) fn collect(bindings: &Graph<'_>) -> Self {
        let defs = bindings.defs;
        let mut graph = Self::default();
        for binding in bindings.radii.values() {
            graph.nodes.insert(
                binding.name.clone(),
                Declaration {
                    kind: "radius".into(),
                    line: binding.line,
                    operation: None,
                },
            );
            for (path, target) in [
                ("radius.part", &binding.part),
                ("radius.selector", &binding.selector),
            ] {
                graph.edges.push(Reference {
                    from: binding.name.clone(),
                    to: target.clone(),
                    kind: "depends_on",
                    path: path.into(),
                    line: binding.line,
                });
            }
        }
        for (name, def) in defs {
            let root = &def.expr;
            graph.nodes.insert(
                name.clone(),
                Declaration {
                    kind: def.decl.clone(),
                    line: def.line,
                    operation: match &root.kind {
                        Kind::Call(n, _) => Some(n.clone()),
                        Kind::Binary('|', _, right) => {
                            if let Kind::Call(n, _) = &right.kind {
                                Some(n.clone())
                            } else {
                                None
                            }
                        }
                        _ => None,
                    },
                },
            );
            let mut pending = vec![(root, String::new())];
            let mut edge = |target: &str, kind, path: String, line| {
                graph.edges.push(Reference {
                    from: name.clone(),
                    to: target.into(),
                    kind,
                    path,
                    line,
                });
            };
            while let Some((expr, path)) = pending.pop() {
                match &expr.kind {
                    Kind::Number(_) | Kind::Text(_) => (),
                    Kind::Name(n) => {
                        if bindings.declared(n) && !def.formals.contains(n) {
                            let alias = path.is_empty() && def.decl == "let";
                            edge(
                                n,
                                if alias { "alias_of" } else { "depends_on" },
                                path,
                                expr.line,
                            );
                        }
                    }
                    Kind::List(items) => {
                        for (i, item) in items.iter().enumerate() {
                            let suffix = if matches!(item.kind, Kind::Call(..) | Kind::Binary(..)) {
                                "."
                            } else {
                                ""
                            };
                            pending.push((item, format!("{path}[{i}]{suffix}")));
                        }
                    }
                    Kind::Binary(op, a, b) => {
                        pending.push((
                            a,
                            format!("{path}{}", if *op == '|' { "input." } else { "lhs." }),
                        ));
                        pending.push((
                            b,
                            if *op == '|' {
                                path
                            } else {
                                format!("{path}rhs.")
                            },
                        ));
                    }
                    Kind::Call(n, args) => {
                        let op = if defs.get(n).is_some_and(|d| !d.formals.is_empty()) {
                            edge(n, "depends_on", format!("{path}function"), expr.line);
                            None
                        } else {
                            registry::lookup(n)
                        };
                        for (i, (k, v)) in args.iter().enumerate() {
                            let p = op.and_then(|op| {
                                if k.is_empty() {
                                    op.params.get(i)
                                } else {
                                    op.parameter(k).ok()
                                }
                            });
                            let role = p.map_or_else(|| i.to_string(), |p| p.name.to_owned());
                            let arg = format!("{path}{n}.{role}");
                            if let Some(p) = p {
                                if p.literal_list() {
                                    continue;
                                }
                                if let Kind::Name(s) = &v.kind
                                    && p.literal_in(n, s, bindings)
                                {
                                    if n == "fuse_rows" && role == "shape" {
                                        edge(s, "depends_on", arg, v.line);
                                    } else if n == "datum" && role == "owner" {
                                        edge(s, "owned_by", arg, v.line);
                                    } else if (matches!(n.as_str(), "place" | "place_array")
                                        && role == "part")
                                        || (op.is_some_and(|o| o.output == registry::Output::Mate)
                                            && matches!(role.as_str(), "a" | "b"))
                                    {
                                        edge(s, "depends_on", arg, v.line);
                                    }
                                    continue;
                                }
                                if p.opening_list()
                                    && let Kind::List(items) = &v.kind
                                {
                                    for (index, item) in items.iter().enumerate() {
                                        if !matches!(&item.kind,Kind::Name(s) if p.literal(s)) {
                                            pending.push((item, format!("{arg}[{index}].")));
                                        }
                                    }
                                    continue;
                                }
                            }
                            pending.push((
                                v,
                                if matches!(v.kind, Kind::Call(..) | Kind::Binary(..)) {
                                    format!("{arg}.")
                                } else {
                                    arg
                                },
                            ));
                        }
                    }
                }
            }
        }
        for edge in &mut graph.edges {
            edge.path = edge.path.trim_end_matches('.').to_owned();
        }
        graph.edges.sort();
        graph.edges.dedup();
        graph
    }
    pub(super) fn order<'a>(
        &'a self,
        only: Option<&str>,
        bindings: &Graph<'_>,
    ) -> Result<Vec<(&'a String, bool)>> {
        let mut inputs = BTreeMap::<_, Vec<_>>::new();
        for e in &self.edges {
            if e.kind != "owned_by"
                && let Some((dep, _)) = self.nodes.get_key_value(&e.to)
            {
                inputs.entry(&e.from).or_default().push(dep);
            }
        }
        let mut numeric: BTreeSet<_> = bindings.radii.keys().copied().collect();
        let mut done = BTreeSet::new();
        let mut active = BTreeSet::new();
        let mut path = vec![];
        let mut result = vec![];
        for root in self.nodes.keys().filter(|k| only.is_none_or(|n| n == *k)) {
            let mut stack = vec![(root, false)];
            while let Some((name, exit)) = stack.pop() {
                if exit {
                    active.remove(name);
                    path.pop();
                    done.insert(name);
                    // A completed part is a solid, not a numeric alias. Neither
                    // ownership nor placing a driven part propagates a scalar.
                    let driven = !numeric.is_empty()
                        && inputs.get(name).is_some_and(|deps| {
                            deps.iter().any(|dep| numeric.contains(dep.as_str()))
                        });
                    if driven {
                        let node = &self.nodes[name];
                        match node.kind.as_str() {
                            "let" | "template" => {
                                numeric.insert(name.as_str());
                            }
                            "param" | "instance" | "mate" => {
                                return Err(Error::new(
                                    "E_DEPENDENCY",
                                    "measured dimensions cannot drive parameters or assembly expressions",
                                ).at(node.line, name));
                            }
                            _ => (),
                        }
                    }
                    result.push((name, driven));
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
                    .at(self.nodes[name].line, name));
                }
                path.push(name.as_str());
                stack.push((name, true));
                if let Some(deps) = inputs.get(name) {
                    stack.extend(deps.iter().map(|dep| (*dep, false)));
                }
            }
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserves_direct_sources_but_not_sketch_ids_or_axis_literals() {
        let d=compile("param z=2;param a=4;let v=2*a;let f=datum((v,0,0),space=part,owner=p);let alias=f;let rel=datum_relative(alias,axis=z);let s=sketch([pt(a,0,0)],[],frame=rel);part p=extrude(s,z);instance i=place(p)".into()).unwrap();
        let edges = &d.graph.edges;
        let has = |from, to, kind, path| {
            edges
                .iter()
                .any(|e| e.from == from && e.to == to && e.kind == kind && e.path == path)
        };
        assert!(has("alias", "f", "alias_of", ""));
        assert!(has("f", "p", "owned_by", "datum.owner"));
        assert!(has("i", "p", "depends_on", "place.part"));
        assert!(has("f", "v", "depends_on", "datum.origin[0]"));
        assert!(has("s", "rel", "depends_on", "sketch.frame"));
        assert!(
            !edges
                .iter()
                .any(|e| (e.to == "a" && e.from == "s") || (e.to == "z" && e.from == "rel"))
        );
    }
}
