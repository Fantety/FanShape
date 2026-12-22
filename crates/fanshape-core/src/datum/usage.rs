//! Check actual consumption sites independently of the geometry cache. Ownership
//! is never a reason to transform, suppress or repair a numerically valid pose.
use super::*;
use fanshape_lang::{Design, Reference};
use serde_json::{Value as Json, json};
use std::collections::BTreeSet;
use std::sync::Arc;

#[derive(Default)]
struct Audit {
    warnings: Vec<Json>,
    uses: Vec<Reference>,
    unspecified: Option<Json>,
    unknown_count: usize,
    seen: HashMap<*const Call, Space>,
    mixed: BTreeSet<*const Call>,
    omitted: usize,
}
impl Audit {
    fn warn(&mut self, code: &str, mut evidence: Json) {
        // Diagnostics share the worker response with the commit receipt.
        if self.warnings.len() >= 256 {
            self.omitted += 1;
            return;
        }
        evidence["code"] = json!(code);
        self.warnings.push(evidence);
    }
    fn check(
        &mut self,
        d: &Design,
        reader: &Reader,
        consumer: &str,
        call: &Call,
        path: &str,
        slot: &str,
    ) -> Result<()> {
        let Some(arg) = call.args.get(slot) else {
            return Ok(());
        };
        let input = arg.call()?;
        let resolved = reader.get(input)?;
        let name = call.references.get(slot);
        let path = format!("{path}{}.{slot}", call.name);
        if let Some(name) = name {
            self.uses.push(Reference {
                kind: "consumed_by",
                from: name.clone(),
                to: consumer.into(),
                line: call.line,
                path: path.clone(),
            });
        }
        let placement = call.name == "place";
        let endpoint = match slot {
            "fa" => Some(call.arg("a")?.symbol()?),
            "fb" => Some(call.arg("b")?.symbol()?),
            _ if placement => Some(consumer),
            _ => None,
        };
        let definition = if let Some(instance) = endpoint {
            d.instances[instance].call()?.arg("part")?.symbol()?
        } else {
            consumer
        };
        let local = Space::Part(definition.into());
        let expected = if placement {
            Space::World
        } else {
            local.clone()
        };
        let evidence = |actual: &Space, expected: &Space, role: &str| {
            json!({
                "datum":name,"declaration_line":name.map_or(input.line,|n|d.graph.nodes[n].line),"source_line":input.line,
                "consumer":consumer,"consumer_line":call.line,"path":path,"role":role,
                "actual":actual,"expected":expected,"instance":endpoint,"definition":definition
            })
        };
        let mut check = |actual: &Space, want: &Space, role: &str, mut node: &Call| -> Result<()> {
            let reason = match actual {
                Space::ConsumerDefined => {
                    self.unknown_count += 1;
                    if self.unspecified.is_none() {
                        self.unspecified = Some(evidence(actual, want, role));
                    }
                    while node.name == "datum_relative" {
                        node = node.arg("base")?.call()?;
                    }
                    if node.name == "datum_align" {
                        node = node
                            .arg(if role == "local" { "local" } else { "target" })?
                            .call()?;
                    }
                    let id = std::ptr::from_ref(node);
                    if let Some(first) = self.seen.get(&id)
                        && first != want
                        && self.mixed.insert(id)
                    {
                        let mut event = evidence(actual, want, role);
                        event["also_used_in"] = json!(first);
                        self.warn("W_DATUM_MIXED_USAGE", event);
                    }
                    self.seen.entry(id).or_insert_with(|| want.clone());
                    return Ok(());
                }
                _ if actual == want => return Ok(()),
                Space::Instance(id)
                    if matches!(want, Space::Part(_)) && endpoint == Some(id.as_str()) =>
                {
                    return Ok(());
                }
                Space::Instance(_) if endpoint.is_some() && matches!(want, Space::Part(_)) => {
                    "W_DATUM_OWNER_MISMATCH"
                }
                Space::Part(_) if matches!(want, Space::Part(_)) => "W_DATUM_OWNER_MISMATCH",
                _ => "W_DATUM_SPACE_MISMATCH",
            };
            self.warn(reason, evidence(actual, want, role));
            Ok(())
        };
        check(
            &resolved.target,
            &expected,
            if resolved.mapping_from.is_some() {
                "target"
            } else {
                slot
            },
            input,
        )?;
        if placement && let Some(from) = &resolved.mapping_from {
            check(from, &local, "local", input)?;
        }
        if placement
            && !d.mates.iter().any(|(_, v)| {
                v.call().is_ok_and(|m| {
                    m.name == "ground" && m.symbol("a", "").is_ok_and(|n| n == consumer)
                })
            })
            && (resolved.mapping_from.is_some() || matches!(resolved.target, Space::Instance(_)))
        {
            self.warn(
                "W_DATUM_SEED_ONLY",
                evidence(&resolved.target, &expected, slot),
            );
        }
        Ok(())
    }
}

pub(crate) fn audit(d: &Design, reader: &Reader) -> Result<(Vec<Json>, Vec<Reference>)> {
    let mut audit = Audit::default();
    // Direct source use (including base/local/target and shared profiles) is
    // distinct from an eventual concrete part or joint consumption site.
    for e in &d.graph.edges {
        if e.kind == "depends_on" && d.datums.contains_key(&e.to) {
            audit.uses.push(Reference {
                from: e.to.clone(),
                to: e.from.clone(),
                line: e.line,
                path: e.path.clone(),
                kind: "consumed_by",
            });
        }
    }
    for (name, v) in &d.instances {
        audit.check(d, reader, name, v.call()?, "", "frame")?;
    }
    for (name, v) in &d.mates {
        for slot in ["fa", "fb"] {
            audit.check(d, reader, name, v.call()?, "", slot)?;
        }
    }
    // A reusable sketch/section may have many owners. Visit shared values once
    // per definition, stopping at nested definition boundaries and datum DAGs.
    let roots: BTreeSet<_> = d
        .parts
        .values()
        .filter_map(|v| v.call().ok().map(std::ptr::from_ref))
        .collect();
    for (name, root) in &d.parts {
        let mut calls = BTreeSet::new();
        let mut lists = BTreeSet::new();
        let mut stack = vec![(root, String::new())];
        while let Some((v, path)) = stack.pop() {
            match v {
                Value::Call(c) if calls.insert(Arc::as_ptr(c)) => {
                    if c.is_datum() || (!path.is_empty() && roots.contains(&Arc::as_ptr(c))) {
                        continue;
                    }
                    if matches!(c.name.as_str(), "sketch" | "section") {
                        audit.check(d, reader, name, c, &path, "frame")?;
                    }
                    for (key, arg) in &c.args {
                        if key != "frame" {
                            stack.push((arg, format!("{path}{}.{key}.", c.name)));
                        }
                    }
                    if let Some(child) = &c.input {
                        stack.push((child, format!("{path}input.")));
                    }
                }
                Value::List(items) if lists.insert(Arc::as_ptr(items)) => {
                    for (i, x) in items.iter().enumerate().rev() {
                        stack.push((x, format!("{}[{i}].", path.trim_end_matches('.'))));
                    }
                }
                _ => (),
            }
        }
    }
    if let Some(mut item) = audit.unspecified.take() {
        item["count"] = json!(audit.unknown_count);
        audit.warn("W_DATUM_SPACE_UNSPECIFIED", item);
    }
    if audit.omitted > 0 {
        audit
            .warnings
            .push(json!({"code":"W_DATUM_WARNINGS_TRUNCATED","omitted":audit.omitted}));
    }
    Ok((audit.warnings, audit.uses))
}
