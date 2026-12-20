use super::*;
impl<K: Kernel> Builder<'_, K> {
    fn tool(&self, c: &Call, nominal: f64, through: bool) -> Result<K::Shape> {
        let extra = k::TOL.extension(nominal);
        let depth = if through { nominal + extra } else { nominal };
        let height = depth + extra;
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
                return self.boolean(&drill, &cyl(rb, h)?, Boolean::Add, 0);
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
                return self.boolean(
                    &drill,
                    &self.translate(&sink, [0., 0., (extra - h) / 2.])?,
                    Boolean::Add,
                    0,
                );
            }
            return Ok(drill);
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
        let solid = self.extrude_region(face, -height)?;
        self.translate(&solid, [0., 0., extra])
    }
    pub(super) fn machine(&self, c: &Call, mut s: K::Shape, tag: u32) -> Result<K::Shape> {
        let face = c.symbol("face", "top")?;
        let frame = workplane::Workplane::new(face)?;
        let (i, side) = (frame.axis, frame.side);
        let stock = self.info(&s)?;
        let entry = stock.bbox[side][i];
        let through = matches!(c.args.get("depth"), None | Some(Value::Symbol(_)))
            && c.symbol("depth", "through")? == "through";
        let depth = if through {
            stock.size[i]
        } else {
            c.positive("depth")?
        };
        if !through && (depth <= k::TOL.length || depth >= stock.size[i] - k::TOL.length) {
            return Err(invalid(
                "blind depth must resolve both the cut and the remaining floor",
            ));
        }
        let tool = self.orient(&self.tool(c, depth, through)?, face)?;
        let mut floors = Vec::new();
        if !through {
            floors.push(frame.plane(entry, depth));
        }
        if c.args.contains_key("cbdepth") {
            floors.push(frame.plane(entry, c.positive("cbdepth")?));
        }
        let sink_end = if c.args.contains_key("csink") {
            let height = (c.positive("csink")? - c.positive("d")?)
                / (2. * (c.default_num("angle", 90.)? / 2.).to_radians().tan());
            // A section exactly on the cone end can coincide with the exit
            // face. Check the smaller bore just past that face as well.
            Some([
                frame.plane(entry, height),
                frame.plane(entry, height + k::TOL.length),
            ])
        } else {
            None
        };
        let mut tools = Vec::new();
        for p in pattern(c.args.get("at"))? {
            if p[2] != 0. {
                return Err(invalid("machining positions are 2D workplane coordinates"));
            }
            self.charge(5)?;
            let t = self.translate(&tool, frame.position(p, entry))?;
            let bounds = self.info(&t)?;
            let reach = (entry - bounds.bbox[1 - side][i]).abs();
            if reach + k::TOL.length < depth || (!through && (reach - depth).abs() > k::TOL.length)
            {
                return Err(err("feature: cutter depth mismatch".into()));
            }
            let (full, covered) = self
                .kernel
                .footprint(&t, &s, frame.plane(entry, 0.))
                .map_err(err)?;
            if full <= 0. || (full - covered).abs() > k::TOL.area + full * k::TOL.relative {
                return Err(invalid(
                    "feature crosses workplane boundary or existing opening; use cut",
                ));
            }
            for end in sink_end.into_iter().flatten() {
                self.charge(1)?;
                // A through-drill can exit early on stepped stock. The
                // countersink must still transition into a smaller bore.
                let (a, b) = self.kernel.footprint(&t, &s, end).map_err(err)?;
                if a <= 0. || (a - b).abs() > k::TOL.area + k::TOL.relative * a {
                    return Err(err("feature: missing countersink transition".into()));
                }
            }
            tools.push((t, bounds));
        }
        let batch = tools.len() > 1 && boolean::separated(&tools);
        for chunk in tools.chunks(32) {
            if chunk.len() > 1 && batch {
                let set = self.op(
                    Op::Compound,
                    &chunk.iter().map(|(t, _)| t).collect::<Vec<_>>(),
                    0,
                )?;
                s = self.boolean(&s, &set, Boolean::Cut, tag)?;
                for (t, _) in chunk {
                    self.kernel.verify_cut(&s, t, &floors).map_err(err)?;
                }
            } else {
                for (t, _) in chunk {
                    if tools.len() > 1 {
                        let (full, covered) = self
                            .kernel
                            .footprint(t, &s, frame.plane(entry, 0.))
                            .map_err(err)?;
                        if (full - covered).abs() > k::TOL.area + full * k::TOL.relative {
                            return Err(invalid("overlapping machining pattern"));
                        }
                    }
                    s = self.boolean(&s, t, Boolean::Cut, tag)?;
                    self.kernel.verify_cut(&s, t, &floors).map_err(err)?;
                }
            }
        }
        Ok(s)
    }
}
