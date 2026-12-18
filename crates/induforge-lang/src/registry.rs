// Argument order in this registry defines the positional syntax and spec output.
pub const OPS: &[(&str, &str, &str)] = &[
    ("core", "box", "w l h at z0"),
    ("core", "cyl", "r h d at z0"),
    ("core", "cone", "r1 r2 h at z0"),
    ("core", "sphere", "r at z0"),
    ("core", "torus", "r tube at z0"),
    ("core", "pipe", "ro ri h at z0"),
    ("core", "add", "tool at tag"),
    ("core", "cut", "tool at tag"),
    ("core", "intersect", "tool tag"),
    (
        "sketches",
        "sketch",
        "points geometry constraints origin u v",
    ),
    ("sketches", "pt", "id x y"),
    ("sketches", "segment", "id a b construction"),
    ("sketches", "sarc", "id a b center clockwise construction"),
    ("sketches", "scircle", "id center initial construction"),
    ("sketches", "fix", "a x y"),
    ("sketches", "horizontal", "a b"),
    ("sketches", "vertical", "a b"),
    ("sketches", "coincident", "a b"),
    ("sketches", "dx", "a b value"),
    ("sketches", "dy", "a b value"),
    ("sketches", "distance", "a b value"),
    ("sketches", "direction", "a b angle"),
    ("sketches", "radius", "id value"),
    ("sketches", "tangent", "a b side internal"),
    ("sketches", "reference", "a b"),
    ("profiles", "circle", "r d"),
    ("profiles", "rect", "w l"),
    ("profiles", "polygon", "points"),
    ("profiles", "profile", "points"),
    ("profiles", "arc", "mid end"),
    ("profiles", "line", "end"),
    ("profiles", "extrude", "profile h axis z0 at"),
    ("profiles", "revolve", "profile angle axis at"),
    (
        "features",
        "hole",
        "d depth at face cbore cbdepth csink angle tag",
    ),
    ("features", "slot", "length width depth at face tag"),
    ("features", "pocket", "profile depth at face tag"),
    ("features", "fillet", "edges r tag"),
    ("features", "chamfer", "edges w tag"),
    ("patterns", "move", "x y z"),
    ("patterns", "rotate", "axis angle"),
    ("patterns", "mirror", "axis"),
    ("patterns", "align", "axis side value"),
    ("patterns", "linear", "n step"),
    ("patterns", "grid", "nx ny dx dy"),
    ("patterns", "radial", "n r angle"),
    (
        "selectors",
        "edges",
        "axis type length radius x y z normal adjacent rim from unique",
    ),
];
// Number of leading required arguments. Radius/diameter alternatives are checked separately.
fn required(name: &str) -> usize {
    match name {
        "sarc" => 4,
        "pt" | "segment" | "scircle" | "fix" | "dx" | "dy" | "distance" | "direction" => 3,
        "sketch" | "horizontal" | "vertical" | "coincident" | "radius" | "tangent"
        | "reference" => 2,
        "box" | "cone" | "pipe" | "move" => 3,
        "torus" | "rect" | "arc" | "extrude" | "slot" | "fillet" | "chamfer" | "linear"
        | "radial" => 2,
        "grid" => 4,
        "cyl" | "circle" | "edges" | "align" | "rotate" | "mirror" => 0,
        _ => 1,
    }
}
pub fn pipe(name: &str) -> bool {
    matches!(
        name,
        "add"
            | "cut"
            | "intersect"
            | "fillet"
            | "chamfer"
            | "move"
            | "rotate"
            | "mirror"
            | "align"
            | "hole"
            | "slot"
            | "pocket"
    )
}
fn mandatory(name: &str, i: usize, key: &str) -> bool {
    i < required(name)
        || matches!(
            (name, key),
            ("cyl", "h") | ("align", "value") | ("rotate", "angle")
        )
}
pub fn check(
    name: &str,
    sig: &str,
    args: &std::collections::BTreeMap<String, super::Value>,
) -> super::Result<()> {
    use super::{Value, invalid};
    for (i, key) in sig.split_whitespace().enumerate() {
        if mandatory(name, i, key) && !args.contains_key(key) {
            return Err(invalid(format!("{name} requires {key}")));
        }
    }
    if matches!(name, "cyl" | "circle") && args.contains_key("r") == args.contains_key("d") {
        return Err(invalid("provide exactly one of r or d"));
    }
    for (key, v) in args {
        let valid = match key.trim_end_matches(['<', '>', '=']) {
            "profile" => {
                matches!(v,Value::Call(c) if matches!(c.name.as_str(),"profile"|"polygon"|"rect"|"circle"|"sketch"))
            }
            "tool" => v.is_solid(),
            "id" | "a" | "b" | "center" => matches!(v, Value::Symbol(_)),
            "construction" | "clockwise" | "internal" => {
                matches!(v, Value::Symbol(s) if matches!(s.as_str(),"true"|"false"))
            }
            "geometry" | "constraints" | "origin" | "u" | "v" | "points" | "mid" | "end"
            | "step" => matches!(v, Value::List(_)),
            "edges" => {
                matches!(v, Value::Symbol(_)) || matches!(v,Value::Call(c) if c.name=="edges")
            }
            "at" => {
                matches!(v, Value::List(_))
                    || matches!(v,Value::Call(c) if matches!(c.name.as_str(),"linear"|"grid"|"radial"))
            }
            "depth" => matches!(v, Value::Num(_)) || matches!(v,Value::Symbol(s) if s=="through"),
            "axis" | "normal" => matches!(v,Value::Symbol(s) if matches!(s.as_str(),"x"|"y"|"z")),
            "unique" | "tag" | "from" | "face" | "side" | "type" | "rim" | "adjacent" => {
                matches!(v, Value::Symbol(_))
            }
            _ => matches!(v, Value::Num(_)),
        };
        if !valid {
            return Err(invalid(format!("{name}: invalid type for {key}")));
        }
    }
    Ok(())
}
pub fn spec(topic: &str) -> Option<String> {
    let intro = match topic {
        "core" => {
            "mm, degrees, Z up. ? = optional field. Centered primitives; at=(x,y,z) or z0=bottom. cyl(r,h) or cyl(d=...,h=...). param t=6; part p=box(80,60,t) | fillet(vertical,3) | hole(d=8). Topics: profiles, sketches, features, patterns, selectors, parameters, validation, export."
        }
        "sketches" => {
            "Local XY. let s=sketch([pt(o,0,0)],[scircle(c,o,4)],[fix(o,0,0),radius(c,5)]); part p=extrude(s,10). Initial values are seeds. IDs are local. Use one closed loop, no auto-close. dx/dy are signed b-a. direction is degrees. tangent side=left|right for directed line, internal=true for circles. Flags true/false. Optional origin,u,v define an extrusion frame. Inspect query {kind:sketch,name:s} for diagnostics."
        }
        "profiles" => {
            "XY closed loops. circle requires r or d. profile([(0,0),line((5,0)),arc((6,2),(5,4)),(0,4)]). extrude(profile,h,axis=z) from 0. pocket and revolve require local z=0. revolve uses (radius,height), angle=360, axis=z."
        }
        "features" => {
            "Pipe onto solid. face=top|bottom|front|back|left|right. Keep entry strictly inside material, clear of edges and openings. depth=through or positive mm with intact floor. Pocket profiles use local z=0. Use cut for openings. hole: cbore and cbdepth for counterbore; csink and angle=90 for countersink with a straight bore below the cone. slot(length,width). pocket(rect(w,l),depth). tag=name for edge history."
        }
        "patterns" => {
            "at=point or list or pattern, 1..1024 distinct positions. Every tool must have an effect. linear starts at origin; grid spans dx,dy centered; radial angle=0 start. rotate(axis,degrees); mirror plane normal; align(axis,min|center|max,value)."
        }
        "selectors" => {
            "vertical horizontal top_outer top_inner bottom_outer bottom_inner top bottom all. edges(axis=z,length>20); type=line|circle, adjacent=plane|cylinder, from=tag matches any retained origin, unique=true requires one match. Numeric filters support < <= > >= =."
        }
        "parameters" => {
            "param name = number; let name = expression; part name = solid. # comments. + - * / ^ pi sqrt sin cos tan abs min max. set changes param only. Forward references OK, no cycles."
        }
        "validation" => {
            "One closed, finite, positive-volume solid per part. Commit checks topology, self-intersection, measurements and feature constraints. Inspect validation for numerical estimates and warnings. lint repeats checks. Failed edits do not commit."
        }
        "export" => {
            ".iforge full source, .step/.stp and .brep exact, .stl mesh, .png quad/front/back/left/right/top/iso. Select part or all. Re-export stale outputs after edits."
        }
        _ => return None,
    };
    let mut text = intro.to_string();
    for &(t, n, args) in OPS {
        if t == topic {
            let fields = args
                .split_whitespace()
                .enumerate()
                .map(|(i, key)| {
                    if mandatory(n, i, key) {
                        key.to_string()
                    } else {
                        format!("{key}?")
                    }
                })
                .collect::<Vec<_>>()
                .join(",");
            let prefix = if pipe(n) { "| " } else { "" };
            text.push_str(&format!("\n{prefix}{n}({fields})"));
        }
    }
    Some(text)
}
