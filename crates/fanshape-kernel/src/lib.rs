//! All coordinates are in millimetres. No backend representation crosses this API.
use serde::{Deserialize, Serialize};
use std::path::Path;
pub mod geometry;
mod topology;
pub use topology::*;
pub type Point2 = [f64; 2];
pub type Point3 = [f64; 3];
pub type Vector3 = Point3;
#[derive(Debug, Clone, Copy)]
pub struct Plane {
    pub point: Point3,
    pub normal: Vector3,
}
pub type EdgeId = u32;
pub type FeatureId = u32;
pub type Triangle = [Point3; 3];
pub type TriangleMesh = Vec<Triangle>;
pub type CornerNormals = [[f32; 3]; 3];

/// One independent triangulation pass, with absolute mm and angles in degrees.
#[derive(Clone, Copy, Debug)]
pub struct MeshSettings {
    pub deflection: f64,
    pub boundary_angle: f64,
    pub interior_angle: f64,
    pub triangle_limit: u32,
    pub shading: bool,
}

#[derive(Default, Debug, Clone)]
pub struct MeshSample {
    pub triangles: TriangleMesh,
    /// Outward unit vectors per triangle corner, or empty for flat-only meshes.
    pub normals: Vec<CornerNormals>,
    /// Sampled by the mesher, not a certified geometric error bound.
    pub estimated_mm: Option<f64>,
    pub fallback_corners: usize,
}
/// Display-only independent samples. Missing values are unknown, not zero.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FaceAnalysis {
    pub classification: String,
    pub before_mm: Option<f64>,
    pub uv_interpolation_mm: Option<f64>,
    pub spatial_sample_mm: Option<f64>,
    pub worst_uv: Option<[f64; 2]>,
    pub node_residual_mm: Option<f64>,
    pub local_rounds: u32,
    /// Zero-based offset in this candidate, after excluding degenerate triangles.
    pub triangle_offset: u32,
    pub added_triangles: u32,
    pub fallback: Option<String>,
}
/// One face in an independent, display-only recovery pass. Indices start at 1.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MeshFace {
    pub face: u32,
    pub surface: String,
    pub orientation: u32,
    pub wires: u32,
    pub uv: bool,
    pub triangles: u32,
    pub degenerate: u32,
    pub fallback_corners: u32,
    pub estimated_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub analysis: Option<FaceAnalysis>,
}
pub struct RecoveryMesh {
    pub edge_samples: u32,
    pub periodic_bands: u32,
    pub sample: Option<MeshSample>,
    pub flags: u32,
    pub faces: Vec<MeshFace>,
}
/// Dimensional absolute floors are expressed in mm, mm² and mm³.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct TolerancePolicy {
    pub length: f64,
    pub direction: f64,
    pub relative: f64,
    pub area: f64,
    pub volume: f64,
    pub integration: f64,
    pub fuzzy: f64,
}
pub const TOL: TolerancePolicy = TolerancePolicy {
    length: 1e-6,
    direction: 1e-6,
    relative: 1e-6,
    area: 1e-10,
    volume: 1e-10,
    integration: 1e-10,
    fuzzy: 1e-7,
};
impl TolerancePolicy {
    pub const MESH: f64 = 0.05;
    pub fn extension(self, span: f64) -> f64 {
        (span * 1e-6).max(self.length * 10000.)
    }
    pub fn position(self, scale: f64) -> f64 {
        self.length.max(scale.abs() * 32. * f64::EPSILON)
    }
    pub fn parallel(self, cosine: f64) -> bool {
        cosine.abs() > 1. - 0.5 * self.direction.powi(2)
    }
}
pub const DESIGN_TOL: f64 = TOL.length;
pub const MESH_TOL: f64 = TolerancePolicy::MESH;
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct MeasurementReport {
    pub volume_error: f64,
    pub area_error: f64,
    /// Zero means adaptive OCCT integration, otherwise the converged quadrature order.
    pub refinement_order: u32,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct FitReport {
    pub function: String,
    pub kind: String,
    pub tol: f64,
    pub max_sample_error: f64,
    pub samples: usize,
    pub intervals: Vec<usize>,
    pub periodic: Vec<bool>,
    pub closed: bool,
}
/// Cubic, uniform knots. Open axes are clamped; periodic axes omit duplicate poles.
/// For a tensor product, U is the fastest varying index.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Spline {
    pub poles: Vec<Point3>,
    pub fit: FitReport,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct LightenReport {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
    pub face: String,
    pub pocket_count: u32,
    pub tool_r: f64,
    pub depth: f64,
    pub through: bool,
    pub volume_before: f64,
    pub volume_after: f64,
    pub removed_volume: f64,
    pub reduction_percent: f64,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct FeatureWarning {
    pub definition: String,
    pub operation: String,
    pub line: usize,
    /// One-based postorder within the definition, including tool features.
    pub feature_index: usize,
    pub kernel_message: String,
}
/// Opaque kernel event identity (not serialized). Multiple calls with identical
/// text are distinct events; shapes may carry an event through several inputs.
#[derive(Clone, Debug)]
pub struct WarningEvent {
    pub id: u64,
    pub message: String,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ValidationReport {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warning_sources: Vec<FeatureWarning>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lighten: Vec<LightenReport>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fits: Vec<FitReport>,
    pub measurement: MeasurementReport,
    pub self_intersection_checked: bool,
    pub feature_count: usize,
    pub warnings: Vec<String>,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct TopologyHistory {
    pub origins: std::collections::BTreeMap<EdgeId, Vec<FeatureId>>,
    pub deleted: Vec<FeatureId>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ShapeSummary {
    pub solids: u32,
    pub volume: f64,
    pub area: f64,
    pub bbox: [Point3; 2],
    pub size: Vector3,
    pub centroid: Point3,
    pub faces: u32,
    pub edges: u32,
}
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SurfaceKind {
    Plane,
    Cylinder,
    Cone,
    Sphere,
    Torus,
    Other,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Face {
    pub id: u32,
    pub kind: SurfaceKind,
    pub area: f64,
    pub centroid: Point3,
    /// Outward normal for planes, axis for surfaces of revolution, zero otherwise.
    pub axis: Vector3,
    /// Cylinder or sphere radius, major radius for tori, zero if not applicable.
    pub radius: f64,
    pub wires: u32,
}
#[derive(Clone, Copy, Debug, Default)]
pub struct Nesting {
    /// Zero-based contour index of the immediate container.
    pub parent: Option<usize>,
    pub depth: usize,
}
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum GeometryKind {
    Line,
    Circle,
    Ellipse,
    Other,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Edge {
    pub id: EdgeId,
    pub kind: GeometryKind,
    #[serde(flatten)]
    pub ellipse: Option<EllipticEdge>,
    pub length: f64,
    pub radius: f64,
    pub axis: Vector3,
    pub center: Point3,
    /// +top/-bottom; 1 outer, 2 inner, 0 neither.
    pub rim: i32,
    pub planar: bool,
    pub cylindrical: bool,
    /// Every axis parallel to a normal of any adjacent plane (x, y, z).
    pub planar_axes: [bool; 3],
    pub normal: Vector3,
    pub origin: FeatureId,
    pub origins: Vec<FeatureId>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Segment {
    Spline(Box<Spline>),
    Line(Point3),
    Arc(Point3, Point3),
    /// Local XY circle specified by design dimensions, not fitted through three points.
    CircularArc {
        center: Point2,
        radius: f64,
        start: f64,
        sweep: f64,
    },
    /// Local XY ellipse, major axis angle and signed parametric interval in radians.
    Ellipse {
        center: Point2,
        major: f64,
        minor: f64,
        angle: f64,
        start: f64,
        sweep: f64,
    },
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub enum Boolean {
    Add,
    Cut,
    Intersect,
}
/// A tangent line/arc chain or a single fitted cubic. Closed paths return to the start.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SweepPath {
    pub start: Point3,
    pub segments: Vec<Segment>,
    pub closed: bool,
}
/// Design inputs for inspecting a spine without constructing section faces.
pub struct SweepRoute {
    pub spine: SweepPath,
    pub guide: Option<SweepPath>,
    pub xdir: Option<Vector3>,
    pub twist_deg: f64,
    pub stations: Vec<f64>,
    pub smooth: bool,
}
pub struct PathSpan {
    pub length: f64,
    pub radius: Option<f64>,
    pub start: Point3,
    pub end: Point3,
}
pub struct PathFrame {
    pub spline_curvature: Option<f64>,
    pub t: f64,
    pub frame: geometry::Frame,
    pub roll_deg: f64,
}
pub struct PathInfo {
    pub length: f64,
    pub guide_length: Option<f64>,
    pub bbox: [Point3; 2],
    pub spans: Vec<PathSpan>,
    pub frames: Vec<PathFrame>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Op {
    Box(Vector3),
    Cylinder(f64, f64),
    Cone(f64, f64, f64),
    Sphere(f64),
    Torus(f64, f64),
    Circle(f64),
    Profile(Point3, Vec<Segment>),
    Surface {
        spline: Box<Spline>,
        cap: bool,
        thickness: Option<f64>,
    },
    Perforate,
    Sweep {
        start: Point3,
        segments: Vec<Segment>,
        xdir: Option<Vector3>,
    },
    /// Single-loop faces, station-major (outer first, then ordered holes).
    /// One station at 0 denotes a constant profile; otherwise include both ends.
    GuidedSweep {
        spine: SweepPath,
        guide: Option<SweepPath>,
        xdir: Option<Vector3>,
        twist_deg: f64,
        stations: Vec<f64>,
        smooth: bool,
    },
    Loft {
        ruled: bool,
    },
    Extrude(Vector3),
    Revolve(Vector3, f64),
    Move(Vector3),
    /// Rigid occurrence of an existing shape; share underlying topology.
    Place {
        origin: Point3,
        u: Vector3,
        v: Vector3,
    },
    Rotate(Vector3, f64),
    Mirror(Vector3),
    Boolean(Boolean),
    Compound,
    Member(u32),
    Fillet(f64, Vec<EdgeId>),
    Chamfer(f64, Vec<EdgeId>),
    /// Signed offset in mm (negative = inward), face IDs local to the input.
    Shell {
        offset: f64,
        openings: Vec<u32>,
    },
    /// Stock extends from local XY toward -Z; remaining inputs are XY keepout faces.
    /// Make disjoint cutter prisms from the accessible planar region.
    ClearancePrisms {
        wall: f64,
        hole_wall: f64,
        tool_r: f64,
        rib_radius: f64,
        ribs: Vec<SweepPath>,
        height: f64,
    },
    /// Section-major single-loop faces: outer, then corresponding holes.
    LoftRegions {
        ruled: bool,
        loops: usize,
    },
}
#[derive(Debug, Clone, Copy)]
pub enum Format {
    Step,
    Brep,
}
mod error;
pub use error::{KernelError, KernelErrorKind, Result};
/// World-space occurrence and presentation-only sRGB color.
pub struct StyledShape<'a, S> {
    pub name: &'a str,
    pub shape: &'a S,
    pub rgb: [u8; 3],
}
/// A world-space orthogonal transformation, including reflections. Rows of [R | t].
pub type Isometry = [[f64; 4]; 3];
#[derive(Serialize, Deserialize, Clone)]
pub struct ProductLink {
    pub id: u32,
    pub parent: u32,
    pub child: u32,
    pub name: String,
}
/// A read-only catalog of occurrences, not an aggregate validated solid.
pub struct ReferenceFile<S> {
    pub catalog: S,
    pub members: u32,
    pub roots: u32,
    pub transferred: u32,
}
#[derive(Serialize)]
pub struct ReferenceMember<S> {
    /// First matching (topology, orientation) in this transfer, never a global ID.
    #[serde(skip)]
    pub definition: u32,
    #[serde(skip)]
    pub shape: S,
    pub kind: &'static str,
    pub path: Vec<u32>,
    pub name: Option<String>,
    pub location: Isometry,
    pub bbox: Option<[Point3; 2]>,
    pub within_budget: bool,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Closest {
    pub distance: f64,
    pub points: [Point3; 2],
}
#[derive(Clone, Copy, Debug, Serialize)]
pub struct WallSample {
    pub face: u32,
    pub point: Point3,
    pub direction: Vector3,
    pub exit_face: u32,
    pub exit_point: Point3,
    pub thickness: f64,
}
#[derive(Clone, Debug)]
pub struct ProbeFailure {
    pub face: u32,
    pub point: Option<Point3>,
    pub reason: &'static str,
}
pub type ProbeResult = std::result::Result<WallSample, ProbeFailure>;

/// Only read-only, definition-local operations may borrow a frozen catalog.
pub trait CatalogView: Sync {
    fn sample(&self, id: u32, settings: MeshSettings) -> Result<MeshSample>;
    /// A previous missing face can only influence traversal order. It is
    /// never evidence of a failure at a different resolution.
    fn sample_ordered(
        &self,
        id: u32,
        settings: MeshSettings,
        _hint: &mut u32,
    ) -> Result<MeshSample> {
        self.sample(id, settings)
    }
    fn recovery(&self, _id: u32, _settings: MeshSettings, _pass: u32) -> Result<RecoveryMesh> {
        Err("catalog recovery unavailable".into())
    }
    fn write_binary(&self, id: u32, path: &Path) -> Result<()>;
}

/// Opaque shapes are immutable and owned by a single session. Angles in degrees.
pub trait Kernel {
    type Shape: Clone;
    fn make(&self, op: &Op, inputs: &[&Self::Shape], origin: FeatureId) -> Result<Self::Shape>;
    /// Rigid world occurrence of a checked local shape. A backend may defer its
    /// native location until an exact world-space operation actually needs it.
    fn occurrence(&self, local: &Self::Shape, pose: geometry::Frame) -> Result<Self::Shape> {
        self.make(
            &Op::Place {
                origin: pose.origin(),
                u: pose.u(),
                v: pose.v(),
            },
            &[local],
            0,
        )
    }
    fn reference_bounds(&self, s: &Self::Shape) -> Result<[Point3; 2]> {
        self.exact_bounds(s)
    }
    fn exact_bounds(&self, s: &Self::Shape) -> Result<[Point3; 2]> {
        Ok(self.analyze(s, false)?.bbox)
    }
    fn product_tree(&self, _path: &Path) -> Result<Vec<ProductLink>> {
        Err("STEP product tree unavailable".into())
    }
    fn write_binary(&self, _s: &Self::Shape, _path: &Path) -> Result<()> {
        Err("binary storage unavailable".into())
    }
    /// Read-only view of a live reference catalog. No session handles escape;
    /// each call triangulates its own copy of one local definition.
    fn catalog_view<'a>(
        &self,
        _file: &'a ReferenceFile<Self::Shape>,
    ) -> Option<Box<dyn CatalogView + 'a>> {
        None
    }
    /// Optional constructor for workers that read only independent immutable
    /// binary shapes. No session handle or shape may cross a thread boundary.
    fn mesh_worker(&self) -> Option<fn() -> Result<Self>>
    where
        Self: Sized,
    {
        None
    }
    fn read_binary(&self, _path: &Path) -> Result<Self::Shape> {
        Err("binary storage unavailable".into())
    }
    fn local_member(
        &self,
        file: &ReferenceFile<Self::Shape>,
        index: u32,
    ) -> Result<ReferenceMember<Self::Shape>> {
        self.reference_member(file, index)
    }
    fn analyze(&self, s: &Self::Shape, deep: bool) -> Result<ShapeSummary>;
    fn measure(&self, s: &Self::Shape, deep: bool) -> Result<(ShapeSummary, MeasurementReport)>;
    /// Independent definitions only; failures are returned in submission order.
    fn intersection_measures(
        &self,
        _stock: &Self::Shape,
        _tools: &[Self::Shape],
    ) -> Option<Vec<(ShapeSummary, MeasurementReport)>> {
        None
    }
    fn symmetry_checks(&self, s: &Self::Shape, transforms: &[Isometry]) -> Vec<Result<bool>> {
        transforms
            .iter()
            .map(|&t| self.equivalent(s, t, &[], &[]))
            .collect()
    }
    fn measure_many(
        &self,
        items: &[&Self::Shape],
    ) -> Vec<Result<(ShapeSummary, MeasurementReport)>> {
        items.iter().map(|s| self.measure(s, true)).collect()
    }
    /// `triangle_limit` is one reservation per item. A parallel kernel can
    /// pool those reservations across skewed definitions, never exceeding
    /// the batch total. The caller rechecks each result in declaration order.
    fn mesh_many(&self, items: &[&Self::Shape], settings: MeshSettings) -> Vec<Result<MeshSample>> {
        items
            .iter()
            .map(|s| self.mesh_sample(s, settings))
            .collect()
    }
    /// Optional two-candidate pipeline for a single costly surface. The caller
    /// retains the usual retry policy and may discard the second candidate.
    fn mesh_pair(
        &self,
        _shape: &Self::Shape,
        _settings: [MeshSettings; 2],
    ) -> Option<[MeshSample; 2]> {
        None
    }
    fn warning_events<'a>(&self, _s: &'a Self::Shape) -> &'a [WarningEvent] {
        &[]
    }
    fn warnings(&self, _s: &Self::Shape) -> Vec<String> {
        Vec::new()
    }
    fn history(&self, s: &Self::Shape) -> Result<TopologyHistory>;
    fn verify_cut(&self, result: &Self::Shape, tool: &Self::Shape, planes: &[Plane]) -> Result<()>;
    fn faces(&self, s: &Self::Shape) -> Result<Vec<Face>>;
    /// Check both directed differences. Empty face sets mean the entire solid.
    fn equivalent(
        &self,
        s: &Self::Shape,
        transform: Isometry,
        source: &[u32],
        target: &[u32],
    ) -> Result<bool>;
    /// One row per request. Missing points advance a deterministic per-face sequence in batch order.
    fn thickness(
        &self,
        s: &Self::Shape,
        reach: f64,
        probes: &[(u32, Option<Point3>)],
    ) -> Result<Vec<ProbeResult>>;
    fn topology(&self, s: &Self::Shape) -> Result<Topology>;
    fn nesting(&self, contours: &[&Self::Shape]) -> Result<Vec<Nesting>>;
    fn edges(&self, s: &Self::Shape) -> Result<Vec<Edge>>;
    /// Common solid volume and its integration error in mm³, zero for contact.
    /// Optional simultaneous narrow phase for BVH candidates with overlapping
    /// bounds. Missing rows must be retried through distance/overlap in order.
    /// Each row contains distance, common volume, and volume integration error.
    fn interference_many(&self, _pairs: &[(&Self::Shape, &Self::Shape)]) -> Vec<Option<[f64; 3]>> {
        Vec::new()
    }
    /// Common volume of conservative subsets, for a sufficient positive test only.
    fn subset_overlap(&self, _a: &Self::Shape, _b: &Self::Shape) -> Result<(f64, f64)> {
        Err("subset intersection unavailable".into())
    }
    fn overlap(&self, a: &Self::Shape, b: &Self::Shape) -> Result<(f64, f64)>;
    fn distance(&self, a: &Self::Shape, b: &Self::Shape) -> Result<f64>;
    fn closest(&self, a: &Self::Shape, b: &Self::Shape) -> Result<Closest>;
    fn path_info(&self, route: &SweepRoute, samples: usize) -> Result<PathInfo>;
    fn section(&self, s: &Self::Shape, point: Point3, normal: Vector3) -> Result<(usize, f64)>;
    /// Require the full tool section inside trimmed planar faces of the stock
    /// with the specified outward normal. A material section is not sufficient.
    fn verify_entry(&self, _tool: &Self::Shape, _stock: &Self::Shape, _plane: Plane) -> Result<()> {
        Err("planar entry verification is unavailable on this backend".into())
    }
    /// Full section area of a tool and area covered by the stock on this plane.
    fn footprint(
        &self,
        tool: &Self::Shape,
        stock: &Self::Shape,
        plane: Plane,
    ) -> Result<(f64, f64)>;
    fn mesh(&self, s: &Self::Shape, deflection: f64) -> Result<TriangleMesh>;
    fn recovery_mesh(
        &self,
        _shape: &Self::Shape,
        _settings: MeshSettings,
        _pass: u32,
    ) -> Result<RecoveryMesh> {
        Err("display recovery unavailable".into())
    }
    fn mesh_sample(&self, s: &Self::Shape, settings: MeshSettings) -> Result<MeshSample> {
        let triangles = self.mesh(s, settings.deflection)?;
        if triangles.len() > settings.triangle_limit as usize {
            return Err(KernelError::new(
                KernelErrorKind::Budget,
                "mesh triangle budget exceeded",
            ));
        }
        Ok(MeshSample {
            fallback_corners: if settings.shading {
                triangles.len() * 3
            } else {
                0
            },
            triangles,
            ..Default::default()
        })
    }
    fn write(&self, s: &Self::Shape, path: &Path, format: Format) -> Result<()>;
    fn write_step_scene(&self, parts: &[StyledShape<'_, Self::Shape>], path: &Path) -> Result<()> {
        let shapes = parts.iter().map(|p| p.shape).collect::<Vec<_>>();
        let compound = self.make(&Op::Compound, &shapes, 0)?;
        self.write(&compound, path, Format::Step)
    }
    /// Hierarchical occurrences. Both leaves and parent frames are in world space.
    fn write_step_tree(
        &self,
        _parts: &[StyledShape<'_, Self::Shape>],
        _groups: &std::collections::BTreeMap<String, geometry::Frame>,
        _path: &Path,
    ) -> Result<()> {
        Err("hierarchical STEP export is unavailable on this backend".into())
    }
    fn read(&self, path: &Path, format: Format) -> Result<Self::Shape>;
    fn read_node(&self, _path: &Path, _ids: &[u32]) -> Result<ReferenceFile<Self::Shape>> {
        Err("source node transfer unavailable".into())
    }
    /// A partition token owns its reader on rank zero. Only child compounds
    /// may cross the process boundary, via a private binary snapshot.
    fn step_partition(
        &self,
        _path: &Path,
        _rank: u32,
        _readers: u32,
    ) -> Result<(Self::Shape, Vec<u32>)> {
        Err("partitioned STEP transfer unavailable".into())
    }
    /// An empty plan requests the legacy full-model partition. A planned
    /// primary must independently verify the complete set of transfer targets.
    fn planned_step(
        &self,
        path: &Path,
        rank: u32,
        readers: u32,
        _entities: u32,
        batches: &[Vec<u32>],
    ) -> Result<(Self::Shape, Vec<u32>)> {
        if !batches.is_empty() {
            return Err("planned transfer unavailable".into());
        }
        self.step_partition(path, rank, readers)
    }
    fn step_join(
        &self,
        _main: &Self::Shape,
        _children: &[(Self::Shape, Vec<u32>)],
    ) -> Result<ReferenceFile<Self::Shape>> {
        Err("partitioned STEP transfer unavailable".into())
    }
    /// Optional identity table for an already read aggregate. Its rows MUST
    /// match Op::Member, not the possibly repeated reference occurrences.
    fn strict_catalog(
        &self,
        _aggregate: &Self::Shape,
    ) -> Result<Option<ReferenceFile<Self::Shape>>> {
        Ok(None)
    }
    fn read_reference(&self, path: &Path, format: Format) -> Result<ReferenceFile<Self::Shape>>;
    fn reference_member(
        &self,
        file: &ReferenceFile<Self::Shape>,
        index: u32,
    ) -> Result<ReferenceMember<Self::Shape>>;
}

pub mod performance;
