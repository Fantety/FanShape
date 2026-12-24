use super::*;
use workplane::Workplane;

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
    oriented: S,
    frame: Workplane,
    depth: Depth,
    recess: Recess,
}

/// Once placed and checked on the input stock, a cut carries everything the
/// executor needs. No other member supplies its entry or verification planes.
struct PlannedCut<S> {
    tool: S,
    bounds: [Point3; 2],
    entry: k::Plane,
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
    fn local_tool(&self, c: &Call, end: Depth) -> Result<(K::Shape, Recess)> {
        let nominal = end.nominal();
        let extra = k::TOL.extension(nominal);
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

    fn cutter(&self, c: &Call, frame: Workplane, depth: Depth) -> Result<Cutter<K::Shape>> {
        let (tool, recess) = self.local_tool(c, depth)?;
        Ok(Cutter {
            oriented: self.orient(tool, &frame)?,
            frame,
            depth,
            recess,
        })
    }

    fn supported(&self, tool: &K::Shape, stock: &K::Shape, plane: k::Plane) -> Result<bool> {
        let (full, covered) = self.kernel.footprint(tool, stock, plane).map_err(err)?;
        Ok(full > 0. && (full - covered).abs() <= k::TOL.area + full * k::TOL.relative)
    }

    fn plan_cut(
        &self,
        stock: &K::Shape,
        cutter: &Cutter<K::Shape>,
        entry: f64,
        uv: Point3,
    ) -> Result<PlannedCut<K::Shape>> {
        if uv[2] != 0. {
            return Err(invalid("machining positions are 2D workplane coordinates"));
        }
        self.charge(5)?;
        let frame = &cutter.frame;
        let tool = self.translate(&cutter.oriented, frame.position(uv, entry))?;
        let bounds = self.info(&tool)?.bbox;
        let reach = (entry - bounds[1 - frame.side][frame.axis]).abs();
        let depth = cutter.depth.nominal();
        if reach + k::TOL.length < depth
            || (matches!(cutter.depth, Depth::Blind(_)) && (reach - depth).abs() > k::TOL.length)
        {
            return Err(err("feature: cutter depth mismatch".into()));
        }
        let entrance = frame.plane(entry, 0.);
        if !self.supported(&tool, stock, entrance)? {
            return Err(invalid(
                "feature crosses workplane boundary or existing opening; use cut",
            ));
        }
        let floor = match cutter.depth {
            Depth::Through(_) => None,
            Depth::Blind(d) => Some(frame.plane(entry, d)),
        };
        let shoulder = match cutter.recess {
            Recess::None => None,
            Recess::Counterbore(h) => Some(frame.plane(entry, h)),
            Recess::Countersink(h) => {
                // On stepped stock the cone can end exactly at an exit.
                // Require the smaller bore just beyond that section as well.
                for offset in [h, h + k::TOL.length] {
                    self.charge(1)?;
                    if !self.supported(&tool, stock, frame.plane(entry, offset))? {
                        return Err(err("feature: missing countersink transition".into()));
                    }
                }
                None
            }
        };
        Ok(PlannedCut {
            tool,
            bounds,
            entry: entrance,
            floor,
            shoulder,
        })
    }

    fn execute_cuts(
        &self,
        mut stock: K::Shape,
        cuts: &[PlannedCut<K::Shape>],
        tag: u32,
    ) -> Result<K::Shape> {
        let batch = cuts.len() > 1 && boolean::separated(cuts, |cut| &cut.bounds);
        for chunk in cuts.chunks(if batch { 32 } else { 1 }) {
            if let [cut] = chunk {
                // The stock may have changed since preflight. This also covers
                // a lone trailing member of an otherwise disjoint batch.
                if cuts.len() > 1 && !self.supported(&cut.tool, &stock, cut.entry)? {
                    return Err(invalid("overlapping machining pattern"));
                }
                stock = self.boolean(&stock, &cut.tool, Boolean::Cut, tag)?;
            } else {
                let tools = chunk.iter().map(|cut| &cut.tool).collect::<Vec<_>>();
                let set = self.op(Op::Compound, &tools, 0)?;
                stock = self.boolean(&stock, &set, Boolean::Cut, tag)?;
            }
            for cut in chunk {
                cut.verify(self.kernel, &stock)?;
            }
        }
        Ok(stock)
    }

    pub(super) fn machine(&self, c: &Call, stock: K::Shape, tag: u32) -> Result<K::Shape> {
        let frame = Workplane::new(c.symbol("face", "top")?)?;
        let summary = self.info(&stock)?;
        let entry = summary.bbox[frame.side][frame.axis];
        let depth = Depth::resolve(c, summary.size[frame.axis])?;
        // The six axial workplanes use a common span and direction. Build and
        // rotate once, then resolve every placement against the same input.
        let cutter = self.cutter(c, frame, depth)?;
        let cuts = pattern(c.args.get("at"))?
            .into_iter()
            .map(|uv| self.plan_cut(&stock, &cutter, entry, uv))
            .collect::<Result<Vec<_>>>()?;
        self.execute_cuts(stock, &cuts, tag)
    }
}

#[cfg(test)]
mod tests;
