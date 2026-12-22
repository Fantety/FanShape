//! Datum expressions map a local frame to the coordinate space of their consumer.
//! Space metadata is advisory: it never changes the numeric transform.
mod binding;
pub(crate) use binding::Bindings;
mod inspect;
mod usage;
use fanshape_kernel::{Point3, geometry::Frame};
use fanshape_lang::{Call, Error, Result, Value, invalid};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};
pub(crate) use usage::audit;

fn error(msg: &str) -> Error {
    Error::new("E_DATUM", msg).with_suggestion("inspect kind=datums and topic=profiles; check the reported datum axes, inputs and composed origin")
}

pub(crate) fn vector(c: &Call, key: &str, default: Point3) -> Result<Point3> {
    let Some(v) = c.args.get(key) else {
        return Ok(default);
    };
    let [a, b, d] = v.list()? else {
        return Err(invalid(format!("{key} requires three coordinates")));
    };
    Ok([a.num()?, b.num()?, d.num()?])
}

#[derive(Clone, Debug, Default, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(tag = "space", content = "owner", rename_all = "snake_case")]
pub(crate) enum Space {
    #[default]
    ConsumerDefined,
    World,
    Part(String),
    Instance(String),
}
#[derive(Clone, Serialize)]
pub(crate) struct Resolved {
    pub frame: Frame,
    #[serde(flatten)]
    pub target: Space,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mapping_from: Option<Space>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub binding: Option<serde_json::Value>,
}
#[derive(Serialize)]
pub(crate) struct NamedDatum {
    #[serde(flatten)]
    pub resolved: Resolved,
    pub operation: String,
    pub source_line: usize,
    pub declaration_line: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub alias_of: Option<String>,
}
pub(crate) type Named = BTreeMap<String, NamedDatum>;

pub(crate) fn named(
    reader: &Reader,
    values: &BTreeMap<String, Value>,
    graph: &fanshape_lang::SourceGraph,
) -> Result<Named> {
    let aliases: BTreeMap<_, _> = graph
        .edges
        .iter()
        .filter(|e| e.kind == "alias_of")
        .map(|e| (&e.from, &e.to))
        .collect();
    values
        .iter()
        .map(|(name, value)| {
            let c = value.call()?;
            Ok((
                name.clone(),
                NamedDatum {
                    resolved: reader.get(c)?.clone(),
                    operation: c.name.clone(),
                    source_line: c.line,
                    declaration_line: graph.nodes.get(name).map_or(c.line, |n| n.line),
                    alias_of: aliases.get(name).map(|v| (*v).clone()),
                },
            ))
        })
        .collect()
}

