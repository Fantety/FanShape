use super::*;
use crate::FaceQuery;
use std::collections::BTreeSet;
use workplane::Workplane;

fn opening<'a>(
    value: &Value,
    faces: &'a [k::Face],
    stock: &k::ShapeSummary,
    path: &str,
) -> Result<Vec<&'a k::Face>> {
    let matches: Vec<_> = match value {
        Value::Symbol(name) => {
            let plane = Workplane::new(name)?;
            let at = stock.bbox[plane.side][plane.axis];
            let sign = if plane.side == 1 { 1. } else { -1. };
            faces
                .iter()
                .filter(|f| {
                    let alignment = sign * f.axis[plane.axis];
                    f.kind == k::SurfaceKind::Plane
                        && alignment > 0.
                        && k::TOL.parallel(alignment)
                        && (f.centroid[plane.axis] - at).abs() <= k::TOL.position(at)
                })
                .collect()
        }
        Value::Call(c) if c.name == "faces" => FaceQuery::opening(c)?.matching(faces, path)?,
        _ => return Err(invalid("expected opening name or faces(...)")),
    };
    if matches.is_empty() || matches.len() > 1 && matches!(value, Value::Symbol(_)) {
        return Err(Error::selection(
            path,
            matches.len(),
            matches.iter().map(|f| format!("face/{}", f.id)),
            "inspect faces; specify faces(normal=...,area=...) or unique=false for all matches",
        ));
    }
    Ok(matches)
}

impl<K: Kernel> Builder<'_, K> {
    pub(super) fn shell(&self, c: &Call, src: &K::Shape, tag: u32) -> Result<K::Shape> {
        let t = c.positive("t")?;
        if t <= k::TOL.length {
            return Err(invalid("shell thickness must exceed length tolerance"));
        }
        let offset = match c.symbol("side", "inward")? {
            "inward" => -t,
            "outward" => t,
            _ => return Err(invalid("shell side must be inward or outward")),
        };
        let stock = self.info(src)?;
        if stock.solids != 1 {
            return Err(invalid("shell requires a single solid"));
        }
        let default = Value::Symbol("top".into());
        let selectors = match c.args.get("open").unwrap_or(&default) {
            Value::List(items) => items.as_slice(),
            one => std::slice::from_ref(one),
        };
        let count = stock.faces as usize;
        self.charge(selectors.len() * (1 + count / 32) + count.saturating_mul(count) / 16)?;
        let faces = self.kernel.faces(src).map_err(err)?;
        let mut ids = BTreeSet::new();
        for (i, value) in selectors.iter().enumerate() {
            let path = format!("shell.open[{i}]");
            for f in opening(value, &faces, &stock, &path)? {
                if !ids.insert(f.id) {
                    return Err(sel(format!("{path}: face/{} selected twice", f.id)));
                }
            }
        }
        if ids.len() == faces.len() {
            return Err(sel("shell must retain at least one wall"));
        }
        let shell = self
            .op(
                Op::Shell {
                    offset,
                    openings: ids.into_iter().collect(),
                },
                &[src],
                tag,
            )
            .map_err(|mut e| {
                e.suggestion = "reduce t or inspect faces and refine shell openings".into();
                e
            })?;
        let result = self.info(&shell)?;
        // Signed offset is a material-side contract, not just an OCCT flag.
        // Reject inverted or detached offsets even if their B-Rep is valid.
        let (shared, error) = self.kernel.overlap(src, &shell).map_err(err)?;
        let expected = if offset < 0. { result.volume } else { 0. };
        let tol = k::TOL.volume + k::TOL.relative * result.volume + error;
        if result.solids != 1
            || (shared - expected).abs() > tol
            || offset < 0. && result.volume >= stock.volume
        {
            return Err(Error::new(
                "E_FEATURE_FAILED",
                "shell did not preserve the requested material side; reduce thickness",
            ));
        }
        Ok(shell)
    }
}
