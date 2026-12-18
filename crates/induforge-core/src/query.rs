//! Read-only queries shared by model revisions and external solids.
use induforge_kernel::{Face, Kernel, SurfaceKind, TOL, Vector3};
use induforge_lang::{Error, Result, invalid};
use serde::Deserialize;
use serde_json::{Value as Json, json};

#[derive(Deserialize)]
#[serde(untagged)]
enum Direction {
    Named(String),
    Vector(Vector3),
}
impl Direction {
    fn unit(self) -> Result<Vector3> {
        match self {
            Self::Named(s) => induforge_inspect::axis(&s).map_err(invalid),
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
#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct FaceQuery {
    #[serde(rename = "type")]
    surface: Option<SurfaceKind>,
    radius: Option<f64>,
    area: Option<f64>,
    wires: Option<u32>,
    x: Option<f64>,
    y: Option<f64>,
    z: Option<f64>,
    normal: Option<Direction>,
    axis: Option<Direction>,
    unique: bool,
}
impl FaceQuery {
    fn select(self, mut faces: Vec<Face>) -> Result<Json> {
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
        Ok(json!({"faces":faces,"count":faces.len()}))
    }
}

/// Distances alone cannot distinguish touching from penetration or containment.
/// Use the bounds only to exclude unambiguously separated solids.
pub(super) fn interference<K: Kernel>(
    k: &K,
    a: &crate::ValidatedSolid<K::Shape>,
    b: &crate::ValidatedSolid<K::Shape>,
    q: &Json,
) -> Result<Json> {
    let (aa, bb) = (a.summary(), b.summary());
    let apart = (0..3).any(|i| {
        aa.bbox[0][i] > bb.bbox[1][i] + TOL.length || bb.bbox[0][i] > aa.bbox[1][i] + TOL.length
    });
    let distance = k.distance(a.shape(), b.shape()).map_err(invalid)?;
    let (volume, error) = if apart {
        (0., 0.)
    } else {
        k.overlap(a.shape(), b.shape())
            .map_err(|s| crate::build::classified("E_BOOLEAN_FAILED", s))?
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
        json!({"a":q["a"],"b":q["b"],"state":state,"distance":distance,"common_volume":volume,"volume_error":error,"length_tolerance":TOL.length}),
    )
}

pub(super) fn shape<K: Kernel>(k: &K, s: &K::Shape, q: &Json) -> Result<Json> {
    match q["kind"].as_str().or_else(|| q.as_str()) {
        Some("faces") => {
            let mut filters = q.as_object().cloned().unwrap_or_default();
            filters.remove("kind");
            let query: FaceQuery = serde_json::from_value(Json::Object(filters))
                .map_err(|e| invalid(e.to_string()))?;
            query.select(k.faces(s).map_err(invalid)?)
        }
        Some("edges") => Ok(
            json!({"edges":k.edges(s).map_err(invalid)?,"history":k.history(s).map_err(invalid)?}),
        ),
        Some("section") => {
            let axis_name = match q.get("axis") {
                Some(v) => v
                    .as_str()
                    .ok_or_else(|| invalid("axis must be x, y or z"))?,
                None => "z",
            };
            let axis = induforge_inspect::axis(axis_name).map_err(invalid)?;
            let offset = match q.get("offset") {
                Some(v) => v
                    .as_f64()
                    .ok_or_else(|| invalid("offset must be numeric"))?,
                None => 0.,
            };
            let (edges, length) = k
                .section(s, axis.map(|x| x * offset), axis)
                .map_err(invalid)?;
            Ok(json!({"edges":edges,"length":length}))
        }
        _ => Err(invalid(
            "expected faces, edges or section; distance and interference require active parts",
        )),
    }
}
