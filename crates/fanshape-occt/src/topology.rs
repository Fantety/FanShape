use super::*;

fn take<'a>(data: &mut &'a [f64], n: usize) -> Result<&'a [f64]> {
    let (chunk, rest) = data.split_at_checked(n).ok_or("truncated topology")?;
    *data = rest;
    Ok(chunk)
}
fn count(n: f64) -> Result<usize> {
    if n.fract() != 0. || !(0. ..=i32::MAX as f64).contains(&n) {
        return Err("invalid topology count".into());
    }
    Ok(n as usize)
}

pub(super) struct EllipseInfo {
    pub center: Point3,
    pub axis: Vector3,
    pub length: f64,
    pub geometry: EllipticEdge,
}
impl OcctKernel {
    // Only called when an edge list actually contains a possible ellipse.
    pub(super) fn ellipses(
        &self,
        s: &Shape,
    ) -> Result<std::collections::BTreeMap<EdgeId, EllipseInfo>> {
        let mut out = std::collections::BTreeMap::new();
        for d in self
            .data(Operation::EllipseInfo, &[s], &[])?
            .as_chunks::<15>()
            .0
        {
            let id = count(d[0])? as EdgeId;
            let (axis, major_direction) = (point(&d[4..]), point(&d[7..]));
            let sweep = d[13] - d[12];
            if id == 0
                || out.contains_key(&id)
                || d[10] < d[11]
                || d[11] <= 0.
                || d[14] <= 0.
                || sweep <= 0.
                || sweep > std::f64::consts::TAU + TOL.direction
                || geometry::Frame::new(point(&d[1..]), major_direction, axis).is_none()
            {
                return Err("invalid ellipse record".into());
            }
            out.insert(
                id,
                EllipseInfo {
                    center: point(&d[1..]),
                    axis,
                    length: d[14],
                    geometry: EllipticEdge {
                        major_direction,
                        major_radius: d[10],
                        minor_radius: d[11],
                        start_param_deg: d[12].to_degrees().rem_euclid(360.),
                        sweep_param_deg: sweep.to_degrees(),
                    },
                },
            );
        }
        Ok(out)
    }
}

/// Keep the existing `faces` wire format intact; extra records use the same map order.
pub(super) fn decode(info: Vec<Face>, mut data: &[f64]) -> Result<Topology> {
    let header = take(&mut data, 2)?;
    let n = count(header[1])?;
    if count(header[0])? != info.len() || n == 0 || n > data.len() / 17 {
        return Err("invalid topology size".into());
    }
    let mut uses = vec![Vec::new(); n];
    let mut faces = Vec::with_capacity(info.len());
    for face in info {
        let d = take(&mut data, 6)?;
        let cylinder = face.kind == SurfaceKind::Cylinder;
        let axis_point = matches!(
            face.kind,
            SurfaceKind::Cylinder | SurfaceKind::Cone | SurfaceKind::Torus
        )
        .then(|| point(d));
        let side = match d[3] {
            1. if cylinder => Some(Side::Outer),
            -1. if cylinder => Some(Side::Inner),
            0. if !cylinder => None,
            _ => return Err("invalid cylinder side".into()),
        };
        if cylinder && (d[4] >= d[5] || face.radius <= 0.) {
            return Err("invalid cylinder bounds".into());
        }
        let axial_range = cylinder.then(|| [d[4], d[5]]);
        let mut loops = vec![];
        for _ in 0..face.wires {
            let wire = take(&mut data, 2)?;
            let outer = match wire[0] {
                1. => true,
                0. => false,
                _ => return Err("invalid loop role".into()),
            };
            let mut edges = vec![];
            for &value in take(&mut data, count(wire[1])?)? {
                let id = count(value.abs())?;
                if id == 0 || id > n {
                    return Err("invalid edge index".into());
                }
                let adjacent = &mut uses[id - 1];
                if adjacent.last() != Some(&face.id) {
                    adjacent.push(face.id);
                }
                edges.push(value as i32);
            }
            if edges.is_empty() {
                return Err("empty wire".into());
            }
            loops.push(Boundary { outer, edges });
        }
        faces.push(TopologyFace {
            face,
            axis_point,
            side,
            axial_range,
            loops,
        });
    }
    let mut edges = Vec::with_capacity(n);
    for (i, adjacent) in uses.into_iter().enumerate() {
        let d = take(&mut data, 17)?;
        let kind = match d[0] {
            0. => CurveKind::Other,
            1. => CurveKind::Line,
            2. => CurveKind::Circle,
            3. => CurveKind::Ellipse,
            4. => CurveKind::Spline,
            5. => CurveKind::Degenerate,
            _ => return Err("invalid curve type".into()),
        };
        let seam = match d[15] {
            0. => false,
            1. => true,
            _ => return Err("invalid seam flag".into()),
        };
        let degenerate = kind == CurveKind::Degenerate;
        let relation = match d[16] {
            0. => Joint::Unknown,
            1. => Joint::Convex,
            2. => Joint::Concave,
            3. => Joint::Tangent,
            _ => return Err("invalid edge relation".into()),
        };
        if adjacent.is_empty()
            || adjacent.len() > 2
            || (!seam && !degenerate && adjacent.len() != 2)
            || d[1] < 0.
            || (kind == CurveKind::Circle && d[14] <= 0.)
        {
            return Err("invalid edge incidence or dimensions".into());
        }
        edges.push(TopologyEdge {
            id: i as u32 + 1,
            kind,
            length: d[1],
            start: point(&d[2..]),
            end: point(&d[5..]),
            center: matches!(kind, CurveKind::Circle | CurveKind::Ellipse).then(|| point(&d[8..])),
            axis: matches!(
                kind,
                CurveKind::Line | CurveKind::Circle | CurveKind::Ellipse
            )
            .then(|| point(&d[11..])),
            radius: (kind == CurveKind::Circle).then_some(d[14]),
            ellipse: None,
            seam,
            degenerate,
            relation,
            faces: adjacent,
        });
    }
    if !data.is_empty() {
        return Err("trailing topology data".into());
    }
    Ok(Topology { faces, edges })
}
