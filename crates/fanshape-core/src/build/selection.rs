use super::*;
fn predicate(e: &Edge, c: &Call, tags: &BTreeMap<String, u32>) -> Result<bool> {
    for (key, v) in &c.args {
        let k = key.trim_end_matches(['<', '>', '=']);
        let cmp = &key[k.len()..];
        let ok = match k {
            "unique" => true,
            "axis" | "normal" => {
                let a = inspect::axis(v.symbol()?).map_err(sel)?;
                if k == "normal" {
                    a.iter()
                        .zip(e.planar_axes)
                        .any(|(axis, adjacent)| *axis != 0. && adjacent)
                } else {
                    k::TOL.parallel(a.iter().zip(e.axis).map(|(x, y)| x * y).sum::<f64>())
                }
            }
            "type" => match v.symbol()? {
                "line" => e.kind == GeometryKind::Line,
                "circle" => e.kind == GeometryKind::Circle,
                "ellipse" => e.kind == GeometryKind::Ellipse,
                _ => return Err(sel("expected line, circle or ellipse")),
            },
            "adjacent" => match v.symbol()? {
                "plane" => e.planar,
                "cylinder" => e.cylindrical,
                _ => return Err(sel("expected plane or cylinder")),
            },
            "rim" => e.rim == inspect::rim(v.symbol()?).map_err(sel)?,
            "from" => e.origins.contains(
                tags.get(v.symbol()?)
                    .ok_or_else(|| sel("unknown feature tag"))?,
            ),
            _ => {
                let x = match k {
                    "length" => e.length,
                    "radius" => e.radius,
                    "major_radius" | "minor_radius" => {
                        let Some(ellipse) = e.ellipse else {
                            return Ok(false);
                        };
                        if k == "major_radius" {
                            ellipse.major_radius
                        } else {
                            ellipse.minor_radius
                        }
                    }
                    "x" => e.center[0],
                    "y" => e.center[1],
                    "z" => e.center[2],
                    _ => return Err(sel("unknown filter")),
                };
                let y = v.num()?;
                match cmp {
                    "<" => x < y,
                    ">" => x > y,
                    "<=" => x <= y,
                    ">=" => x >= y,
                    _ => (x - y).abs() <= k::DESIGN_TOL,
                }
            }
        };
        if !ok {
            return Ok(false);
        }
    }
    Ok(true)
}
pub(super) fn select(edges: &[Edge], v: &Value, tags: &BTreeMap<String, u32>) -> Result<Vec<u32>> {
    matching(edges, v, tags, None)
}
pub(super) fn matching(
    edges: &[Edge],
    v: &Value,
    tags: &BTreeMap<String, u32>,
    projection: Option<&str>,
) -> Result<Vec<u32>> {
    let mut ids = vec![];
    let mut unique = false;
    for e in edges {
        let yes = match v {
            Value::Symbol(s) => inspect::named(e, s).map_err(sel)?,
            Value::Call(c) if c.name == "edges" => {
                unique = match c.symbol("unique", "false")? {
                    "true" => true,
                    "false" => false,
                    _ => return Err(sel("unique must be true or false")),
                };
                predicate(e, c, tags)?
            }
            _ => return Err(sel("expected edges(...) or named selector")),
        };
        if yes {
            ids.push(e.id)
        }
    }
    if let Some(id) = projection
        && ids.len() != 1
    {
        return Err(Error::selection(
            &format!("sketch/references/{id}"),
            ids.len(),
            edges
                .iter()
                .filter(|e| ids.is_empty() || ids.contains(&e.id))
                .map(|e| format!("{} {:?} center={:?}", e.id, e.kind, e.center)),
            "inspect source edges; refine project_edge with type, axis, x/y/z or from",
        ));
    }
    if ids.is_empty() || unique && ids.len() != 1 {
        return Err(sel(format!(
            "{} matches; candidates: {:?}",
            ids.len(),
            edges
                .iter()
                .filter(|e| ids.is_empty() || ids.contains(&e.id))
                .take(8)
                .map(|e| (e.id, e.kind, e.center))
                .collect::<Vec<_>>()
        )));
    }
    Ok(ids)
}

/// Describe the *requested* treatment, not a guessed failing edge. A general
/// solid's extents are not a radius limit, especially after cuts and blends.
pub(super) fn treatment_error(
    mut error: Error,
    call: &Call,
    op: &Op,
    edges: &[Edge],
    bounds: impl FnOnce() -> Option<[Point3; 2]>,
) -> Error {
    if matches!(error.code.as_str(), "E_KERNEL" | "E_BUDGET") {
        return error;
    }
    let (parameter, size, ids) = match op {
        Op::Fillet(r, ids) => ("r", r, ids),
        Op::Chamfer(w, ids) => ("w", w, ids),
        _ => return error,
    };
    let samples = ids.iter().take(4).filter_map(|&id| {
        edges.iter().find(|e| e.id == id).map(|e| {
            format!(
                "{} {:?} center={:?} length={}",
                id, e.kind, e.center, e.length
            )
        })
    });
    error.selection = Some(Box::new(fanshape_lang::Selection {
        object_path: format!("{}/edges", call.name),
        candidate_count: ids.len(),
        candidates: samples.collect(),
    }));
    let extent = bounds().map(|[lo, hi]| k::geometry::sub(hi, lo));
    error.reason = format!(
        "{}; {} {parameter}={size} mm, {} selected edges, stock XYZ size (mm)={}",
        error.reason,
        call.name,
        ids.len(),
        serde_json::json!(extent)
    )
    .into();
    // Only a single axis-aligned box with all four Z edges treated has
    // this simple half-span bound. Never infer it from a general AABB.
    if let Some(Value::Call(src)) = &call.input
        && src.name == "box"
        && edges.len() == 12
        && ids.len() == 4
        && call.symbol("edges", "").ok() == Some("vertical")
        && let (Ok(w), Ok(l), Ok(h)) = (src.num("w"), src.num("l"), src.num("h"))
        && *size >= w.min(l) / 2.
    {
        let thin = if w < l { "x" } else { "y" };
        let mut hint = format!(
            "vertical selects Z-parallel edges; keep {parameter} below {} mm (half the smaller XY span) to leave a straight land",
            w.min(l) / 2.
        );
        if *size < w.max(l).min(h) / 2. {
            hint.push_str(&format!(
                "; for a rounded broad-face outline instead, check | {}(edges(type=line,axis={thin}),{size}) before other cuts", call.name
            ));
        }
        error.suggestion = hint.into();
    } else if matches!(
        error.code.as_str(),
        "E_FILLET_FAILED" | "E_CHAMFER_FAILED" | "E_FEATURE_FAILED"
    ) {
        error.suggestion = "Check adjacent lands and edge direction before reducing size. For a thin plate's outline select lines parallel to its thickness, e.g. edges(type=line,axis=y) for an XZ panel. Treat the outline before nearby cuts. The samples are selected edges, not identified culprits.".into();
    }
    error
}
