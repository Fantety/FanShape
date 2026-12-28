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
            Segment::CircularArc {
                center,
                radius,
                start,
                sweep,
            } => {
                if path {
                    return Err("center-defined arcs require a local XY profile".into());
                }
                v.extend([4., center[0], center[1], *radius, *start, *sweep]);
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
                    let conic = segs.iter().any(|s| {
                        matches!(s, Segment::Ellipse { .. } | Segment::CircularArc { .. })
                    });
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
                if matches!(op, Op::Rotate(..)) {
                    // Preserve the ordinary axis/radians prefix. Only exact signed
                    // permutations get an explicit basis; revolve is not a pose.
                    if let Some(f) = geometry::Frame::cardinal_turn([0.; 3], *a, *d) {
                        v.extend(f.u());
                        v.extend(f.v());
                        v.extend(f.normal());
                    }
                    (Operation::Rotate, v)
                } else {
                    (Operation::Revolve, v)
                }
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
    fn reference_bounds(&self, s: &Shape) -> Result<[Point3; 2]> {
        let d = self.data(Operation::ReferenceBounds, &[s], &[])?;
        Ok([point(&d), point(&d[3..])])
    }
    fn exact_bounds(&self, s: &Shape) -> Result<[Point3; 2]> {
        let d = self.data(Operation::ExactBounds, &[s], &[])?;
        if d.len() != 6 || d.iter().any(|v| !v.is_finite()) {
            return Err("invalid bounds".into());
        }
        Ok([point(&d), point(&d[3..])])
    }
    fn product_tree(&self, path: &Path) -> Result<Vec<ProductLink>> {
        let (_, data) = self.call(Operation::ProductTree, &[], &[], Some(path), 0)?;
        reference::tree(&data)
    }
    fn write_binary(&self, s: &Shape, path: &Path) -> Result<()> {
        self.call(Operation::BinaryWrite, &[s], &[], Some(path), 0)
            .map(drop)
    }
    fn catalog_view<'a>(
        &self,
        file: &'a ReferenceFile<Shape>,
    ) -> Option<Box<dyn CatalogView + 'a>> {
        self.frozen_catalog(&file.catalog)
    }
    fn mesh_worker(&self) -> Option<fn() -> Result<Self>> {
        Some(Self::new)
    }
    fn read_binary(&self, path: &Path) -> Result<Shape> {
        self.call(Operation::BinaryRead, &[], &[], Some(path), 0)?
            .0
            .ok_or_else(|| "empty binary shape".into())
    }
    fn local_member(
        &self,
        file: &ReferenceFile<Shape>,
        index: u32,
    ) -> Result<ReferenceMember<Shape>> {
        let (shape, data) = self.call(
            Operation::LocalMember,
            &[&file.catalog],
            &[index.into()],
            None,
            0,
        )?;
        reference::member(shape, &data)
    }
    fn analyze(&self, s: &Shape, deep: bool) -> Result<ShapeSummary> {
        self.measure(s, deep).map(|r| r.0)
    }
    fn measure(&self, s: &Shape, deep: bool) -> Result<(ShapeSummary, MeasurementReport)> {
        if !deep && let Some(hit) = s.measurements(self).and_then(|c| c.get()) {
            performance::add("measurement_reuses", 1.);
            return Ok(hit.clone());
        }

        performance::add(if deep { "deep_checks" } else { "measurements" }, 1.);
        let _timer = performance::span(if deep {
            "deep_check_ms"
        } else {
            "measurement_ms"
        });
        let result = self.check_rows(&[s], deep).pop().unwrap()?;
        if let Some(cell) = s.measurements(self) {
            let _ = cell.set(result.clone());
        }
        Ok(result)
    }
    fn intersection_measures(
        &self,
        stock: &Shape,
        tools: &[Shape],
    ) -> Option<Vec<(ShapeSummary, MeasurementReport)>> {
        if performance::jobs() == 1 || tools.len() < 2 {
            return None;
        }
        let _timer = performance::span("pattern_overlap_ms");
        performance::add("pattern_overlaps", tools.len() as f64);
        let inputs = std::iter::once(stock).chain(tools).collect::<Vec<_>>();
        let (_, data) = self
            .call(
                Operation::IntersectionMany,
                &inputs,
                &[performance::jobs() as f64],
                None,
                0,
            )
            .ok()?;
        if data.len() != 18 * tools.len() || data.iter().any(|v| !v.is_finite()) {
            return None;
        }
        data.as_chunks::<18>()
            .0
            .iter()
            .map(|row| {
                if row[0] == 17. {
                    unpack_summary(&row[1..]).ok()
                } else {
                    None
                }
            })
            .collect()
    }
    fn symmetry_checks(&self, s: &Shape, transforms: &[Isometry]) -> Vec<Result<bool>> {
        let _timer = performance::span("symmetry_ms");
        performance::add("symmetry_checks", transforms.len() as f64);
        let serial = || {
            transforms
                .iter()
                .map(|&t| self.equivalent(s, t, &[], &[]))
                .collect()
        };
        if performance::jobs() == 1 || transforms.len() < 2 {
            return serial();
        }
        let args = std::iter::once(performance::jobs() as f64)
            .chain(transforms.iter().flatten().flatten().copied())
            .collect::<Vec<_>>();
        let Ok((_, data)) = self.call(
            Operation::SymmetryMany,
            &vec![s; transforms.len()],
            &args,
            None,
            0,
        ) else {
            return serial();
        };
        if data.len() != transforms.len() * 2
            || !data
                .as_chunks::<2>()
                .0
                .iter()
                .all(|r| matches!(r, [1., 0.] | [1., 1.]))
        {
            return serial();
        }
        data.as_chunks::<2>()
            .0
            .iter()
            .map(|r| Ok(r[1] == 1.))
            .collect()
    }
    fn measure_many(&self, items: &[&Shape]) -> Vec<Result<(ShapeSummary, MeasurementReport)>> {
        if items.len() < 2 || performance::jobs() == 1 {
            return items.iter().map(|s| self.measure(s, true)).collect();
        }
        let _t = performance::span("deep_check_ms");
        performance::add("deep_checks", items.len() as f64);
        self.check_rows(items, true)
    }
    fn mesh_pair(&self, shape: &Shape, settings: [MeshSettings; 2]) -> Option<[MeshSample; 2]> {
        if performance::jobs() < 2 {
            return None;
        }
        let args = settings.map(|s| {
            [
                s.deflection,
                s.boundary_angle,
                s.interior_angle,
                s.triangle_limit as f64,
                f64::from(s.shading),
            ]
        });
        let _t = performance::span("mesh_ms");
        let (None, data) = self
            .call_buffer(Operation::MeshPair, &[shape], args.as_flattened(), None, 0)
            .ok()?
        else {
            return None;
        };
        let (&count, rest) = data.as_slice().split_first()?;
        let (a, b) = rest.split_at_checked(count as usize)?;
        if count != a.len() as f64 || rest.iter().any(|x| !x.is_finite()) {
            return None;
        }
        performance::add("mesh_pipelines", 1.);
        performance::add("mesh_passes", 2.);
        Some([
            mesh::indexed(a, settings[0]).ok()?,
            mesh::indexed(b, settings[1]).ok()?,
        ])
    }
    fn mesh_many(&self, items: &[&Shape], settings: MeshSettings) -> Vec<Result<MeshSample>> {
        if items.len() < 2 || performance::jobs() == 1 {
            return items
                .iter()
                .map(|s| self.mesh_sample(s, settings))
                .collect();
        }
        let _t = performance::span("mesh_ms");
        performance::add("mesh_passes", items.len() as f64);
        let args = [
            performance::jobs() as f64,
            settings.deflection,
            settings.boundary_angle,
            settings.interior_angle,
            settings.triangle_limit as f64,
            f64::from(settings.shading),
            2., // face-local indexed protocol
        ];
        self.batch(
            Operation::MeshMany,
            items,
            &args,
            |d| {
                if d == [-2.] {
                    Err("unmeshed face (mesh_sample)".into())
                } else if d == [-1.] {
                    Err(KernelError::new(
                        KernelErrorKind::Budget,
                        "mesh batch reservation exceeded",
                    ))
                } else {
                    mesh::indexed(
                        d,
                        MeshSettings {
                            triangle_limit: settings
                                .triangle_limit
                                .saturating_mul(items.len() as u32),
                            ..settings
                        },
                    )
                }
            },
            |s| self.mesh_sample(s, settings),
        )
    }
    fn warning_events<'a>(&self, s: &'a Shape) -> &'a [fanshape_kernel::WarningEvent] {
        s.warning_events()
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
    fn interference_many(&self, pairs: &[(&Shape, &Shape)]) -> Vec<Option<[f64; 3]>> {
        if pairs.len() < 2 || performance::jobs() == 1 {
            return Vec::new();
        }
        let input = pairs.iter().flat_map(|&(a, b)| [a, b]).collect::<Vec<_>>();
        let Ok((None, data)) = self.call(
            Operation::InterferenceMany,
            &input,
            &[performance::jobs() as f64],
            None,
            0,
        ) else {
            return Vec::new();
        };
        if data.len() != 4 * pairs.len() {
            return Vec::new();
        }
        data.as_chunks::<4>()
            .0
            .iter()
            .map(|&[len, d, v, err]| {
                (len == 3.
                    && [d, v, err].iter().all(|x| x.is_finite() && *x >= 0.)
                    && err <= TOL.volume + TOL.relative * v)
                    .then_some([d, v, err])
            })
            .collect()
    }
    fn subset_overlap(&self, a: &Shape, b: &Shape) -> Result<(f64, f64)> {
        let d = self.data(Operation::Overlap, &[a, b], &[1.])?;
        Ok((d[0], d[1]))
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
    fn read_node(&self, path: &Path, ids: &[u32]) -> Result<ReferenceFile<Shape>> {
        let args = ids.iter().map(|i| f64::from(*i)).collect::<Vec<_>>();
        let (catalog, data) = self.call(Operation::ReadNode, &[], &args, Some(path), 0)?;
        reference::file(catalog, &data)
    }
    fn step_partition(&self, path: &Path, rank: u32, readers: u32) -> Result<(Shape, Vec<u32>)> {
        self.planned_step(path, rank, readers, 0, &[])
    }
    fn planned_step(
        &self,
        path: &Path,
        rank: u32,
        readers: u32,
        entities: u32,
        batches: &[Vec<u32>],
    ) -> Result<(Shape, Vec<u32>)> {
        let mut args = vec![rank.into(), readers.into(), entities.into()];
        for batch in batches {
            args.push(batch.len() as f64);
            args.extend(batch.iter().copied().map(f64::from));
        }
        let (shape, values) = self.call(Operation::PlannedStep, &[], &args, Some(path), 0)?;
        let [parse, plan, parsed, transfer, labels @ ..] = values.as_slice() else {
            return Err("missing partition header".into());
        };
        if labels.is_empty()
            || labels
                .iter()
                .any(|x| *x < 1. || *x > i32::MAX as f64 || x.fract() != 0.)
        {
            return Err("invalid product labels".into());
        }
        performance::add("parse_ms", *parse);
        performance::add("step_parsed_entities", *parsed);
        performance::add("step_partition_transfer_ms", *transfer);
        performance::add("step_plan_ms", *plan);
        performance::add("partition_products", labels.len() as f64);
        Ok((
            shape.ok_or("missing partition")?,
            labels.iter().map(|x| *x as u32).collect(),
        ))
    }
    fn step_join(
        &self,
        main: &Shape,
        children: &[(Shape, Vec<u32>)],
    ) -> Result<ReferenceFile<Shape>> {
        let mut inputs = vec![main];
        let mut labels = vec![];
        for (child, ids) in children {
            inputs.push(child);
            labels.push(ids.len() as f64);
            labels.extend(ids.iter().copied().map(f64::from));
        }
        let (shape, values) = self.call(Operation::StepJoin, &inputs, &labels, None, 0)?;
        reference::file(shape, &values)
    }
    fn strict_catalog(&self, aggregate: &Shape) -> Result<Option<ReferenceFile<Shape>>> {
        let (catalog, data) = self.call(Operation::StrictCatalog, &[aggregate], &[], None, 0)?;
        reference::file(catalog, &data).map(Some)
    }
    fn read_reference(&self, path: &Path, format: Format) -> Result<ReferenceFile<Shape>> {
        let step = matches!(format, Format::Step);
        let (catalog, data) = self.call(
            Operation::ReadReference,
            &[],
            &[f64::from(step), f64::from(performance::enabled()), 1.],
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
            &[index.into(), 1.],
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
    fn recovery_mesh(&self, s: &Shape, settings: MeshSettings, pass: u32) -> Result<RecoveryMesh> {
        let values = [
            settings.deflection,
            settings.boundary_angle,
            settings.interior_angle,
            settings.triangle_limit as f64,
            1.,
        ];
        let _t = performance::span("recovery_task_ms");
        performance::add("recovery_passes", 1.);
        let (_, data) = self.call_buffer(Operation::RecoveryMesh, &[s], &values, None, pass + 3)?;
        mesh::detailed(data.as_slice(), settings)
    }
    fn mesh_sample(&self, s: &Shape, settings: MeshSettings) -> Result<MeshSample> {
        let args = [
            settings.deflection,
            settings.boundary_angle,
            settings.interior_angle,
            settings.triangle_limit as f64,
            f64::from(settings.shading),
            performance::jobs() as f64,
            2., // face-local indexed protocol
        ];
        let _t = performance::span("mesh_ms");
        performance::add("mesh_passes", 1.);
        let (shape, data) = self.call_buffer(Operation::MeshSample, &[s], &args, None, 0)?;
        if shape.is_some() || data.as_slice().iter().any(|x| !x.is_finite()) {
            return Err("invalid mesh sample response".into());
        }
        mesh::indexed(data.as_slice(), settings)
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

fn unpack_summary(d: &[f64]) -> Result<(ShapeSummary, MeasurementReport)> {
    if d.len() == 21 {
        for (name, &value) in [
            "topology_validation_ms",
            "self_intersection_ms",
            "bounds_ms",
            "integration_ms",
        ]
        .into_iter()
        .zip(&d[17..])
        {
            performance::add(name, value);
        }
    } else if d.len() != 17 {
        return Err("invalid summary row".into());
    }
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

impl OcctKernel {
    /// Only at isolated-worker startup, before other OCCT work starts.
    pub fn configure_worker_pool(&self) -> Result<()> {
        self.call(
            Operation::WorkerPool,
            &[],
            &[performance::jobs() as f64],
            None,
            0,
        )?;
        Ok(())
    }
    fn check_rows(
        &self,
        items: &[&Shape],
        deep: bool,
    ) -> Vec<Result<(ShapeSummary, MeasurementReport)>> {
        let args = [performance::jobs() as f64];
        let tag = u32::from(performance::enabled()) | (u32::from(deep) << 1);
        let decode = |row: &[f64]| {
            let [status, len, rest @ ..] = row else {
                return Err("invalid check row".into());
            };
            let (trace, payload) = rest
                .split_at_checked(*len as usize)
                .ok_or("invalid trace length")?;
            if *len != trace.len() as f64
                || trace.len() != if tag & 1 == 1 { 20 } else { 0 }
                || trace.iter().any(|v| *v < 0.)
            {
                return Err("invalid check trace".into());
            }
            if !trace.is_empty() {
                for (key, &value) in [
                    "topology_walk_ms",
                    "manifold_ms",
                    "closure_ms",
                    "brep_validation_ms",
                    "self_intersection_ms",
                    "bounds_ms",
                    "integration_ms",
                    "inner_parallel_checks",
                    "self_intersections",
                    "check_aborts",
                    "fault_compounds",
                    "fault_compsolids",
                    "fault_solids",
                    "fault_shells",
                    "fault_faces",
                    "fault_wires",
                    "fault_edges",
                    "fault_vertices",
                    "fault_shapes",
                    "early_vertex_rejections",
                ]
                .into_iter()
                .zip(trace)
                {
                    performance::add(key, value)
                }
                performance::add("topology_validation_ms", trace[..4].iter().sum());
                performance::add("check_task_ms", trace[..7].iter().sum());
            }
            if *status == 0. {
                if payload.len() != 17 {
                    return Err("invalid check payload".into());
                }
                return unpack_summary(payload);
            }
            if payload.len() > 1023 || payload.iter().any(|&x| x != f64::from(x as u8)) {
                return Err("invalid check diagnostic".into());
            }
            performance::add("check_failures", 1.);
            let kind = match *status {
                1. => KernelErrorKind::Backend,
                2. => KernelErrorKind::Measurement,
                3. => KernelErrorKind::Topology,
                6. => KernelErrorKind::Budget,
                _ => KernelErrorKind::Indeterminate,
            };
            let msg =
                String::from_utf8_lossy(&payload.iter().map(|x| *x as u8).collect::<Vec<_>>())
                    .into_owned();
            Err(KernelError::new(kind, format!("{msg} (summary)")))
        };
        let result = self.call_buffer(Operation::CheckMany, items, &args, None, tag);
        let data = match result {
            Ok((None, data)) => data,
            _ => {
                return vec![
                    Err(KernelError::new(
                        KernelErrorKind::Indeterminate,
                        "geometry check failed"
                    ));
                    items.len()
                ];
            }
        };
        Self::batch_rows(items, data.as_slice(), decode, |_| {
            Err("empty check response".into())
        })
    }
    fn batch<T>(
        &self,
        op: Operation,
        items: &[&Shape],
        args: &[f64],
        decode: impl Fn(&[f64]) -> Result<T>,
        fallback: impl Fn(&Shape) -> Result<T>,
    ) -> Vec<Result<T>> {
        let Ok((None, data)) =
            self.call_buffer(op, items, args, None, u32::from(performance::enabled()))
        else {
            return items.iter().map(|s| fallback(s)).collect();
        };
        Self::batch_rows(items, data.as_slice(), decode, fallback)
    }
    fn batch_rows<T>(
        items: &[&Shape],
        mut rest: &[f64],
        decode: impl Fn(&[f64]) -> Result<T>,
        fallback: impl Fn(&Shape) -> Result<T>,
    ) -> Vec<Result<T>> {
        let mut rows = Vec::with_capacity(items.len());
        for shape in items {
            let Some((&len, tail)) = rest.split_first() else {
                break;
            };
            let Some((row, next)) = tail.split_at_checked(len as usize) else {
                break;
            };
            if len != row.len() as f64 || row.iter().any(|x| !x.is_finite()) {
                break;
            }
            rows.push(if row.is_empty() {
                fallback(shape)
            } else {
                decode(row)
            });
            rest = next;
        }
        if rows.len() == items.len() && rest.is_empty() {
            rows
        } else {
            items
                .iter()
                .map(|_| Err("invalid batch response".into()))
                .collect()
        }
    }
}
