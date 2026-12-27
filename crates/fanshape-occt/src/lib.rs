//! Safe geometry operations. The ABI and handle lifetimes live in `bridge`.
mod bridge;
mod cargo_layout;
mod mesh;
mod reference;
mod topology;
use bridge::Operation;
pub use bridge::{OcctKernel, Shape};
use fanshape_kernel::*;
use std::path::Path;

fn encode_spline(v: &mut Vec<f64>, s: &Spline, axes: usize) -> Result<()> {
    if s.fit.periodic.len() != axes || s.fit.intervals.len() != axes {
        return Err("bad spline dimension".into());
    }
    let mut poles = 1;
    for (&count, &periodic) in s.fit.intervals.iter().zip(&s.fit.periodic) {
        if !(4..=4096).contains(&count) {
            return Err("bad spline resolution".into());
        }
        poles *= count + if periodic { 0 } else { 3 };
        v.extend([count as f64, periodic as u8 as f64]);
    }
    if poles != s.poles.len() {
        return Err("bad spline control net".into());
    }
    v.extend(s.poles.iter().flatten().copied());
    Ok(())
}
fn encode_segments(v: &mut Vec<f64>, p: &Point3, segs: &[Segment], path: bool) -> Result<()> {
    v.extend(p);
    for seg in segs {
        match seg {
            Segment::Spline(s) => {
                v.push(3.);
                encode_spline(v, s, 1)?;
            }
            Segment::Line(p) => {
                v.push(0.);
                v.extend(p)
            }
            Segment::Ellipse {
                center,
                major,
                minor,
                angle,
                start,
                sweep,
            } => {
                if path {
                    return Err("elliptic sweep paths are not supported".into());
                }
                v.extend([
                    2., center[0], center[1], *major, *minor, *angle, *start, *sweep,
                ]);
            }
            Segment::Arc(m, p) => {
                v.push(1.);
                v.extend(m);
                v.extend(p)
            }
        }
    }
    Ok(())
}

fn encode_route(
    spine: &SweepPath,
    guide: Option<&SweepPath>,
    xdir: Option<Vector3>,
    twist: f64,
    smooth: bool,
    stations: &[f64],
) -> Result<Vec<f64>> {
    if guide.is_some_and(|g| g.closed != spine.closed || xdir.is_some()) {
        return Err("guide must match spine closure and excludes xdir".into());
    }
    let mut v = xdir.unwrap_or_default().to_vec();
    v.extend([
        spine.closed as u8 as f64,
        twist,
        smooth as u8 as f64,
        stations.len() as f64,
    ]);
    v.extend(stations);
    for path in std::iter::once(spine).chain(guide) {
        v.push(path.segments.len() as f64);
        encode_segments(&mut v, &path.start, &path.segments, true)?;
    }
    Ok(v)
}

