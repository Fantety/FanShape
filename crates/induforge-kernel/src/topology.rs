//! One solid's indexed B-Rep. IDs start at one; edge uses preserve wire direction.
use crate::{EdgeId, Face, Point3, Vector3};
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Joint {
    Unknown,
    Convex,
    Concave,
    Tangent,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum CurveKind {
    Other,
    Line,
    Circle,
    Ellipse,
    Spline,
    Degenerate,
}
/// Increasing eccentric anomaly about `axis`; the signed wire use determines
/// traversal. The minor direction is `axis` cross `major_direction`.
#[derive(Debug, Clone, Copy, Serialize, serde::Deserialize)]
pub struct EllipticEdge {
    pub major_radius: f64,
    pub minor_radius: f64,
    pub major_direction: Vector3,
    pub start_param_deg: f64,
    pub sweep_param_deg: f64,
}
#[derive(Debug, Serialize)]
pub struct TopologyEdge {
    pub id: EdgeId,
    pub kind: CurveKind,
    pub length: f64,
    pub start: Point3,
    pub end: Point3,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub center: Option<Point3>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub axis: Option<Vector3>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub radius: Option<f64>,
    #[serde(flatten)]
    pub ellipse: Option<EllipticEdge>,
    pub seam: bool,
    pub degenerate: bool,
    pub relation: Joint,
    pub faces: Vec<u32>,
}
#[derive(Debug, Serialize)]
pub struct Boundary {
    pub outer: bool,
    /// A negative sign traverses the edge from end to start.
    pub edges: Vec<i32>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    Inner,
    Outer,
}
#[derive(Debug, Serialize)]
pub struct TopologyFace {
    #[serde(flatten)]
    pub face: Face,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub axis_point: Option<Point3>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub side: Option<Side>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub axial_range: Option<[f64; 2]>,
    pub loops: Vec<Boundary>,
}
impl TopologyFace {
    pub fn edge_ids(&self) -> impl Iterator<Item = u32> + '_ {
        self.loops
            .iter()
            .flat_map(|w| w.edges.iter().map(|id| id.unsigned_abs()))
    }
}
#[derive(Debug)]
pub struct Topology {
    pub faces: Vec<TopologyFace>,
    pub edges: Vec<TopologyEdge>,
}
impl Topology {
    pub fn edge(&self, id: u32) -> &TopologyEdge {
        &self.edges[id as usize - 1]
    }
    pub fn face(&self, id: u32) -> &TopologyFace {
        &self.faces[id as usize - 1]
    }
}
