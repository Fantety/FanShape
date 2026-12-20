//! One declaration per operation drives binding, validation, result types and `spec`.
use super::{Result, Value, invalid};
use std::collections::BTreeMap;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Output {
    Solid,
    Feature,
    Profile,
    Sketch,
    Region,
    Path,
    Datum,
    Section,
    Station,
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
    Sections,
    SweepProfile,
    Openings,
    Direction,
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
    pub fn literal(&self, name: &str) -> bool {
        match self.kind {
            Input::Symbol | Input::Axis | Input::Flag => true,
            Input::Direction => matches!(name, "x" | "y" | "z"),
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
    pub fn accepts(&self, v: &Value) -> bool {
        use Input::*;
        match self.kind {
            Num | Comparable => matches!(v, Value::Num(_)),
            List => matches!(v, Value::List(_)),
            Symbol => matches!(v, Value::Symbol(_)),
            Symbols => {
                matches!(v, Value::List(ids) if !ids.is_empty() && ids.iter().all(|id| matches!(id, Value::Symbol(_))))
            }
            Flag => matches!(v,Value::Symbol(s) if matches!(s.as_str(),"true"|"false")),
            Axis => matches!(v,Value::Symbol(s) if matches!(s.as_str(),"x"|"y"|"z")),
            Depth => matches!(v, Value::Num(_)) || matches!(v,Value::Symbol(s) if s=="through"),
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
            Datum => v.output() == Some(Output::Datum),
            Path => v.output() == Some(Output::Path),
            Sketch => v.output() == Some(Output::Sketch),
            Sections => {
                matches!(v,Value::List(items) if items.iter().all(|item|matches!(item.output(),Some(Output::Section|Output::Sketch|Output::Region))))
            }
            Direction => {
                matches!(v, Value::Symbol(s) if matches!(s.as_str(),"x"|"y"|"z"))
                    || matches!(v,Value::List(a) if a.len()==3 && a.iter().all(|x| matches!(x, Value::Num(_))))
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
    pub fn check(&self, args: &BTreeMap<String, Value>) -> Result<()> {
        let mut choice = None;
        for p in self.params {
            let present = args.contains_key(p.name);
            match p.presence {
                Presence::Required if !present => {
                    return Err(invalid(format!("{} requires {}", self.name, p.name)));
                }
                Presence::OneOf => *choice.get_or_insert(0) += usize::from(present),
                _ => (),
            }
        }
        if choice.is_some_and(|n| n != 1) {
            let alternatives = self
                .params
                .iter()
                .filter(|p| p.presence == Presence::OneOf)
                .map(|p| p.name)
                .collect::<Vec<_>>()
                .join(" or ");
            return Err(invalid(format!("provide exactly one of {alternatives}")));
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
    op!(assembly, place => Instance; part: Symbol, at: List Optional, axis: Direction Optional, angle: Num Optional, frame: Datum Optional),
    op!(assembly, ground => Mate; a: Symbol),
    op!(assembly, mate_point => Mate; a: Symbol, b: Symbol, pa: List Optional, pb: List Optional),
    op!(assembly, mate_plane => Mate; a: Symbol, b: Symbol, da: Direction, db: Direction, pa: List Optional, pb: List Optional, offset: Num Optional, flip: Flag Optional),
    op!(assembly, mate_axis => Mate; a: Symbol, b: Symbol, da: Direction, db: Direction, pa: List Optional, pb: List Optional, flip: Flag Optional),
    op!(assembly, mate_parallel => Mate; a: Symbol, b: Symbol, da: Direction, db: Direction, flip: Flag Optional),
    op!(assembly, mate_angle => Mate; a: Symbol, b: Symbol, da: Direction, db: Direction, value: Num),
    op!(assembly, mate_offset => Mate; a: Symbol, b: Symbol, da: Direction, value: Num, pa: List Optional, pb: List Optional),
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
        origin: List Optional, u: List Optional, v: List Optional, frame: Datum Optional,
        references: List Optional),
    op!(sketches, project => Projection; id: Symbol, source: Sketch, member: Symbol),
    op!(sketches, project_boundary => Projection; id: Symbol, source: Sketch, member: Symbol),
    op!(sketches, project_edge => Projection; id: Symbol, source: Solid, selector: Selector),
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
    op!(profiles, profile => Profile; points: List),
    op!(profiles, arc => Segment; mid: List, end: List),
    op!(profiles, line => Segment; end: List),
    op!(profiles, datum => Datum; origin: List, u: List Optional, v: List Optional),
    op!(profiles, section => Section; profile: Profile, frame: Datum Optional,
        origin: List Optional, u: List Optional, v: List Optional, holes: Symbols Optional),
    op!(profiles, path => Path; points: List, closed: Flag Optional),
    op!(profiles, station => Station; profile: Profile, t: Num, holes: Symbols Optional),
    op!(profiles, sweep => Solid; profile: SweepProfile, path: Path, xdir: List Optional,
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

pub fn spec(topic: &str) -> Option<String> {
    let intro = match topic {
        "core" => {
            "mm, degrees, Z up. ? = optional field. Centered primitives; at=(x,y,z) or z0=bottom. cyl(r,h) or cyl(d=...,h=...). param t=6; part p=box(80,60,t) | fillet(vertical,3) | hole(d=8). Topics: profiles, sketches, features, patterns, selectors, assembly, motion, inspection, structure, parameters, validation, export."
        }
        "assembly" => {
            "part pin=cyl(2,10); instance a=place(pin); instance b=place(pin,at=(10,0,0)); mate anchor=ground(a); mate join=mate_point(a,b,(0,0,5),(0,0,-5)). Any instance makes all parts definitions only. Query/export by instance. place rotates about local origin (axis z by default, degrees), then translates, or use frame=datum(...). Ungrounded poses are seeds. pa,pb are local points (default origins); da,db local directions x/y/z or triples. Plane normals oppose by default; axis and parallel directions agree; flip=true reverses this. Plane offset and mate_offset measure B minus A along A direction in mm; mate_offset does not align. Angle 0..180 degrees. Inspect {kind:assembly} for world poses, color_rgb (sRGB), drift, local DOF and redundant mates; add part to focus. For joint mates and read-only sampling see topic=motion."
        }
        "motion" => {
            "mate hinge=revolute(base,arm,fa=datum((5,0,0)),angle=30,angle_limit=[0,120]). fa,fb are local datum frames (default identity). B relative to A: travel along Z, x/y in plane (mm), right-handed angle about Z (deg), spherical Rz(yaw) Ry(pitch) Rx(roll), pitch strictly inside +/-90. Omit coordinates for free DOF. Optional [min,max] limits per coordinate. Inspect kind=assembly for measured coordinates. Read-only query {kind:motion,steps:5,duration:2,drives:[{joint:hinge,coordinate:angle,from:0,to:120}],instances:[arm],pairs:[[arm,stop]]}. 2..128 samples including endpoints; positive duration seconds. Use rate per second instead of to. 1..16 distinct drives override script coordinates. Optional instances filters returned poses only (<=1024 poses); optional pairs (<=128 pair samples), default none. Frame indices start at 0. Check first_issue, failed frames and remaining DOF. Discrete samples do not certify continuous clearance."
        }
        "structure" => {
            "Read one active part/instance or external STEP/BREP member. {kind:structure,mode?:compact|full} returns datums, coaxial segments, hole_systems (families, patterns and independent_centers), symmetries, repetitions, candidates and limitations. World mm/degrees. Full also checks up to 32 solid transforms and samples 64 wall points. A feature_group symmetry does not imply solid_check=verified. Check partial and limitations. Candidate use is not a fit specification. {kind:relations,type?:coaxial|symmetry|hole_system|repetition|thickness,id?,mode?,detail?,unique?,offset?,limit?}; detail includes evidence, limit 1..128, default 32. Use id with mode=full to check one symmetry beyond the batch budget. Compound bore arrays reference folded axes via family.coaxial_refs; inspect relations for individual segments. IDs scoped to revision/part or digest/member. {kind:thickness,face:1,point:[x,y,z]} measures the first continuous material interval along the inward normal. Or omit point and request samples 1..256, optionally restricted to a face. min_sampled is not a global bound. Do not infer manufacturing history. Transfer verified dimensions into an independent design and verify clearance."
        }
        "inspection" => {
            "Read only. Use part for one active solid, or file for STEP/STP/BREP (member: 1-based, sha256 optional). For multiple members first omit query. For {kind:structure}, relations and thickness see topic=structure. Strict query: {kind:features,type?,subtype?,detail?,unique?,offset?,limit?}. Optional subtype matches kind within type: hole(through|blind|counterbore|countersink), slot(obround|rectangular), pocket(polygonal|profile), step(linear|shoulder), pattern(linear|rectangular|circular); or type=plane|cylinder|boss. Counts cover the solid. One compound hole: diameter=small, depth=total, recess_diameter/depth, angle_deg=included, termination=through|blind. Axis from start to end in mm. Pattern members match hole IDs. Slot length includes caps. Closed cuts: detail=true gives evidence.contour in world coordinates. Linear step height is shorter leg; shoulder height is radial. Plane datum=(origin,u,v); centroid need not lie inside. For uncertain cylinders use detail=true for evidence. {kind:adjacency,face?,offset?,limit?} returns face rows, direct neighbors and shared edges. Negative loop edge IDs mean reversed. Ellipse edges expose major_radius, minor_radius, major_direction, start_param_deg and sweep_param_deg. Pages start at offset 0; limit 1..128 (default 32); follow next_offset until null. IDs only within this part/revision or file digest/member. Other queries: {kind:assembly} (active instances; topic=assembly), {kind:motion,...} (topic=motion), {kind:faces,type?,normal?|axis?,radius?,x?,y?,z?,area?,wires?,unique?}, {kind:edges}, {kind:section,axis?,offset?}, {kind:distance|interference,a,b} (active parts only), {kind:sketch,name,code?|file?}. Omit unused fields, not null."
        }
        "sketches" => {
            "Local XY. let s=sketch([pt(o,0,0)],[scircle(c,o,4)],[fix(o,0,0),radius(c,5)]); part p=extrude(s,10). IDs are local. references=[project(id,sourceSketch,pointOrCurve),project_boundary(prefix,sourceSketch,loopCurve),project_edge(id,solid,edges(...))] creates read-only construction references; boundary names prefix_sourceID. Use one exact line, circle, ellipse or trimmed arc. Endpoints: id_a/id_b, center: id_center, ellipse tip: id_axis. Oblique circles project as ellipses; edge-on conics fail. sellipse and selliptic_arc use center and axis point IDs; their difference sets major radius and direction. initial seeds the minor radius. Drive with major_radius, minor_radius and direction. equal_axes copies both radii, not orientation (circle: both equal). Elliptic trims use eccentric anomaly, not polar angles. Initial values are seeds except rigid([a,b,curve]) preserves the initial shape, including listed radii. Needs two distinct positions; fix one point and drive direction to place. arc_length(id,value) drives positive mm along sarc a to b (CCW unless clockwise=true), including major arcs. Closed loops only, no auto-close. Even nesting depths are material. Use region(s,outerCurveId) for multiple regions. dx/dy are signed b-a. direction is degrees. tangent side=left|right for directed line, internal=true for circles. Flags true/false. parallel/perpendicular/collinear/equal_length take segments; angle is directed from a to b. concentric accepts circular or elliptic curves. equal_radius is circular only. on_curve and midpoint take point,curve. symmetric uses a segment axis. Optional origin,u,v or frame=datum(...) defines placement. Inspect query {kind:sketch,name:s} for diagnostics."
        }
        "profiles" => {
            "XY closed loops. circle requires r or d. ellipse(major,minor,angle=0) takes semi-axes in mm (major >= minor > 0) and major axis angle in degrees from +X. profile([(0,0),line((5,0)),arc((6,2),(5,4)),(0,4)]). extrude(profile,h,axis=z) from 0. pocket and revolve require local z=0. revolve uses (radius,height), angle=360, axis=z. sweep(profile,path([start,line(end),arc(mid,end)])) uses local XY and a tangent path. closed=true requires an explicit tangent return and matching frame. Initial X: xdir projected normal to path OR guide=path(...) at equal arc length fractions. twist=degrees adds right-hand rotation along travel (±1440). On open paths replace profile with [station(rect(6,3),0),station(rect(4,2),1)] (2..32 rising t, same ordered edges and arc spans); smooth=true eases size changes to zero slope at stations. Hole matching as for loft. loft([section(circle(4)),section(circle(2),datum((0,0,8)))],ruled=true) uses 2..32 sections. Same hole count required. One hole is implicit; multiple holes match identical local curve ID sets or give section(s,holes=[a,b]) on every section, one curve per hole in matching order."
        }
        "features" => {
            "Pipe onto solid. face=top|bottom|front|back|left|right. Keep entry strictly inside material, clear of edges and openings. depth=through or positive mm with intact floor. Pocket profiles use local z=0. Use cut for openings. hole: cbore and cbdepth for counterbore; csink and angle=90 for countersink with a straight bore below the cone. slot(length,width). pocket(rect(w,l),depth). tag=name for edge history. shell(t,open=top,side=inward): positive wall, inward|outward, sharp joins. open accepts a face name, faces(normal=(0,0,-1)) or [top,bottom]."
        }
        "patterns" => {
            "at=point or list or pattern, 1..1024 distinct positions. Every tool must have an effect. linear starts at origin; grid spans dx,dy centered; radial angle=0 start. rotate(axis,degrees); mirror plane normal; align(axis,min|center|max,value)."
        }
        "selectors" => {
            "vertical horizontal top_outer top_inner bottom_outer bottom_inner top bottom all. edges(axis=z,length>20); type=line|circle|ellipse, major_radius/minor_radius filter elliptic edges, adjacent=plane|cylinder, from=tag matches any retained origin, unique=true requires one match. Numeric filters support < <= > >= =. shell openings: named extreme planes or faces(normal=z,area=120) with unique=true by default; use unique=false for all matches. normal is directed, axis unsigned; use x/y/z or a triple. Read-only inspect query {kind:faces,type?,radius?,normal?,axis?,x?,y?,z?,area?,wires?,unique?}. Face IDs are revision-local."
        }
        "parameters" => {
            "param name = number; let name = expression; part name = solid. # comments. + - * / ^ pi sqrt sin cos tan abs min max. set changes param only. Forward references OK, no cycles."
        }
        "validation" => {
            "One closed, finite, positive-volume solid per part. Commit checks topology, self-intersection, measurements and feature constraints. Inspect validation for numerical estimates and warnings. Query {kind:interference,a,b} for fixed-pose distance and common volume. lint repeats checks. Failed edits do not commit."
        }
        "export" => {
            ".iforge full source, .step/.stp and .brep exact, .stl mesh, .png quad/front/back/left/right/top/iso. Select part or all. PNG and STEP color each visible part or instance by sorted name before filtering. Re-export stale outputs after edits."
        }
        _ => return None,
    };
    let mut text = intro.to_string();
    for op in OPS.iter().filter(|op| op.topic == topic) {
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
        text.push_str(&format!("\n{prefix}{}({fields})", op.name));
    }
    Some(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    #[test]
    fn every_operation_has_a_unique_documented_signature() {
        let mut names = BTreeSet::new();
        for op in OPS {
            assert!(names.insert(op.name), "{}", op.name);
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
            assert!(spec(op.topic).unwrap().lines().any(|line| {
                line.trim_start_matches("| ")
                    .starts_with(&format!("{}(", op.name))
            }));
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
