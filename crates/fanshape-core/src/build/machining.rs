use super::*;
use k::geometry::Frame;
use workplane::Workplane;

mod lighten;

/// Axial faces start at a known extreme. A datum needs evidence of an
/// outward support on the actual stock, including on a recessed land.
#[derive(Clone, Copy)]
enum Setup {
    Extreme(Workplane, f64),
    Datum(Frame),
}

impl Setup {
    /// Report the definition-space location, not an assumed world placement.
    /// Only decorate an identified member, never guess on compound failures.
    fn diagnostic(self, c: &Call, index: usize, uv: Point3, mut e: Error) -> Error {
        if !matches!(
            e.code.as_str(),
            "E_TYPE" | "E_FEATURE_FAILED" | "E_BOOLEAN_FAILED"
        ) || uv[2] != 0.
            || e.argument.is_some()
        {
            return e;
        }
        let (face, entry, normal) = match self {
            Self::Extreme(frame, offset) => (
                c.symbol("face", "top").unwrap_or("top"),
                frame.position(uv, offset),
                frame.plane(offset).normal,
            ),
            Self::Datum(frame) => ("datum", frame.transform(uv), frame.normal()),
        };
        let diameter = c.num("d").ok();
        let mut suggestion = "check this member's workplane, entry, floor and prior openings; machine a recessed land before adding a raised feature if appropriate".to_owned();
        if let Some(d) = diameter {
            suggestion.push_str(&format!("; if an explicit cut is intended preserve diameter with cyl(d={d},h=...), not positional radius; choose axis, start and depth, preserve recesses and verify the result"));
        }
        e.argument = Some(Box::new(fanshape_lang::ArgumentDiagnostic {
            operation: c.name.clone(),
            parameter: "at".into(),
            expected: "supported cutter footprint and valid termination".into(),
            actual: format!("member {} on {face} at {entry:?} mm", index + 1),
            example: format!("at=({},{})", uv[0], uv[1]),
            machining: Some(fanshape_lang::MachiningDiagnostic {
                face: face.into(),
                member: index + 1,
                uv: [uv[0], uv[1]],
                entry,
                normal,
                diameter,
            }),
        }));
        e.with_suggestion(&suggestion)
    }
}

/// Keep the member coordinates, not the whole setup, through execution.
/// A point in a pattern is unique and stays identifiable on reordering.
#[derive(Clone, Copy)]
enum Entry {
    Extreme(k::Plane),
    Datum(k::Plane, k::Point2),
}
impl Entry {
    fn plane(self, depth: f64) -> k::Plane {
        let mut p = match self {
            Self::Extreme(p) | Self::Datum(p, _) => p,
        };
        p.point = k::geometry::along(p.point, p.normal, -depth);
        p
    }
    fn context(self, mut error: Error) -> Error {
        if let Self::Datum(_, [u, v]) = self {
            error.reason = format!("at=({u},{v}): {}", error.reason).into();
        }
        error
    }
}

#[derive(Clone, Copy)]
enum Depth {
    Through(f64),
    Blind(f64),
}
impl Depth {
    fn resolve(c: &Call, span: f64) -> Result<Self> {
        if matches!(c.args.get("depth"), None | Some(Value::Symbol(_)))
            && c.symbol("depth", "through")? == "through"
        {
            return Ok(Self::Through(span));
        }
        let depth = c.positive("depth")?;
        if depth <= k::TOL.length || depth >= span - k::TOL.length {
            return Err(invalid(
                "blind depth must resolve both the cut and the remaining floor",
            ));
        }
        Ok(Self::Blind(depth))
    }
    fn nominal(self) -> f64 {
        match self {
            Self::Through(d) | Self::Blind(d) => d,
        }
    }
}

enum Recess {
    None,
    Counterbore(f64),
    Countersink(f64),
}

/// Reusable only for the same profile, direction and termination. Recess depths
/// come from the tool construction, not a second reading of the source call.
struct Cutter<S> {
    template: S,
    setup: Setup,
    depth: Depth,
    recess: Recess,
}

