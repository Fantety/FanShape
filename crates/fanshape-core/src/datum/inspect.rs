//! Source-only queries. Never walk B-Rep topology or choose a default occurrence.
use super::*;
use crate::{DependencyDirection, Engine, Kernel, assembly::Instance};
use fanshape_lang::Reference;
use serde_json::{Value as Json, json};

fn applicable(space: &Space, name: &str, i: &Instance) -> bool {
    match space {
        Space::Part(owner) => owner == &i.definition,
        Space::Instance(owner) => owner == name,
        _ => false,
    }
}
fn projection_entry(out: &mut Json, r: &Resolved, name: &str, instance: &Instance) {
    let status = if applicable(&r.target, name, instance) {
        out["world_frame"] = json!(instance.pose.compose(r.frame));
        "solved_pose_times_local"
    } else {
        match r.target {
            Space::World => "already_world",
            Space::ConsumerDefined => "space_unspecified",
            _ => "owner_mismatch",
        }
    };
    out["projection"] =
        json!({"status":status,"instance":name,"definition":instance.definition,"read_only":true});
}
impl<K: Kernel> Engine<K> {
    pub(crate) fn solved_instance(&self, name: &str) -> Result<&Instance> {
        self.assembly
            .as_ref()
            .and_then(|a| a.instances.get(name))
            .ok_or_else(|| Error::new("E_DEPENDENCY", format!("expected instance: {name}")))
    }
    pub(crate) fn datum_inspect(
        &self,
        name: Option<&str>,
        instance: Option<&str>,
        offset: usize,
        limit: usize,
    ) -> Result<Json> {
        if let Some(n) = name
            && !self.datums.contains_key(n)
        {
            return Err(Error::new(
                "E_DEPENDENCY",
                format!("unknown source datum: {n}"),
            ));
        }
        let pose = instance
            .map(|n| self.solved_instance(n).map(|i| (n, i)))
            .transpose()?;
        let mut entries = BTreeMap::new();
        let total = if name.is_some() { 1 } else { self.datums.len() };
        for (n, datum) in self
            .datums
            .iter()
            .filter(|(n, _)| name.is_none_or(|key| key == *n))
            .skip(offset)
            .take(limit)
        {
            let mut out = json!(datum);
            if datum.resolved.target == Space::World {
                out["world_frame"] = json!(datum.resolved.frame);
            }
            if let Some((id, i)) = pose {
                projection_entry(&mut out, &datum.resolved, id, i);
            }
            let mut dependencies = vec![];
            let mut consumers = vec![];
            let mut aliases = vec![];
            for e in &self.sources.edges {
                if &e.from == n {
                    if e.kind == "consumed_by" {
                        consumers.push(e);
                    } else if e.kind == "depends_on" {
                        dependencies.push(e);
                    }
                }
                if &e.to == n && e.kind == "alias_of" {
                    aliases.push(&e.from);
                }
            }
            out["relation_counts"] = json!({"dependencies":dependencies.len(),"consumers":consumers.len(),"aliases":aliases.len()});
            // Bounded previews: dependencies provides fully pageable edges.
            out["depends_on"] = json!(dependencies.iter().take(32).collect::<Vec<_>>());
            out["consumed_by"] = json!(consumers.iter().take(32).collect::<Vec<_>>());
            out["aliases"] = json!(aliases.iter().take(32).collect::<Vec<_>>());
            entries.insert(n, out);
        }
        let warnings = self
            .datum_warnings
            .iter()
            .filter(|w| name.is_none_or(|n| w["datum"] == n))
            .collect::<Vec<_>>();
        Ok(
            json!({"schema":"fanshape.datums.v1","total":total,"offset":offset,"limit":limit,"entries":entries,"datum_warnings":warnings}),
        )
    }
    pub(crate) fn dependency_inspect(
        &self,
        name: &str,
        direction: DependencyDirection,
        offset: usize,
        limit: usize,
    ) -> Result<Json> {
        use DependencyDirection::*;
        let node = self.sources.nodes.get(name).ok_or_else(|| {
            Error::new(
                "E_DEPENDENCY",
                format!("unknown source declaration: {name}"),
            )
        })?;
        let mut edges = vec![];
        for edge in &self.sources.edges {
            let consumer = edge.kind == "consumed_by";
            let (up, down) = if consumer {
                (&edge.to, &edge.from)
            } else {
                (&edge.from, &edge.to)
            };
            if (direction != Downstream && up == name) || (direction != Upstream && down == name) {
                edges.push(edge);
            }
        }
        let mut projections = vec![];
        if let Some(scene) = &self.assembly {
            // Enumerate only the requested node's neighbors, never a Cartesian table.
            let mut add = |datum: &str, instance: &str| {
                projections.push(Reference {
                    from: datum.into(),
                    to: instance.into(),
                    kind: "projects_through",
                    path: "solved_pose".into(),
                    line: self.sources.nodes[instance].line,
                })
            };
            if direction != Upstream
                && let Some(d) = self.datums.get(name)
            {
                for (id, i) in &scene.instances {
                    if applicable(&d.resolved.target, id, i) {
                        add(name, id);
                    }
                }
            }
            if direction != Downstream
                && let Some(i) = scene.instances.get(name)
            {
                for (id, d) in &self.datums {
                    if applicable(&d.resolved.target, name, i) {
                        add(id, name);
                    }
                }
            }
        }
        edges.extend(&projections);
        edges.sort();
        let total = edges.len();
        let edges = edges
            .into_iter()
            .skip(offset)
            .take(limit)
            .collect::<Vec<_>>();
        let warnings = self
            .datum_warnings
            .iter()
            .filter(|w| w["datum"] == name || w["consumer"] == name)
            .collect::<Vec<_>>();
        Ok(
            json!({"schema":"fanshape.dependencies.v1","name":name,"node":node,"direction":direction,"offset":offset,"limit":limit,"total":total,"edges":edges,"datum_warnings":warnings}),
        )
    }
}
