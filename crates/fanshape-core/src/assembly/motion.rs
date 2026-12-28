//! Read-only samples. Only successful solves become local seeds. No frame,
//! even on error, is ever published into the engine or the session history.
use super::*;
use crate::{
    Engine, Motion,
    proximity::{self, State},
    query,
};
use fanshape_kernel::Kernel;
use std::collections::BTreeSet;

struct Driver {
    mate: usize,
    channel: usize,
    start: f64,
    end: f64,
}
impl Assembly {
    fn drivers(&self, q: &Motion) -> Result<Vec<Driver>> {
        if !(2..=128).contains(&q.steps) || !(1..=16).contains(&q.drives.len()) {
            return Err(Error::new(
                "E_BUDGET",
                "motion requires 2..128 samples and 1..16 drives",
            )
            .with_suggestion(
                "adjust steps and drives; inspect assembly for joint coordinates (topic=motion)",
            ));
        }
        if !q.duration.is_finite() || q.duration <= 0. {
            return Err(invalid("duration must be positive seconds"));
        }
        let mut used = BTreeSet::new();
        let mut drivers = vec![];
        for d in &q.drives {
            let Some((mate, joint)) = self
                .constraints
                .iter()
                .enumerate()
                .find_map(|(i, m)| (m.name == d.joint).then_some((i, m.joint.as_ref()?)))
            else {
                let joints = self.constraints.iter().filter(|m| m.joint.is_some());
                return Err(Error::selection(
                    &format!("assembly/joints/{}", d.joint),
                    joints.clone().count(),
                    joints.map(|m| m.name.clone()),
                    "inspect kind=assembly and select a joint mate",
                ));
            };
            let Some(channel) = joint
                .coordinates
                .iter()
                .position(|c| c.name == d.coordinate)
            else {
                return Err(Error::selection(
                    &format!("assembly/joints/{}/coordinates", d.joint),
                    joint.coordinates.len(),
                    joint.coordinates.iter().map(|c| c.name.into()),
                    "choose a coordinate supported by this joint",
                ));
            };
            if !used.insert((mate, channel)) {
                return Err(invalid("duplicate motion drive"));
            }
            let end = match (d.to, d.rate) {
                (Some(to), None) => to,
                (None, Some(rate)) => d.from + q.duration * rate,
                _ => return Err(invalid("each drive requires exactly one of to or rate")),
            };
            for v in [d.from, end] {
                joint.coordinates[channel].validate(v)?;
            }
            drivers.push(Driver {
                mate,
                channel,
                start: d.from,
                end,
            });
        }
        Ok(drivers)
    }
    pub(crate) fn motion<K: Kernel>(&self, engine: &Engine<K>, mut q: Motion) -> Result<Json> {
        // A coupling denotes a second prescribed coordinate, not physical contact.
        // Resolve only against the original drives: no cycles or order dependence.
        let direct = q.drives.len();
        if direct.saturating_add(q.couplings.len()) > 16 {
            return Err(Error::new(
                "E_BUDGET",
                "motion limits drives plus couplings to 16",
            ));
        }
        for link in &q.couplings {
            let source = q.drives[..direct]
                .iter()
                .find(|d| d.joint == link.source_joint && d.coordinate == link.source_coordinate)
                .ok_or_else(|| invalid("coupling source must be a direct motion drive"))?;
            if !link.ratio.is_finite() || link.ratio == 0. || !link.offset.is_finite() {
                return Err(invalid(
                    "coupling requires a nonzero finite ratio and finite offset",
                ));
            }
            let map = |value| link.ratio * value + link.offset;
            q.drives.push(crate::Drive {
                joint: link.joint.clone(),
                coordinate: link.coordinate.clone(),
                from: map(source.from),
                to: source.to.map(map),
                rate: source.rate.map(|rate| rate * link.ratio),
            });
        }
        let drivers = self.drivers(&q)?;
        let names = self.instances.keys().cloned().collect::<Vec<_>>();
        let mut instruments =
            measurement::Instruments::new(self, engine, &names, &q.measurements, q.steps)?;
        let all = engine.parts.keys().cloned().collect::<Vec<_>>();
        let selected = q.instances.as_ref().unwrap_or(&all);
        let budget = fanshape_lang::ResourceBudget::current();
        budget.check(
            "motion",
            "pose output",
            selected.len().saturating_mul(q.steps).saturating_mul(2048),
            budget.bytes() / 4,
        )?;
        if q.pairs.len() > 128 / q.steps {
            return Err(
                Error::new("E_BUDGET", "motion allows 128 pair checks total").with_suggestion(
                    "reduce steps or split instances and pairs across queries; see topic=motion",
                ),
            );
        }
        if selected.is_empty() || selected.iter().collect::<BTreeSet<_>>().len() != selected.len() {
            return Err(invalid("expected distinct, nonempty motion instances"));
        }
        let mut seen = BTreeSet::new();
        for [a, b] in &q.pairs {
            if a == b || !seen.insert((a.min(b), a.max(b))) {
                return Err(invalid("expected distinct, non-repeated instance pairs"));
            }
        }
        let mut indices = BTreeMap::new();
        for name in selected.iter().chain(q.pairs.iter().flatten()) {
            if !self.instances.contains_key(name) || q.pairs.iter().flatten().any(|n| n == name) {
                engine.part(name)?;
            }
            let parent = name.split('/').next().unwrap();
            indices.insert(
                name,
                names
                    .binary_search_by(|s| s.as_str().cmp(parent))
                    .map_err(|_| invalid("unknown motion instance"))?,
            );
        }
        let colors = selected
            .iter()
            .map(|name| {
                (
                    name,
                    self.instances[name.split('/').next().unwrap()].color_rgb,
                )
            })
            .collect::<BTreeMap<_, _>>();
        let grounded = self
            .instances
            .values()
            .map(|i| i.grounded)
            .collect::<Vec<_>>();
        let mut last = self.instances.values().map(|i| i.pose).collect::<Vec<_>>();
        let mut mates = self.constraints.clone();
        // The graph is invariant across the request. Do not re-solve unrelated
        // components, or let numerical drift change their saved world poses.
        let mut groups = vec![];
        let mut unchanged_dof = 0;
        for component in &self.components {
            if drivers
                .iter()
                .any(|d| component.bodies.contains(&mates[d.mate].a))
            {
                groups.push(component.bodies.clone());
            } else {
                unchanged_dof += component.dof;
            }
        }
        let linked: usize = self
            .components
            .iter()
            .filter(|c| drivers.iter().any(|d| c.bodies.contains(&mates[d.mate].a)))
            .map(|c| c.bodies.len())
            .sum();
        let mut moved = BTreeSet::new();
        let mut solved = 0;
        let mut frames = vec![];
        let mut first_issue = None;
        let mut failures: Vec<[usize; 2]> = vec![];
        let mut counts = BTreeMap::<String, usize>::new();
        for index in 0..q.steps {
            let fraction = index as f64 / (q.steps - 1) as f64;
            let time = q.duration * fraction;
            let mut values = vec![];
            for d in &drivers {
                let v = if index == q.steps - 1 {
                    d.end
                } else {
                    d.start + (d.end - d.start) * fraction
                };
                mates[d.mate].joint.as_mut().unwrap().coordinates[d.channel].target = Some(v);
                values.push(v);
            }
            let mut poses = last.clone();
            let mut frame = json!({"index":index,"time":time,"values":values});
            let (state, issue) =
                match Self::resolve(&groups, &mates, &grounded, &names, &mut poses, None) {
                    Err(e) => {
                        frame["error"] = json!(e);
                        query::add_sample(&mut failures, index);
                        ("failed", true)
                    }
                    Ok((components, _, _)) => {
                        solved += 1;
                        for (i, (pose, saved)) in
                            poses.iter().zip(self.instances.values()).enumerate()
                        {
                            let delta = |a, b| {
                                fanshape_kernel::geometry::norm(fanshape_kernel::geometry::sub(
                                    a, b,
                                ))
                            };
                            if delta(pose.origin(), saved.pose.origin())
                                > fanshape_kernel::TOL.length
                                || delta(pose.u(), saved.pose.u()) > fanshape_kernel::TOL.direction
                                || delta(pose.v(), saved.pose.v()) > fanshape_kernel::TOL.direction
                            {
                                moved.insert(&names[i]);
                            }
                        }
                        frame["dof"] =
                            json!(unchanged_dof + components.iter().map(|c| c.dof).sum::<usize>());
                        frame["poses"] = json!(
                            selected
                                .iter()
                                .map(|n| {
                                    let root = &self.instances[n.split('/').next().unwrap()];
                                    let pose = poses[indices[n]];
                                    (
                                        n,
                                        if n.contains('/') {
                                            pose.compose(
                                                root.pose.inverse().compose(engine.leaves[n].pose),
                                            )
                                        } else {
                                            pose
                                        },
                                    )
                                })
                                .collect::<BTreeMap<_, _>>()
                        );
                        let (state, checks) = self.check_pairs(engine, &q.pairs, &poses, &indices);
                        frame["interference"] = json!(checks);
                        instruments.sample(&poses, &mut frame);
                        last = poses;
                        (
                            state.map_or("unchecked", State::label),
                            matches!(state, Some(State::Uncertain | State::Penetrating)),
                        )
                    }
                };
            frame["state"] = json!(state);
            *counts.entry(state.into()).or_default() += 1;
            if issue && first_issue.is_none() {
                first_issue = Some(json!({"index":index,"time":time,"state":state}));
            }
            frames.push(frame);
        }
        let mut result = json!({
            "sampling":"discrete", "duration":q.duration, "drives":q.drives,
            "color_rgb":colors, "pairs":q.pairs, "counts":counts,
            "first_issue":first_issue,"failed_ranges":failures, "frames":frames
        });
        let mut coverage = self.coverage();
        coverage["drive_component_instances"] = json!(linked);
        coverage["outside_drive_components"] = json!(names.len() - linked);
        coverage["solved_samples"] = json!(solved);
        coverage["moved_from_saved"] = json!(moved.len());
        coverage["moved_sample"] = json!(moved.into_iter().take(32).collect::<Vec<_>>());
        result["coverage"] = coverage;
        instruments.report(&mut result);
        if !q.measurements.is_empty() {
            // Keep the established first_issue specific to solving and interference.
            let first = result["frames"]
                .as_array()
                .unwrap()
                .iter()
                .find_map(|frame| {
                    let evidence = if frame["state"] == "failed" {
                        json!({"status":"unresolved", "reason":"solve failed"})
                    } else {
                        frame["measurements"]
                            .as_array()?
                            .iter()
                            .find(|m| m["status"] == "violation" || m["status"] == "unresolved")?
                            .clone()
                    };
                    Some(
                        json!({"index":frame["index"],"time":frame["time"],"measurement":evidence}),
                    )
                });
            result["first_measurement_issue"] = json!(first);
        }
        if !q.couplings.is_empty() {
            result["couplings"] = json!(q.couplings);
        }
        Ok(result)
    }
    fn check_pairs<K: Kernel>(
        &self,
        engine: &Engine<K>,
        pairs: &[[String; 2]],
        poses: &[Frame],
        indices: &BTreeMap<&String, usize>,
    ) -> (Option<State>, Vec<Json>) {
        // Materialize each requested body only once for this frame. Cache an
        // error too: all its pairs are uncertain, never reported as separated.
        let mut solids = BTreeMap::new();
        for name in pairs.iter().flatten() {
            solids.entry(name).or_insert_with(|| {
                let inst = &self.instances[name.split('/').next().unwrap()];
                let pose = poses[indices[name]];
                if pose == inst.pose {
                    Ok(engine.parts[name].solid.clone())
                } else {
                    let leaf = &engine.leaves[name];
                    engine.place(
                        &leaf.local.solid,
                        pose.compose(inst.pose.inverse().compose(leaf.pose)),
                    )
                }
            });
        }
        let mut state = None;
        let mut checks = vec![];
        for [a, b] in pairs {
            let result = match (&solids[a], &solids[b]) {
                (Ok(sa), Ok(sb)) => proximity::interference(engine.kernel.as_ref(), sa, sb),
                (Err(e), _) | (_, Err(e)) => Err(e.clone()),
            };
            let (severity, report) = match result {
                Ok(facts) => (facts.state, facts.report((a, b))),
                Err(e) => (
                    State::Uncertain,
                    json!({"a":a,"b":b,"state":"uncertain","error":e}),
                ),
            };
            state = state.max(Some(severity));
            checks.push(report);
        }
        (state, checks)
    }
}
