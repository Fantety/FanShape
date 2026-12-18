//! Read-only queries shared by model revisions and external solids.
use crate::diagnostic::{classified, query_error};
use induforge_kernel::{Edge, Face, Kernel, SurfaceKind, TOL, TopologyHistory, Vector3};
use induforge_lang::{Error, Result, invalid};
use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};
use std::path::PathBuf;

/// The same schema is used for direct calls, active models and external files.
/// Empty struct variants (rather than unit variants) reject stray fields too.
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum Query {
    Faces(FaceQuery),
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
        code: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        file: Option<PathBuf>,
    },
}
impl Query {
    pub fn parse(value: Json) -> Result<Self> {
        // Keep the original shorthand for parameterless geometry queries.
        let value = match value {
            Json::String(kind) => json!({"kind":kind}),
            Json::Object(ref obj) if obj.values().any(Json::is_null) => {
                return Err(invalid("omit unused query fields instead of null"));
            }
            other => other,
        };
        serde_json::from_value(value).map_err(|e| invalid(e.to_string()))
    }
    pub(crate) fn is_shape(&self) -> bool {
        matches!(self, Self::Faces(_) | Self::Edges {} | Self::Section { .. })
    }
}
#[derive(Debug, Default, Serialize, Deserialize)]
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

#[derive(Debug, Serialize, Deserialize)]
#[serde(untagged)]
enum Direction {
    Named(Axis),
    Vector(Vector3),
}
impl Direction {
    fn unit(self) -> Result<Vector3> {
        match self {
            Self::Named(axis) => Ok(axis.unit()),
            Self::Vector(v) => {
                let norm = v[0].hypot(v[1]).hypot(v[2]);
                if !norm.is_finite() || norm < TOL.fuzzy {
                    return Err(invalid("expected a nonzero direction"));
                }
                Ok(v.map(|n| n / norm))
            }
        }
    }
}
#[derive(Debug, Default, Serialize, Deserialize)]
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
    Faces {
        faces: Vec<Face>,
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
    fn select(self, mut faces: Vec<Face>) -> Result<ShapeReport> {
        if self.axis.is_some() && self.normal.is_some() {
            return Err(invalid("use axis or normal"));
        }
        if self.radius.is_some_and(|r| r <= 0.) || self.area.is_some_and(|a| a <= 0.) {
            return Err(invalid("face radius and area must be positive"));
        }
        let normal = self.normal.map(Direction::unit).transpose()?;
        let axis = self.axis.map(Direction::unit).transpose()?;
        let near = |v: f64, target: f64| (v - target).abs() <= TOL.position(target);
        faces.retain(|f| {
            let dot = |d: Vector3| d[0] * f.axis[0] + d[1] * f.axis[1] + d[2] * f.axis[2];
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
                    f.kind == SurfaceKind::Plane && dot(n) > 0. && TOL.parallel(dot(n))
                })
                && axis.is_none_or(|d| TOL.parallel(dot(d)))
        });
        if self.unique && faces.len() != 1 {
            return Err(Error::new(
                "E_SELECTION",
                format!("expected one face, matched {}", faces.len()),
            ));
        }
        Ok(ShapeReport::Faces {
            count: faces.len(),
            faces,
        })
    }
}

/// Distances alone cannot distinguish touching from penetration or containment.
/// Use the bounds only to exclude unambiguously separated solids.
pub(super) fn interference<K: Kernel>(
    k: &K,
    a: &crate::ValidatedSolid<K::Shape>,
    b: &crate::ValidatedSolid<K::Shape>,
    names: (&str, &str),
) -> Result<Json> {
    let (aa, bb) = (a.summary(), b.summary());
    let apart = (0..3).any(|i| {
        aa.bbox[0][i] > bb.bbox[1][i] + TOL.length || bb.bbox[0][i] > aa.bbox[1][i] + TOL.length
    });
    let distance = k.distance(a.shape(), b.shape()).map_err(query_error)?;
    let (volume, error) = if apart {
        (0., 0.)
    } else {
        k.overlap(a.shape(), b.shape())
            .map_err(|s| classified("E_BOOLEAN_FAILED", s))?
    };
    let limit = aa.volume.min(bb.volume);
    if volume > limit + TOL.volume + TOL.relative * limit || distance < 0. {
        return Err(Error::new(
            "E_MEASUREMENT",
            "inconsistent distance or common volume",
        ));
    }
    let state = if volume > TOL.volume + error && distance <= TOL.length {
        "penetrating"
    } else if volume == 0. && distance > TOL.length {
        "separated"
    } else if volume == 0. && distance == 0. && !apart {
        "contact"
    } else {
        "uncertain"
    };
    Ok(
        json!({"a":names.0,"b":names.1,"state":state,"distance":distance,"common_volume":volume,"volume_error":error,"length_tolerance":TOL.length}),
    )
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
        for q in [
            json!("edges"),
            json!("faces"),
            json!("section"),
            json!({"kind":"section","axis":"y","offset":0.3}),
            json!({"kind":"distance","a":"a","b":"b"}),
            json!({"kind":"interference","a":"a","b":"b"}),
            json!({"kind":"sketch","name":"s"}),
        ] {
            let query = Query::parse(q).unwrap();
            let encoded = serde_json::to_value(&query).unwrap();
            let decoded = Query::parse(encoded.clone()).unwrap();
            assert_eq!(serde_json::to_value(decoded).unwrap(), encoded);
        }
        for q in [
            json!({"kind":"edges","length":3}),
            json!({"kind":"section","axis":"w"}),
            json!({"kind":"sketch","name":"s","coed":""}),
            json!({"kind":"distance","a":"a"}),
            json!({"kind":"interference","a":2,"b":"b"}),
        ] {
            assert!(Query::parse(q).is_err());
        }
    }
}
