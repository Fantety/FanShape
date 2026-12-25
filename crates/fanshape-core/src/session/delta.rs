//! A projection of an already checked full receipt. Never replay or validate a delta.
use super::*;
use fanshape_lang::PatchMap;

const DETAIL: usize = 32;

impl BuildReport {
    pub(super) fn delta(&self, old: &Self, edits: &PatchMap, base: u64) -> Json {
        let (edited, added): (Vec<_>, Vec<_>) =
            edits.edits.iter().partition(|e| e.kind == "extend");
        let names = |rows: &[&fanshape_lang::Edit]| {
            rows.iter()
                .take(DETAIL)
                .map(|e| e.name.clone())
                .collect::<Vec<_>>()
        };
        let visible = self.assembly.as_ref().map_or_else(
            || {
                self.rebuilt
                    .iter()
                    .filter(|n| self.parts.contains_key(*n))
                    .collect::<Vec<_>>()
            },
            |a| a.changed_instances.iter().collect(),
        );
        let changed: Vec<_> = self
            .params
            .iter()
            .filter(|(k, v)| old.params.get(*k) != Some(*v))
            .collect();
        let mut r = json!({"base_revision":base, "valid":self.valid,
            "edited": names(&edited), "added":names(&added), "changed":{},
            "rebuilt":&self.rebuilt[..self.rebuilt.len().min(DETAIL)],
            "reused_features":{},"parts":{},"validation":{},"unchanged":self.parts.len()-visible.len()});
        for (name, value) in changed.iter().take(DETAIL).copied() {
            r["changed"][name] = json!([old.params.get(name), value]);
        }
        for name in self.rebuilt.iter().take(DETAIL) {
            r["reused_features"][name] = json!(self.reused_features[name]);
            if let Some(stats) = self.sketch_solve.get(name) {
                r["sketch_solve"][name] = json!(stats);
            }
        }
        for &name in visible.iter().take(DETAIL) {
            let p = &self.parts[name];
            let mut data = json!({"size":p.size,"volume":p.volume,"centroid":p.centroid});
            if let Some(placement) = self.placements.get(name) {
                data["definition"] = json!(placement.definition);
                data["pose"] = json!({"origin":placement.origin,"u":placement.u,"v":placement.v});
                data["change"] = json!(
                    if self.reused_features.contains_key(&placement.definition) {
                        "definition_rebuilt"
                    } else {
                        "pose_only"
                    }
                );
            }
            r["parts"][name] = data;
            r["validation"][name] = json!(self.validation[name]);
        }
        // Truncation and reuse never silence warnings.
        for (name, validation) in &self.validation {
            if !validation.warnings.is_empty() && r["validation"].get(name).is_none() {
                r["warnings"][name] = json!(validation.warnings);
            }
        }
        if let Some(a) = &self.assembly {
            r["assembly"] = json!({"instances":a.instances,"dof":a.dof,"drift_dof":a.drift_dof,"redundant":a.redundant});
            let hidden: Vec<_> = added
                .iter()
                .filter(|e| e.kind == "part")
                .map(|e| &e.name)
                .collect();
            if !hidden.is_empty() {
                r["unplaced"] = json!(&hidden[..hidden.len().min(DETAIL)]);
            }
        }
        if !self.datum_warnings.is_empty() || !old.datum_warnings.is_empty() {
            r["datum_warnings"] = json!(self.datum_warnings);
        }
        if !self.readings.is_empty() {
            r["readings"] = json!(self.readings);
        }
        if !self.checks.is_empty() {
            r["checks"] = json!(self.checks);
        }
        for (key, total) in [
            ("parts", visible.len()),
            ("rebuilt", self.rebuilt.len()),
            ("edited", edited.len()),
            ("added", added.len()),
            ("changed", changed.len()),
        ] {
            if total > DETAIL {
                r["truncated"][key] = json!({"offset":0,"returned":DETAIL,"total":total});
                r["more"] = json!(
                    "inspect {} for geometry/validation, query kind=assembly for poses, kind=source with name for a declaration; export .iforge for full source"
                );
            }
        }
        r
    }
}
