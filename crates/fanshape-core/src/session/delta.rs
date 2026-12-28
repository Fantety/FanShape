//! Both edit views project the same facts from complete, checked receipts.
//! Nothing in a projection participates in validation, commit or replay.
use super::*;
use fanshape_lang::PatchMap;

const DETAIL: usize = 32;

struct ChangeSet<'a> {
    old: &'a BuildReport,
    current: &'a BuildReport,
    params: Vec<(&'a str, Option<f64>, f64)>,
    visible: Vec<&'a String>,
}

impl BuildReport {
    pub(super) fn project_changes(&self, old: &Self, edits: Option<&PatchMap>, base: u64) -> Json {
        let changes = ChangeSet::between(old, self);
        let mut reply = json!({"valid": self.valid,"changed":{},"parts":{},"validation":{}});
        let limit = if edits.is_some() { DETAIL } else { usize::MAX };
        for &(name, before, after) in changes.params.iter().take(limit) {
            reply["changed"][name] = json!([before, after]);
        }
        for &name in changes.visible.iter().take(limit) {
            reply["parts"][name] = changes.part(name, edits.is_some());
            if self.assembly.is_some() || edits.is_some() {
                reply["validation"][name] = json!(self.validation[name]);
            }
        }
        if let Some(map) = edits {
            changes.patch(&mut reply, map, base);
        } else {
            changes.ordinary(&mut reply);
        }
        if !self.datum_warnings.is_empty() || !old.datum_warnings.is_empty() {
            reply["datum_warnings"] = json!(self.datum_warnings);
        }
        if !self.readings.is_empty() {
            reply["readings"] = json!(self.readings);
        }
        if !self.checks.is_empty() {
            reply["checks"] = json!(self.checks);
        }
        reply
    }
}

impl<'a> ChangeSet<'a> {
    fn between(old: &'a BuildReport, current: &'a BuildReport) -> Self {
        let params = current
            .params
            .iter()
            .filter_map(|(name, &after)| {
                let before = old.params.get(name).copied();
                (before != Some(after)).then_some((name.as_str(), before, after))
            })
            .collect();
        // A changed pose is visible even with no rebuild. Unplaced definitions
        // and dependency-only changes never count as world occurrences.
        let visible = match &current.assembly {
            Some(scene) => scene.changed_instances.iter().collect(),
            None => current
                .rebuilt
                .iter()
                .filter(|name| current.parts.contains_key(*name))
                .collect(),
        };
        Self {
            old,
            current,
            params,
            visible,
        }
    }

    fn part(&self, name: &str, patch: bool) -> Json {
        let report = self.current;
        let p = &report.parts[name];
        let mut data = json!({"size":p.size,"volume":p.volume});
        if !patch {
            data["previous_volume"] = json!(self.old.parts.get(name).map(|s| s.volume));
        }
        if patch || report.assembly.is_some() {
            data["centroid"] = json!(p.centroid);
        }
        if let Some(placement) = report.placements.get(name) {
            data["definition"] = json!(placement.definition);
            data["pose"] = json!({"origin":placement.origin,"u":placement.u,"v":placement.v});
            data["change"] = json!(
                if report.reused_features.contains_key(&placement.definition) {
                    "definition_rebuilt"
                } else {
                    "pose_only"
                }
            );
        }
        data
    }

    fn ordinary(&self, r: &mut Json) {
        let report = self.current;
        r["reused_features"] = json!(report.reused_features);
        if !report.sketch_solve.is_empty() {
            r["sketch_solve"] = json!(report.sketch_solve);
        }
        if let Some(scene) = &report.assembly {
            r["assembly"] = json!(scene);
            r["rebuilt"] = json!(report.rebuilt);
        } else {
            // Public compatibility: non-assembly set includes every validation.
            r["validation"] = json!(report.validation);
        }
    }

    fn patch(&self, r: &mut Json, edits: &PatchMap, base: u64) {
        let report = self.current;
        let (edited, added): (Vec<_>, Vec<_>) =
            edits.edits.iter().partition(|e| e.kind == "extend");
        let names = |rows: &[&fanshape_lang::Edit]| {
            rows.iter()
                .take(DETAIL)
                .map(|e| e.name.clone())
                .collect::<Vec<_>>()
        };
        r["base_revision"] = json!(base);
        r["edited"] = json!(names(&edited));
        r["added"] = json!(names(&added));
        r["unchanged"] = json!(report.parts.len() - self.visible.len());
        r["rebuilt"] = json!(&report.rebuilt[..report.rebuilt.len().min(DETAIL)]);
        r["reused_features"] = json!({});
        for name in report.rebuilt.iter().take(DETAIL) {
            r["reused_features"][name] = json!(report.reused_features[name]);
            if let Some(stats) = report.sketch_solve.get(name) {
                r["sketch_solve"][name] = json!(stats);
            }
        }
        // Truncation and reuse never silence warnings.
        for (name, validation) in &report.validation {
            if !validation.warning_sources.is_empty() && r["validation"].get(name).is_none() {
                r["warning_sources"][name] = json!(validation.warning_sources);
            }
            if !validation.warnings.is_empty() && r["validation"].get(name).is_none() {
                r["warnings"][name] = json!(validation.warnings);
            }
        }
        if let Some(a) = &report.assembly {
            r["assembly"] = json!({"instances":a.instances,"dof":a.dof,"drift_dof":a.drift_dof,"redundant":a.redundant});
            let hidden: Vec<_> = added
                .iter()
                .filter(|e| e.kind == "part")
                .take(DETAIL)
                .map(|e| &e.name)
                .collect();
            if !hidden.is_empty() {
                r["unplaced"] = json!(hidden);
            }
        }
        for (key, total) in [
            ("parts", self.visible.len()),
            ("rebuilt", report.rebuilt.len()),
            ("edited", edited.len()),
            ("added", added.len()),
            ("changed", self.params.len()),
        ] {
            if total > DETAIL {
                r["truncated"][key] = json!({"offset":0,"returned":DETAIL,"total":total});
                r["more"] = json!(
                    "inspect {} for geometry/validation, query kind=assembly for poses, kind=source with name for a declaration; export .iforge for full source"
                );
            }
        }
    }
}
