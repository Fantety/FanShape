//! Discrete, common world-space motion of a group, independent of any mates.
use super::*;
use crate::{Reach, Trajectory};
use fanshape_kernel::{
    TOL,
    geometry::{norm, sub},
};

impl Trajectory {
    fn transforms(&self, pairs: usize) -> Result<Vec<Frame>> {
        let steps = match self {
            Self::Translate { steps, .. } | Self::Rotate { steps, .. } => *steps,
            Self::Poses { poses } => poses.len(),
        };
        if !(2..=128).contains(&steps) || steps * pairs > 128 {
            return Err(Error::new(
                "E_BUDGET",
                "reach requires 2..128 samples and samples × moving × obstacles <= 128",
            ));
        }
        let mut transforms = Vec::with_capacity(steps);
        for index in 0..steps {
            let t = index as f64 / (steps - 1) as f64;
            let frame = match self {
                Self::Poses { poses } => poses[index].frame()?,
                Self::Translate { delta, .. } => {
                    if norm(*delta) <= TOL.length {
                        return Err(invalid("expected nonzero translation delta in mm"));
                    }
                    Frame::new(delta.map(|x| x * t), [1., 0., 0.], [0., 1., 0.])
                        .ok_or_else(|| invalid("invalid translation"))?
                }
                Self::Rotate {
                    origin,
                    axis,
                    angle,
                    ..
                } => {
                    if origin.iter().any(|v| v.abs() > 1e9) || *angle == 0. || angle.abs() > 1440. {
                        return Err(invalid(
                            "expected pivot within ±1e9 mm and nonzero angle within ±1440 degrees",
                        ));
                    }
                    let rotation = Frame::axis_angle([0.; 3], *axis, angle.to_radians() * t)
                        .ok_or_else(|| invalid("expected a nonzero rotation axis"))?;
                    // p + R(x-p) = (p-Rp) + Rx. Do not rotate the group about its own center.
                    Frame::new(
                        sub(*origin, rotation.direction(*origin)),
                        rotation.u(),
                        rotation.v(),
                    )
                    .ok_or_else(|| invalid("invalid rotation"))?
                }
            };
            if frame.origin().iter().any(|v| v.abs() > 1e9) {
                return Err(invalid("trajectory transform outside ±1e9 mm"));
            }
            transforms.push(frame);
        }
        Ok(transforms)
    }
}

impl<K: Kernel> Engine<K> {
    pub(crate) fn reach(&self, q: Reach) -> Result<Json> {
        let ids = object_ids(&q.objects, q.clearance)?;
        if q.moving.is_empty() || q.moving.len() >= ids.len() {
            return Err(invalid(
                "expected at least one moving object and one obstacle",
            ));
        }
        let mut moving = BTreeSet::new();
        for name in &q.moving {
            let index = ids
                .get(name)
                .ok_or_else(|| invalid("unknown moving object id"))?;
            if !moving.insert(*index) {
                return Err(invalid("duplicate moving object id"));
            }
        }
        let obstacles: Vec<_> = (0..ids.len()).filter(|i| !moving.contains(i)).collect();
        let transforms = q.trajectory.transforms(moving.len() * obstacles.len())?;
        let Scene { objects, solids } = self.prepare_scene(&q.objects, q.clearance)?;
        let mut frames = Vec::new();
        let mut first_issue = None;
        let mut minimum: Option<(f64, Json)> = None;
        let (mut failed_ranges, mut unresolved_ranges) = (vec![], vec![]);
        let (mut failed, mut unresolved, mut unchecked_count) = (0, 0, 0);
        for (index, transform) in transforms.into_iter().enumerate() {
            let mut pairs = Vec::new();
            let (mut violation, mut pending) = (false, false);
            for &i in &moving {
                // Always start at the prepared pose. A failed placement leaves every
                // dependent pair unchecked, not the last successful pose in its place.
                let placed = self.place(&solids[i], transform);
                for &j in &obstacles {
                    let names = (q.objects[i].id.as_str(), q.objects[j].id.as_str());
                    let measurement = match &placed {
                        Ok(a) => measure(self.kernel.as_ref(), a, &solids[j]),
                        Err(e) => Measurement::Unchecked(e.clone(), None),
                    };
                    let pair = measurement.report(names, q.clearance);
                    if let Some(d) = measurement.distance()
                        && minimum.as_ref().is_none_or(|(old, _)| d < *old)
                    {
                        minimum = Some((d, json!({"index":index,"pair":pair})));
                    }
                    let meets = measurement.meets(q.clearance);
                    if meets != Some(true) {
                        first_issue.get_or_insert_with(
                            || json!({"index":index,"transform":transform,"pair":pair}),
                        );
                        if meets == Some(false) {
                            violation = true;
                            failed += 1;
                        } else {
                            pending = true;
                            unresolved += 1;
                            if matches!(measurement, Measurement::Unchecked(..)) {
                                unchecked_count += 1;
                            }
                        }
                    }
                    pairs.push(pair);
                }
            }
            if violation {
                query::add_sample(&mut failed_ranges, index);
            }
            if pending {
                query::add_sample(&mut unresolved_ranges, index);
            }
            let state = if violation {
                "failed"
            } else if pending {
                "unresolved"
            } else {
                "clear"
            };
            frames.push(json!({"index":index,"transform":transform,"state":state,"pairs":pairs}));
        }
        Ok(json!({
            "mode":"reach", "scope":"moving_vs_obstacles", "units":"mm", "sampling":"discrete",
            "continuous_verified":false, "objects":objects, "moving":q.moving, "trajectory":q.trajectory,
            "clearance":q.clearance, "first_issue":first_issue,
            "min_measured_clearance":minimum.as_ref().map(|m|m.0), "minimum":minimum.map(|m|m.1),
            "failed":failed, "unresolved":unresolved, "unchecked":unchecked_count,
            "failed_ranges":failed_ranges, "unresolved_ranges":unresolved_ranges, "frames":frames
        }))
    }
}
