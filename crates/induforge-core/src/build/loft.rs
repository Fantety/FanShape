use super::*;
use crate::sketch::Boundaries;

#[derive(PartialEq)]
enum Correspondence {
    Implicit,
    Named(Vec<Vec<String>>),
    Explicit,
}

fn hole_error(reason: impl Into<String>) -> Error {
    let mut e = sel(reason);
    e.suggestion =
        "inspect sketch regions; specify holes=[a,b,...] on every section in matching order".into();
    e
}

// An explicit list names one local curve on each immediate inner loop. Two
// different curves on the same loop must not silently count as two holes.
fn order<S>(
    loops: &mut Boundaries<S>,
    ids: Option<&Value>,
    index: usize,
) -> Result<Correspondence> {
    let holes = &mut loops.holes;
    if let Some(ids) = ids {
        let ids = ids.list()?;
        if ids.len() != holes.len() {
            return Err(hole_error(format!(
                "section {index}: holes needs one curve per hole (expected {}, got {})",
                holes.len(),
                ids.len()
            )));
        }
        for (pos, id) in ids.iter().enumerate() {
            let name = id.symbol()?;
            let Some(slot) = holes
                .iter()
                .position(|(names, _)| names.iter().any(|n| n == name))
            else {
                return Err(Error::selection(
                    &format!("loft.sections[{index}].holes[{pos}]/{name}"),
                    0,
                    holes.iter().map(|(names, _)| names[0].clone()),
                    "inspect sketch regions; use one boundary curve per inner loop",
                ));
            };
            if slot < pos {
                return Err(hole_error(format!(
                    "section {index}: repeated hole loop at {name}"
                )));
            }
            holes.swap(pos, slot);
        }
        return Ok(Correspondence::Explicit);
    }
    if holes.len() < 2 {
        return Ok(Correspondence::Implicit);
    }
    for (names, _) in holes.iter_mut() {
        names.sort_unstable();
    }
    holes.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    Ok(Correspondence::Named(
        holes.iter().map(|(names, _)| names.clone()).collect(),
    ))
}

impl<K: Kernel> Builder<'_, K> {
    fn loft_row(&self, section: &Value, index: usize) -> Result<(Correspondence, Vec<K::Shape>)> {
        let c = section.call()?;
        let (profile, frame, ids) = if c.name == "section" {
            (
                c.arg("profile")?,
                crate::sketch::read_frame(c)?,
                c.args.get("holes"),
            )
        } else {
            (section, None, None)
        };
        let (mut loops, local) = self.boundaries(profile, true)?;
        if frame.is_some() && local.is_some() {
            return Err(invalid("section frame conflicts with sketch frame"));
        }
        let key = order(&mut loops, ids, index)?;
        let row = std::iter::once(loops.outer)
            .chain(loops.holes.into_iter().map(|(_, s)| s))
            .map(|s| match frame.or(local) {
                Some(f) => self.place(s, f),
                None => Ok(s),
            })
            .collect::<Result<Vec<_>>>()?;
        Ok((key, row))
    }
    pub(super) fn loft(&self, c: &Call) -> Result<K::Shape> {
        let sections = c.arg("sections")?.list()?;
        let n = sections.len();
        if !(2..=32).contains(&n) {
            return Err(invalid("loft requires 2..32 sections"));
        }
        let mut faces = Vec::new();
        let mut expected = None;
        for (i, section) in sections.iter().enumerate() {
            let line = section.call()?.line;
            let (key, row) = self
                .loft_row(section, i)
                .map_err(|e| e.at(line, "section"))?;
            if let Some((width, ref first)) = expected {
                if row.len() != width {
                    return Err(hole_error(format!(
                        "section {i}: expected {} holes, got {}",
                        width - 1,
                        row.len() - 1
                    ))
                    .at(line, "section"));
                }
                if *first != key {
                    return Err(
                        hole_error(format!("section {i}: ambiguous hole correspondence"))
                            .at(line, "section"),
                    );
                }
            } else {
                self.charge(n * n * row.len() + row.len() * (row.len() - 1) / 2)?;
                expected = Some((row.len(), key));
            }
            faces.extend(row);
        }
        let ruled = c.symbol("ruled", "false")? == "true";
        let loops = faces.len() / n;
        let op = if loops == 1 {
            Op::Loft { ruled }
        } else {
            Op::LoftRegions { ruled, loops }
        };
        self.op(op, &faces.iter().collect::<Vec<_>>(), 0)
            .map_err(|mut e| {
                if loops > 1 {
                    e.suggestion =
                        "check holes order, wall clearance and section spacing; try ruled=true"
                            .into();
                }
                e
            })
    }
}
