use super::*;
pub(super) fn separated<T>(tools: &[T], bounds: impl Fn(&T) -> &[Point3; 2]) -> bool {
    let mut boxes = tools.iter().map(bounds).collect::<Vec<_>>();
    if boxes.len() < 2 {
        return true;
    }
    // Sweep the widest center extent. Only disjoint projections can be
    // discarded; every remaining pair still uses the original tolerance.
    let axis = (0..3)
        .max_by(|&a, &b| {
            let span = |j: usize| {
                let (lo, hi) = boxes
                    .iter()
                    .map(|p| p[0][j] + p[1][j])
                    .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| {
                        (lo.min(v), hi.max(v))
                    });
                hi - lo
            };
            span(a).total_cmp(&span(b))
        })
        .unwrap();
    boxes.sort_unstable_by(|a, b| a[0][axis].total_cmp(&b[0][axis]));
    boxes.iter().enumerate().all(|(i, a)| {
        boxes[i + 1..]
            .iter()
            .take_while(|b| b[0][axis] <= a[1][axis] + k::TOL.length)
            .all(|b| {
                (0..3)
                    .any(|j| a[1][j] + k::TOL.length < b[0][j] || b[1][j] + k::TOL.length < a[0][j])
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
        let evidence = |mut e: Error| {
            if e.code != "E_BUDGET" {
                let bounds = |operand| serde_json::json!(self.kernel.exact_bounds(operand).ok());
                e.reason = format!(
                    "{}; {b:?} operands (mm): stock_bbox={}, tool_bbox={}",
                    e.reason,
                    bounds(s),
                    bounds(t)
                )
                .into();
                e.suggestion = "Inspect both operands and a section through their interface. Check for tangency, coincident faces or small overlap; these are hypotheses, not established causes.".into();
            }
            e
        };
        let fail = |s| evidence(classified("E_BOOLEAN_FAILED", s));
        self.charge(2)?;
        let result = self
            .kernel
            .make(&Op::Boolean(b), &[s, t], tag)
            .map_err(fail)?;
        let (before, mb) = self.measured(s).map_err(evidence)?;
        let (after, ma) = self.measured(&result).map_err(evidence)?;
        inspect::changed(before.volume, after.volume, b).map_err(fail)?;
        if (after.volume - before.volume).abs() <= mb.volume_error + ma.volume_error {
            return Err(evidence(Error::new(
                "E_MEASUREMENT",
                "boolean volume change is below measurement uncertainty",
            )));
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
        if c.row_step() == Some(fanshape_lang::RowStep::Join) {
            // Each row was checked at its boundary. Reuse the effect check's
            // post-union summary rather than integrating the result again.
            let (result, _, after) = self.checked_boolean(&s, &t, Boolean::Add, tag)?;
            if after.solids != 1 {
                return Err(Error::new(
                    "E_TOPOLOGY", "row does not form one connected solid with previous rows",
                ).with_suggestion(
                    "check the row position, orientation and overlap; order connecting rows first or use separate instances",
                ));
            }
            return Ok(result);
        }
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
        for &d in &offsets {
            for t in &tools.0 {
                placed.push(self.translate(t, d)?);
            }
        }
        if b == Boolean::Cut && total > 1 {
            let candidates = if let [tool] = tools.0.as_slice() {
                // The same solid is translated, never rotated, scaled, or cut.
                // Use the checked local integral and translate its *exact* box.
                // This is only the separation test: each actual tool/stock
                // intersection, conservation and residual check still follows.
                let (local, report) = self.measured(tool)?;
                let mut candidates = Vec::with_capacity(total);
                for (i, d) in offsets.into_iter().enumerate() {
                    if i > 0 {
                        self.charge_measurement(&local)?;
                    }
                    let mut info = local.clone();
                    info.bbox = info.bbox.map(|p| k::geometry::along(p, d, 1.));
                    info.centroid = k::geometry::along(info.centroid, d, 1.);
                    inspect::check_measurement(&info, &report)
                        .map_err(|e| classified("E_MEASUREMENT", e))?;
                    candidates.push(info);
                }
                candidates
            } else {
                placed
                    .iter()
                    .map(|t| self.info(t))
                    .collect::<Result<Vec<_>>>()?
            };
            if separated(&candidates, |s| &s.bbox) {
                for chunk in placed.chunks(32) {
                    let mut expected = 0.;
                    let batch = self
                        .kernel
                        .intersection_measures(&s, chunk)
                        .filter(|v| v.len() == chunk.len());
                    for (i, tool) in chunk.iter().enumerate() {
                        let amount = if let Some(entries) = &batch {
                            self.charge(3)?;
                            let (a, m) = &entries[i];
                            self.charge_measurement(a)?;
                            inspect::check_measurement(a, m)
                                .map(|_| a.clone())
                                .map_err(|e| classified("E_MEASUREMENT", e))
                        } else {
                            let overlap =
                                self.op(Op::Boolean(Boolean::Intersect), &[&s, tool], 0)?;
                            self.info(&overlap)
                        }
                        .map_err(|e| {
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
