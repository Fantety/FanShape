//! Translate geometric relations to scalar equations without running the solver.
use super::*;

impl Model {
    fn tangent(&mut self, c: &Call) -> Result<()> {
        let (a, b) = (self.curve(symbol(c, "a")?)?, self.curve(symbol(c, "b")?)?);
        if symbol(c, "a")? == symbol(c, "b")? {
            return Err(error("tangency requires two distinct curves"));
        }
        self.tangencies.push((c.line, a, b));
        match (a, b) {
            (Curve::Line(i, j), round) | (round, Curve::Line(i, j)) => {
                if c.args.contains_key("internal") {
                    return Err(error("use side with a line"));
                }
                let (p, r) = match round {
                    Curve::Ellipse(e) => (e.center, e.support(i, j)),
                    _ => round.circle()?,
                };
                let side = match c.symbol("side", "left")? {
                    "left" => 1.,
                    "right" => -1.,
                    _ => return Err(invalid("tangent side must be left or right")),
                };
                self.equation(c, vec![(Offset(i, j, p), 1.), (r, -side)], 0.);
            }
            _ => {
                if c.args.contains_key("side") {
                    return Err(error("use internal with two circles"));
                }
                let ((p, r), (q, s)) = (a.circle()?, b.circle()?);
                let sign = if c.symbol("internal", "false")? == "true" {
                    1.
                } else {
                    -1.
                };
                self.equation(c, vec![(length(p, q), 1.), (r, -1.), (s, sign)], 0.);
            }
        }
        Ok(())
    }
    fn relate(&mut self, c: &Call) -> Result<()> {
        let (a, b) = (symbol(c, "a")?, symbol(c, "b")?);
        if a == b {
            return Err(error("expected two distinct curves"));
        }
        let (a, b) = (self.curve(a)?, self.curve(b)?);
        match c.name.as_str() {
            "concentric" => {
                let (p, q) = (a.center()?, b.center()?);
                for k in 0..2 {
                    self.equation(
                        c,
                        vec![(Coordinate(p + k), 1.), (Coordinate(q + k), -1.)],
                        0.,
                    );
                }
            }
            "equal_radius" => {
                let ((_, r), (_, s)) = (a.circle()?, b.circle()?);
                self.equation(c, vec![(r, 1.), (s, -1.)], 0.);
            }
            "equal_axes" => {
                let ([p, r], [q, s]) = (a.axes()?, b.axes()?);
                self.equation(c, vec![(p, 1.), (q, -1.)], 0.);
                if (p, q) != (r, s) {
                    self.equation(c, vec![(r, 1.), (s, -1.)], 0.);
                }
            }
            _ => {
                let ((i, j), (p, q)) = (a.line()?, b.line()?);
                match c.name.as_str() {
                    "equal_length" => {
                        self.equation(c, vec![(length(i, j), 1.), (length(p, q), -1.)], 0.)
                    }
                    "collinear" => {
                        for t in [p, q] {
                            self.equation(c, vec![(Offset(i, j, t), 1.)], 0.);
                        }
                    }
                    _ => {
                        let target = match c.name.as_str() {
                            "parallel" => 0.,
                            "perpendicular" => std::f64::consts::FRAC_PI_2,
                            "angle" => c.num("value")?.rem_euclid(360.).to_radians(),
                            _ => return Err(error("unknown segment relation")),
                        };
                        // Canonical argument order also detects reversed duplicate dimensions.
                        let (u, v) = (Direction(i, j), Direction(p, q));
                        let (u, v, target) = if u <= v {
                            (u, v, target)
                        } else {
                            (v, u, -target)
                        };
                        self.equation(c, vec![(u, -1.), (v, 1.)], target);
                    }
                }
            }
        }
        Ok(())
    }
    fn point_curve(&mut self, c: &Call) -> Result<()> {
        let p = self.point(symbol(c, "a")?)?;
        let curve = self.curve(symbol(c, "id")?)?;
        match c.name.as_str() {
            "midpoint" => {
                let (a, b) = curve.line()?;
                for k in 0..2 {
                    self.equation(
                        c,
                        vec![
                            (Coordinate(p + k), 1.),
                            (Coordinate(a + k), -0.5),
                            (Coordinate(b + k), -0.5),
                        ],
                        0.,
                    );
                }
            }
            "signed_distance" => {
                let (a, b) = curve.line()?;
                self.equation(c, vec![(Offset(a, b, p), 1.)], c.num("value")?);
            }
            _ => {
                let terms = match curve {
                    Curve::Line(a, b) => vec![(Offset(a, b, p), 1.)],
                    Curve::Ellipse(e) => vec![(e.incidence(p), 1.)],
                    _ => {
                        let (o, r) = curve.circle()?;
                        vec![(length(o, p), 1.), (r, -1.)]
                    }
                };
                self.equation(c, terms, 0.);
                self.incidences.push((c.line, p, curve));
            }
        }
        Ok(())
    }
    pub(super) fn constrain(&mut self, c: &Call) -> Result<()> {
        let driven = match c.name.as_str() {
            "fix" => Some(symbol(c, "a")?),
            "radius" | "diameter" | "arc_length" | "major_radius" | "minor_radius" => {
                Some(symbol(c, "id")?)
            }
            _ => None,
        };
        if let Some(id) = driven {
            self.require_writable(id)?;
        }
        match c.name.as_str() {
            "tangent" => return self.tangent(c),
            "rigid" => return self.rigid(c),
            "major_radius" | "minor_radius" => {
                let [major, minor] = self.curve(symbol(c, "id")?)?.ellipse()?.radii();
                let term = if c.name == "major_radius" {
                    major
                } else {
                    minor
                };
                self.equation(c, vec![(term, 1.)], c.positive("value")?);
                return Ok(());
            }
            "arc_length" => {
                let id = symbol(c, "id")?;
                let Curve::Arc {
                    a,
                    b,
                    center,
                    clockwise,
                } = self.curve(id)?
                else {
                    return Err(error(format!("arc_length requires a sarc, got {id}")));
                };
                let (dx, dy) = delta(&self.seed, a, b);
                if dx.hypot(dy) <= TOL.fuzzy {
                    return Err(Error::new(
                        "E_SKETCH_DEGENERATE",
                        format!("{id}: start and end must differ; use scircle for a full turn"),
                    ));
                }
                // Swapping the endpoints and reversing sense gives the same arc.
                let term = if a < b {
                    ArcLength(a, b, center, clockwise)
                } else {
                    ArcLength(b, a, center, !clockwise)
                };
                self.equation(c, vec![(term, 1.)], c.positive("value")?);
                return Ok(());
            }
            "parallel" | "perpendicular" | "angle" | "collinear" | "equal_length"
            | "equal_radius" | "equal_axes" | "concentric" => return self.relate(c),
            "midpoint" | "signed_distance" | "on_curve" => return self.point_curve(c),
            "radius" | "diameter" => {
                let (_, r) = self.curve(symbol(c, "id")?)?.circle()?;
                let scale = if c.name == "diameter" { 2. } else { 1. };
                self.equation(c, vec![(r, scale)], c.positive("value")?);
                return Ok(());
            }
            _ => (),
        }
        let a = self.point(symbol(c, "a")?)?;
        if c.name == "fix" {
            self.equation(c, vec![(Coordinate(a), 1.)], c.num("x")?);
            self.equation(c, vec![(Coordinate(a + 1), 1.)], c.num("y")?);
            return Ok(());
        }
        let b = self.point(symbol(c, "b")?)?;
        if a == b {
            return Err(error("expected distinct point names"));
        }
        let diff = |k: usize| vec![(Coordinate(b + k), 1.), (Coordinate(a + k), -1.)];
        match c.name.as_str() {
            "symmetric" => {
                let (i, j) = self.curve(symbol(c, "axis")?)?.line()?;
                self.equation(c, vec![(Offset(i, j, a), 1.), (Offset(i, j, b), 1.)], 0.);
                self.equation(
                    c,
                    vec![(Projection(i, j, a), 1.), (Projection(i, j, b), -1.)],
                    0.,
                );
            }
            "horizontal" => self.equation(c, diff(1), 0.),
            "vertical" => self.equation(c, diff(0), 0.),
            "coincident" => {
                self.equation(c, diff(0), 0.);
                self.equation(c, diff(1), 0.)
            }
            "dx" => self.equation(c, diff(0), c.num("value")?),
            "dy" => self.equation(c, diff(1), c.num("value")?),
            "distance" => self.equation(c, vec![(length(a, b), 1.)], c.positive("value")?),
            "direction" => self.equation(
                c,
                vec![(Direction(a, b), 1.)],
                c.num("angle")?.rem_euclid(360.).to_radians(),
            ),
            "reference" => self.references.push((c.line, a, b)),
            _ => return Err(error("unknown sketch constraint")),
        }
        Ok(())
    }
}