// Postorder is shared by all consumers. Keys identify live calls only for this build.
#[derive(Default)]
pub(crate) struct Reader {
    done: HashMap<*const Call, Resolved>,
}
impl Reader {
    fn get(&self, c: &Call) -> Result<&Resolved> {
        self.done
            .get(&std::ptr::from_ref(c))
            .ok_or_else(|| Error::new("E_DEPENDENCY", "unresolved datum").at(c.line, &c.name))
    }
    pub fn required(&self, c: &Call) -> Result<Frame> {
        Ok(self.get(c)?.frame)
    }
    pub fn prepare(&mut self, c: &Call) -> Result<()> {
        self.insert(c, None)
    }
    fn insert(&mut self, c: &Call, binding: Option<(Frame, serde_json::Value)>) -> Result<()> {
        if self.done.len() >= 4096 {
            return Err(
                Error::new("E_BUDGET", "datum evaluation budget: 4096 distinct calls")
                    .at(c.line, &c.name)
                    .with_suggestion(
                        "reduce distinct datum expressions; no geometry has been committed",
                    ),
            );
        }
        let (frame, binding) = match binding {
            Some((frame, evidence)) => (checked(frame)?, Some(evidence)),
            None => (
                self.read(c)
                    .map_err(|e| e.at(c.line, &c.name))?
                    .ok_or_else(|| invalid("expected datum"))?,
                None,
            ),
        };
        let (target, mapping_from) = match c.name.as_str() {
            "datum_plane" | "datum_axis" => (Space::Part(c.references["part"].clone()), None),
            "datum_relative" => {
                let base = self.get(c.arg("base")?.call()?)?;
                (base.target.clone(), base.mapping_from.clone())
            }
            "datum_align" => (
                self.get(c.arg("target")?.call()?)?.target.clone(),
                Some(self.get(c.arg("local")?.call()?)?.target.clone()),
            ),
            _ => (
                match c.symbol("space", "consumer_defined")? {
                    "part" => Space::Part(c.arg("owner")?.symbol()?.into()),
                    "instance" => Space::Instance(c.arg("owner")?.symbol()?.into()),
                    "world" => Space::World,
                    _ => Space::ConsumerDefined,
                },
                None,
            ),
        };
        self.done.insert(
            std::ptr::from_ref(c),
            Resolved {
                frame,
                target,
                mapping_from,
                binding,
            },
        );
        Ok(())
    }
    pub fn read(&self, c: &Call) -> Result<Option<Frame>> {
        match c.name.as_str() {
            "datum_relative" => {
                let base = self.required(c.arg("base")?.call()?)?;
                let offset = vector(c, "offset", [0.; 3])?;
                checked_origin(offset)?;
                let axis = match c.args.get("axis") {
                    Some(Value::Symbol(s)) => match s.as_str() {
                        "x" => [1., 0., 0.],
                        "y" => [0., 1., 0.],
                        "z" => [0., 0., 1.],
                        _ => {
                            return Err(invalid(
                                "datum_relative axis must be x/y/z or a nonzero triple",
                            ));
                        }
                    },
                    _ => vector(c, "axis", [0., 0., 1.])?,
                };
                let local =
                    Frame::axis_angle(offset, axis, c.default_num("angle", 0.)?.to_radians())
                        .ok_or_else(|| error("datum_relative axis must be finite and nonzero"))?;
                checked(base.compose(local)).map(Some)
            }
            "datum_align" => {
                let local = self.required(c.arg("local")?.call()?)?;
                let target = self.required(c.arg("target")?.call()?)?;
                checked(target.compose(local.inverse())).map(Some)
            }
            _ => {
                let inline = ["origin", "u", "v"].iter().any(|k| c.args.contains_key(*k));
                if let Some(frame) = c.args.get("frame") {
                    if inline {
                        return Err(invalid("frame conflicts with origin/u/v"));
                    }
                    return self.required(frame.call()?).map(Some);
                }
                if !inline {
                    return Ok(None);
                }
                let origin = vector(c, "origin", [0.; 3])?;
                checked_origin(origin)?;
                let u = vector(c, "u", [1., 0., 0.])?;
                let v = vector(c, "v", [0., 1., 0.])?;
                Frame::new(origin, u, v)
                    .map(Some)
                    .ok_or_else(|| error("datum u and v must be nonzero and perpendicular"))
            }
        }
    }
}
fn checked_origin(origin: Point3) -> Result<()> {
    if origin.iter().any(|v| !v.is_finite() || v.abs() > 1e9) {
        return Err(error("frame origin must be finite and within ±1e9 mm"));
    }
    Ok(())
}
fn checked(frame: Frame) -> Result<Frame> {
    checked_origin(frame.origin())?;
    Frame::new(frame.origin(), frame.u(), frame.v())
        .ok_or_else(|| error("invalid composed datum basis"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn node_budget_counts_distinct_expressions_not_aliases() {
        fn named(values: &BTreeMap<String, Value>) -> Result<Named> {
            let mut r = Reader::default();
            for step in crate::build::dependencies::order(&BTreeMap::new(), values.values().rev())?
            {
                if let crate::build::dependencies::Step::Datum(c) = step {
                    r.prepare(c)?;
                }
            }
            super::named(&r, values, &Default::default())
        }
        let make = |i: usize| {
            Value::Call(Arc::new(Call {
                datum_depth: 1,
                name: "datum".into(),
                references: BTreeMap::new(),
                line: i + 1,
                input: None,
                args: BTreeMap::from([(
                    "origin".into(),
                    Value::List(Arc::new(vec![
                        Value::Num(i as f64),
                        Value::Num(0.),
                        Value::Num(0.),
                    ])),
                )]),
            }))
        };
        let shared = make(0);
        let aliases = (0..4200)
            .map(|i| (format!("d{i:04}"), shared.clone()))
            .collect();
        assert_eq!(named(&aliases).unwrap().len(), 4200);
        let mut values = (0..4096)
            .map(|i| (format!("d{i:04}"), make(i)))
            .collect::<BTreeMap<_, _>>();
        assert_eq!(named(&values).unwrap().len(), 4096);
        values.insert("extra".into(), make(4096));
        let err = named(&values).err().unwrap();
        assert_eq!(err.code, "E_BUDGET");
        assert_eq!(err.line, 4097);
    }
}
