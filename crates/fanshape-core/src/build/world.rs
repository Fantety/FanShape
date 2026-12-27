//! Materialize one candidate world. All downstream checks see this table,
//! never a mixture of candidate definitions and previously published poses.
use super::candidate::Candidate;
use crate::{Engine, Kernel, Part, Timer, assembly, assets};
use fanshape_lang::{Design, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Placement {
    pub definition: String,
    pub origin: [f64; 3],
    pub u: [f64; 3],
    pub v: [f64; 3],
}

pub(crate) struct World<S> {
    pub assembly: Option<assembly::Assembly>,
    pub summary: Option<Box<assembly::Summary>>,
    pub leaves: BTreeMap<String, assets::Leaf<S>>,
    pub parts: BTreeMap<String, Part<S>>,
    pub placements: BTreeMap<String, Placement>,
}

impl<S: Clone> World<S> {
    pub fn solve<K: Kernel<Shape = S>>(
        engine: &Engine<K>,
        design: &Design,
        staged: &mut Candidate<S>,
        include_poses: bool,
    ) -> Result<Self> {
        let timer = Timer::start(staged.timing.is_some());
        let assembly = assembly::Assembly::solve(design, &staged.frames, engine.assembly.as_ref())?;
        if let Some(t) = &mut staged.timing {
            t.assembly_solve_ms = timer.ms();
        }
        let mut parts = BTreeMap::new();
        let mut leaves = BTreeMap::new();
        let mut placements = BTreeMap::new();
        let summary = if let Some(scene) = &assembly {
            let mut changed = vec![];
            for (name, instance) in &scene.instances {
                let id = &instance.definition;
                let unchanged = engine
                    .assembly
                    .as_ref()
                    .and_then(|a| a.instances.get(name))
                    .is_some_and(|old| old.definition == *id && old.pose == instance.pose)
                    && !staged.reused.contains_key(id);
                let asset = staged.assets.get(id);
                let group = asset.filter(|a| !a.leaves.contains_key(""));
                let count = parts
                    .len()
                    .saturating_add(group.map_or(1, |g| g.leaves.len()));
                let b = fanshape_lang::ResourceBudget::current();
                b.check(
                    "assembly",
                    "world tables",
                    count.saturating_mul(2048),
                    b.bytes() / 2,
                )?;
                let mut insert = |path: String, leaf: assets::Leaf<S>| -> Result<()> {
                    let part = if unchanged {
                        engine.parts[&path].clone()
                    } else {
                        let solid = engine.place_timed(
                            &leaf.local.solid,
                            leaf.pose,
                            staged.timing.as_mut(),
                        )?;
                        changed.push(path.clone());
                        if include_poses {
                            placements.insert(
                                path.clone(),
                                Placement {
                                    definition: id.clone(),
                                    origin: leaf.pose.origin(),
                                    u: leaf.pose.u(),
                                    v: leaf.pose.v(),
                                },
                            );
                        }
                        Part {
                            solid,
                            tags: leaf.local.tags.clone(),
                            analysis: Default::default(),
                        }
                    };
                    leaves.insert(path.clone(), leaf);
                    parts.insert(path, part);
                    Ok(())
                };
                if let Some(group) = group {
                    for (child, local) in &group.leaves {
                        let mut leaf = local.clone();
                        leaf.pose = instance.pose.compose(local.pose);
                        insert(format!("{name}/{child}"), leaf)?;
                    }
                } else {
                    let mut leaf = asset
                        .map(|a| a.leaves[""].clone())
                        .unwrap_or_else(|| assets::Leaf::native(id, &staged.next[id].local));
                    leaf.pose = instance.pose;
                    leaf.definition = id.clone();
                    let line = design.instances[name].call()?.line;
                    insert(name.clone(), leaf).map_err(|e| e.at(line, name))?;
                }
            }
            changed.sort();
            Some(Box::new(
                scene.summary(design.parts.keys().cloned().collect(), changed),
            ))
        } else {
            for (name, def) in &staged.next {
                if !design.assets.contains_key(name) {
                    parts.insert(name.clone(), (*def.local).clone());
                    leaves.insert(name.clone(), assets::Leaf::native(name, &def.local));
                }
            }
            None
        };
        Ok(Self {
            assembly,
            summary,
            parts,
            leaves,
            placements,
        })
    }
}