/// Once placed and checked on the input stock, a cut carries everything the
/// executor needs. No other member supplies its entry or verification planes.
struct PlannedCut<S> {
    tool: S,
    bounds: [Point3; 2],
    entry: Entry,
    floor: Option<k::Plane>,
    shoulder: Option<k::Plane>,
}
impl<S> PlannedCut<S> {
    fn verify(&self, kernel: &impl Kernel<Shape = S>, stock: &S) -> Result<()> {
        // Keep the two possible checks inline, even for large blind arrays.
        let planes: &[k::Plane] = match (self.floor, self.shoulder) {
            (Some(floor), Some(shoulder)) => &[floor, shoulder],
            (Some(p), None) | (None, Some(p)) => &[p],
            (None, None) => &[],
        };
        kernel.verify_cut(stock, &self.tool, planes).map_err(err)
    }
}

impl<K: Kernel> Builder<'_, K> {
    fn local_tool(&self, c: &Call, end: Depth, extra: f64) -> Result<(K::Shape, Recess)> {
        let nominal = end.nominal();
        let depth = match end {
            Depth::Through(d) => d + extra,
            Depth::Blind(d) => d,
        };
        let cyl = |r: f64, h: f64| -> Result<K::Shape> {
            let b = self.op(Op::Cylinder(r, h + extra), &[], 0)?;
            self.translate(&b, [0., 0., (extra - h) / 2.])
        };
        if c.name == "hole" {
            if c.args.contains_key("angle") && !c.args.contains_key("csink") {
                return Err(invalid("angle requires csink"));
            }
            let r = c.positive("d")? / 2.;
            let drill = cyl(r, depth)?;
            if c.args.contains_key("cbore") || c.args.contains_key("cbdepth") {
                let rb = c.positive("cbore")? / 2.;
                let h = c.positive("cbdepth")?;
                if rb - r <= k::TOL.length
                    || h <= k::TOL.length
                    || h >= nominal - k::TOL.length
                    || c.args.contains_key("csink")
                {
                    return Err(invalid("invalid counterbore"));
                }
                let tool = self.boolean(&drill, &cyl(rb, h)?, Boolean::Add, 0)?;
                return Ok((tool, Recess::Counterbore(h)));
            }
            if c.args.contains_key("csink") {
                let rs = c.positive("csink")? / 2.;
                let angle = c.default_num("angle", 90.)?;
                if rs - r <= k::TOL.length || !(1.0..180.).contains(&angle) {
                    return Err(invalid("invalid countersink"));
                }
                let slope = (angle / 2.).to_radians().tan();
                let h = (rs - r) / slope;
                if h <= k::TOL.length || h >= nominal - k::TOL.length {
                    return Err(invalid("countersink deeper than hole"));
                }
                let sink = self.op(Op::Cone(r, rs + extra * slope, h + extra), &[], 0)?;
                let tool = self.boolean(
                    &drill,
                    &self.translate(&sink, [0., 0., (extra - h) / 2.])?,
                    Boolean::Add,
                    0,
                )?;
                return Ok((tool, Recess::Countersink(h)));
            }
            return Ok((drill, Recess::None));
        }
        let face = if c.name == "slot" {
            let r = c.positive("width")? / 2.;
            let x = c.positive("length")? / 2. - r;
            if x <= 0. {
                return Err(invalid("slot length must exceed width"));
            }
            self.slot_region(x, r)?
        } else {
            self.profile(c.arg("profile")?, true)?
        };
        let solid = self.extrude_region(face, -(depth + extra))?;
        Ok((self.translate(&solid, [0., 0., extra])?, Recess::None))
    }

    fn cutter(&self, c: &Call, setup: Setup, depth: Depth) -> Result<Cutter<K::Shape>> {
        // Only an extreme guarantees empty space outside the entry. A datum
        // cutter starts flush so its allowance cannot damage a facing wall.
        let extra = match setup {
            Setup::Extreme(..) => k::TOL.extension(depth.nominal()),
            Setup::Datum(_) => 0.,
        };
        let (tool, recess) = self.local_tool(c, depth, extra)?;
        let template = match setup {
            Setup::Extreme(frame, _) => self.orient(tool, &frame)?,
            Setup::Datum(_) => {
                // Measure reach in cutter coordinates, never from a rotated AABB.
                let bounds = self.info(&tool)?.bbox;
                if bounds[1][2].abs() > k::TOL.length
                    || (bounds[0][2] + depth.nominal()).abs() > k::TOL.length
                {
                    return Err(err("feature: cutter depth mismatch".into()));
                }
                tool
            }
        };
        Ok(Cutter {
            template,
            setup,
            depth,
            recess,
        })
    }

    fn check_entry(
        &self,
        tool: &K::Shape,
        stock: &K::Shape,
        entry: Entry,
        missing: &str,
    ) -> Result<()> {
        match entry {
            Entry::Extreme(plane) => {
                let (full, covered) = self.kernel.footprint(tool, stock, plane).map_err(err)?;
                if !Self::coverage_ok(full, covered) {
                    return Err(invalid(format!(
                        "{missing}; entry coverage {covered} of {full} mm^2"
                    )));
                }
                Ok(())
            }
            Entry::Datum(plane, _) => {
                self.charge(2)?;
                self.kernel.verify_entry(tool, stock, plane).map_err(err)
            }
        }
    }

    fn supported(&self, tool: &K::Shape, stock: &K::Shape, plane: k::Plane) -> Result<bool> {
        let (full, covered) = self.kernel.footprint(tool, stock, plane).map_err(err)?;
        Ok(Self::coverage_ok(full, covered))
    }
    fn coverage_ok(full: f64, covered: f64) -> bool {
        full > 0. && (full - covered).abs() <= k::TOL.area + full * k::TOL.relative
    }

    fn plan_cut(
        &self,
        stock: &K::Shape,
        cutter: &Cutter<K::Shape>,
        uv: Point3,
    ) -> Result<PlannedCut<K::Shape>> {
        if uv[2] != 0. {
            return Err(invalid("machining positions are 2D workplane coordinates"));
        }
        self.charge(5)?;
        let (tool, entry) = match cutter.setup {
            Setup::Extreme(frame, offset) => (
                self.translate(&cutter.template, frame.position(uv, offset)),
                Entry::Extreme(frame.plane(offset)),
            ),
            Setup::Datum(frame) => {
                let uv = [uv[0], uv[1]];
                let origin = frame.world(uv);
                let plane = k::Plane {
                    point: origin,
                    normal: frame.normal(),
                };
                let placement = Op::Place {
                    origin,
                    u: frame.u(),
                    v: frame.v(),
                };
                (
                    self.op(placement, &[&cutter.template], 0),
                    Entry::Datum(plane, uv),
                )
            }
        };
        tool.and_then(|tool| self.check_member(stock, cutter, tool, entry))
            .map_err(|e| entry.context(e))
    }

    fn check_member(
        &self,
        stock: &K::Shape,
        cutter: &Cutter<K::Shape>,
        tool: K::Shape,
        entry: Entry,
    ) -> Result<PlannedCut<K::Shape>> {
        let bounds = self.info(&tool)?.bbox;
        if let Setup::Extreme(frame, offset) = cutter.setup {
            let reach = (offset - bounds[1 - frame.side][frame.axis]).abs();
            let depth = cutter.depth.nominal();
            if reach + k::TOL.length < depth
                || (matches!(cutter.depth, Depth::Blind(_))
                    && (reach - depth).abs() > k::TOL.length)
            {
                return Err(err("feature: cutter depth mismatch".into()));
            }
        }
        self.check_entry(
            &tool,
            stock,
            entry,
            "feature crosses workplane boundary or existing opening; use cut",
        )?;
        let floor = match cutter.depth {
            Depth::Through(_) => None,
            Depth::Blind(d) => Some(entry.plane(d)),
        };
        let shoulder = match cutter.recess {
            Recess::None => None,
            Recess::Counterbore(h) => Some(entry.plane(h)),
            Recess::Countersink(h) => {
                // On stepped stock the cone can end exactly at an exit.
                // Require the smaller bore just beyond that section as well.
                for offset in [h, h + k::TOL.length] {
                    self.charge(1)?;
                    if !self.supported(&tool, stock, entry.plane(offset))? {
                        return Err(err("feature: missing countersink transition".into()));
                    }
                }
                None
            }
        };
        Ok(PlannedCut {
            tool,
            bounds,
            entry,
            floor,
            shoulder,
        })
    }

    fn execute_cuts(
        &self,
        mut stock: K::Shape,
        cuts: &[PlannedCut<K::Shape>],
        tag: u32,
        contextualize: impl Fn(usize, Error) -> Error,
    ) -> Result<K::Shape> {
        let batch = cuts.len() > 1 && boolean::separated(cuts, |cut| &cut.bounds);
        let size = if batch { 32 } else { 1 };
        for (block, chunk) in cuts.chunks(size).enumerate() {
            let start = block * size;
            if let [cut] = chunk {
                // The stock may have changed since preflight. This also covers
                // a lone trailing member of an otherwise disjoint batch.
                if cuts.len() > 1 {
                    self.check_entry(
                        &cut.tool,
                        &stock,
                        cut.entry,
                        "overlapping machining pattern",
                    )
                    .map_err(|e| contextualize(start, cut.entry.context(e)))?;
                }
                stock = self
                    .boolean(&stock, &cut.tool, Boolean::Cut, tag)
                    .map_err(|e| contextualize(start, cut.entry.context(e)))?;
            } else {
                let tools = chunk.iter().map(|cut| &cut.tool).collect::<Vec<_>>();
                let set = self.op(Op::Compound, &tools, 0)?;
                stock = self.boolean(&stock, &set, Boolean::Cut, tag)?;
            }
            for (i, cut) in chunk.iter().enumerate() {
                cut.verify(self.kernel, &stock)
                    .map_err(|e| contextualize(start + i, cut.entry.context(e)))?;
            }
        }
        Ok(stock)
    }

    pub(super) fn machine(&self, c: &Call, stock: K::Shape, tag: u32) -> Result<K::Shape> {
        let (setup, span) = match c.args.get("face") {
            // Internal bound value only. The language still binds face as a symbol.
            Some(Value::Call(datum)) if datum.is_datum() => {
                let frame = self.frames.required(datum)?;
                if !matches!(c.args.get("depth"), Some(Value::Num(_))) {
                    return Err(invalid(
                        "datum machining requires an explicit numeric depth",
                    ));
                }
                // A read-only occurrence gives a conservative depth limit along
                // local -Z. Actual support and floors are checked per member.
                let inv = frame.inverse();
                let view = self.op(
                    Op::Place {
                        origin: inv.origin(),
                        u: inv.u(),
                        v: inv.v(),
                    },
                    &[&stock],
                    0,
                )?;
                (Setup::Datum(frame), -self.info(&view)?.bbox[0][2])
            }
            _ => {
                let frame = Workplane::new(c.symbol("face", "top")?)?;
                let summary = self.info(&stock)?;
                let offset = summary.bbox[frame.side][frame.axis];
                (Setup::Extreme(frame, offset), summary.size[frame.axis])
            }
        };
        let cutter = self.cutter(c, setup, Depth::resolve(c, span)?)?;
        let positions = pattern(c.args.get("at"))?;
        let context = |index, error| setup.diagnostic(c, index, positions[index], error);
        let cuts = positions
            .iter()
            .enumerate()
            .map(|(i, &uv)| {
                self.plan_cut(&stock, &cutter, uv)
                    .map_err(|e| context(i, e))
            })
            .collect::<Result<Vec<_>>>()?;
        self.execute_cuts(stock, &cuts, tag, context)
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod datum_tests;
