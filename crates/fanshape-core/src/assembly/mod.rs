//! A definition lives in its local coordinate system. Only the solved poses
//! cross into the geometry layer. Replaying the same source uses the same seeds.
mod joint;
mod motion;
mod solver;
use crate::datum::{Reader, vector};
use fanshape_kernel::{
    Point3, Vector3,
    geometry::{Frame, unit},
};
use fanshape_lang::{Call, Design, Error, Result, Value, invalid};
use joint::Joint;
use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};
use std::collections::BTreeMap;

const ZERO: Point3 = [0.; 3];
const Z: Vector3 = [0., 0., 1.];

#[derive(Debug, Serialize, Deserialize)]
pub struct Summary {
    pub definitions: Vec<String>,
    pub instances: usize,
    pub changed_instances: Vec<String>,
    pub dof: usize,
    pub drift_dof: usize,
    pub redundant: Vec<String>,
}
#[derive(Serialize)]
pub(super) struct Instance {
    pub definition: String,
    pub pose: Frame,
    pub grounded: bool,
    pub color_rgb: [u8; 3],
}
#[derive(Serialize)]
struct Component {
    #[serde(skip)]
    bodies: Vec<usize>,
    members: Vec<String>,
    dof: usize,
    drift_dof: usize,
    iterations: usize,
}
#[derive(Serialize)]
struct Evidence {
    kind: String,
    line: usize,
    a: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    b: Option<String>,
    rank_gain: usize,
    equations: usize,
    residual_mm: f64,
    residual_rad: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    joint: Option<Json>,
}
pub(super) struct Assembly {
    pub instances: BTreeMap<String, Instance>,
    components: Vec<Component>,
    mates: BTreeMap<String, Evidence>,
    constraints: Vec<Mate>,
}

