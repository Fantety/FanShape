//! A definition lives in its local coordinate system. Only the solved poses
//! cross into the geometry layer. Replaying the same source uses the same seeds.
mod joint;
mod measurement;
mod motion;
mod solver;
mod sparse;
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
#[derive(Clone, Serialize)]
struct Component {
    #[serde(skip)]
    bodies: Vec<usize>,
    members: Vec<String>,
    dof: usize,
    drift_dof: usize,
    iterations: usize,
}
#[derive(Clone, Serialize)]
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
    pub arrays: BTreeMap<String, Vec<String>>,
    components: Vec<Component>,
    mates: BTreeMap<String, Evidence>,
    constraints: Vec<Mate>,
    seeds: Vec<Frame>,
    pub reused_components: usize,
}

#[derive(Clone, Copy, PartialEq)]
enum Position {
    Point,
    Axis(Vector3),
    Offset(Vector3, f64),
    Distance(f64),
}
#[derive(Clone, Copy, PartialEq)]
struct Angle {
    da: Vector3,
    db: Vector3,
    radians: f64,
}
#[derive(Clone, PartialEq)]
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
    pub fn solve(d: &Design, frames: &Reader, previous: Option<&Self>) -> Result<Option<Self>> {
        if d.instances.is_empty() {
            return Ok(None);
        }
        let names: Vec<_> = d.instances.keys().cloned().collect();
        let ids = names
            .iter()
            .enumerate()
            .map(|(i, n)| (n.as_str(), i))
            .collect();
        let mut arrays: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let mut grounded = Vec::with_capacity(names.len());
        let mut poses = vec![];
        for (name, value) in &d.instances {
            let c = value.call()?;
            let mut pose = placement(c, frames).map_err(|e| e.at(c.line, name))?;
            if let Some(root) = c.args.get("array") {
                arrays
                    .entry(root.symbol()?.into())
                    .or_default()
                    .push(name.clone());
                let p = pose.transform(point(c, "offset")?);
                if p.iter().any(|x| !x.is_finite() || x.abs() > 1e9) {
                    return Err(invalid("array origin outside ±1e9 mm").at(c.line, name));
                }
                pose = Frame::new(p, pose.u(), pose.v())
                    .ok_or_else(|| invalid("invalid array frame"))?;
            }
            grounded.push(c.symbol("fixed", "false")? == "true");
            poses.push(pose);
        }
        let mut mates = vec![];

        for (name, v) in &d.mates {
            let c = v.call()?;
            let m = Mate::parse(name, c, frames, &ids).map_err(|e| e.at(c.line, name))?;
            if m.ground() {
                grounded[m.a] = true;
            }
            mates.push(m);
        }
        let groups = Self::groups(&mates, names.len());
        let seeds = poses.clone();
        // Reuse only complete components. Matching the ordered body table keeps
        // endpoint IDs comparable; rebuilding is always safe after a rename.
        let previous = previous.filter(|old| old.instances.keys().eq(names.iter()));
        let (components, evidence, reused_components) =
            Self::resolve(&groups, &mates, &grounded, &names, &mut poses, previous)?;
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
            arrays,
            components,
            mates: evidence,
            constraints: mates,
            seeds,
            reused_components,
        }))
    }
    fn groups(mates: &[Mate], count: usize) -> Vec<Vec<usize>> {
        let mut adjacency = vec![vec![]; count];
        for m in mates {
            if !m.ground() {
                adjacency[m.a].push(m.b);
                adjacency[m.b].push(m.a);
            }
        }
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
                for &b in &adjacency[group[i]] {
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
        previous: Option<&Self>,
    ) -> Result<(Vec<Component>, BTreeMap<String, Evidence>, usize)> {
        let mut reused = 0;
        let mut evidence = BTreeMap::new();
        let mut components = Vec::with_capacity(groups.len());
        let mut index = vec![(usize::MAX, 0); names.len()];
        for (i, g) in groups.iter().enumerate() {
            for (j, &id) in g.iter().enumerate() {
                index[id] = (i, j);
            }
        }
        // Compare ordered equations as well as seeds and fixed flags. A removed
        // equation or a split/merged component must invalidate the whole solve.
        let project = |constraints: &[Mate]| {
            let mut edges = vec![Vec::new(); groups.len()];
            for m in constraints {
                let (i, a) = index[m.a];
                if i != usize::MAX {
                    edges[i].push(Mate {
                        a,
                        b: index[m.b].1,
                        ..m.clone()
                    });
                }
            }
            edges
        };
        let edges = project(mates);
        let prior = previous.map(|old| (old, project(&old.constraints)));
        for (i, (group, edges)) in groups.iter().zip(edges).enumerate() {
            if edges.is_empty() {
                let id = group[0];
                let drift = if grounded[id] { 0 } else { 6 };
                components.push(Component {
                    bodies: group.clone(),
                    members: vec![names[id].clone()],
                    dof: drift,
                    drift_dof: drift,
                    iterations: 0,
                });
                continue;
            }
            if let Some((old, prior_edges)) = &prior
                && let Some(component) = old.components.get(i)
                && component.bodies == *group
                && edges == prior_edges[i]
                && group.iter().all(|&id| {
                    old.seeds[id] == poses[id] && old.instances[&names[id]].grounded == grounded[id]
                })
            {
                for &id in group {
                    poses[id] = old.instances[&names[id]].pose;
                }
                for m in edges {
                    evidence.insert(m.name.clone(), old.mates[&m.name].clone());
                }
                components.push(component.clone());
                reused += 1;
                continue;
            }
            let local_names = group
                .iter()
                .map(|&id| names[id].clone())
                .collect::<Vec<_>>();
            let fixed = group.iter().map(|&id| grounded[id]).collect::<Vec<_>>();
            let mut local = group.iter().map(|&id| poses[id]).collect::<Vec<_>>();
            let ids = (0..group.len()).collect::<Vec<_>>();
            let edges = edges.iter().collect::<Vec<_>>();
            joint::seed(&ids, &edges, &fixed, &mut local)?;
            let mut component = solver::solve(
                &ids,
                &edges,
                &fixed,
                &local_names,
                &mut local,
                &mut evidence,
            )?;
            for (&id, p) in group.iter().zip(local) {
                poses[id] = p;
            }
            component.bodies = group.clone();
            components.push(component);
        }
        Ok((components, evidence, reused))
    }
    pub(crate) fn coverage(&self) -> Json {
        let grounded = self.instances.values().filter(|i| i.grounded).count();
        let isolated = self
            .components
            .iter()
            .filter(|c| c.members.len() == 1 && self.instances[&c.members[0]].grounded)
            .count();
        json!({"scope":"all_top_level_instances", "instances": self.instances.len(),
            "grounded_instances":grounded,"independently_grounded_instances":isolated,
            "joint_count":self.constraints.iter().filter(|c|c.joint.is_some()).count(),
            "constraint_components":self.components.len(),
            "largest_linked_component":self.components.iter().map(|c|c.members.len()).max().unwrap_or(0)})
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
        self.inspect_subset(|n| part.is_none_or(|p| p == n))
    }
    pub fn inspect_subset(&self, selected: impl Fn(&str) -> bool) -> Json {
        let instances = self
            .instances
            .iter()
            .filter(|(n, _)| selected(n))
            .collect::<BTreeMap<_, _>>();
        let components = self
            .components
            .iter()
            .filter(|c| c.members.iter().any(|s| selected(s)))
            .collect::<Vec<_>>();
        let mates = self
            .mates
            .iter()
            .filter(|(_, m)| selected(&m.a) || m.b.as_deref().is_some_and(&selected))
            .collect::<BTreeMap<_, _>>();
        let dof: usize = components.iter().map(|c| c.dof).sum();
        let drift: usize = components.iter().map(|c| c.drift_dof).sum();
        let redundant = mates
            .iter()
            .filter(|(_, m)| m.rank_gain == 0)
            .map(|(n, _)| n)
            .collect::<Vec<_>>();
        json!({"coverage":self.coverage(),"instances":instances,"mates":mates,"components":components,"dof":dof,"drift_dof":drift,"redundant":redundant})
    }
}
