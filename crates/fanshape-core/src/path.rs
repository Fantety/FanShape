//! Analyze committed path expressions, not reconstructed mesh centerlines.
use crate::{Engine, PathQuery, build::profile, compare, diagnostic::query_error};
use fanshape_kernel::{Kernel, Point3, SweepRoute, TOL, geometry::Frame};
use fanshape_lang::{Error, Result, invalid};
use serde_json::{Value as Json, json};
use std::collections::BTreeSet;

fn translation(offset: Point3) -> Result<Frame> {
    Frame::new(offset, [1., 0., 0.], [0., 1., 0.])
        .ok_or_else(|| invalid("invalid path translation"))
}

impl<K: Kernel> Engine<K> {
    /// Walk a single rigid chain outside-in, composing in the same order as
    /// construction. Do not guess which spine survives a boolean or pattern.
    fn placed_sweep(&self, part: &str) -> Result<(SweepRoute, Frame)> {
        self.part(part)?;
        let (definition, mut pose) = if let Some(scene) = &self.assembly {
            let instance = &scene.instances[part];
            (instance.definition.as_str(), instance.pose)
        } else {
            (part, translation([0.; 3])?)
        };
        let def = &self.definitions[definition];
        let mut shifts = def.alignments.iter().rev();
        let mut aligned = || {
            translation(
                *shifts
                    .next()
                    .ok_or_else(|| invalid("missing path alignment"))?,
            )
        };
        let mut call = def.expr.call()?;
        while let Some(child) = &call.input {
            let step = match call.name.as_str() {
                "align" => aligned()?,
                "move" => translation([call.num("x")?, call.num("y")?, call.num("z")?])?,
                "rotate" => Frame::axis_angle(
                    [0.; 3],
                    fanshape_inspect::axis(call.symbol("axis", "z")?).map_err(invalid)?,
                    call.num("angle")?.to_radians(),
                )
                .ok_or_else(|| invalid("invalid path rotation"))?,
                _ => {
                    return Err(invalid(
                        "expected a single sweep with optional move/rotate/align; inspect the named path instead",
                    ));
                }
            };
            pose = pose.compose(step);
            call = child.call()?;
        }
        if call.name != "sweep" {
            return Err(invalid("expected a sweep part or instance"));
        }
        let offset = if call.args.contains_key("z0") {
            aligned()?
        } else {
            translation(profile::single_offset(call)?)?
        };
        if shifts.next().is_some() {
            return Err(invalid("ambiguous sweep alignment"));
        }
        Ok((
            profile::sweep_route(call, |_| Ok(()))?,
            pose.compose(offset),
        ))
    }

    pub(super) fn path_report(&self, part: Option<&str>, q: PathQuery) -> Result<Json> {
        let samples = q.samples.unwrap_or(9);
        if !(2..=128).contains(&samples) || q.neighbors.len() > 15 {
            return Err(Error::new(
                "E_BUDGET",
                "path requires 2..128 samples and at most 15 neighbors",
            ));
        }
        if q.min_radius.is_some_and(|r| r <= 0. || r > 1e9) {
            return Err(invalid("min_radius must be positive and <= 1e9 mm"));
        }
        if q.clearance.is_some() && q.neighbors.is_empty() {
            return Err(invalid("path clearance requires neighbors"));
        }
        let clearance = q.clearance.unwrap_or_default();
        compare::check_clearance(clearance)?;
        let (route, pose) = match (part, q.name.as_deref()) {
            (Some(part), None) => self.placed_sweep(part)?,
            (None, Some(name)) => {
                if !q.neighbors.is_empty() {
                    return Err(invalid(
                        "a centerline has no section; specify a sweep part for neighbor checks",
                    ));
                }
                let path = self
                    .paths
                    .get(name)
                    .ok_or_else(|| invalid(format!("unknown named path: {name}")))?;
                let spine = profile::sweep_path(path.call()?, |_| Ok(()))?;
                (
                    SweepRoute {
                        spine,
                        guide: None,
                        xdir: None,
                        twist_deg: 0.,
                        stations: vec![0.],
                        smooth: false,
                    },
                    translation([0.; 3])?,
                )
            }
            _ => {
                return Err(invalid(
                    "choose either part (sweep) or query.name (named path)",
                ));
            }
        };
        let mut seen = BTreeSet::new();
        for name in &q.neighbors {
            if Some(name.as_str()) == part || !seen.insert(name) {
                return Err(invalid("duplicate or self neighbor"));
            }
            self.part(name)?;
        }
        let info = self
            .kernel
            .path_info(&route, samples)
            .map_err(query_error)?;
        let mut segments = vec![];
        let (mut failed, mut unresolved) = (vec![], vec![]);
        let mut s = 0.;
        for (index, span) in info.spans.iter().enumerate() {
            let end = s + span.length;
            let meets = q.min_radius.and_then(|limit| match span.radius {
                None => Some(true),
                Some(r) if (r - limit).abs() <= TOL.position(limit) => {
                    unresolved.push(index);
                    None
                }
                Some(r) if r < limit => {
                    failed.push(index);
                    Some(false)
                }
                Some(_) => Some(true),
            });
            segments.push(json!({"index":index,"type":if span.radius.is_some() {"arc"} else {"line"},
                "start":pose.transform(span.start),"end":pose.transform(span.end),"s":[s,end],
                "length":span.length,"radius":span.radius,"curvature":span.radius.map_or(0., |r|1./r),
                "meets_min_radius":meets}));
            s = end;
        }
        let frames: Vec<_> = info
            .frames
            .iter()
            .map(|f| {
                json!({
                    "t":f.t, "s":f.t*info.length, "frame":pose.compose(f.frame),
                    "twist_deg":f.t*route.twist_deg, "roll_deg":f.roll_deg
                })
            })
            .collect();
        let mut pairs = vec![];
        let envelope = if let Some(name) = part {
            let solid = &self.part(name)?.solid;
            for other in &q.neighbors {
                let names = (name, other.as_str());
                pairs.push(
                    compare::measure(
                        self.kernel.as_ref(),
                        solid,
                        &self.part(other)?.solid,
                        names,
                        clearance,
                    )
                    .unwrap_or_else(|e| compare::unchecked(names, &e)),
                );
            }
            json!({"kind":"solid_bbox","bbox":solid.summary().bbox})
        } else {
            json!({"kind":"centerline_bbox","bbox":info.bbox})
        };
        Ok(json!({
            "mode":"path", "units":"mm", "part":part, "name":q.name,
            "space":if part.is_some() {"world"} else {"source"}, "closed":route.spine.closed,
            "length":info.length,"guide_length":info.guide_length,"segments":segments,
            "min_radius":info.spans.iter().filter_map(|s|s.radius).reduce(f64::min),
            "required_min_radius":q.min_radius, "failed_segments":failed, "unresolved_segments":unresolved,
            "stations":if part.is_some(){route.stations.as_slice()}else{&[]},
            "twist_deg":route.twist_deg, "frame_source":if route.guide.is_some(){"guide_projection"}else{"parallel_transport"},
            "frames":frames,"sampling":"discrete_design_frames", "envelope":envelope,
            "clearance":(!pairs.is_empty()).then_some(clearance),
            "failed_pairs":pairs.iter().filter(|p|p["meets_clearance"]==false).count(),
            "unresolved_pairs":pairs.iter().filter(|p|p["meets_clearance"].is_null()).count(),
            "pairs":pairs
        }))
    }
}