#[derive(Clone, Copy)]
enum Position {
    Point,
    Axis(Vector3),
    Offset(Vector3, f64),
    Distance(f64),
}
#[derive(Clone, Copy)]
struct Angle {
    da: Vector3,
    db: Vector3,
    radians: f64,
}
#[derive(Clone)]
struct Mate {
    name: String,
    line: usize,
    kind: String,
    a: usize,
    b: usize,
    pa: Point3,
    pb: Point3,
    position: Option<Position>,
    angle: Option<Angle>,
    joint: Option<Joint>,
    lock: Option<(Frame, Frame)>,
}
fn point(c: &Call, key: &str) -> Result<Point3> {
    let p = vector(c, key, ZERO)?;
    if p.iter().any(|x| x.abs() > 1e9) {
        return Err(invalid(format!("{key} outside ±1e9 mm")));
    }
    Ok(p)
}
fn direction(c: &Call, key: &str) -> Result<Vector3> {
    let d = crate::datum::direction(c, key, Z)?;
    unit(d).ok_or_else(|| invalid(format!("{key} must be a nonzero direction")))
}
fn placement(c: &Call, frames: &Reader) -> Result<Frame> {
    if c.args.contains_key("frame") {
        if ["at", "axis", "angle"]
            .iter()
            .any(|k| c.args.contains_key(*k))
        {
            return Err(invalid("use frame or at/axis/angle, not both"));
        }
        return frames.read(c)?.ok_or_else(|| invalid("expected datum"));
    }
    Frame::axis_angle(
        point(c, "at")?,
        direction(c, "axis")?,
        c.default_num("angle", 0.)?.to_radians(),
    )
    .ok_or_else(|| invalid("invalid rigid pose"))
}
impl Mate {
    fn parse(name: &str, c: &Call, frames: &Reader, ids: &BTreeMap<&str, usize>) -> Result<Self> {
        let a = ids[c.arg("a")?.symbol()?];
        let b = if c.name == "ground" {
            a
        } else {
            ids[c.arg("b")?.symbol()?]
        };
        let paired = if c.name.starts_with("mate_") && c.args.contains_key("fa") {
            Some((
                frames.required(c.arg("fa")?.call()?)?,
                frames.required(c.arg("fb")?.call()?)?,
            ))
        } else {
            None
        };
        let da = paired.map_or(direction(c, "da")?, |(a, _)| a.normal());
        let db = paired.map_or(direction(c, "db")?, |(_, b)| b.normal());
        let flip = c.symbol("flip", "false")? == "true";
        let joint = Joint::parse(c, frames)?;
        let position = match c.name.as_str() {
            "mate_point" | "mate_frame" => Some(Position::Point),
            "mate_distance" => match c.num("value")? {
                0. => Some(Position::Point),
                d if (0.0..=1e9).contains(&d) => Some(Position::Distance(d)),
                _ => return Err(invalid("distance outside 0..1e9 mm")),
            },
            "mate_plane" => Some(Position::Offset(da, c.default_num("offset", 0.)?)),
            "mate_axis" => Some(Position::Axis(da)),
            "mate_offset" => Some(Position::Offset(da, c.num("value")?)),
            _ => None,
        };
        if matches!(position,Some(Position::Offset(_,d)) if d.abs()>1e9) {
            return Err(invalid("offset outside ±1e9 mm"));
        }
        let angle = if c.args.contains_key("db")
            || (paired.is_some()
                && !matches!(
                    c.name.as_str(),
                    "mate_point" | "mate_distance" | "mate_offset"
                )) {
            let degrees = if c.name == "mate_angle" {
                c.num("value")?
            } else if (c.name == "mate_plane") != flip {
                180.
            } else {
                0.
            };
            if !(0.0..=180.).contains(&degrees) {
                return Err(invalid("mate_angle requires 0..180 degrees"));
            }
            Some(Angle {
                da,
                db,
                radians: degrees.to_radians(),
            })
        } else {
            None
        };
        Ok(Self {
            name: name.into(),
            kind: c.name.clone(),
            line: c.line,
            a,
            b,
            pa: paired.map_or(
                joint.as_ref().map_or(point(c, "pa")?, |j| j.fa.origin()),
                |(a, _)| a.origin(),
            ),
            pb: paired.map_or(
                joint.as_ref().map_or(point(c, "pb")?, |j| j.fb.origin()),
                |(_, b)| b.origin(),
            ),
            lock: paired.filter(|_| c.name == "mate_frame"),
            position: joint.as_ref().map(Joint::position).or(position),
            angle: joint.as_ref().and_then(Joint::alignment).or(angle),
            joint,
        })
    }
    fn ground(&self) -> bool {
        self.a == self.b
    }
    fn failure(&self, code: &str, reason: &str, related: impl Iterator<Item = String>) -> Error {
        let mut e = Error::new(code, reason).at(self.line, &self.name);
        e.assembly = Some(Box::new(fanshape_lang::MateDiagnostic {
            object_path: format!("assembly/mates/{}", self.name),
            mates: std::iter::once(self.name.clone())
                .chain(related)
                .take(8)
                .collect(),
        }));
        e
    }
}
impl Assembly {
    pub fn solve(d: &Design, frames: &Reader) -> Result<Option<Self>> {
        if d.instances.is_empty() {
            return Ok(None);
        }
        if d.instances.len() > 128 || d.mates.len() > 256 {
            return Err(Error::new(
                "E_BUDGET",
                "assembly allows 128 instances and 256 mates",
            ));
        }
        let names: Vec<_> = d.instances.keys().cloned().collect();
        let ids = names
            .iter()
            .enumerate()
            .map(|(i, n)| (n.as_str(), i))
            .collect();
        let mut poses = vec![];
        for (name, value) in &d.instances {
            let c = value.call()?;
            poses.push(placement(c, frames).map_err(|e| e.at(c.line, name))?);
        }
        let mut mates = vec![];
        let mut grounded = vec![false; names.len()];
        for (name, v) in &d.mates {
            let c = v.call()?;
            let m = Mate::parse(name, c, frames, &ids).map_err(|e| e.at(c.line, name))?;
            if m.ground() {
                grounded[m.a] = true;
            }
            mates.push(m);
        }
        let groups = Self::groups(&mates, names.len());
        let (components, evidence) = Self::resolve(&groups, &mates, &grounded, &names, &mut poses)?;
        let mut instances = BTreeMap::new();
        for (i, name) in names.into_iter().enumerate() {
            let definition = d.instances[&name].call()?.arg("part")?.symbol()?.into();
            instances.insert(
                name,
                Instance {
                    definition,
                    pose: poses[i],
                    grounded: grounded[i],
                    color_rgb: fanshape_render::color(i),
                },
            );
        }
        Ok(Some(Self {
            instances,
            components,
            mates: evidence,
            constraints: mates,
        }))
    }
    fn groups(mates: &[Mate], count: usize) -> Vec<Vec<usize>> {
        let mut groups = vec![];
        let mut visited = vec![false; count];
        for root in 0..count {
            if visited[root] {
                continue;
            }
            let mut group = vec![root];
            visited[root] = true;
            let mut i = 0;
            while i < group.len() {
                let a = group[i];
                for m in mates {
                    let b = if m.a == a {
                        m.b
                    } else if m.b == a {
                        m.a
                    } else {
                        continue;
                    };
                    if !visited[b] {
                        group.push(b);
                        visited[b] = true;
                    }
                }
                i += 1;
            }
            groups.push(group);
        }
        groups
    }
    fn resolve(
        groups: &[Vec<usize>],
        mates: &[Mate],
        grounded: &[bool],
        names: &[String],
        poses: &mut [Frame],
    ) -> Result<(Vec<Component>, BTreeMap<String, Evidence>)> {
        let mut evidence = BTreeMap::new();
        let mut components = vec![];
        for group in groups {
            let edges = mates
                .iter()
                .filter(|m| group.contains(&m.a))
                .collect::<Vec<_>>();
            joint::seed(group, &edges, grounded, poses)?;
            components.push(solver::solve(
                group,
                &edges,
                grounded,
                names,
                poses,
                &mut evidence,
            )?);
        }
        Ok((components, evidence))
    }
    pub fn summary(&self, definitions: Vec<String>, changed_instances: Vec<String>) -> Summary {
        Summary {
            definitions,
            instances: self.instances.len(),
            changed_instances,
            dof: self.components.iter().map(|c| c.dof).sum(),
            drift_dof: self.components.iter().map(|c| c.drift_dof).sum(),
            redundant: self
                .mates
                .iter()
                .filter(|(_, m)| m.rank_gain == 0)
                .map(|(n, _)| n.clone())
                .collect(),
        }
    }
    /// Source-named constraints, not inferred contact or mechanical intent.
    pub fn relationships(&self, part: Option<&str>) -> Json {
        json!(self.mates.iter().filter(|(_, m)| {
            part.is_none_or(|p| p == m.a || m.b.as_deref() == Some(p))
        }).map(|(name, m)| {
            let mut endpoints = vec![m.a.as_str()];
            if let Some(b) = &m.b {
                endpoints.push(b);
            }
            json!({
                "id": name, "source": "assembly", "kind": m.kind,
                "endpoints": endpoints, "evidence": m,
                "scope": "current_revision",
                "limitations": ["constraint satisfaction does not certify physical contact or clearance"]
            })
        }).collect::<Vec<_>>())
    }

    pub fn inspect(&self, part: Option<&str>) -> Json {
        let instances = self
            .instances
            .iter()
            .filter(|(n, _)| part.is_none_or(|p| p == *n))
            .collect::<BTreeMap<_, _>>();
        let components = self
            .components
            .iter()
            .filter(|c| part.is_none_or(|p| c.members.iter().any(|s| s == p)))
            .collect::<Vec<_>>();
        let mates = self
            .mates
            .iter()
            .filter(|(_, m)| part.is_none_or(|p| p == m.a || m.b.as_deref() == Some(p)))
            .collect::<BTreeMap<_, _>>();
        let dof: usize = components.iter().map(|c| c.dof).sum();
        let drift: usize = components.iter().map(|c| c.drift_dof).sum();
        let redundant = mates
            .iter()
            .filter(|(_, m)| m.rank_gain == 0)
            .map(|(n, _)| n)
            .collect::<Vec<_>>();
        json!({"instances":instances,"mates":mates,"components":components,"dof":dof,"drift_dof":drift,"redundant":redundant})
    }
}