impl Kernel for OcctKernel {
    type Shape = Shape;
    fn occurrence(&self, local: &Shape, pose: geometry::Frame) -> Result<Shape> {
        self.located(local, pose)
    }
    fn make(&self, op: &Op, input: &[&Shape], feature: u32) -> Result<Shape> {
        let (name, v) = match op {
            Op::Member(i) => (Operation::Member, vec![*i as f64]),
            Op::Box(v) => (Operation::Box, v.to_vec()),
            Op::Cylinder(r, h) => (Operation::Cyl, vec![*r, *h]),
            Op::Cone(a, b, h) => (Operation::Cone, vec![*a, *b, *h]),
            Op::Sphere(r) => (Operation::Sphere, vec![*r]),
            Op::Torus(a, b) => (Operation::Torus, vec![*a, *b]),
            Op::Circle(r) => (Operation::Circle, vec![*r]),
            Op::Surface {
                spline,
                cap,
                thickness,
            } => {
                let mut v = vec![*cap as u8 as f64, thickness.unwrap_or_default()];
                encode_spline(&mut v, spline, 2)?;
                (Operation::FunctionSurface, v)
            }
            Op::Perforate => (Operation::Perforate, vec![]),
            Op::Loft { ruled } => (Operation::Loft, vec![*ruled as u8 as f64]),
            Op::LoftRegions { ruled, loops } => (
                Operation::LoftRegions,
                vec![*ruled as u8 as f64, *loops as f64],
            ),
            Op::ClearancePrisms {
                wall,
                hole_wall,
                tool_r,
                rib_radius,
                ribs,
                height,
            } => {
                let mut v = vec![*wall, *hole_wall, *tool_r, *rib_radius, *height];
                for path in ribs {
                    if path
                        .segments
                        .iter()
                        .any(|s| !matches!(s, Segment::Line(_) | Segment::Arc(..)))
                    {
                        return Err("expected line or circular arc ribs".into());
                    }
                    v.push(path.segments.len() as f64);
                    encode_segments(&mut v, &path.start, &path.segments, true)?;
                }
                (Operation::ClearancePrisms, v)
            }
            Op::Shell { offset, openings } => {
                let mut v = vec![*offset];
                v.extend(openings.iter().map(|&id| f64::from(id)));
                (Operation::Shell, v)
            }
            Op::Profile(p, segs)
            | Op::Sweep {
                start: p,
                segments: segs,
                ..
            } => {
                let (name, mut v) = if let Op::Sweep { xdir, .. } = op {
                    (Operation::Sweep, xdir.unwrap_or_default().to_vec())
                } else {
                    let conic = segs.iter().any(|s| matches!(s, Segment::Ellipse { .. }));
                    (
                        if matches!(segs.as_slice(), [Segment::Spline(_)]) {
                            Operation::SplineProfile
                        } else if conic {
                            Operation::ConicProfile
                        } else {
                            Operation::Profile
                        },
                        vec![],
                    )
                };
                encode_segments(&mut v, p, segs, matches!(op, Op::Sweep { .. }))?;
                (name, v)
            }
            Op::GuidedSweep {
                spine,
                guide,
                xdir,
                twist_deg,
                stations,
                smooth,
            } => {
                let v = encode_route(spine, guide.as_ref(), *xdir, *twist_deg, *smooth, stations)?;
                (Operation::GuidedSweep, v)
            }
            Op::Extrude(v) => (Operation::Extrude, v.to_vec()),
            Op::Place { origin, u, v } => {
                let f = geometry::Frame::new(*origin, *u, *v).ok_or("invalid instance frame")?;
                (
                    Operation::Place,
                    [f.origin(), f.u(), f.v(), f.normal()].concat(),
                )
            }
            Op::Move(v) => (Operation::Move, v.to_vec()),
            Op::Mirror(v) => (Operation::Mirror, v.to_vec()),
            Op::Rotate(a, d) | Op::Revolve(a, d) => {
                let mut v = a.to_vec();
                v.push(d.to_radians());
                (
                    if matches!(op, Op::Rotate(..)) {
                        Operation::Rotate
                    } else {
                        Operation::Revolve
                    },
                    v,
                )
            }
            Op::Boolean(b) => (
                match b {
                    Boolean::Cut => Operation::Cut,
                    Boolean::Add => Operation::Add,
                    Boolean::Intersect => Operation::Intersect,
                },
                vec![],
            ),
            Op::Compound => (Operation::Compound, vec![]),
            Op::Fillet(d, ids) | Op::Chamfer(d, ids) => {
                let mut v = vec![*d];
                v.extend(ids.iter().map(|i| *i as f64));
                (
                    if matches!(op, Op::Fillet(..)) {
                        Operation::Fillet
                    } else {
                        Operation::Chamfer
                    },
                    v,
                )
            }
        };
        self.call(name, input, &v, None, feature)?
            .0
            .ok_or_else(|| format!("{name} returned no shape").into())
    }
    fn analyze(&self, s: &Shape, deep: bool) -> Result<ShapeSummary> {
        self.measure(s, deep).map(|r| r.0)
    }
    fn measure(&self, s: &Shape, deep: bool) -> Result<(ShapeSummary, MeasurementReport)> {
        let d = self.data(Operation::Summary, &[s], &[deep as u8 as f64])?;
        Ok((
            ShapeSummary {
                solids: d[0] as _,
                volume: d[1],
                area: d[2],
                bbox: [point(&d[3..]), point(&d[6..])],
                size: std::array::from_fn(|i| d[i + 6] - d[i + 3]),
                centroid: point(&d[9..]),
                faces: d[12] as _,
                edges: d[13] as _,
            },
            MeasurementReport {
                volume_error: d[14],
                area_error: d[15],
                refinement_order: d[16] as u32,
            },
        ))
    }
    fn warnings(&self, s: &Shape) -> Vec<String> {
        s.warnings()
    }
    fn verify_cut(&self, result: &Shape, tool: &Shape, planes: &[Plane]) -> Result<()> {
        let mut args = Vec::new();
        for p in planes {
            args.extend(p.point);
            args.extend(p.normal);
        }
        self.call(Operation::VerifyCut, &[result, tool], &args, None, 0)
            .map(|_| ())
    }
    fn history(&self, s: &Shape) -> Result<TopologyHistory> {
        let mut h = TopologyHistory::default();
        for pair in self.data(Operation::History, &[s], &[])?.as_chunks::<2>().0 {
            let (edge, tag) = (pair[0] as u32, pair[1] as u32);
            if edge == 0 {
                h.deleted.push(tag)
            } else {
                h.origins.entry(edge).or_default().push(tag)
            }
        }
        Ok(h)
    }
    fn nesting(&self, contours: &[&Shape]) -> Result<Vec<Nesting>> {
        let d = self.data(Operation::Nesting, contours, &[])?;
        let mut out = Vec::with_capacity(contours.len());
        for &[parent, depth] in d.as_chunks::<2>().0 {
            if parent.fract() != 0.
                || depth.fract() != 0.
                || !(-1. ..contours.len() as f64).contains(&parent)
                || !(0. ..contours.len() as f64).contains(&depth)
            {
                return Err("invalid contour nesting index".into());
            }
            out.push(Nesting {
                parent: (parent >= 0.).then_some(parent as usize),
                depth: depth as usize,
            });
        }
        if out
            .iter()
            .any(|n| n.depth != n.parent.map_or(0, |i| out[i].depth + 1))
        {
            return Err("invalid contour nesting depth".into());
        }
        Ok(out)
    }
    fn faces(&self, s: &Shape) -> Result<Vec<Face>> {
        self.data(Operation::Faces, &[s], &[])?
            .as_chunks::<11>()
            .0
            .iter()
            .enumerate()
            .map(|(i, d)| {
                if d[0] != (i + 1) as f64
                    || d[2] <= 0.
                    || d[9] < 0.
                    || d[10].fract() != 0.
                    || !(0. ..=u32::MAX as f64).contains(&d[10])
                {
                    return Err("invalid face data".into());
                }
                Ok(Face {
                    id: d[0] as _,
                    kind: match d[1] {
                        0. => SurfaceKind::Other,
                        1. => SurfaceKind::Plane,
                        2. => SurfaceKind::Cylinder,
                        3. => SurfaceKind::Cone,
                        4. => SurfaceKind::Sphere,
                        5. => SurfaceKind::Torus,
                        _ => return Err("invalid surface type".into()),
                    },
                    area: d[2],
                    centroid: point(&d[3..]),
                    axis: point(&d[6..]),
                    radius: d[9],
                    wires: d[10] as _,
                })
            })
            .collect()
    }
    fn equivalent(
        &self,
        s: &Shape,
        transform: Isometry,
        source: &[u32],
        target: &[u32],
    ) -> Result<bool> {
        let mut v: Vec<_> = transform.into_iter().flatten().collect();
        v.push(source.len() as f64);
        v.extend(source.iter().chain(target).map(|&x| x as f64));
        Ok(self.data(Operation::Equivalent, &[s], &v)?[0] == 1.)
    }
    fn thickness(
        &self,
        s: &Shape,
        reach: f64,
        probes: &[(u32, Option<Point3>)],
    ) -> Result<Vec<ProbeResult>> {
        let mut v = vec![reach];
        for &(face, p) in probes {
            v.extend([face as f64, if p.is_some() { -1. } else { 0. }]);
            v.extend(p.unwrap_or_default());
        }
        let data = self.data(Operation::Thickness, &[s], &v)?;
        if data.len() != probes.len() * 12 {
            return Err("invalid probe count".into());
        }
        data.as_chunks::<12>()
            .0
            .iter()
            .zip(probes)
            .map(|(row, &(face, _))| {
                let p = point(&row[1..]);
                let reason = match row[0] {
                    0. if row[7] > 0.
                        && row[7].fract() == 0.
                        && row[11] > TOL.length
                        && row[11] <= reach =>
                    {
                        return Ok(Ok(WallSample {
                            face,
                            point: p,
                            direction: point(&row[4..]),
                            exit_face: row[7] as u32,
                            exit_point: point(&row[8..]),
                            thickness: row[11],
                        }));
                    }
                    1. => "no interior sample in trimmed domain",
                    2. => "point is off the face, on its boundary or inside a cutout",
                    3. => "singular normal or ambiguous material interval",
                    4. => "no reliable first exit from solid",
                    5. => "surface evaluation or intersection failed",
                    _ => return Err("invalid probe response".into()),
                };
                Ok(Err(ProbeFailure {
                    face,
                    point: (row[0] != 1.).then_some(p),
                    reason,
                }))
            })
            .collect()
    }
    fn topology(&self, s: &Shape) -> Result<Topology> {
        let data = self.data(Operation::Topology, &[s], &[])?;
        let mut graph = topology::decode(self.faces(s)?, &data)?;
        if graph.edges.iter().any(|e| e.kind == CurveKind::Ellipse) {
            let mut info = self.ellipses(s)?;
            for e in graph
                .edges
                .iter_mut()
                .filter(|e| e.kind == CurveKind::Ellipse)
            {
                let facts = info.remove(&e.id).ok_or("missing ellipse data")?;
                e.ellipse = Some(facts.geometry);
                e.length = facts.length;
            }
            if !info.is_empty() {
                return Err("unmatched ellipse data".into());
            }
        }
        Ok(graph)
    }
    fn edges(&self, s: &Shape) -> Result<Vec<Edge>> {
        let history = self.history(s)?;
        let mut edges: Vec<_> = self
            .data(Operation::Edges, &[s], &[])?
            .as_chunks::<16>()
            .0
            .iter()
            .map(|d| Edge {
                ellipse: None,
                id: d[0] as _,
                kind: match d[1] as u8 {
                    1 => GeometryKind::Line,
                    2 => GeometryKind::Circle,
                    _ => GeometryKind::Other,
                },
                length: d[2],
                radius: d[3],
                axis: point(&d[4..]),
                center: point(&d[7..]),
                rim: d[10] as _,
                planar: d[11] as i32 & 1 != 0,
                cylindrical: d[11] as i32 & 2 != 0,
                normal: point(&d[12..]),
                planar_axes: std::array::from_fn(|i| (d[11] as u32) & (4 << i) != 0),
                origin: d[15] as _,
                origins: history
                    .origins
                    .get(&(d[0] as u32))
                    .cloned()
                    .unwrap_or_default(),
            })
            .collect();
        if edges.iter().any(|e| e.kind == GeometryKind::Other) {
            let info = self.ellipses(s)?;
            for e in &mut edges {
                if let Some(facts) = info.get(&e.id) {
                    e.kind = GeometryKind::Ellipse;
                    e.ellipse = Some(facts.geometry);
                    e.center = facts.center;
                    e.axis = facts.axis;
                    e.length = facts.length;
                }
            }
        }
        Ok(edges)
    }
    fn overlap(&self, a: &Shape, b: &Shape) -> Result<(f64, f64)> {
        let d = self.data(Operation::Overlap, &[a, b], &[])?;
        if d[0] < 0. || d[1] < 0. || d[1] > TOL.volume + TOL.relative * d[0] {
            return Err(KernelError::new(
                KernelErrorKind::Measurement,
                "measurement: invalid common volume or integration error",
            ));
        }
        Ok((d[0], d[1]))
    }
    fn distance(&self, a: &Shape, b: &Shape) -> Result<f64> {
        Ok(self.data(Operation::Distance, &[a, b], &[])?[0])
    }
    fn closest(&self, a: &Shape, b: &Shape) -> Result<Closest> {
        let d = self.data(Operation::Closest, &[a, b], &[])?;
        Ok(Closest {
            distance: d[0],
            points: [point(&d[1..]), point(&d[4..])],
        })
    }
    fn path_info(&self, r: &SweepRoute, samples: usize) -> Result<PathInfo> {
        let mut args = encode_route(
            &r.spine,
            r.guide.as_ref(),
            r.xdir,
            r.twist_deg,
            r.smooth,
            &r.stations,
        )?;
        args.insert(0, samples as f64);
        let d = self.data(Operation::PathInfo, &[], &args)?;
        let n = r.spine.segments.len();
        let offset = 9 + n * 8;
        let spline = matches!(r.spine.segments.as_slice(), [Segment::Spline(_)]);
        let stride = if spline { 12 } else { 11 };
        if d[0] <= 0.
            || d[1] < 0.
            || (d[1] > 0.) != r.guide.is_some()
            || d[8] != n as f64
            || d.len() < offset + 2 * stride
            || !(d.len() - offset).is_multiple_of(stride)
            || d.len() > offset + stride * (samples + 32 + 2 * 128)
        {
            return Err("invalid path info layout".into());
        }
        let mut spans = Vec::with_capacity(n);
        for row in d[9..offset].as_chunks::<8>().0 {
            if row[0] <= 0. || row[1] < 0. {
                return Err("invalid path span".into());
            }
            spans.push(PathSpan {
                length: row[0],
                radius: (row[1] > 0.).then_some(row[1]),
                start: point(&row[2..]),
                end: point(&row[5..]),
            });
        }
        let mut frames = Vec::new();
        let mut previous = -1.;
        for row in d[offset..].chunks_exact(stride) {
            let t = row[0];
            if !(0.0..=1.0).contains(&t) || t <= previous || (frames.is_empty() && t != 0.) {
                return Err("invalid path sample".into());
            }
            previous = t;
            let frame = geometry::Frame::new(point(&row[1..]), point(&row[4..]), point(&row[7..]))
                .ok_or("invalid path frame")?;
            frames.push(PathFrame {
                t,
                frame,
                roll_deg: row[10],
                spline_curvature: row.get(11).copied(),
            });
        }
        if previous != 1. {
            return Err("missing path endpoint".into());
        }
        Ok(PathInfo {
            length: d[0],
            guide_length: (d[1] > 0.).then_some(d[1]),
            bbox: [point(&d[2..]), point(&d[5..])],
            spans,
            frames,
        })
    }
    fn read_reference(&self, path: &Path, format: Format) -> Result<ReferenceFile<Shape>> {
        let step = matches!(format, Format::Step);
        let (catalog, data) = self.call(
            Operation::ReadReference,
            &[],
            &[f64::from(step)],
            Some(path),
            0,
        )?;
        reference::file(catalog, &data)
    }
    fn reference_member(
        &self,
        file: &ReferenceFile<Shape>,
        index: u32,
    ) -> Result<ReferenceMember<Shape>> {
        let (shape, data) = self.call(
            Operation::ReferenceMember,
            &[&file.catalog],
            &[index.into()],
            None,
            0,
        )?;
        reference::member(shape, &data)
    }
    fn section(&self, s: &Shape, p: Point3, n: Vector3) -> Result<(usize, f64)> {
        let d = self.data(Operation::Section, &[s], &[p, n].concat())?;
        Ok((d[0] as _, d[1]))
    }
    fn verify_entry(&self, tool: &Shape, stock: &Shape, plane: Plane) -> Result<()> {
        self.call(
            Operation::VerifyEntry,
            &[tool, stock],
            &[plane.point, plane.normal].concat(),
            None,
            0,
        )
        .map(|_| ())
    }
    fn footprint(&self, tool: &Shape, stock: &Shape, plane: Plane) -> Result<(f64, f64)> {
        let d = self.data(
            Operation::Footprint,
            &[tool, stock],
            &[plane.point, plane.normal].concat(),
        )?;
        Ok((d[0], d[1]))
    }
    fn mesh(&self, s: &Shape, t: f64) -> Result<TriangleMesh> {
        Ok(self
            .data(Operation::Mesh, &[s], &[t])?
            .as_chunks::<9>()
            .0
            .iter()
            .map(|d| [point(d), point(&d[3..]), point(&d[6..])])
            .collect())
    }
    fn mesh_sample(&self, s: &Shape, settings: MeshSettings) -> Result<MeshSample> {
        let args = [
            settings.deflection,
            settings.boundary_angle,
            settings.interior_angle,
            settings.triangle_limit as f64,
            f64::from(settings.shading),
        ];
        let data = self.data(Operation::MeshSample, &[s], &args)?;
        mesh::decode(&data, settings)
    }
    fn write(&self, s: &Shape, path: &Path, format: Format) -> Result<()> {
        self.call(
            match format {
                Format::Step => Operation::Step,
                Format::Brep => Operation::Brep,
            },
            &[s],
            &[],
            Some(path),
            0,
        )?;
        Ok(())
    }
    fn write_step_scene(&self, parts: &[StyledShape<'_, Shape>], path: &Path) -> Result<()> {
        let mut styles = Vec::new();
        let mut input = Vec::with_capacity(parts.len());
        for part in parts {
            input.push(part.shape);
            styles.extend(part.rgb.map(f64::from));
            styles.push(part.name.len() as f64);
            styles.extend(part.name.bytes().map(f64::from));
        }
        self.call(Operation::StepScene, &input, &styles, Some(path), 0)?;
        Ok(())
    }
    fn write_step_tree(
        &self,
        parts: &[StyledShape<'_, Shape>],
        groups: &std::collections::BTreeMap<String, geometry::Frame>,
        path: &Path,
    ) -> Result<()> {
        let mut styles = Vec::new();
        let mut input = Vec::with_capacity(parts.len());
        for part in parts {
            input.push(part.shape);
            styles.extend(part.rgb.map(f64::from));
            styles.push(part.name.len() as f64);
            styles.extend(part.name.bytes().map(f64::from));
            for (i, _) in part.name.match_indices('/') {
                let p = groups
                    .get(&part.name[..i])
                    .ok_or("missing STEP group pose")?;
                styles.extend(p.origin());
                styles.extend(p.u());
                styles.extend(p.v());
                styles.extend(p.normal());
            }
        }
        self.call(Operation::StepTree, &input, &styles, Some(path), 0)?;
        Ok(())
    }
    fn read(&self, path: &Path, format: Format) -> Result<Shape> {
        self.call(
            match format {
                Format::Step => Operation::ReadStep,
                Format::Brep => Operation::ReadBrep,
            },
            &[],
            &[],
            Some(path),
            0,
        )?
        .0
        .ok_or("empty shape".into())
    }
}
fn point(d: &[f64]) -> Point3 {
    [d[0], d[1], d[2]]
}
