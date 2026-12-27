//! Plan in the same face-local axes as `pocket`. Only transient cutting solids
//! are transformed; cut the original stock so its edge history survives.
use super::*;

fn items(value: Option<&Value>) -> &[Value] {
    match value {
        None => &[],
        Some(Value::List(list)) => list,
        Some(one) => std::slice::from_ref(one),
    }
}

fn placement(frame: Frame) -> Op {
    Op::Place {
        origin: frame.origin(),
        u: frame.u(),
        v: frame.v(),
    }
}

impl<K: Kernel> Builder<'_, K> {
    fn rib_paths(&self, c: &Call) -> Result<Vec<k::SweepPath>> {
        let mut paths = vec![];
        let mut count = 0;
        for (i, value) in items(c.args.get("ribs")).iter().enumerate() {
            let path = value.call()?;
            if !matches!(path.arg("points")?, Value::List(_)) {
                return Err(invalid(format!(
                    "ribs[{i}]: use line or arc segments, not a function"
                )));
            }
            let rib = profile::sweep_path(path, |n| self.charge(n))?;
            count += rib.segments.len();
            if count > 128 {
                return Err(Error::new(
                    "E_BUDGET",
                    "lighten allows up to 128 rib segments",
                ));
            }
            let mut last = rib.start;
            for (j, seg) in rib.segments.iter().enumerate() {
                let end = match *seg {
                    Segment::Line(end) => end,
                    Segment::Arc(mid, end) if mid[2].abs() <= k::TOL.fuzzy => end,
                    _ => {
                        return Err(invalid(format!(
                            "ribs[{i}] segment {j}: use local XY lines or arcs"
                        )));
                    }
                };
                if last[2].abs() > k::TOL.fuzzy
                    || end[2].abs() > k::TOL.fuzzy
                    || k::geometry::norm(k::geometry::sub(end, last)) <= k::TOL.length
                {
                    return Err(invalid(format!(
                        "ribs[{i}] segment {j}: expected distinct endpoints in local XY"
                    )));
                }
                last = end;
            }
            if rib.closed && k::geometry::norm(k::geometry::sub(last, rib.start)) > k::TOL.fuzzy {
                return Err(invalid(format!(
                    "ribs[{i}]: closed path must return to its start"
                )));
            }
            paths.push(rib);
        }
        Ok(paths)
    }

    fn protected_profiles(&self, c: &Call) -> Result<Vec<K::Shape>> {
        let mut faces = Vec::new();
        for (i, value) in items(c.args.get("keep")).iter().enumerate() {
            let keep = value.call()?;
            let at = pattern(keep.args.get("at"))?;
            if faces.len() + at.len() > 64 {
                return Err(Error::new(
                    "E_BUDGET",
                    "lighten allows up to 64 placed keepouts",
                ));
            }
            let profile = self.profile(keep.arg("profile")?, true)?.0;
            for offset in at {
                if offset[2] != 0. {
                    return Err(invalid(format!(
                        "keep[{i}]: at must use workplane coordinates"
                    )));
                }
                faces.push(self.translate(&profile, offset)?);
            }
        }
        Ok(faces)
    }

    pub(in crate::build) fn lighten(
        &mut self,
        c: &Call,
        stock: &K::Shape,
        tag: u32,
    ) -> Result<K::Shape> {
        let face = c.symbol("face", "top")?;
        let plane = Workplane::new(face)?;
        let wall = c.positive("wall")?;
        let hole_wall = c.default_num("hole_wall", wall)?;
        let tool_r = c.positive("tool_r")?;
        let rib_radius = c.default_num("rib_width", 0.)? / 2.;
        if [wall, hole_wall, tool_r]
            .iter()
            .any(|d| *d <= k::TOL.length)
            || (c.args.contains_key("ribs") && rib_radius <= k::TOL.length)
        {
            return Err(invalid(
                "wall, hole_wall, tool_r and half rib_width must exceed length tolerance",
            ));
        }
        let summary = self.info(stock)?;
        let span = summary.size[plane.axis];
        if summary.solids != 1 || span <= k::TOL.length {
            return Err(invalid(
                "lighten needs one solid plate with measurable thickness",
            ));
        }
        let depth = Depth::resolve(c, span)?;
        let offset = summary.bbox[plane.side][plane.axis];
        let frame = Frame::new(
            plane.position([0.; 3], offset),
            plane.position([1., 0., 0.], 0.),
            plane.position([0., 1., 0.], 0.),
        )
        .ok_or_else(|| invalid("invalid workplane"))?;
        let local = self.op(placement(frame.inverse()), &[stock], 0)?;
        let ribs = self.rib_paths(c)?;
        let keep = self.protected_profiles(c)?;
        let complexity = summary.edges as usize
            + keep.len() * 4
            + ribs.iter().map(|p| p.segments.len()).sum::<usize>();
        self.charge(16 + complexity.saturating_mul(complexity) / 8)?;
        let inputs = std::iter::once(&local)
            .chain(keep.iter())
            .collect::<Vec<_>>();
        let through = matches!(depth, Depth::Through(_));
        let extra = k::TOL.extension(depth.nominal());
        let height = depth.nominal() + if through { 2. * extra } else { extra };
        let prisms = self
            .op(
                Op::ClearancePrisms {
                    wall,
                    hole_wall,
                    tool_r,
                    rib_radius,
                    ribs,
                    height,
                },
                &inputs,
                0,
            )
            .map_err(|e| match e.code.as_str() {
                "E_FEATURE_FAILED" => e.with_suggestion(
                    "use a constant-thickness plate; check ribs, keepouts and tool radius",
                ),
                _ => e,
            })?;
        let tools = self.info(&prisms)?;
        self.charge(8 * tools.solids as usize + tools.edges as usize)?;
        let raised = self.translate(&prisms, [0., 0., extra])?;
        let tool = self.op(placement(frame), &[&raised], 0)?;
        let entry = Entry::Extreme(plane.plane(offset));
        self.kernel
            .verify_entry(&tool, stock, entry.plane(0.))
            .map_err(err)?;
        let (result, before, after) = self.checked_boolean(stock, &tool, Boolean::Cut, tag)?;
        if after.solids != 1 {
            return Err(Error::new(
                "E_FEATURE_FAILED",
                format!(
                    "lighten left {} disconnected solids (isolated material)",
                    after.solids
                ),
            )
            .with_suggestion(
                "connect protected islands to the rim with ribs or use a blind depth",
            ));
        }
        let floor = (!through).then(|| entry.plane(depth.nominal()));
        self.kernel
            .verify_cut(&result, &tool, floor.as_slice())
            .map_err(err)?;
        let removed = before.volume - after.volume;
        let expected = tools.volume * (depth.nominal() / height);
        if (removed - expected).abs()
            > k::TOL.volume + k::TOL.relative * expected + k::TOL.integration * before.volume
        {
            return Err(Error::new(
                "E_MEASUREMENT",
                "lighten removal does not match the planned prism volume",
            ));
        }
        self.cache.lighten.push(k::LightenReport {
            tag: c
                .args
                .get("tag")
                .map(Value::symbol)
                .transpose()?
                .map(str::to_owned),
            face: face.to_owned(),
            pocket_count: tools.solids,
            tool_r,
            depth: depth.nominal(),
            through,
            volume_before: before.volume,
            volume_after: after.volume,
            removed_volume: removed,
            reduction_percent: 100. * removed / before.volume,
        });
        Ok(result)
    }
}
