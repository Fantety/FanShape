mod budget;
pub use budget::{ResourceBudget, ResourceUsage};
mod arrays;
mod assets;
pub use assets::{Asset, assets};
mod dimensions;
#[doc(hidden)]
pub use dimensions::{RadiusBinding, Ready};
mod function;
mod parser;
pub use function::Function;
pub use parser::patch::{Edit, PatchMap, apply_patch, source_declaration};
mod registry;
mod schedule;
mod template;
use parser::{Def, Expr, Kind};
pub use registry::{operation_spec, spec};
pub use schedule::{Declaration, Reference, SourceGraph};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashSet},
    sync::Arc,
};
pub use template::{RowStep, Site as ExpansionSite};
const MAX_DATUM_DEPTH: usize = 128;
fn datum_depth_error(line: usize, op: &str) -> Error {
    Error::new(
        "E_BUDGET",
        format!("datum evaluation budget: {MAX_DATUM_DEPTH} nested calls"),
    )
    .at(line, op)
    .with_suggestion(
        "shorten the chain of named or inline datums; consumers and aliases do not count",
    )
}
pub type Params = BTreeMap<String, f64>;
pub type Result<T> = std::result::Result<T, Error>;
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Selection {
    pub object_path: String,
    pub candidate_count: usize,
    pub candidates: Vec<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MateDiagnostic {
    pub object_path: String,
    pub mates: Vec<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MachiningDiagnostic {
    pub face: String,
    pub member: usize,
    pub uv: [f64; 2],
    pub entry: [f64; 3],
    pub normal: [f64; 3],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diameter: Option<f64>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArgumentDiagnostic {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub machining: Option<MachiningDiagnostic>,
    pub operation: String,
    pub parameter: String,
    pub expected: String,
    pub actual: String,
    pub example: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Error {
    pub code: String,
    pub line: usize,
    pub feature: String,
    pub reason: Box<str>,
    pub suggestion: Box<str>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub argument: Option<Box<ArgumentDiagnostic>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selection: Option<Box<Selection>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assembly: Option<Box<MateDiagnostic>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<Box<ResourceUsage>>,
}
impl Error {
    pub fn new(code: &str, reason: impl Into<String>) -> Self {
        let suggestion = match code {
            "E_SKETCH" | "E_SKETCH_OPEN" | "E_SKETCH_DEGENERATE" => {
                "inspect the sketch, check endpoints, radii and frame"
            }
            "E_JOINT_LIMIT" => "inspect the joint coordinates and correct the target or limits",
            "E_ASSEMBLY_CONFLICT" => "correct incompatible mates or release a grounded instance",
            "E_ASSEMBLY_CONVERGENCE" => {
                "check mate directions, flip and initial poses; isolate the indicated mates"
            }
            "E_SKETCH_DOF" => "constrain the movable coordinates reported by inspect kind=sketch",
            "E_SKETCH_CONFLICT" => "remove or correct the conflicting dimensions",
            "E_SKETCH_SINGULAR" | "E_SKETCH_CONVERGENCE" => {
                "check initial positions, tangency branches and dimensions"
            }
            "E_SKETCH_REGION" => {
                "inspect sketch regions, separate touching contours or select an outer curve"
            }
            "E_SELECTION" => "inspect edges or faces and refine the selector",
            "E_BOOLEAN_FAILED" => "check tool position, overlap and coincident faces",
            "E_FILLET_FAILED" | "E_CHAMFER_FAILED" => {
                "reduce the size or narrow the edge selection"
            }
            "E_MEASUREMENT" => "review thin or nearly coincident geometry and scale",
            "E_TOPOLOGY" => "check solid connectivity, duplicate instances and touching boundaries",
            "E_BUDGET" => "reduce the reported workload or split it into smaller operations",
            "E_FEATURE_FAILED" => {
                "check workplane, depth, edge clearance and floor, or use cut for openings"
            }
            "E_ASSET" => "check STEP/BREP input, file size and solid validity",
            "E_ASSET_CHANGED" => "recover the original file or explicitly review the new digest",
            "E_KERNEL" => "inspect the last valid design and check the geometry worker",
            "E_EXPORT" => {
                "check paths, extensions and permissions; review exports and failures before retrying"
            }
            "E_DEPENDENCY" => "check names and remove cycles",
            "E_PARSE" => "check ForgeScript syntax and declaration separators; see topic=core",
            _ => {
                "check the reported arguments and values; see topic=core for syntax and query guides"
            }
        };
        Self {
            code: code.into(),
            line: 0,
            feature: String::new(),
            reason: reason.into().into_boxed_str(),
            suggestion: suggestion.into(),
            argument: None,
            selection: None,
            assembly: None,
            usage: None,
        }
    }
    pub fn with_suggestion(mut self, suggestion: &str) -> Self {
        self.suggestion = suggestion.into();
        self
    }
    pub fn selection(
        path: &str,
        count: usize,
        candidates: impl Iterator<Item = String>,
        suggestion: &str,
    ) -> Self {
        let mut e = Self::new(
            "E_SELECTION",
            format!("{path}: expected one match, got {count}"),
        );
        e.suggestion = suggestion.into();
        e.selection = Some(Box::new(Selection {
            object_path: path.into(),
            candidate_count: count,
            candidates: candidates.take(8).collect(),
        }));
        e
    }
    fn parse(line: usize, s: impl Into<String>) -> Self {
        Self::new("E_PARSE", s).at(line, "")
    }
    pub fn at(mut self, line: usize, feature: &str) -> Self {
        if self.line == 0 {
            self.line = line;
            self.feature = feature.chars().take(180).collect()
        }
        self
    }
}
pub fn invalid(s: impl Into<String>) -> Error {
    Error::new("E_TYPE", s)
}
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Function(Arc<Function>),
    Text(String),
    Num(f64),
    Symbol(String),
    List(Arc<Vec<Value>>),
    Call(Arc<Call>),
}
#[derive(Debug, Clone, PartialEq)]
pub struct Call {
    /// Original template and one-based table row, independent of the feature line.
    pub expansion: Option<Arc<ExpansionSite>>,
    /// Height of this datum subtree, zero for non-datum operations.
    pub datum_depth: usize,
    /// Direct source names before folding. Literal symbols are not references.
    pub references: BTreeMap<String, String>,
    pub name: String,
    pub line: usize,
    pub args: BTreeMap<String, Value>,
    pub input: Option<Value>,
}
impl Value {
    fn output(&self) -> Option<registry::Output> {
        if let Self::Call(c) = self {
            registry::lookup(&c.name).map(|op| op.output)
        } else {
            None
        }
    }
    fn is_solid(&self) -> bool {
        matches!(
            self.output(),
            Some(registry::Output::Solid | registry::Output::Feature)
        )
    }
    pub fn text(&self) -> Result<&str> {
        if let Self::Text(s) = self {
            Ok(s)
        } else {
            Err(invalid("expected a string"))
        }
    }
    pub fn num(&self) -> Result<f64> {
        if let Self::Num(n) = self {
            Ok(*n)
        } else {
            Err(invalid("expected a number"))
        }
    }
    pub fn symbol(&self) -> Result<&str> {
        if let Self::Symbol(n) = self {
            Ok(n)
        } else {
            Err(invalid("expected a symbol"))
        }
    }
    pub fn list(&self) -> Result<&[Self]> {
        if let Self::List(v) = self {
            Ok(v)
        } else {
            Err(invalid("expected a list or tuple"))
        }
    }
    pub fn call(&self) -> Result<&Call> {
        if let Self::Call(c) = self {
            Ok(c)
        } else {
            Err(invalid("expected a geometry operation"))
        }
    }
}
fn datum_op(name: &str) -> bool {
    registry::lookup(name).is_some_and(|op| op.output == registry::Output::Datum)
}
impl Call {
    pub fn is_datum(&self) -> bool {
        datum_op(&self.name)
    }
    pub fn arg(&self, n: &str) -> Result<&Value> {
        self.args
            .get(n)
            .ok_or_else(|| invalid(format!("{} requires {n}", self.name)))
    }
    pub fn num(&self, n: &str) -> Result<f64> {
        self.arg(n)?.num()
    }
    pub fn positive(&self, n: &str) -> Result<f64> {
        let x = self.num(n)?;
        if x > 0. {
            Ok(x)
        } else {
            Err(invalid(format!("{n} must be positive")))
        }
    }
    pub fn default_num(&self, n: &str, d: f64) -> Result<f64> {
        self.args.get(n).map(Value::num).unwrap_or(Ok(d))
    }
    pub fn symbol<'a>(&'a self, n: &str, d: &'a str) -> Result<&'a str> {
        self.args.get(n).map(Value::symbol).unwrap_or(Ok(d))
    }
}
pub struct Design {
    pub assets: BTreeMap<String, Asset>,
    pub graph: SourceGraph,
    pub source: String,
    pub params: Params,
    pub parts: BTreeMap<String, Value>,
    pub instances: BTreeMap<String, Value>,
    /// Source-named datum expressions, retained independently of their consumers.
    pub datums: BTreeMap<String, Value>,
    pub paths: BTreeMap<String, Value>,
    /// Named sketches and selected regions share nodes with their actual consumers.
    pub sketches: BTreeMap<String, Value>,
    /// In declaration order for deterministic redundancy diagnostics.
    pub mates: Vec<(String, Value)>,
}
pub fn set(source: &str, changes: &Params) -> Result<String> {
    let defs = parser::parse(source)?;
    let mut edits = vec![];
    for (key, val) in changes {
        let def = defs
            .get(key)
            .filter(|d| d.decl == "param")
            .ok_or_else(|| invalid(format!("not a parameter: {key}")))?;
        if !val.is_finite() {
            return Err(invalid("non-finite parameter"));
        }
        edits.push((def.expr.span.clone(), val.to_string()));
    }
    edits.sort_by_key(|e| e.0.start);
    let mut text = source.to_string();
    for (span, value) in edits.into_iter().rev() {
        text.replace_range(span, &value)
    }
    Ok(text)
}
struct Graph<'a> {
    scope: Option<template::Scope>,
    expansion_budget: usize,
    function_budget: usize,
    defs: &'a BTreeMap<String, Def>,
    radii: BTreeMap<&'a str, &'a RadiusBinding>,
    driven: bool,
    vector_names: HashSet<&'static str>,
    active: HashSet<String>,
    done: BTreeMap<String, Value>,
    depth: usize,
}
fn finite(n: f64) -> Result<Value> {
    if n.is_finite() {
        Ok(Value::Num(n))
    } else {
        Err(invalid("non-finite result or division by zero"))
    }
}
impl<'a> Graph<'a> {
    fn new(defs: &'a BTreeMap<String, Def>) -> Self {
        // Before shorthand was accepted, a let named x/y/z could legally
        // supply a vector in these positions. Keep its identity and geometry.
        // Resolve at most three alias chains; non-lists cannot be vectors.
        let vector_names = ["x", "y", "z"]
            .into_iter()
            .filter(|axis| {
                let mut name = *axis;
                let mut seen = HashSet::new();
                while let Some(d) = defs.get(name) {
                    if d.decl != "let" || !seen.insert(name) {
                        break;
                    }
                    match &d.expr.kind {
                        Kind::List(_) => return true,
                        Kind::Name(next) => name = next,
                        _ => break,
                    }
                }
                false
            })
            .collect();
        Self {
            defs,
            scope: None,
            expansion_budget: 65_536,
            function_budget: 1_048_576,
            radii: BTreeMap::new(),
            driven: false,
            vector_names,
            active: HashSet::new(),
            done: BTreeMap::new(),
            depth: 0,
        }
    }
    fn declared(&self, name: &str) -> bool {
        self.defs.contains_key(name) || self.radii.contains_key(name)
    }
    fn resolve(&mut self, key: &str) -> Result<Value> {
        if let Some(v) = self.done.get(key) {
            return Ok(v.clone());
        }
        let Some(def) = self.defs.get(key) else {
            return match key {
                "pi" => Ok(Value::Num(std::f64::consts::PI)),
                "x" | "y" | "z" | "top" | "bottom" | "left" | "right" | "back" | "front"
                | "through" | "horizontal" | "vertical" | "top_outer" | "top_inner"
                | "bottom_inner" | "bottom_outer" | "all" | "center" | "max" | "min" | "line"
                | "circle" | "plane" | "cylinder" | "true" | "false" => {
                    Ok(Value::Symbol(key.into()))
                }
                _ => Err(Error::new("E_DEPENDENCY", format!("undefined name: {key}"))),
            };
        };
        if def.decl == "template" {
            return Err(invalid(format!(
                "{key} is a solid template; supply its arguments"
            )));
        }
        if !self.active.insert(key.into()) {
            return Err(Error::new(
                "E_DEPENDENCY",
                format!("circular dependency: {key}"),
            ));
        }
        let v = if def.formals.is_empty() {
            self.eval(&def.expr)?
        } else {
            let f = Function::compile(self, key, def).map_err(|e| e.at(def.line, key))?;
            self.charge_math(f.cost())?;
            Value::Function(Arc::new(f))
        };
        self.active.remove(key);
        self.done.insert(key.into(), v.clone());
        Ok(v)
    }
    fn eval(&mut self, e: &Expr) -> Result<Value> {
        if self.scope.is_some() {
            self.expansion_budget = self.expansion_budget.checked_sub(1).ok_or_else(|| {
                Error::new(
                    "E_BUDGET",
                    "template expansion exceeds 65536 expression visits",
                )
            })?;
        }
        self.depth += 1;
        if self.depth > 128 {
            return Err(invalid("dependency depth limit"));
        }
        let r = self.eval_inner(e).map_err(|err| err.at(e.line, ""));
        self.depth -= 1;
        r
    }
    // Bound consumed coordinates and dimensions, not arithmetic intermediates
    // (a squared length may be large even for a perfectly valid result).
    fn argument(&mut self, e: &Expr) -> Result<Value> {
        let v = self.eval(e)?;
        if self.driven && matches!(v, Value::Num(n) if n.abs() > 1e9) {
            return Err(invalid("geometry-driven argument outside ±1e9").at(e.line, ""));
        }
        Ok(v)
    }
    fn eval_inner(&mut self, e: &Expr) -> Result<Value> {
        match &e.kind {
            Kind::Name(s) => {
                if let Some(scope) = &self.scope {
                    if let Some(v) = scope.locals.get(s) {
                        return Ok(v.clone());
                    }
                    let v = self.resolve(s)?;
                    if !matches!(v, Value::Num(_) | Value::Function(_) | Value::Symbol(_)) {
                        return Err(invalid(
                            "templates may only capture numbers and numeric functions",
                        ));
                    }
                    Ok(v)
                } else {
                    self.resolve(s)
                }
            }
            Kind::Text(s) => Ok(Value::Text(s.clone())),
            Kind::Number(n) => finite(*n),
            Kind::List(v) => Ok(Value::List(Arc::new(
                v.iter().map(|x| self.argument(x)).collect::<Result<_>>()?,
            ))),
            Kind::Binary('|', a, b) => {
                let input = self.eval(a)?;
                if let Kind::Call(n, args) = &b.kind {
                    self.call(n, args, b.line, Some(input))
                        .map_err(|err| err.at(b.line, n))
                } else {
                    Err(invalid("expected operation after |"))
                }
            }
            Kind::Binary(op, a, b) => {
                let a = self.eval(a)?.num()?;
                let b = self.eval(b)?.num()?;
                finite(function::binary(*op, a, b))
            }
            Kind::Call(n, args) => self.call(n, args, e.line, None),
        }
    }
    fn call(
        &mut self,
        n: &str,
        args: &[(String, Expr)],
        line: usize,
        input: Option<Value>,
    ) -> Result<Value> {
        // Bind nested arguments in postorder so inline and named datums share
        // the same height check. The core evaluates each numeric frame once.
        let mut ready = BTreeMap::new();
        if datum_op(n) {
            let mut pending: Vec<_> = args.iter().map(|(_, arg)| (arg, false)).collect();
            while let Some((expr, expanded)) = pending.pop() {
                if let Kind::Call(op, children) = &expr.kind
                    && datum_op(op)
                {
                    if expanded {
                        let v = self
                            .bind(op, children, expr.line, None, &mut ready)
                            .map_err(|err| err.at(expr.line, op))?;
                        ready.insert(expr.span.start, v);
                    } else {
                        pending.push((expr, true));
                        pending.extend(children.iter().map(|(_, child)| (child, false)));
                    }
                }
            }
        }
        self.bind(n, args, line, input, &mut ready)
    }
    fn bind(
        &mut self,
        n: &str,
        args: &[(String, Expr)],
        line: usize,
        input: Option<Value>,
        ready: &mut BTreeMap<usize, Value>,
    ) -> Result<Value> {
        if self.defs.get(n).is_some_and(|d| d.decl == "template") {
            if input.is_some() || args.iter().any(|(k, _)| !k.is_empty()) {
                return Err(invalid(
                    "templates are solid expressions with positional arguments",
                ));
            }
            let values = args
                .iter()
                .map(|(_, e)| self.argument(e))
                .collect::<Result<Vec<_>>>()?;
            return self.instantiate(n, &values, line, None);
        }
        if function::builtin(n) || self.defs.get(n).is_some_and(|d| !d.formals.is_empty()) {
            if input.is_some() || args.iter().any(|(k, _)| !k.is_empty()) {
                return Err(invalid("positional math arguments only"));
            }
            let v = args
                .iter()
                .map(|(_, a)| self.eval(a)?.num())
                .collect::<Result<Vec<_>>>()?;
            if function::builtin(n) {
                return finite(function::math(n, &v)?);
            }
            let Value::Function(f) = self.resolve(n)? else {
                unreachable!()
            };
            self.charge_math(f.cost())?;
            let point = f.evaluate(&v)?;
            return Ok(if f.dimension() == 1 {
                Value::Num(point[0])
            } else {
                Value::List(Arc::new(
                    point[..f.dimension()]
                        .iter()
                        .copied()
                        .map(Value::Num)
                        .collect(),
                ))
            });
        }
        let op = registry::lookup(n).ok_or_else(|| invalid(format!("unknown operation: {n}")))?;
        if op.pipe() != input.is_some() || input.as_ref().is_some_and(|v| !v.is_solid()) {
            return Err(invalid(format!("{n}: incorrect use of solid pipeline")));
        }
        let mut mapped = BTreeMap::new();
        let mut references = BTreeMap::new();
        let mut kw = false;
        for (i, (key, expr)) in args.iter().enumerate() {
            let (key, param) = if key.is_empty() {
                if kw {
                    return Err(invalid("positional argument after keyword"));
                }
                let p = op
                    .params
                    .get(i)
                    .ok_or_else(|| invalid("too many arguments"))?;
                (p.name, p)
            } else {
                kw = true;
                (key.as_str(), op.parameter(key)?)
            };
            if mapped.contains_key(key) {
                return Err(invalid(format!("{n}: duplicate argument {key}")));
            }
            if matches!(n, "datum_plane" | "datum_axis" | "datum_child")
                && key == "part"
                && !matches!(&expr.kind, Kind::Name(s) if self.defs.get(s).is_some_and(|d| matches!(d.decl.as_str(), "part"|"external")))
            {
                return Err(Error::new(
                    "E_DEPENDENCY",
                    "geometry datum requires a named part definition",
                )
                .at(line, n));
            }
            if let Kind::Name(s) = &expr.kind
                && !param.literal_in(n, s, self)
                && self.declared(s)
                && !self
                    .scope
                    .as_ref()
                    .is_some_and(|t| t.locals.contains_key(s))
            {
                references.insert(key.into(), s.clone());
            }
            let v = match &expr.kind {
                Kind::Name(sym) if param.literal_in(n, sym, self) => Value::Symbol(sym.clone()),
                Kind::List(items) if param.opening_list() => {
                    let openings = items
                        .iter()
                        .map(|item| match &item.kind {
                            Kind::Name(sym) if param.literal(sym) => Ok(Value::Symbol(sym.clone())),
                            _ => self.eval(item),
                        })
                        .collect::<Result<_>>()?;
                    Value::List(Arc::new(openings))
                }
                Kind::List(items) if param.literal_list() => {
                    // Sketch IDs are local literals even when a parameter or let
                    // with the same spelling exists in the surrounding program.
                    let ids = items
                        .iter()
                        .map(|item| match &item.kind {
                            Kind::Name(id) => Ok(Value::Symbol(id.clone())),
                            _ => Err(param
                                .type_error(op, "list containing a non-identifier".into())
                                .at(item.line, n)),
                        })
                        .collect::<Result<_>>()?;
                    Value::List(Arc::new(ids))
                }
                _ if param.literal_list() => {
                    let actual = match expr.kind {
                        Kind::Name(_) => "identifier",
                        Kind::Number(_) => "number",
                        _ => "expression",
                    };
                    return Err(param.type_error(op, actual.into()).at(expr.line, n));
                }
                _ => match ready.remove(&expr.span.start) {
                    Some(v) => v,
                    None => self.argument(expr)?,
                },
            };
            if !param.accepts(&v) {
                return Err(param.mismatch(op, Some(&v)).at(expr.line, n));
            }
            mapped.insert(key.into(), v);
        }
        op.check(&mapped).map_err(|e| e.at(line, n))?;
        if n == "fuse_rows" {
            return self.fuse_rows(mapped["shape"].symbol()?, mapped["rows"].list()?, line);
        }
        if matches!(n, "profile" | "path" | "surface") {
            function::check_geometry(n, &mapped).map_err(|e| e.at(line, n))?;
        }
        if n.starts_with("mate_") {
            let has = |key: &str| mapped.contains_key(key);
            if has("fa") || has("fb") {
                if !has("fa") || !has("fb") || ["pa", "pb", "da", "db"].into_iter().any(has) {
                    return Err(invalid(
                        "use fa and fb together instead of point/direction arguments",
                    ));
                }
            } else if !matches!(n, "mate_point" | "mate_distance")
                && (!has("da") || (n != "mate_offset" && !has("db")))
            {
                return Err(invalid("expected local directions or paired fa and fb"));
            }
        }
        if n == "datum" {
            let space = mapped
                .get("space")
                .map(Value::symbol)
                .transpose()?
                .unwrap_or("consumer_defined");
            let owner = mapped.get("owner").map(Value::symbol).transpose()?;
            match (space, owner) {
                ("world" | "consumer_defined", None) => (),
                ("part" | "instance", Some(name)) => {
                    if !self.defs.get(name).is_some_and(|d| {
                        d.decl == space || (space == "part" && d.decl == "external")
                    }) {
                        return Err(Error::new(
                            "E_DEPENDENCY",
                            format!("expected {space} owner: {name}"),
                        )
                        .at(line, n));
                    }
                }
                _ => {
                    let msg = "datum: use space=world/consumer_defined without owner, or space=part/instance with owner";
                    return Err(invalid(msg).at(line, n));
                }
            }
        }
        // Reject as we bind, before a pathological chain of Arcs can form.
        // Even an iterative evaluator would otherwise recurse during Drop.
        let datum_depth = if op.output == registry::Output::Datum {
            let height = 1 + mapped
                .values()
                .filter_map(|v| match v {
                    Value::Call(c) => Some(c.datum_depth),
                    _ => None,
                })
                .max()
                .unwrap_or(0);
            if height > MAX_DATUM_DEPTH {
                return Err(datum_depth_error(line, n));
            }
            height
        } else {
            0
        };
        Ok(Value::Call(Arc::new(Call {
            expansion: self.scope.as_ref().map(|s| s.site.clone()),
            datum_depth,
            name: n.into(),
            line,
            references,
            args: mapped,
            input,
        })))
    }
}
/// Resolve only the requested draft. No part or committed design is needed.
pub fn sketch_draft(source: &str, name: &str) -> Result<Value> {
    Ok(sketch_inputs(source, name)?.0)
}
pub fn sketch_inputs(source: &str, name: &str) -> Result<(Value, BTreeMap<String, Value>)> {
    let defs = parser::parse(source)?;
    if !defs.get(name).is_some_and(|d| d.decl == "let") {
        return Err(invalid(format!("expected let {name} = sketch(...)")));
    }
    let mut graph = Graph::new(&defs);
    let source_graph = SourceGraph::collect(&graph);
    for (key, _) in source_graph.order(Some(name), &graph)? {
        if defs[key].decl == "template" {
            graph.check_template(key)?;
        } else {
            graph.resolve(key)?;
        }
    }
    let value = graph.resolve(name)?;
    if !matches!(
        value.output(),
        Some(registry::Output::Sketch | registry::Output::Region)
    ) {
        return Err(invalid("expected a sketch or selected region"));
    }
    let external = graph
        .done
        .into_iter()
        .filter(|(key, _)| defs[key].decl == "external")
        .collect();
    Ok((value, external))
}
pub fn compile(source: String) -> Result<Design> {
    compile_with_radii(source, &[], |_, _, _| unreachable!())
}

/// Internal staging boundary, not a ForgeScript operation. The host only sees
/// the ready prefix of the design; it cannot supply or mutate parameters.
#[doc(hidden)]
pub fn compile_with_radii(
    source: String,
    radii: &[RadiusBinding],
    mut read: impl FnMut(&RadiusBinding, &Call, Ready<'_>) -> Result<f64>,
) -> Result<Design> {
    let defs = parser::parse(&source)?;
    let assets = assets::validate(&defs)?;
    let mut g = Graph::new(&defs);
    g.register(radii, &assets)?;
    let mut params = Params::new();
    let mut parts = BTreeMap::new();
    let mut instances = BTreeMap::new();
    let mut arrays = vec![];
    let mut datums = BTreeMap::new();
    let mut paths = BTreeMap::new();
    let mut sketches = BTreeMap::new();
    let mut mates = vec![];
    let mut graph = SourceGraph::collect(&g);
    for (key, driven) in graph.order(None, &g)? {
        if let Some(&binding) = g.radii.get(key.as_str()) {
            let selector = g
                .done
                .get(&binding.selector)
                .filter(|v| v.output() == Some(registry::Output::FaceSelector))
                .ok_or_else(|| {
                    invalid("radius requires a named faces selector").at(binding.line, key)
                })?;
            let ready = Ready {
                source: &source,
                parts: &parts,
                assets: &assets,
            };
            let radius =
                read(binding, selector.call()?, ready).map_err(|e| e.at(binding.line, key))?;
            if !RadiusBinding::valid(radius) {
                return Err(Error::new(
                    "E_MEASUREMENT",
                    "expected a cylinder radius in (0, 1e9] mm",
                )
                .at(binding.line, key));
            }
            g.done.insert(key.clone(), Value::Num(radius));
            continue;
        }
        g.driven = driven;
        let d = &defs[key];
        if d.decl == "template" {
            g.check_template(key)?;
            continue;
        }
        let v = g.resolve(key)?;
        match d.decl.as_str() {
            "param" => {
                params.insert(key.clone(), v.num().map_err(|e| e.at(d.expr.line, key))?);
            }
            "external" => {
                parts.insert(key.clone(), v);
            }
            "part" => {
                if !v.is_solid() {
                    return Err(invalid("part requires a solid").at(d.expr.line, key));
                }
                parts.insert(key.clone(), v);
            }
            "instance" | "mate" => {
                let instance = d.decl == "instance";
                let expected = if instance {
                    registry::Output::Instance
                } else {
                    registry::Output::Mate
                };
                if v.output() != Some(expected) {
                    return Err(invalid(
                        "instance requires place(...) or place_array(...); mate requires a mate operation",
                    )
                    .at(d.expr.line, key));
                }
                let call = v.call()?;
                if instance {
                    let name = call.arg("part")?.symbol()?;
                    if !defs
                        .get(name)
                        .is_some_and(|def| matches!(def.decl.as_str(), "part" | "external"))
                    {
                        return Err(Error::new("E_DEPENDENCY", format!("expected part: {name}"))
                            .at(d.expr.line, key));
                    }
                    if call.name == "place_array" {
                        arrays.push((key.clone(), v));
                    } else {
                        instances.insert(key.clone(), v);
                    }
                } else {
                    if call.args.get("b") == call.args.get("a") {
                        return Err(
                            invalid("mate requires distinct instances").at(d.expr.line, key)
                        );
                    }
                    mates.push((key.clone(), v));
                }
            }
            "let"
                if matches!(
                    v.output(),
                    Some(registry::Output::Sketch | registry::Output::Region)
                ) =>
            {
                sketches.insert(key.clone(), v);
            }
            "let" if v.output() == Some(registry::Output::Datum) => {
                datums.insert(key.clone(), v);
            }
            "let" if v.output() == Some(registry::Output::Path) => {
                paths.insert(key.clone(), v);
            }
            _ => (),
        }
    }
    for (key, v) in arrays {
        let call = v.call()?;
        arrays::expand(&key, call, &mut instances, &defs, &mut graph)
            .map_err(|e| e.at(call.line, &key))?;
    }
    for (key, mate) in &mates {
        let c = mate.call()?;
        for field in ["a", "b"] {
            if let Some(v) = c.args.get(field) {
                let name = v.symbol()?;
                if !instances.contains_key(name) {
                    return Err(
                        Error::new("E_DEPENDENCY", format!("expected instance: {name}"))
                            .at(c.line, key),
                    );
                }
            }
        }
    }
    mates.sort_by_key(|(key, _)| defs[key].expr.span.start);
    if parts.is_empty() || (instances.is_empty() && parts.values().all(|v| !v.is_solid())) {
        return Err(invalid("declare at least one part"));
    }
    Ok(Design {
        assets,
        graph,
        source,
        params,
        parts,
        instances,
        datums,
        paths,
        sketches,
        mates,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn assembly_references_are_typed_declarations_not_geometry_aliases() {
        let d = compile(
            "mate anchor=ground(x); instance x=place(y,axis=z); param z=5;part y=box(1,2,z)".into(),
        )
        .unwrap();
        assert_eq!(
            d.instances["x"].call().unwrap().symbol("axis", "").unwrap(),
            "z"
        );
        assert_eq!(d.mates[0].0, "anchor");
        for bad in [
            "instance i=p",
            "instance i=place(missing)",
            "mate m=ground(p)",
            "mate m=place(p)",
            "part q=place(p)",
            "instance i=place(p);part q=i|move(1,0,0)",
            "instance i=place(p);mate m=mate_point(i,i)",
            "instance i=place(p);mate m=mate_axis(i,p,x,z)",
            "instance i=place(p,axis=3)",
            "instance i=place(p);instance j=place(i)",
            "instance i=place(p);mate m=mate_point(i,missing)",
        ] {
            assert!(compile(format!("part p=cyl(3,5);{bad}")).is_err(), "{bad}");
        }
    }
    #[test]
    fn named_datums_preserve_forward_references_and_enforce_typed_inputs() {
        let d = compile("let pose=datum_align(local,target); let target=datum_relative(local,offset=(4,0,0),axis=x,angle=30); let local=datum((0,0,0)); let alias=pose; part p=box(1,2,3); instance i=place(p,frame=alias)".into()).unwrap();
        assert_eq!(d.datums.len(), 4);
        assert_eq!(d.datums["pose"], d.datums["alias"]);
        for bad in [
            "let d=datum_relative(1)",
            "let d=datum_relative(datum((0,0,0)),axis=(1,2))",
            "let d=datum_relative(datum((0,0,0)),axis=plane)",
            "let d=datum_relative(datum((0,0,0)),angle=x)",
            "let d=datum_relative(datum((0,0,0)),at=(1,2,3))",
            "let d=datum_align(datum((0,0,0)),circle(2))",
            "let d=datum_align(datum((0,0,0)))",
            "instance i=place(p,frame=circle(2))",
        ] {
            assert!(
                compile(format!("part p=box(1,2,3);{bad}")).is_err(),
                "{bad}"
            );
        }
        let err = compile(
            "part p=box(1,2,3);let a=datum_relative(b);let b=datum_align(a,datum((0,0,0)))".into(),
        )
        .err()
        .unwrap();
        assert_eq!(err.code, "E_DEPENDENCY");
        // Direction literals must not accidentally resolve parameters with axis names.
        let d = compile(
            "param x=42;let d=datum_relative(datum((0,0,0)),axis=x);part p=box(1,2,x)".into(),
        )
        .unwrap();
        assert_eq!(
            d.datums["d"].call().unwrap().symbol("axis", "").unwrap(),
            "x"
        );
    }
    #[test]
    fn vector_variables_named_like_axes_keep_their_value_in_legacy_slots() {
        let d=compile("let f=datum((0,0,0),u=x,v=z);let x=side;let side=(0,1,0);param z=9;part p=box(1,2,z);instance a=place(p,axis=x)".into()).unwrap();
        let f = d.datums["f"].call().unwrap();
        assert_eq!(f.arg("u").unwrap().list().unwrap()[1], Value::Num(1.));
        assert_eq!(f.symbol("v", "").unwrap(), "z");
        assert!(d.graph.edges.iter().any(|e| e.from == "f" && e.to == "x"));
        assert!(!d.graph.edges.iter().any(|e| e.from == "f" && e.to == "z"));
        assert_eq!(
            d.instances["a"].call().unwrap().symbol("axis", "").unwrap(),
            "x"
        );
    }
    #[test]
    fn parameter_diagnostics_cover_direction_shape_scalar_and_local_roles() {
        for (src, op, field, actual, example) in [
            (
                "let f=datum((0,0,0),u=(1,0))",
                "datum",
                "u",
                "list[2]",
                "u=(1,0,0)",
            ),
            (
                "let f=datum((0,0,0),v=(1,0,true))",
                "datum",
                "v",
                "list[3] with non-numeric component",
                "v=(0,1,0)",
            ),
            (
                "let f=datum(x)",
                "datum",
                "origin",
                "symbol x",
                "origin=(0,0,0)",
            ),
            (
                "let f=datum_relative(circle(2))",
                "datum_relative",
                "base",
                "Profile (circle)",
                "base=datum((0,0,0))",
            ),
            (
                "let f=rigid([a,1])",
                "rigid",
                "members",
                "list containing a non-identifier",
                "members=[a,b]",
            ),
            ("part b=box(1,2)", "box", "h", "missing", "h=5"),
            ("part b=box(1,2,true)", "box", "h", "symbol true", "h=5"),
            (
                "part b=box(1,2,3)|mirror(axis=(1,0,0))",
                "mirror",
                "axis",
                "list[3]",
                "axis=z",
            ),
        ] {
            let err = compile(format!("part p=box(1,2,3)\n{src}")).err().unwrap();
            assert_eq!(err.code, "E_TYPE", "{src}");
            assert_eq!(err.line, 2);
            let argument = err.argument.unwrap();
            assert_eq!(argument.operation, op);
            assert_eq!(argument.parameter, field);
            assert_eq!(argument.actual, actual);
            assert_eq!(argument.example, example);
            assert!(err.reason.contains(&argument.expected));
            assert!(err.suggestion.contains(example));
        }
    }
    #[test]
    fn changes() {
        let s = "# 尺寸\nparam t = 3 # mm\nparam b=2^3+sin(90)+t\npart a=box(2, b,t)";
        let updated = set(s, &Params::from([("t".into(), 4.)])).unwrap();
        assert_eq!(updated, s.replace("3 #", "4 #"));
        assert_eq!(compile(updated).unwrap().params["b"], 13.)
    }
    #[test]
    fn errors() {
        for s in [
            "part a=box(b,1,2)\nlet b=a",
            "param t=NaN; part a=box(1,1,1)",
            "part x=box(foo,1,1)",
            "part x=exec(hi)",
            "part a=box(1/0,2,3)",
            "part x=box(",
            "part bad=linear(2,(1,2))",
            "let bad=cyl(d=2); part ok=box(1,2,3)",
            "part bad=extrude(box(3,3,3),1)",
            "part bad=box(1,2,3)|add(rect(1,1))",
            "part bad=box(1,2,3)|rotate(bogus,90)",
        ] {
            assert!(compile(s.into()).is_err(), "{s}")
        }
    }
}

#[cfg(test)]
mod sketch_tests {
    use super::*;
    #[test]
    fn local_names_and_draft_resolution() {
        let s = "param o=12; let s=sketch([pt(o,1,2)],[scircle(c,o,3)],[fix(o,0,0),radius(c,o)])";
        let v = sketch_draft(s, "s").unwrap();
        let sketch = v.call().unwrap();
        let r = sketch.arg("constraints").unwrap().list().unwrap()[1]
            .call()
            .unwrap();
        assert_eq!(r.num("value").unwrap(), 12.);
        assert_eq!(r.symbol("id", "").unwrap(), "c");
        assert!(compile(s.into()).is_err());
        assert!(compile(format!("{s}; part p=extrude(s,4)")).is_ok());
        assert!(
            spec("sketches")
                .unwrap()
                .contains("sarc(id,a,b,center,clockwise?,construction?)")
        );
        for invalid in [
            "pt(p,0)",
            "scircle(c,o,2,construction=yes)",
            "ellipse(10)",
            "sellipse(c,o,2,3)",
            "selliptic_arc(c,a,b,o,t,2,clockwise=left)",
            "minor_radius(c)",
            "major_radius(c,abc)",
            "equal_axes(c,2)",
            "segment(l,1,2)",
            "sketch([],1)",
            "direction(a,b)",
            "region(circle(2),rim)",
            "angle(a,b)",
            "loft([circle(2)])",
            "loft([],ruled=maybe)",
            "section(circle(2),frame=(0,0,0))",
            "sweep(rect(2,2),profile([(1,2),(2,2),(2,1)]))",
            "symmetric(a,b,2)",
            "arc_length(a)",
            "arc_length(1,2)",
            "rigid(a)",
            "rigid([])",
            "rigid([a,2])",
            "rigid([a,b+1])",
            "fix(a,0,0,x=1)",
        ] {
            assert!(
                compile(format!("let s={invalid}; part p=box(1,2,3)")).is_err(),
                "{invalid}"
            );
        }
    }
}
