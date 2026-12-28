//! Read-only queries shared by model revisions and external solids.
mod catalog;
use crate::diagnostic::query_error;
pub use catalog::{QueryScope, QuerySpec};
use fanshape_kernel::geometry::{Frame, dot, unit};
use fanshape_kernel::{Edge, Face, Kernel, SurfaceKind, TOL, TopologyHistory, Vector3};
use fanshape_lang::{Error, Result, invalid};
use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FeatureType {
    Plane,
    Cylinder,
    Hole,
    Slot,
    Pocket,
    Step,
    Boss,
    Pattern,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AnalysisMode {
    #[default]
    Compact,
    Full,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RelationType {
    Coaxial,
    Symmetry,
    HoleSystem,
    Repetition,
    Thickness,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DependencyDirection {
    Upstream,
    Downstream,
    #[default]
    Both,
}

fn page_size() -> usize {
    32
}

/// Append one index per affected frame, in sampling order.
pub(crate) fn add_sample(ranges: &mut Vec<[usize; 2]>, index: usize) {
    if let Some([_, end]) = ranges.last_mut()
        && *end + 1 == index
    {
        *end = index;
    } else {
        ranges.push([index, index]);
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Drive {
    pub joint: String,
    pub coordinate: String,
    pub from: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rate: Option<f64>,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Coupling {
    pub source_joint: String,
    pub source_coordinate: String,
    pub joint: String,
    pub coordinate: String,
    pub ratio: f64,
    #[serde(default)]
    pub offset: f64,
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MeasurementType {
    PointDistance,
    AxisAngle,
    SignedAngle,
    ProjectedDisplacement,
    AxisOffset,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Measurement {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: MeasurementType,
    pub a: String,
    pub b: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pa: Option<Vector3>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pb: Option<Vector3>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub da: Option<Vector3>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub db: Option<Vector3>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub normal: Option<Vector3>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub range: Option<[f64; 2]>,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Motion {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub measurements: Vec<Measurement>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub couplings: Vec<Coupling>,
    pub drives: Vec<Drive>,
    pub steps: usize,
    pub duration: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub instances: Option<Vec<String>>,
    #[serde(default)]
    pub pairs: Vec<[String; 2]>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reference {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub member: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub offset: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub verify: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<Json>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Alignment {
    pub origin: Vector3,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub u: Option<Vector3>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub v: Option<Vector3>,
}
impl Alignment {
    pub(crate) fn frame(&self) -> Result<Frame> {
        if self.origin.iter().any(|x| x.abs() > 1e9) {
            return Err(invalid("frame origin outside ±1e9 mm"));
        }
        let (u, v) = match (self.u, self.v) {
            (None, None) => ([1., 0., 0.], [0., 1., 0.]),
            (Some(u), Some(v)) => (u, v),
            _ => return Err(invalid("specify both u and v, or neither")),
        };
        Frame::new(self.origin, u, v)
            .ok_or_else(|| invalid("expected a finite origin and orthogonal u,v axes"))
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CompareObject {
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub part: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub member: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<Alignment>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to: Option<Alignment>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Compare {
    pub objects: Vec<CompareObject>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pairs: Option<Vec<[String; 2]>>,
    #[serde(default)]
    pub clearance: f64,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase", deny_unknown_fields)]
pub enum Trajectory {
    Translate {
        delta: Vector3,
        steps: usize,
    },
    Rotate {
        origin: Vector3,
        axis: Vector3,
        angle: f64,
        steps: usize,
    },
    Poses {
        poses: Vec<Alignment>,
    },
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reach {
    pub objects: Vec<CompareObject>,
    pub moving: Vec<String>,
    pub trajectory: Trajectory,
    #[serde(default)]
    pub clearance: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExportFormat {
    Stl,
    #[serde(alias = "stp")]
    Step,
    Brep,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportCheck {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub offset: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub format: Option<ExportFormat>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub compare: Option<ExportComparison>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub material: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub interfaces: Option<Vec<ExportInterface>>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportInterface {
    pub id: String,
    pub part: String,
    pub face: FaceQuery,
    pub tolerance: f64,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportComparison {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub selection: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub part: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PathQuery {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub samples: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_radius: Option<f64>,
    #[serde(default)]
    pub neighbors: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clearance: Option<f64>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TrialCandidate {
    pub id: String,
    pub set: fanshape_lang::Params,
}

/// The same schema is used for direct calls, active models and external files.
/// Empty struct variants (rather than unit variants) reject stray fields too.
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum Query {
    Source {
        name: String,
        #[serde(default)]
        offset: usize,
    },
    Definition {
        name: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        child: Option<String>,
        detail: Json,
    },
    Assets {
        #[serde(skip_serializing_if = "Option::is_none")]
        file: Option<PathBuf>,
    },
    #[serde(rename = "asset_diff")]
    AssetDiff {
        name: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        path: Option<PathBuf>,
        #[serde(skip_serializing_if = "Option::is_none")]
        member: Option<u32>,
        #[serde(skip_serializing_if = "Option::is_none")]
        part: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        file: Option<PathBuf>,
    },
    Bom {
        #[serde(skip_serializing_if = "Option::is_none")]
        offset: Option<usize>,
        #[serde(skip_serializing_if = "Option::is_none")]
        limit: Option<usize>,
        #[serde(default)]
        hierarchical: bool,
    },
    Tree {},
    Node {
        path: Vec<u32>,
        #[serde(skip_serializing_if = "Option::is_none")]
        reference: Option<Reference>,
    },
    Batch {
        queries: Vec<Json>,
    },
    Reference(Reference),
    Compare(Compare),
    Reach(Reach),
    Path(PathQuery),
    Lighten {},
    Export(ExportCheck),
    Acceptance {
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        checks: Vec<crate::AcceptanceCheck>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        keepouts: Vec<crate::Keepout>,
    },
    Study {
        cases: Vec<TrialCandidate>,
        #[serde(default)]
        checks: Vec<crate::AcceptanceCheck>,
        #[serde(default)]
        measurements: Vec<Measurement>,
        #[serde(default)]
        rigid: Vec<String>,
        #[serde(default)]
        interference: bool,
    },
    Trial {
        candidates: Vec<TrialCandidate>,
        checks: Vec<crate::AcceptanceCheck>,
    },
    Faces(FaceQuery),
    Adjacency {
        #[serde(skip_serializing_if = "Option::is_none")]
        face: Option<u32>,
        #[serde(default)]
        offset: usize,
        #[serde(default = "page_size")]
        limit: usize,
    },
    Features {
        #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
        filter: Option<FeatureType>,
        #[serde(skip_serializing_if = "Option::is_none")]
        subtype: Option<String>,
        #[serde(default)]
        detail: bool,
        #[serde(default)]
        unique: bool,
        #[serde(default)]
        offset: usize,
        #[serde(default = "page_size")]
        limit: usize,
    },
    Structure {
        #[serde(default)]
        mode: AnalysisMode,
    },
    Relations {
        #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
        filter: Option<RelationType>,
        #[serde(skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        #[serde(default)]
        mode: AnalysisMode,
        #[serde(default)]
        detail: bool,
        #[serde(default)]
        unique: bool,
        #[serde(default)]
        offset: usize,
        #[serde(default = "page_size")]
        limit: usize,
    },
    Thickness {
        #[serde(skip_serializing_if = "Option::is_none")]
        face: Option<u32>,
        #[serde(skip_serializing_if = "Option::is_none")]
        point: Option<Vector3>,
        #[serde(skip_serializing_if = "Option::is_none")]
        samples: Option<usize>,
    },
    Assembly {
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        measurements: Vec<Measurement>,
        #[serde(skip_serializing_if = "Option::is_none")]
        offset: Option<usize>,
        #[serde(skip_serializing_if = "Option::is_none")]
        limit: Option<usize>,
        #[serde(skip_serializing_if = "Option::is_none")]
        expanded: Option<bool>,
    },
    /// Agent-oriented scene graph with stable frames and semantic anchors.
    Scene {
        #[serde(skip_serializing_if = "Option::is_none")]
        offset: Option<usize>,
        #[serde(skip_serializing_if = "Option::is_none")]
        limit: Option<usize>,
        #[serde(skip_serializing_if = "Option::is_none")]
        bounds: Option<[[f64; 3]; 2]>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        interference: bool,
    },
    /// Static proximity graph, not a mate or function check.
    Fit {
        gap: f64,
    },
    Interfaces(InterfaceQuery),
    Datums {
        #[serde(skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        instance: Option<String>,
        #[serde(default)]
        offset: usize,
        #[serde(default = "page_size")]
        limit: usize,
    },
    Dependencies {
        name: String,
        #[serde(default)]
        direction: DependencyDirection,
        #[serde(default)]
        offset: usize,
        #[serde(default = "page_size")]
        limit: usize,
    },
    Motion(Motion),
    Edges {},
    Section {
        #[serde(default)]
        axis: Axis,
        #[serde(default)]
        offset: f64,
    },
    Distance {
        a: String,
        b: String,
    },
    Interference {
        a: String,
        b: String,
    },
    Sketch {
        name: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        instance: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        code: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        file: Option<PathBuf>,
    },
}
impl Query {
    pub fn parse(value: Json) -> Result<Self> {
        fn has_null(value: &Json) -> bool {
            match value {
                Json::Null => true,
                Json::Array(a) => a.iter().any(has_null),
                Json::Object(o) => o.values().any(has_null),
                _ => false,
            }
        }
        // Keep the original shorthand for parameterless geometry queries.
        let mut value = match value {
            Json::String(kind) => json!({"kind":kind}),
            ref v if has_null(v) => {
                return Err(invalid("omit unused query fields instead of null"));
            }
            other => other,
        };
        crate::acceptance::expand_chains(&mut value)?;
        let query = serde_json::from_value(value).map_err(|e| invalid(e.to_string()))?;
        match query {
            Self::Sketch {
                instance: Some(_),
                code: Some(_),
                ..
            }
            | Self::Sketch {
                instance: Some(_),
                file: Some(_),
                ..
            } => Err(invalid(
                "sketch.instance requires the active assembly; omit draft code/file",
            )),
            Self::Fit { gap } if !(0.0..=1e9).contains(&gap) => {
                Err(invalid("fit gap must be in 0..=1e9 mm"))
            }
            Self::Scene { limit: Some(0), .. }
            | Self::Assembly { limit: Some(0), .. }
            | Self::Bom { limit: Some(0), .. }
            | Self::Export(ExportCheck { limit: Some(0), .. }) => {
                Err(invalid("limit must be positive"))
            }
            Self::Thickness { face: Some(0), .. } => Err(invalid("face must be 1-based")),
            Self::Thickness {
                point: Some(_),
                face: None,
                ..
            }
            | Self::Thickness {
                point: Some(_),
                samples: Some(_),
                ..
            } => Err(invalid("point requires face and excludes samples")),
            Self::Thickness {
                samples: Some(n), ..
            } if !(1..=256).contains(&n) => Err(invalid("samples must be in 1..=256")),
            Self::Relations {
                id: Some(ref id), ..
            } if id.trim().is_empty() => Err(invalid("expected nonempty relation id")),
            Self::Interfaces(InterfaceQuery { limit, .. })
            | Self::Datums { limit, .. }
            | Self::Dependencies { limit, .. }
            | Self::Relations { limit, .. }
            | Self::Features { limit, .. }
            | Self::Adjacency { limit, .. }
                if !(1..=128).contains(&limit) =>
            {
                Err(invalid("limit must be in 1..=128"))
            }
            Self::Features {
                filter,
                subtype: Some(ref subtype),
                ..
            } if !matches!(
                (filter, subtype.as_str()),
                (
                    Some(FeatureType::Hole),
                    "through" | "blind" | "counterbore" | "countersink"
                ) | (Some(FeatureType::Slot), "rectangular" | "obround")
                    | (Some(FeatureType::Pocket), "polygonal" | "profile")
                    | (Some(FeatureType::Step), "linear" | "shoulder")
                    | (
                        Some(FeatureType::Pattern),
                        "linear" | "rectangular" | "circular"
                    )
            ) =>
            {
                Err(invalid(
                    "expected a matching features type and subtype; inspect topic=inspection",
                ))
            }
            Self::Adjacency { face: Some(0), .. } => Err(invalid("face must be 1-based")),
            _ => Ok(query),
        }
    }
    pub(crate) fn is_shape(&self) -> bool {
        self.spec().scope == QueryScope::Shape
    }
}
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Axis {
    X,
    Y,
    #[default]
    Z,
}
impl Axis {
    fn unit(&self) -> Vector3 {
        match self {
            Self::X => [1., 0., 0.],
            Self::Y => [0., 1., 0.],
            Self::Z => [0., 0., 1.],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
enum Direction {
    Named(Axis),
    Vector(Vector3),
}
impl Direction {
    fn unit(self) -> Result<Vector3> {
        match self {
            Self::Named(axis) => Ok(axis.unit()),
            Self::Vector(v) => unit(v).ok_or_else(|| invalid("expected a nonzero direction")),
        }
    }
}
/// Unlike general face queries, only definition-local planes and cylinders
/// are meaningful here. Keep filtering separate from rule uniqueness.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InterfaceQuery {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub child: Option<String>,
    pub definition: String,
    #[serde(default)]
    pub offset: usize,
    #[serde(default = "page_size")]
    pub limit: usize,
    // Preserve the original evidence-rich response when mode is omitted.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode: Option<AnalysisMode>,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    surface: Option<InterfaceType>,
    #[serde(skip_serializing_if = "Option::is_none")]
    radius: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    area: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    wires: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    x: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    y: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    z: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    normal: Option<Direction>,
    #[serde(skip_serializing_if = "Option::is_none")]
    axis: Option<Direction>,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum InterfaceType {
    #[serde(alias = "mounting_face")]
    Plane,
    #[serde(alias = "cylindrical_axis")]
    Cylinder,
}
impl InterfaceQuery {
    pub(crate) fn filter(self) -> Result<FaceQuery> {
        let surface = self.surface.map(|kind| match kind {
            InterfaceType::Plane => SurfaceKind::Plane,
            InterfaceType::Cylinder => SurfaceKind::Cylinder,
        });
        if self.wires == Some(0)
            || (self.normal.is_some()
                && (self.axis.is_some()
                    || self.radius.is_some()
                    || surface == Some(SurfaceKind::Cylinder)))
            || (surface == Some(SurfaceKind::Plane) && self.radius.is_some())
        {
            return Err(invalid(
                "interfaces: use a positive wire count, normal for planes, radius for cylinders, and either normal or axis",
            ));
        }
        Ok(FaceQuery {
            surface,
            radius: self.radius,
            area: self.area,
            wires: self.wires,
            x: self.x,
            y: self.y,
            z: self.z,
            normal: self.normal,
            axis: self.axis,
            unique: false,
        })
    }
}
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct FaceQuery {
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    surface: Option<SurfaceKind>,
    #[serde(skip_serializing_if = "Option::is_none")]
    radius: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    area: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    wires: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    x: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    y: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    z: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    normal: Option<Direction>,
    #[serde(skip_serializing_if = "Option::is_none")]
    axis: Option<Direction>,
    unique: bool,
}
/// The same geometry payload can be embedded in an asset or an active revision.
#[derive(Serialize)]
#[serde(untagged)]
pub(super) enum ShapeReport {
    Analysis(Json),
    Faces {
        faces: Vec<Json>,
        count: usize,
    },
    Edges {
        edges: Vec<Edge>,
        history: TopologyHistory,
    },
    Section {
        edges: usize,
        length: f64,
    },
}
impl FaceQuery {
    pub(crate) fn validate_interface(&mut self) -> Result<()> {
        if !matches!(
            self.surface,
            Some(SurfaceKind::Plane | SurfaceKind::Cylinder)
        ) || (self.surface == Some(SurfaceKind::Cylinder) && self.normal.is_some())
            || (self.surface == Some(SurfaceKind::Plane) && self.radius.is_some())
            || self.wires == Some(0)
        {
            return Err(invalid(
                "interface face requires type plane or cylinder and compatible filters",
            ));
        }
        self.candidates(&[], "interface")?;
        // The effective selector in the evidence receipt is always unique.
        self.unique = true;
        Ok(())
    }
    /// Bind ForgeScript face criteria to the same typed filters as inspect.
    pub(crate) fn opening(c: &fanshape_lang::Call) -> Result<Self> {
        use fanshape_lang::Value;
        let number = |name| c.args.get(name).map(Value::num).transpose();
        let direction = |name| -> Result<Option<Direction>> {
            c.args
                .get(name)
                .map(|_| crate::datum::direction(c, name, [0.; 3]).map(Direction::Vector))
                .transpose()
        };
        let surface = c
            .args
            .get("type")
            .map(|v| {
                serde_json::from_value(json!(v.symbol()?)).map_err(|_| invalid("unknown face type"))
            })
            .transpose()?;
        let wires = number("wires")?
            .map(|n| {
                if n.fract() != 0. || !(1.0..=u32::MAX as f64).contains(&n) {
                    return Err(invalid("expected positive integer wire count"));
                }
                Ok(n as u32)
            })
            .transpose()?;
        Ok(Self {
            surface,
            wires,
            normal: direction("normal")?,
            axis: direction("axis")?,
            radius: number("radius")?,
            area: number("area")?,
            x: number("x")?,
            y: number("y")?,
            z: number("z")?,
            unique: c.symbol("unique", "true")? == "true",
        })
    }
    /// A definition binding has exactly one source even if the discovery selector
    /// used unique=false. Collect all matches first for actionable diagnostics.
    pub(crate) fn binding(
        c: &fanshape_lang::Call,
        kind: SurfaceKind,
    ) -> Result<(Self, Option<Vector3>)> {
        let mut filter = Self::opening(c)?;
        if filter.surface.is_some_and(|s| s != kind)
            || (kind == SurfaceKind::Cylinder && filter.normal.is_some())
        {
            return Err(invalid(
                "datum selector conflicts with the requested surface type",
            ));
        }
        filter.surface = Some(kind);
        filter.unique = true;
        let direction = match &filter.axis {
            Some(Direction::Vector(v)) => {
                Some(unit(*v).ok_or_else(|| invalid("expected a nonzero direction"))?)
            }
            _ => None,
        };
        Ok((filter, direction))
    }
    pub(crate) fn candidates<'a>(&self, faces: &'a [Face], path: &str) -> Result<Vec<&'a Face>> {
        Self {
            unique: false,
            ..self.clone()
        }
        .matching(faces, path)
    }
    pub(crate) fn matching<'a>(self, faces: &'a [Face], path: &str) -> Result<Vec<&'a Face>> {
        self.match_iter(faces.iter(), path)
    }
    pub(crate) fn match_iter<'a>(
        self,
        faces: impl Iterator<Item = &'a Face>,
        path: &str,
    ) -> Result<Vec<&'a Face>> {
        if self.axis.is_some() && self.normal.is_some() {
            return Err(invalid("use axis or normal"));
        }
        if self.radius.is_some_and(|r| r <= 0.) || self.area.is_some_and(|a| a <= 0.) {
            return Err(invalid("face radius and area must be positive"));
        }
        let normal = self.normal.map(Direction::unit).transpose()?;
        let axis = self.axis.map(Direction::unit).transpose()?;
        let near = |v: f64, target: f64| (v - target).abs() <= TOL.position(target);
        let matches: Vec<_> = faces
            .filter(|f| {
                self.surface.is_none_or(|kind| kind == f.kind)
                    && self
                        .radius
                        .is_none_or(|r| f.radius > 0. && near(f.radius, r))
                    && self
                        .area
                        .is_none_or(|a| (f.area - a).abs() <= TOL.area + TOL.relative * a)
                    && self.wires.is_none_or(|n| f.wires == n)
                    && [self.x, self.y, self.z]
                        .into_iter()
                        .zip(f.centroid)
                        .all(|(filter, x)| filter.is_none_or(|t| near(x, t)))
                    && normal.is_none_or(|n| {
                        f.kind == SurfaceKind::Plane
                            && dot(n, f.axis) > 0.
                            && TOL.parallel(dot(n, f.axis))
                    })
                    && axis.is_none_or(|d| TOL.parallel(dot(d, f.axis)))
            })
            .collect();
        if self.unique && matches.len() != 1 {
            return Err(Error::selection(
                path,
                matches.len(),
                matches.iter().map(|f| format!("face/{}", f.id)),
                "inspect faces without unique; refine normal, position, radius or area",
            ));
        }
        Ok(matches)
    }
    fn select(self, faces: Vec<Face>) -> Result<ShapeReport> {
        let faces = self.matching(&faces, "faces")?;
        Ok(ShapeReport::Faces {
            count: faces.len(),
            faces: faces
                .iter()
                .map(|f| {
                    let mut out = json!(f);
                    if f.kind == SurfaceKind::Plane {
                        out["datum"] = json!(Frame::from_normal(f.centroid, f.axis));
                    }
                    out
                })
                .collect(),
        })
    }
}

pub(super) fn shape<K: Kernel>(k: &K, s: &K::Shape, q: Query) -> Result<ShapeReport> {
    match q {
        Query::Faces(query) => query.select(k.faces(s).map_err(query_error)?),
        Query::Edges {} => Ok(ShapeReport::Edges {
            edges: k.edges(s).map_err(query_error)?,
            history: k.history(s).map_err(query_error)?,
        }),
        Query::Section { axis, offset } => {
            let axis = axis.unit();
            let (edges, length) = k
                .section(s, axis.map(|x| x * offset), axis)
                .map_err(query_error)?;
            Ok(ShapeReport::Section { edges, length })
        }
        _ => Err(invalid("expected a faces, edges or section query")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn queries_round_trip_through_the_worker_schema() {
        let mut seen = std::collections::BTreeSet::new();
        for q in [
            json!({"kind":"assets"}),
            json!({"kind":"asset_diff","name":"block"}),
            json!({"kind":"definition","name":"stock","detail":{"kind":"edges"}}),
            json!({"kind":"bom"}),
            json!({"kind":"source","name":"plate","offset":123}),
            json!({"kind":"node","path":[12,54]}),
            json!({"kind":"tree"}),
            json!({"kind":"batch","queries":[{"kind":"reference","member":1}]}),
            json!({"kind":"reference","member":1,"detail":{"kind":"faces"}}),
            json!({"kind":"compare","objects":[{"id":"a","part":"body","to":{"origin":[1,2,3]}}]}),
            json!({"kind":"reach","objects":[],"moving":["body"],"trajectory":{"type":"poses","poses":[{"origin":[0,0,0]}]}}),
            json!({"kind":"path","name":"route","min_radius":5}),
            json!({"kind":"export","format":"stl"}),
            json!({"kind":"export","compare":{},"material":true,"interfaces":[{"id":"seat","part":"p","face":{"type":"plane","normal":"z"},"tolerance":0.01}]}),
            json!({"kind":"export","format":"stp","compare":{"part":"body"}}),
            json!("edges"),
            json!({"kind":"assembly"}),
            json!({"kind":"scene"}),
            json!({"kind":"fit","gap":0.25}),
            json!({"kind":"interfaces","definition":"body"}),
            json!({"kind":"interfaces","definition":"panel","type":"cylinder","axis":[0,0,1],"radius":3,"mode":"compact","limit":2}),
            json!({"kind":"sketch","name":"s","instance":"installed"}),
            json!({"kind":"datums"}),
            json!({"kind":"datums","name":"seat","instance":"a"}),
            json!({"kind":"dependencies","name":"s","direction":"downstream","offset":2}),
            json!({"kind":"motion","steps":2,"duration":1,"drives":[{"joint":"j","coordinate":"travel","from":0,"rate":2}]}),
            json!("faces"),
            json!("section"),
            json!("structure"),
            json!({"kind":"structure","mode":"full"}),
            json!({"kind":"relations","type":"hole_system","id":"hole_system/1","detail":true,"unique":true}),
            json!({"kind":"thickness","face":4,"point":[1,2,3]}),
            json!({"kind":"thickness","samples":256}),
            json!({"kind":"lighten"}),
            json!("features"),
            json!({"kind":"features","type":"hole","detail":true,"unique":true,"limit":1}),
            json!({"kind":"features","type":"slot","subtype":"obround"}),
            json!({"kind":"adjacency","face":3}),
            json!({"kind":"section","axis":"y","offset":0.3}),
            json!({"kind":"distance","a":"a","b":"b"}),
            json!({"kind":"interference","a":"a","b":"b"}),
            json!({"kind":"acceptance","checks":[{"id":"seat","type":"contact","a":"a","b":"b"},{"id":"gap","type":"clearance","a":"c","b":"a","minimum":1.0}]}),
            json!({"kind":"study","cases":[{"id":"pose","set":{"h":6}}],"interference":true}),
            json!({"kind":"trial","candidates":[{"id":"wide","set":{"w":15.0}}],"checks":[{"id":"seat","type":"contact","a":"a","b":"b"}]}),
            json!({"kind":"sketch","name":"s"}),
        ] {
            let query = Query::parse(q).unwrap();
            let encoded = serde_json::to_value(&query).unwrap();
            let spec = query.spec();
            assert_eq!(encoded["kind"], spec.kind);
            assert_eq!(Query::lookup(spec.kind).unwrap().scope, spec.scope);
            seen.insert(spec.kind);
            let decoded = Query::parse(encoded.clone()).unwrap();
            assert_eq!(serde_json::to_value(decoded).unwrap(), encoded);
        }
        assert_eq!(
            seen.len(),
            Query::CATALOG.len(),
            "missing or duplicate query fixture"
        );
        for q in [
            json!({"kind":"motion","steps":2,"duration":1,"drives":[{"joint":"j","coordinate":"travel","from":0,"to":1,"rate":null}]}),
            json!({"kind":"export","format":"png"}),
            json!({"kind":"export","material":"true"}),
            json!({"kind":"export","interfaces":[{"id":"a","part":"p","face":{"id":2},"tolerance":0.01}]}),
            json!({"kind":"export","compare":{"file":"x"}}),
            json!({"kind":"path","name":"route","samples":null}),
            json!({"kind":"path","name":"route","file":"x"}),
            json!({"kind":"reach","objects":[],"moving":[],"trajectory":{"type":"poses","poses":[],"steps":2}}),
            json!({"kind":"motion","steps":2,"duration":1,"drives":[{"joint":"j","coordinate":"travel","from":0,"to":1,"speed":1}]}),
            json!({"kind":"structure","mode":"fast"}),
            json!({"kind":"structure","detail":true}),
            json!({"kind":"relations","limit":129}),
            json!({"kind":"relations","type":"hole"}),
            json!({"kind":"relations","id":""}),
            json!({"kind":"thickness","point":[0,0,1]}),
            json!({"kind":"thickness","face":1,"point":[0,0,1],"samples":1}),
            json!({"kind":"thickness","samples":257}),
            json!({"kind":"thickness","face":0}),
            json!({"kind":"scene","unique":true}),
            json!({"kind":"fit","gap":-1}),
            json!({"kind":"fit","gap":1e10}),
            json!({"kind":"fit","gap":0,"limit":1}),
            json!({"kind":"datums","limit":0}),
            json!({"kind":"dependencies","name":"n","direction":"none"}),
            json!({"kind":"datums","part":"p"}),
            json!({"kind":"edges","length":3}),
            json!({"kind":"features","limit":129}),
            json!({"kind":"features","type":"mounts"}),
            json!({"kind":"features","type":"slot","subtype":"shoulder"}),
            json!({"kind":"features","subtype":"rectangular"}),
            json!({"kind":"features","detail":null}),
            json!({"kind":"features","face":1}),
            json!({"kind":"adjacency","limit":0}),
            json!({"kind":"adjacency","face":0}),
            json!({"kind":"adjacency","offset":-2}),
            json!({"kind":"adjacency","edges":true}),
            json!({"kind":"section","axis":"w"}),
            json!({"kind":"sketch","name":"s","coed":""}),
            json!({"kind":"sketch","name":"s","code":"", "instance":"i"}),
            json!({"kind":"interfaces","definition":"panel","mode":"unknown"}),
            json!({"kind":"interfaces","definition":"panel","limit":0}),
            json!({"kind":"distance","a":"a"}),
            json!({"kind":"interference","a":2,"b":"b"}),
        ] {
            assert!(Query::parse(q).is_err());
        }
    }
}
