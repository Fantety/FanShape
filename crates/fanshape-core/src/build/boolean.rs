use super::*;
pub(super) fn separated<T>(tools: &[T], bounds: impl Fn(&T) -> &[Point3; 2]) -> bool {
    tools.iter().enumerate().all(|(i, tool)| {
        let a = bounds(tool);
        tools[..i].iter().all(|other| {
            let b = bounds(other);
            (0..3).any(|j| a[1][j] + k::TOL.length < b[0][j] || b[1][j] + k::TOL.length < a[0][j])
        })
    })
}
impl<K: Kernel> Builder<'_, K> {
    pub(super) fn boolean(
        &self,
        s: &K::Shape,
        t: &K::Shape,
        b: Boolean,
        tag: u32,
    ) -> Result<K::Shape> {
        self.checked_boolean(s, t, b, tag)
            .map(|(result, _, _)| result)
    }

    /// Return the effect check's summaries with their result, never via a
    /// cache that could outlive a stock change or a failed transaction.
    pub(super) fn checked_boolean(
        &self,
        s: &K::Shape,
        t: &K::Shape,
        b: Boolean,
        tag: u32,
    ) -> Result<(K::Shape, k::ShapeSummary, k::ShapeSummary)> {
        let fail = |s| classified("E_BOOLEAN_FAILED", s);
        self.charge(2)?;
        let result = self
            .kernel
            .make(&Op::Boolean(b), &[s, t], tag)
            .map_err(fail)?;
        let (before, mb) = self.measured(s)?;
        let (after, ma) = self.measured(&result)?;
        inspect::changed(before.volume, after.volume, b).map_err(fail)?;
        if (after.volume - before.volume).abs() <= mb.volume_error + ma.volume_error {
            return Err(Error::new(
                "E_MEASUREMENT",
                "boolean volume change is below measurement uncertainty",
            ));
        }
        Ok((result, before, after))
    }
}

/// A tool compound is an explicit set of validated, individually effective operands.
struct SolidSet<S>(Vec<S>);
impl<K: Kernel> Builder<'_, K> {
    fn tool_set(&self, t: K::Shape) -> Result<SolidSet<K::Shape>> {
        let a = self.info(&t)?;
        if a.solids == 1 {
            return Ok(SolidSet(vec![t]));
        }
        if !(2..=1024).contains(&a.solids) {
            return Err(invalid("expected 1..1024 tool solids"));
        }
        let mut members = Vec::with_capacity(a.solids as usize);
        for i in 0..a.solids {
            members.push(self.op(Op::Member(i), &[&t], 0)?);
        }
        Ok(SolidSet(members))
    }
    pub(super) fn boolean_feature(
        &mut self,
        mut s: K::Shape,
        c: &Call,
        tag: u32,
    ) -> Result<K::Shape> {
        let t = self.solid(c.arg("tool")?)?;
        let b = match c.name.as_str() {
            "add" => Boolean::Add,
            "cut" => Boolean::Cut,
            _ => Boolean::Intersect,
        };
        if b == Boolean::Intersect {
            // A compound denotes the union of its members here. Repeated
            // pairwise intersection would change that meaning.
            let checked = self.tool_set(t.clone())?;
            if checked.0.len() > 1 {
                for member in checked.0 {
                    let overlap = self.op(Op::Boolean(b), &[&s, &member], 0)?;
                    self.info(&overlap).map_err(|e| {
                        Error::new(
                            "E_BOOLEAN_FAILED",
                            format!("empty intersection member: {}", e.reason),
                        )
                    })?;
                }
            }
            return self.boolean(&s, &t, b, tag);
        }
        let tools = self.tool_set(t)?;
        let offsets = pattern(c.args.get("at"))?;
        let total = offsets.len() * tools.0.len();
        if total > 1024 {
            return Err(Error::new(
                "E_BUDGET",
                "expanded tool pattern exceeds 1024 positions",
            ));
        }
        // Only disjoint cuts can be batched without changing sequential
        // semantics. Check each overlap against the uncut stock, then check
        // conservation and the absence of residual solids for the whole batch.
        let mut placed = Vec::with_capacity(total);
        for d in offsets {
            for t in &tools.0 {
                placed.push(self.translate(t, d)?);
            }
        }
        if b == Boolean::Cut && total > 1 {
            let candidates = placed
                .iter()
                .map(|t| self.info(t))
                .collect::<Result<Vec<_>>>()?;
            if separated(&candidates, |s| &s.bbox) {
                for chunk in placed.chunks(32) {
                    let mut expected = 0.;
                    for tool in chunk {
                        let overlap = self.op(Op::Boolean(Boolean::Intersect), &[&s, tool], 0)?;
                        let amount = self.info(&overlap).map_err(|e| {
                            Error::new(
                                "E_BOOLEAN_FAILED",
                                format!("pattern tool overlap: {}", e.reason),
                            )
                        })?;
                        expected += amount.volume;
                    }
                    let tools = self.op(Op::Compound, &chunk.iter().collect::<Vec<_>>(), 0)?;
                    let (result, before, after) = self.checked_boolean(&s, &tools, b, tag)?;
                    // Keep the logical cost of the batch conservation check,
                    // without integrating either unchanged shape a second time.
                    self.charge_measurement(&before)?;
                    self.charge_measurement(&after)?;
                    s = result;
                    let removed = before.volume - after.volume;
                    if (removed - expected).abs()
                        > k::TOL.volume
                            + k::TOL.relative * expected
                            + k::TOL.integration * before.volume
                    {
                        return Err(Error::new(
                            "E_MEASUREMENT",
                            "batch cut violates volume conservation",
                        ));
                    }
                    self.kernel.verify_cut(&s, &tools, &[]).map_err(err)?;
                }
                return Ok(s);
            }
        }
        for tool in placed {
            s = self.boolean(&s, &tool, b, tag)?;
        }
        Ok(s)
    }
}
