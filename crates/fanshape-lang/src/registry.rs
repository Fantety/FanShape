//! One declaration per operation drives binding, validation, result types and `spec`.
use super::{Result, Value, invalid};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Output {
    External,
    Solid,
    Feature,
    Profile,
    Sketch,
    Region,
    Path,
    Datum,
    Section,
    Station,
    Keepout,
    Segment,
    Point,
    Curve,
    Projection,
    Constraint,
    Pattern,
    Selector,
    FaceSelector,
    Instance,
    Mate,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Input {
    Function,
    CurveSource,
    Text,
    Geometry,
    Num,
    Comparable,
    Symbol,
    Symbols,
    Flag,
    Axis,
    List,
    Solid,
    Profile,
    Datum,
    Sketch,
    Path,
    Paths,
    Keepouts,
    Sections,
    SweepProfile,
    FaceSelector,
    Openings,
    Direction,
    SweepDirection,
    Triple,
    Selector,
    Placement,
    Depth,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Presence {
    Required,
    Optional,
    OneOf,
}

pub(super) struct Parameter {
    pub name: &'static str,
    kind: Input,
    presence: Presence,
}
impl Parameter {
    /// Only newly widened slots used to resolve x/y/z as vector variables.
    /// The scheduler and evaluator must make exactly the same choice.
    pub fn literal_in(&self, op: &str, name: &str, graph: &super::Graph<'_>) -> bool {
        let legacy_vector = matches!(
            (op, self.name),
            ("datum" | "sketch" | "section", "u" | "v") | ("sweep", "xdir")
        );
        self.literal(name) && !(legacy_vector && graph.vector_names.contains(name))
    }
    pub fn literal(&self, name: &str) -> bool {
        match self.kind {
            Input::Symbol | Input::Axis | Input::Flag => true,
            Input::Direction | Input::SweepDirection => matches!(name, "x" | "y" | "z"),
            Input::Openings => {
                matches!(name, "top" | "bottom" | "front" | "back" | "left" | "right")
            }
            _ => false,
        }
    }
    pub fn opening_list(&self) -> bool {
        self.kind == Input::Openings
    }
    pub fn literal_list(&self) -> bool {
        self.kind == Input::Symbols
    }
    /// Keep examples beside the input contract, not in each geometry backend.
    pub fn mismatch(&self, op: &Operation, value: Option<&Value>) -> super::Error {
        let actual = match value {
            None => "missing".to_owned(),
            Some(Value::Function(_)) => "function".into(),
            Some(Value::Text(_)) => "string".into(),
            Some(Value::Num(_)) => "number".into(),
            Some(Value::Symbol(s)) => format!("symbol {}", s.chars().take(48).collect::<String>()),
            Some(Value::List(items))
                if matches!(
                    self.kind,
                    Input::Direction | Input::SweepDirection | Input::Triple
                ) && items.iter().any(|v| !matches!(v, Value::Num(_))) =>
            {
                format!("list[{}] with non-numeric component", items.len())
            }
            Some(Value::List(items)) => format!("list[{}]", items.len()),
            Some(v @ Value::Call(c)) => {
                format!("{:?} ({})", v.output().expect("bound operation"), c.name)
            }
        };
        self.type_error(op, actual)
    }
    pub fn type_error(&self, op: &Operation, actual: String) -> super::Error {
        use Input::*;
        let (expected, example) = match self.kind {
            Num | Comparable => ("number", "5"),
            Symbol => (
                "identifier",
                match self.name {
                    "space" => "world",
                    "face" => "top",
                    "type" => "plane",
                    _ => "pin",
                },
            ),
            Symbols => ("list of local IDs", "[a,b]"),
            Flag => ("boolean flag", "true"),
            Axis => ("principal axis x/y/z", "z"),
            Function => ("function of two numbers returning (x,y,z)", "skin"),
            List | CurveSource => (
                "list or tuple",
                match (op.name, self.name) {
                    ("sketch", "points") => "[pt(o,0,0)]",
                    ("sketch", "geometry") => "[scircle(c,o,2)]",
                    ("sketch", "constraints") => "[fix(o,0,0),radius(c,2)]",
                    ("sketch", "references") => "[project(ref,s,o)]",
                    ("path", "points") => "[(0,0,0),(0,0,5)]",
                    (_, "points") => "[(0,0),(2,0),(0,2)]",
                    _ => "[1,2]",
                },
            ),
            Triple => ("three numeric coordinates", "(0,0,0)"),
            Direction | SweepDirection => (
                if self.kind == SweepDirection {
                    "x/y/z or a nonzero numeric pair/triple"
                } else {
                    "x/y/z or a nonzero numeric triple"
                },
                match self.name {
                    "v" => "(0,1,0)",
                    "u" | "xdir" => "(1,0,0)",
                    _ => "(0,0,1)",
                },
            ),
            Text => ("quoted string", r#""part.step""#),
            Geometry => ("solid or external definition", "component"),
            Solid => ("solid", "box(8,6,2)"),
            Profile => ("profile, sketch or region", "circle(2)"),
            SweepProfile => ("profile, sketch, region or list of stations", "circle(2)"),
            Datum => ("datum", "datum((0,0,0))"),
            Sketch => ("sketch", "sketch([pt(o,0,0)],[scircle(c,o,2)])"),
            Paths => ("path or nonempty list of paths", "[path([(-10,0),(10,0)])]"),
            Keepouts => (
                "keepout or nonempty list of keepouts",
                "[keepout(circle(4))]",
            ),
            Path => ("path", "path([(0,0,0),(0,0,5)])"),
            Sections => (
                "list of sections, sketches or regions",
                "[section(circle(2)),section(circle(1),origin=(0,0,5))]",
            ),
            FaceSelector => ("face selector", "faces(normal=z)"),
            Openings => ("face name, selector or list", "top"),
            Selector => ("edge selector or symbol", "edges(axis=z)"),
            Placement => ("position, position list or pattern", "(1,2)"),
            Depth => ("number or through", "through"),
        };
        let parameter = self.name;
        let operation = op.name;
        let example = format!("{parameter}={example}");
        let mut err = invalid(format!(
            "{operation}.{parameter}: expected {expected}, got {actual}"
        ))
        .with_suggestion(&format!("example: {example}; see topic={}", op.topic));
        err.argument = Some(Box::new(super::ArgumentDiagnostic {
            machining: None,
            operation: operation.into(),
            parameter: parameter.into(),
            expected: expected.into(),
            actual,
            example,
        }));
        err
    }
    pub fn accepts(&self, v: &Value) -> bool {
        use Input::*;
        match self.kind {
            Num | Comparable => matches!(v, Value::Num(_)),
            List => matches!(v, Value::List(_)),
            Function => matches!(v, Value::Function(_)),
            CurveSource => matches!(v, Value::Function(_) | Value::List(_)),
            Symbol => matches!(v, Value::Symbol(_)),
            Symbols => {
                matches!(v, Value::List(ids) if !ids.is_empty() && ids.iter().all(|id| matches!(id, Value::Symbol(_))))
            }
            Flag => matches!(v,Value::Symbol(s) if matches!(s.as_str(),"true"|"false")),
            Axis => matches!(v,Value::Symbol(s) if matches!(s.as_str(),"x"|"y"|"z")),
            Depth => matches!(v, Value::Num(_)) || matches!(v,Value::Symbol(s) if s=="through"),
            Text => matches!(v, Value::Text(_)),
            Geometry => v.is_solid() || v.output() == Some(Output::External),
            Solid => v.is_solid(),
            Profile => matches!(
                v.output(),
                Some(Output::Profile | Output::Sketch | Output::Region)
            ),
            SweepProfile => {
                matches!(
                    v.output(),
                    Some(Output::Profile | Output::Sketch | Output::Region)
                ) || matches!(v, Value::List(items) if items.iter().all(|item| item.output()==Some(Output::Station)))
            }
            FaceSelector => v.output() == Some(Output::FaceSelector),
            Datum => v.output() == Some(Output::Datum),
            Paths | Keepouts => {
                let kind = if matches!(self.kind, Paths) {
                    Output::Path
                } else {
                    Output::Keepout
                };
                v.output() == Some(kind)
                    || matches!(v, Value::List(items) if !items.is_empty() && items.iter().all(|v| v.output() == Some(kind)))
            }
            Path => v.output() == Some(Output::Path),
            Sketch => v.output() == Some(Output::Sketch),
            Sections => {
                matches!(v,Value::List(items) if items.iter().all(|item|matches!(item.output(),Some(Output::Section|Output::Sketch|Output::Region))))
            }
            Triple | Direction | SweepDirection => {
                matches!(v, Value::Symbol(s) if self.literal(s))
                    || matches!(v,Value::List(a) if (a.len()==3 || (self.kind==SweepDirection && a.len()==2)) && a.iter().all(|x| matches!(x, Value::Num(_))))
            }
            Openings => {
                let face = |v: &Value| {
                    matches!(v, Value::Symbol(s) if self.literal(s))
                        || v.output() == Some(Output::FaceSelector)
                };
                face(v)
                    || matches!(v, Value::List(list) if !list.is_empty() && list.iter().all(face))
            }
            Selector => matches!(v, Value::Symbol(_)) || v.output() == Some(Output::Selector),
            Placement => matches!(v, Value::List(_)) || v.output() == Some(Output::Pattern),
        }
    }
}

pub(super) struct Operation {
    topic: &'static str,
    name: &'static str,
    pub output: Output,
    pub params: &'static [Parameter],
}
impl Operation {
    pub fn pipe(&self) -> bool {
        self.output == Output::Feature
    }
    pub fn parameter(&self, key: &str) -> Result<&Parameter> {
        let name = key.trim_end_matches(['<', '>', '=']);
        let param = self
            .params
            .iter()
            .find(|p| p.name == name)
            .ok_or_else(|| invalid(format!("{}: invalid argument {key}", self.name)))?;
        if name != key && param.kind != Input::Comparable {
            return Err(invalid("comparison requires a numeric edge property"));
        }
        Ok(param)
    }
    fn alternatives(&self) -> String {
        self.params
            .iter()
            .filter(|p| p.presence == Presence::OneOf)
            .map(|p| p.name)
            .collect::<Vec<_>>()
            .join(" or ")
    }
    // Literal external declarations use the same presence checks before evaluation.
    pub fn check<T>(&self, args: &BTreeMap<String, T>) -> Result<()> {
        let mut choice = None;
        for p in self.params {
            let present = args.contains_key(p.name);
            match p.presence {
                Presence::Required if !present => {
                    return Err(p.mismatch(self, None));
                }
                Presence::OneOf => *choice.get_or_insert(0) += usize::from(present),
                _ => (),
            }
        }
        if self.name == "lighten" && args.contains_key("ribs") != args.contains_key("rib_width") {
            return Err(invalid("lighten: provide ribs and rib_width together"));
        }
        if let Some(count) = choice
            && count != 1
        {
            let action = if count == 0 { "supply" } else { "keep" };
            return Err(invalid(format!(
                "{}: expected exactly one of {}, got {count}",
                self.name,
                self.alternatives()
            ))
            .with_suggestion(&format!("{action} one alternative (topic={})", self.topic)));
        }
        Ok(())
    }
}

// Parameters are required by default. OneOf fields form one exclusive choice.
macro_rules! op {
    (@presence) => {Presence::Required};
    (@presence $mode:ident) => {Presence::$mode};
    ($topic:ident, $name:ident => $out:ident; $($key:ident: $kind:ident $($mode:ident)?),+ $(,)?) => {
        Operation {
            topic: stringify!($topic),
            name: stringify!($name),
            output: Output::$out,
            params: &[$(Parameter {
                name: stringify!($key),
                kind: Input::$kind,
                presence: op!(@presence $($mode)?),
            }),+],
        }
    };
}
const OPS: &[Operation] = &[
    op!(patterns, fuse_rows => Solid; shape: Symbol, rows: List),
    op!(assets, asset => External; path: Text, member: Num OneOf, sha256: Text, part: Text OneOf, assembly: Flag OneOf),
    op!(assembly, mate_distance => Mate; a: Symbol, b: Symbol, value: Num, pa: Triple Optional, pb: Triple Optional, fa: Datum Optional, fb: Datum Optional),
    op!(assembly, mate_frame => Mate; a: Symbol, b: Symbol, fa: Datum, fb: Datum),
    op!(assembly, place_array => Instance; part: Symbol, positions: Placement, frame: Datum Optional, fixed: Flag Optional),
    op!(assembly, place => Instance; part: Symbol, at: Triple Optional, axis: Direction Optional, angle: Num Optional, frame: Datum Optional),
    op!(assembly, ground => Mate; a: Symbol),
    op!(assembly, mate_point => Mate; a: Symbol, b: Symbol, pa: Triple Optional, pb: Triple Optional, fa: Datum Optional, fb: Datum Optional),
    op!(assembly, mate_plane => Mate; a: Symbol, b: Symbol, da: Direction Optional, db: Direction Optional, pa: Triple Optional, pb: Triple Optional, offset: Num Optional, flip: Flag Optional, fa: Datum Optional, fb: Datum Optional),
    op!(assembly, mate_axis => Mate; a: Symbol, b: Symbol, da: Direction Optional, db: Direction Optional, pa: Triple Optional, pb: Triple Optional, flip: Flag Optional, fa: Datum Optional, fb: Datum Optional),
    op!(assembly, mate_parallel => Mate; a: Symbol, b: Symbol, da: Direction Optional, db: Direction Optional, flip: Flag Optional, fa: Datum Optional, fb: Datum Optional),
    op!(assembly, mate_angle => Mate; a: Symbol, b: Symbol, da: Direction Optional, db: Direction Optional, value: Num, fa: Datum Optional, fb: Datum Optional),
    op!(assembly, mate_offset => Mate; a: Symbol, b: Symbol, da: Direction Optional, value: Num, pa: Triple Optional, pb: Triple Optional, fa: Datum Optional, fb: Datum Optional),
    op!(motion, revolute => Mate; a: Symbol, b: Symbol, fa: Datum Optional, fb: Datum Optional, angle: Num Optional, angle_limit: List Optional),
    op!(motion, prismatic => Mate; a: Symbol, b: Symbol, fa: Datum Optional, fb: Datum Optional, travel: Num Optional, travel_limit: List Optional),
    op!(motion, cylindrical => Mate; a: Symbol, b: Symbol, fa: Datum Optional, fb: Datum Optional, angle: Num Optional, travel: Num Optional, angle_limit: List Optional, travel_limit: List Optional),
    op!(motion, spherical => Mate; a: Symbol, b: Symbol, fa: Datum Optional, fb: Datum Optional, roll: Num Optional, pitch: Num Optional, yaw: Num Optional, roll_limit: List Optional, pitch_limit: List Optional, yaw_limit: List Optional),
    op!(motion, planar => Mate; a: Symbol, b: Symbol, fa: Datum Optional, fb: Datum Optional, x: Num Optional, y: Num Optional, angle: Num Optional, x_limit: List Optional, y_limit: List Optional, angle_limit: List Optional),
    op!(core, box => Solid; w: Num, l: Num, h: Num, at: Placement Optional, z0: Num Optional),
    op!(core, cyl => Solid; r: Num OneOf, h: Num, d: Num OneOf, at: Placement Optional,
        z0: Num Optional),
    op!(core, cone => Solid; r1: Num, r2: Num, h: Num, at: Placement Optional, z0: Num Optional),
    op!(core, sphere => Solid; r: Num, at: Placement Optional, z0: Num Optional),
    op!(core, torus => Solid; r: Num, tube: Num, at: Placement Optional, z0: Num Optional),
    op!(core, pipe => Solid; ro: Num, ri: Num, h: Num, at: Placement Optional, z0: Num Optional),
    op!(core, add => Feature; tool: Solid, at: Placement Optional, tag: Symbol Optional),
    op!(core, cut => Feature; tool: Solid, at: Placement Optional, tag: Symbol Optional),
    op!(core, intersect => Feature; tool: Solid, tag: Symbol Optional),
    op!(sketches, sketch => Sketch; points: List, geometry: List, constraints: List Optional,
        origin: Triple Optional, u: Direction Optional, v: Direction Optional, frame: Datum Optional,
        references: List Optional),
    op!(sketches, project => Projection; id: Symbol, source: Sketch, member: Symbol),
    op!(sketches, project_boundary => Projection; id: Symbol, source: Sketch, member: Symbol),
    op!(sketches, project_edge => Projection; id: Symbol, source: Geometry, selector: Selector),
    op!(sketches, pt => Point; id: Symbol, x: Num, y: Num),
    op!(sketches, segment => Curve; id: Symbol, a: Symbol, b: Symbol,
        construction: Flag Optional),
    op!(sketches, sarc => Curve; id: Symbol, a: Symbol, b: Symbol, center: Symbol,
        clockwise: Flag Optional, construction: Flag Optional),
    op!(sketches, scircle => Curve; id: Symbol, center: Symbol, initial: Num,
        construction: Flag Optional),
    op!(sketches, sellipse => Curve; id: Symbol, center: Symbol, axis: Symbol, initial: Num,
        construction: Flag Optional),
    op!(sketches, selliptic_arc => Curve; id: Symbol, a: Symbol, b: Symbol, center: Symbol,
        axis: Symbol, initial: Num, clockwise: Flag Optional, construction: Flag Optional),
    op!(sketches, major_radius => Constraint; id: Symbol, value: Num),
    op!(sketches, minor_radius => Constraint; id: Symbol, value: Num),
    op!(sketches, equal_axes => Constraint; a: Symbol, b: Symbol),
    op!(sketches, fix => Constraint; a: Symbol, x: Num, y: Num),
    op!(sketches, horizontal => Constraint; a: Symbol, b: Symbol),
    op!(sketches, vertical => Constraint; a: Symbol, b: Symbol),
    op!(sketches, coincident => Constraint; a: Symbol, b: Symbol),
    op!(sketches, dx => Constraint; a: Symbol, b: Symbol, value: Num),
    op!(sketches, dy => Constraint; a: Symbol, b: Symbol, value: Num),
    op!(sketches, distance => Constraint; a: Symbol, b: Symbol, value: Num),
    op!(sketches, direction => Constraint; a: Symbol, b: Symbol, angle: Num),
    op!(sketches, radius => Constraint; id: Symbol, value: Num),
    op!(sketches, arc_length => Constraint; id: Symbol, value: Num),
    op!(sketches, rigid => Constraint; members: Symbols),
    op!(sketches, tangent => Constraint; a: Symbol, b: Symbol, side: Symbol Optional,
        internal: Flag Optional),
    op!(sketches, parallel => Constraint; a: Symbol, b: Symbol),
    op!(sketches, perpendicular => Constraint; a: Symbol, b: Symbol),
    op!(sketches, collinear => Constraint; a: Symbol, b: Symbol),
    op!(sketches, angle => Constraint; a: Symbol, b: Symbol, value: Num),
    op!(sketches, equal_length => Constraint; a: Symbol, b: Symbol),
    op!(sketches, equal_radius => Constraint; a: Symbol, b: Symbol),
    op!(sketches, concentric => Constraint; a: Symbol, b: Symbol),
    op!(sketches, diameter => Constraint; id: Symbol, value: Num),
    op!(sketches, midpoint => Constraint; a: Symbol, id: Symbol),
    op!(sketches, on_curve => Constraint; a: Symbol, id: Symbol),
    op!(sketches, signed_distance => Constraint; a: Symbol, id: Symbol, value: Num),
    op!(sketches, symmetric => Constraint; a: Symbol, b: Symbol, axis: Symbol),
    op!(sketches, region => Region; sketch: Sketch, id: Symbol),
    op!(sketches, reference => Constraint; a: Symbol, b: Symbol),
    op!(profiles, circle => Profile; r: Num OneOf, d: Num OneOf),
    op!(profiles, ellipse => Profile; major: Num, minor: Num, angle: Num Optional),
    op!(profiles, rect => Profile; w: Num, l: Num),
    op!(profiles, polygon => Profile; points: List),
    op!(profiles, wrap => Profile; disks: List, offset: Num Optional, wall: Num Optional),
    op!(profiles, profile => Profile; points: CurveSource, t: List Optional, tol: Num Optional),
    op!(profiles, arc => Segment; mid: List, end: List),
    op!(profiles, line => Segment; end: List),
    op!(profiles, datum => Datum; origin: Triple, u: Direction Optional, v: Direction Optional, space: Symbol Optional, owner: Symbol Optional),
    op!(assets, datum_child => Datum; part: Geometry, name: Text),
    op!(profiles, datum_plane => Datum; part: Geometry, selector: FaceSelector, u: Direction Optional, child: Text Optional),
    op!(profiles, datum_axis => Datum; part: Geometry, selector: FaceSelector, u: Direction Optional, child: Text Optional),
    op!(profiles, datum_relative => Datum; base: Datum, offset: Triple Optional, axis: Direction Optional, angle: Num Optional),
    op!(profiles, datum_align => Datum; local: Datum, target: Datum),
    op!(profiles, section => Section; profile: Profile, frame: Datum Optional,
        origin: Triple Optional, u: Direction Optional, v: Direction Optional, holes: Symbols Optional),
    op!(profiles, path => Path; points: CurveSource, closed: Flag Optional, t: List Optional, tol: Num Optional),
    op!(profiles, surface => Solid; f: Function, u: List, v: List, cap: Flag Optional,
        thickness: Num Optional, tol: Num Optional, at: Placement Optional, z0: Num Optional),
    op!(profiles, station => Station; profile: Profile, t: Num, holes: Symbols Optional),
    op!(profiles, sweep => Solid; profile: SweepProfile, path: Path, xdir: SweepDirection Optional,
        at: Placement Optional, z0: Num Optional, guide: Path Optional, twist: Num Optional,
        smooth: Flag Optional),
    op!(profiles, loft => Solid; sections: Sections, ruled: Flag Optional,
        at: Placement Optional, z0: Num Optional),
    op!(profiles, extrude => Solid; profile: Profile, h: Num, axis: Axis Optional,
        z0: Num Optional, at: Placement Optional),
    op!(profiles, revolve => Solid; profile: Profile, angle: Num Optional, axis: Axis Optional,
        at: Placement Optional),
    op!(features, hole => Feature; d: Num, depth: Depth Optional, at: Placement Optional,
        face: Symbol Optional, cbore: Num Optional, cbdepth: Num Optional, csink: Num Optional,
        angle: Num Optional, tag: Symbol Optional),
    op!(features, slot => Feature; length: Num, width: Num, depth: Depth Optional,
        at: Placement Optional, face: Symbol Optional, tag: Symbol Optional),
    op!(features, pocket => Feature; profile: Profile, depth: Depth Optional,
        at: Placement Optional, face: Symbol Optional, tag: Symbol Optional),
    op!(features, keepout => Keepout; profile: Profile, at: Placement Optional),
    op!(features, lighten => Feature; wall: Num, tool_r: Num, face: Symbol Optional,
        depth: Depth Optional, hole_wall: Num Optional, ribs: Paths Optional,
        rib_width: Num Optional, keep: Keepouts Optional, tag: Symbol Optional),
    op!(features, shell => Feature; t: Num, open: Openings Optional, side: Symbol Optional,
        tag: Symbol Optional),
    op!(features, fillet => Feature; edges: Selector, r: Num, tag: Symbol Optional),
    op!(features, chamfer => Feature; edges: Selector, w: Num, tag: Symbol Optional),
    op!(patterns, move => Feature; x: Num, y: Num, z: Num),
    op!(patterns, rotate => Feature; axis: Axis Optional, angle: Num),
    op!(patterns, mirror => Feature; axis: Axis Optional),
    op!(patterns, align => Feature; axis: Axis Optional, side: Symbol Optional, value: Num),
    op!(patterns, linear => Pattern; n: Num, step: List),
    op!(patterns, grid => Pattern; nx: Num, ny: Num, dx: Num, dy: Num),
    op!(patterns, radial => Pattern; n: Num, r: Num, angle: Num Optional),
    op!(selectors, faces => FaceSelector; normal: Direction Optional, axis: Direction Optional,
        type: Symbol Optional, radius: Num Optional, area: Num Optional, wires: Num Optional,
        x: Num Optional, y: Num Optional, z: Num Optional, unique: Flag Optional),
    op!(selectors, edges => Selector; axis: Axis Optional, type: Symbol Optional,
        length: Comparable Optional, radius: Comparable Optional, x: Comparable Optional,
        y: Comparable Optional, z: Comparable Optional, normal: Axis Optional,
        adjacent: Symbol Optional, rim: Symbol Optional, from: Symbol Optional,
        unique: Symbol Optional, major_radius: Comparable Optional, minor_radius: Comparable Optional),
];
pub(super) fn lookup(name: &str) -> Option<&'static Operation> {
    OPS.iter().find(|op| op.name == name)
}

mod topics;

fn signature(op: &Operation) -> String {
    let fields = op
        .params
        .iter()
        .map(|p| {
            if p.presence == Presence::Required {
                p.name.to_owned()
            } else {
                format!("{}?", p.name)
            }
        })
        .collect::<Vec<_>>()
        .join(",");
    let prefix = if op.pipe() { "| " } else { "" };
    format!("{prefix}{}({fields})", op.name)
}

/// A narrow lookup for tooling that already knows which operations it needs.
pub fn operation_spec(name: &str) -> Option<String> {
    let op = lookup(name)?;
    let choices = op.alternatives();
    let mut line = format!("{} -> {:?} [topic={}]", signature(op), op.output, op.topic);
    if !choices.is_empty() {
        line.push_str(&format!("; requires exactly one of {choices}"));
    }
    Some(line)
}

pub fn spec(topic: &str) -> Option<String> {
    let mut text = topics::guide(topic)?;
    let operations = OPS.iter().filter(|op| op.topic == topic);
    // Keep the trailing machine-readable signatures and their field order unchanged.
    for op in operations.clone() {
        let choices = op.alternatives();
        if !choices.is_empty() {
            text.push_str(&format!("\n{} requires exactly one of {choices}.", op.name));
        }
    }
    for op in operations {
        text.push('\n');
        text.push_str(&signature(op));
    }
    Some(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    #[test]
    fn patch_entry_uses_exactly_the_registered_feature_set() {
        let syntax = include_str!("../../../grammar/ForgeScript.ebnf");
        assert!(
            syntax.contains("patch       = edit")
                && syntax.contains(r#""extend", name, "|", call"#)
        );
        assert!(spec("parameters").unwrap().contains("extend p |"));
        for op in OPS {
            // This phase checks syntax and name binding. Required arguments are validated at build time.
            let patch = format!("extend p | {}()", op.name);
            let accepted =
                crate::apply_patch("part p=box(1,1,1)", &patch, &mut crate::PatchMap::default())
                    .is_ok();
            assert_eq!(accepted, op.pipe(), "{patch}");
        }
    }
    #[test]
    fn every_operation_has_a_unique_documented_signature() {
        let mut names = BTreeSet::new();
        let index = spec("core").unwrap();
        for op in OPS {
            assert!(names.insert(op.name), "{}", op.name);
            let brief = operation_spec(op.name).unwrap();
            assert!(
                brief.starts_with(&signature(op))
                    && spec(op.topic).unwrap().lines().any(|l| l == signature(op))
            );

            let mut fields = BTreeSet::new();
            for p in op.params {
                assert!(fields.insert(p.name), "{}.{}", op.name, p.name);
            }
            assert_ne!(
                op.params
                    .iter()
                    .filter(|p| p.presence == Presence::OneOf)
                    .count(),
                1
            );
            assert!(
                index
                    .lines()
                    .any(|l| l.split_once(": ").is_some_and(|(name, _)| name == op.topic))
            );
            let guide = spec(op.topic).unwrap();
            let prefix = format!("{}{}(", if op.pipe() { "| " } else { "" }, op.name);
            // Only the trailing registry entries are signatures. Usage examples can
            // start with the very same operation, e.g. sweep(...).
            let count = OPS.iter().filter(|other| other.topic == op.topic).count();
            let mut signatures = guide
                .lines()
                .rev()
                .take(count)
                .filter_map(|l| l.strip_prefix(&prefix));
            let args = signatures.next().unwrap().strip_suffix(')').unwrap();
            assert!(signatures.next().is_none());
            let fields: Vec<_> = args.split(',').collect();
            assert_eq!(fields.len(), op.params.len(), "{}", op.name);
            for (field, param) in fields.into_iter().zip(op.params) {
                assert_eq!(field.trim_end_matches('?'), param.name);
                assert_eq!(field.ends_with('?'), param.presence != Presence::Required);
            }
        }
    }
    #[test]
    fn exclusive_choices_match_guides_and_distinguish_missing_from_conflict() {
        for (op, topic, args, missing, conflict) in [
            (
                "cyl",
                "core",
                "r or d",
                "part p=cyl(h=3)",
                "part p=cyl(1,3,d=2)",
            ),
            (
                "circle",
                "profiles",
                "r or d",
                "part p=extrude(circle(),3)",
                "part p=extrude(circle(1,d=2),3)",
            ),
            (
                "asset",
                "assets",
                "member or part or assembly",
                r#"external p=asset("a.step",sha256="HASH")"#,
                r#"external p=asset("a.step",member=1,assembly=true,sha256="HASH")"#,
            ),
        ] {
            let note = format!("{op} requires exactly one of {args}.");
            assert_eq!(spec(topic).unwrap().matches(&note).count(), 1);
            for (source, action) in [(missing, "supply"), (conflict, "keep")] {
                let err = crate::compile(format!(
                    "# check line\n{}",
                    source.replace("HASH", &"a".repeat(64))
                ))
                .err()
                .unwrap();
                assert_eq!(err.code, "E_TYPE");
                assert_eq!(err.line, 2);
                assert_eq!(err.feature, if op == "asset" { "p" } else { op });
                assert!(err.reason.contains(args), "{err:?}");
                assert!(err.suggestion.starts_with(action));
                assert!(err.suggestion.contains(&format!("topic={topic}")));
            }
        }
    }
    #[test]
    fn binding_uses_the_operation_not_just_the_argument_name() {
        for source in [
            "let c=symmetric(a,b,guide);part p=box(1,2,3)|rotate(angle=90)",
            "part p=cyl(d=2,h=3)|align(value=1)",
            "param z=9; let caps=faces(axis=z,unique=false); part p=cyl(4,z)|shell(1,open=caps)",
            "param top=7; let cap=faces(normal=(0,0,-1)); part p=box(5,6,top)|shell(1,open=[top,cap])",
            "part p=box(5,6,7)|shell(1,open=[top,faces(normal=(0,-1,0))],side=outward)",
            "part p=box(1,2,3)|fillet(edges(length>1,length<4),0.1)",
        ] {
            assert!(crate::compile(source.into()).is_ok(), "{source}");
        }
        for source in [
            "sweep([section(rect(3,2))],path([(0,0),(1,0)]))",
            "sweep([station(rect(3,2),0),circle(1)],path([(0,0),(1,0)]))",
            "sweep(circle(1),path([(0,0),(1,0)],closed=maybe))",
            "sweep(circle(1),path([(0,0),(1,0)]),guide=[(0,1),(1,1)])",
            "sweep(circle(1),path([(0,0),(1,0)]),twist=true)",
            "loft([station(circle(1),0),station(circle(2),1)])",
            "cyl(h=3)",
            "cyl(1,3,2)",
            "cyl(d=2)",
            "box(1,2,3)|rotate(axis=guide,angle=30)",
            "box(1,2,3)|align(axis=z)",
            "box(w>1,l=2,h=3)",
            "box(5,6,7)|lighten(1)",
            "box(5,6,7)|lighten(1,1,ribs=path([(0,0),(0,5)]))",
            "box(5,6,7)|lighten(1,1,rib_width=2)",
            "box(5,6,7)|lighten(1,1,ribs=[circle(1)],rib_width=2)",
            "box(5,6,7)|lighten(1,1,keep=[])",
            "box(5,6,7)|lighten(1,1,keep=[rect(2,1)])",
            "box(5,6,7)|shell()",
            "box(5,6,7)|shell(1,open=1)",
            "box(5,6,7)|shell(1,open=[])",
            "box(5,6,7)|shell(1,open=[top,edges(axis=x)])",
            "box(5,6,7)|shell(1,open=faces(normal=(1,2)))",
            "box(5,6,7)|shell(1,open=faces(unique=maybe))",
            "box(5,6,7)|fillet(faces(axis=z),1)",
            "loft([section(circle(2),holes=[1])])",
            "loft([section(circle(2),holes=[])])",
        ] {
            assert!(
                crate::compile(format!("part p={source}")).is_err(),
                "{source}"
            );
        }
    }
}
