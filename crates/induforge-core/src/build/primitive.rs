use super::*;
impl<K: Kernel> Builder<'_, K> {
    pub(super) fn primitive(&self, c: &Call) -> Result<K::Shape> {
        let name = c.name.as_str();
        let basic = |op| self.op(op, &[], 0);
        let mut s = match name {
            "box" => basic(Op::Box([
                c.positive("w")?,
                c.positive("l")?,
                c.positive("h")?,
            ]))?,
            "cyl" => basic(Op::Cylinder(radius(c)?, c.positive("h")?))?,
            "cone" => {
                let a = c.num("r1")?;
                let b = c.num("r2")?;
                if a < 0. || b < 0. || a == b {
                    return Err(invalid("invalid cone radii"));
                }
                basic(Op::Cone(a, b, c.positive("h")?))?
            }
            "sphere" => basic(Op::Sphere(c.positive("r")?))?,
            "torus" => {
                let r = c.positive("r")?;
                let t = c.positive("tube")?;
                if t >= r {
                    return Err(invalid("major radius must exceed tube radius"));
                }
                basic(Op::Torus(r, t))?
            }
            "pipe" => {
                let ro = c.positive("ro")?;
                let ri = c.positive("ri")?;
                let h = c.positive("h")?;
                if ri >= ro {
                    return Err(invalid("pipe radii"));
                }
                self.boolean(
                    &basic(Op::Cylinder(ro, h))?,
                    &basic(Op::Cylinder(ri, h + 2. * k::TOL.extension(h)))?,
                    Boolean::Cut,
                    0,
                )?
            }
            "extrude" => {
                let mut f = self.profile(c.arg("profile")?, false)?;
                let h = c.positive("h")?;
                let frame = f.1.take();
                let mut out = self.extrude_region(f, h)?;
                if let Some(frame) = frame {
                    if c.args.contains_key("axis") {
                        return Err(invalid("explicit sketch frame conflicts with axis"));
                    }
                    for (axis, angle) in ["x", "y", "z"].into_iter().zip(frame.rotations()) {
                        if angle != 0. {
                            out = self.rotate(&out, axis, angle)?;
                        }
                    }
                    self.translate(&out, frame.origin)?
                } else {
                    self.orient(
                        &out,
                        match c.symbol("axis", "z")? {
                            "x" => "right",
                            "y" => "back",
                            "z" => "top",
                            _ => return Err(invalid("invalid axis")),
                        },
                    )?
                }
            }
            "revolve" => {
                let p = self.profile(c.arg("profile")?, true)?;
                let a = c.default_num("angle", 360.)?;
                if a <= 0. || a > 360. {
                    return Err(invalid("angle must be in (0,360]"));
                }
                let out = self.revolve_region(p, a)?;
                self.orient(
                    &out,
                    match c.symbol("axis", "z")? {
                        "x" => "right",
                        "y" => "back",
                        "z" => "top",
                        _ => return Err(invalid("invalid axis")),
                    },
                )?
            }
            _ => return Err(invalid(format!("{name} is not a solid"))),
        };
        if let Some(z) = c.args.get("z0") {
            if c.args.contains_key("at") {
                return Err(invalid("use at or z0"));
            }
            s = self.aligned(&s, 2, 0., z.num()?)?
        }
        if let Some(at) = c.args.get("at") {
            let copies = pattern(Some(at))?
                .into_iter()
                .map(|p| self.translate(&s, p))
                .collect::<Result<Vec<_>>>()?;
            if copies.len() == 1 {
                return Ok(copies[0].clone());
            }
            return self.op(Op::Compound, &copies.iter().collect::<Vec<_>>(), 0);
        }
        Ok(s)
    }
}
