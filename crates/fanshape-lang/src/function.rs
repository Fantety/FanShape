//! Pure numeric functions compile once to bounded straight-line registers.
//! Calls are inlined by remapping operand indices, never by textual substitution.
use super::*;

pub(super) fn builtin(n: &str) -> bool {
    matches!(n, "sin" | "cos" | "tan" | "abs" | "min" | "max" | "sqrt")
}
pub(super) fn binary(op: char, a: f64, b: f64) -> f64 {
    match op {
        '+' => a + b,
        '-' => a - b,
        '*' => a * b,
        '/' => a / b,
        '^' => a.powf(b),
        _ => unreachable!(),
    }
}
pub(super) fn math(name: &str, args: &[f64]) -> Result<f64> {
    Ok(match (name, args) {
        ("sin", [x]) => x.to_radians().sin(),
        ("cos", [x]) => x.to_radians().cos(),
        ("tan", [x]) => x.to_radians().tan(),
        ("abs", [x]) => x.abs(),
        ("sqrt", [x]) => x.sqrt(),
        ("min", [x, y]) => x.min(*y),
        ("max", [x, y]) => x.max(*y),
        _ => return Err(invalid("invalid math argument count")),
    })
}
fn budget() -> Error {
    Error::new("E_BUDGET", "numeric function expansion or evaluation limit")
        .with_suggestion("simplify nested functions")
}
impl Graph<'_> {
    pub(super) fn charge_math(&mut self, n: usize) -> Result<()> {
        self.function_budget = self.function_budget.checked_sub(n).ok_or_else(budget)?;
        Ok(())
    }
}
#[derive(Clone, Debug, PartialEq)]
enum Code {
    Constant(u64),
    Binary(char),
    Math(String),
}
#[derive(Clone, Debug, PartialEq)]
struct Instruction {
    code: Code,
    a: usize,
    b: usize,
    line: usize,
}
#[derive(Debug, PartialEq)]
pub struct Function {
    pub name: String,
    formals: Vec<String>,
    code: Vec<Instruction>,
    output: Vec<usize>,
    depth: usize,
}
impl Function {
    /// Reuse sampled geometry across source moves, but preserve the function
    /// identity in fit evidence, operand order, captured values and cost.
    pub fn same_program(&self, other: &Self) -> bool {
        self.name == other.name
            && self.formals == other.formals
            && self.output == other.output
            && self.depth == other.depth
            && self.code.len() == other.code.len()
            && self
                .code
                .iter()
                .zip(&other.code)
                .all(|(x, y)| x.code == y.code && x.a == y.a && x.b == y.b)
    }
    pub fn cost(&self) -> usize {
        self.code.len() + self.formals.len()
    }
    pub fn dimension(&self) -> usize {
        self.output.len()
    }
    pub fn evaluate(&self, args: &[f64]) -> Result<[f64; 3]> {
        if args.len() != self.formals.len() {
            return Err(invalid(format!(
                "{} expects {} arguments",
                self.name,
                self.formals.len()
            )));
        }
        let mut regs = Vec::with_capacity(self.cost());
        regs.extend_from_slice(args);
        for i in &self.code {
            let x = match &i.code {
                Code::Constant(bits) => f64::from_bits(*bits),
                Code::Binary(op) => binary(*op, regs[i.a], regs[i.b]),
                Code::Math(n) if matches!(n.as_str(), "min" | "max") => {
                    math(n, &[regs[i.a], regs[i.b]])?
                }
                Code::Math(n) => math(n, &[regs[i.a]])?,
            };
            if !x.is_finite() {
                return Err(invalid(format!(
                    "{}({args:?}): non-finite result or division by zero in {:?}",
                    self.name, i.code
                ))
                .at(i.line, &self.name));
            }
            regs.push(x);
        }
        let mut p = [0.; 3];
        for (v, i) in p.iter_mut().zip(&self.output) {
            *v = regs[*i];
        }
        Ok(p)
    }
    pub(super) fn compile(g: &mut Graph<'_>, name: &str, d: &Def) -> Result<Self> {
        let mut f = Self {
            name: name.into(),
            formals: d.formals.clone(),
            code: vec![],
            output: vec![],
            depth: 1,
        };
        f.output = f.emit(g, &d.expr, 0)?;
        Ok(f)
    }
    fn push(&mut self, i: Instruction) -> Result<usize> {
        let next = self.cost();
        if next >= 4096 {
            return Err(budget());
        }
        self.code.push(i);
        Ok(next)
    }
    fn scalar(&mut self, g: &mut Graph<'_>, e: &Expr, depth: usize) -> Result<usize> {
        match self.emit(g, e, depth)?.as_slice() {
            [i] => Ok(*i),
            _ => Err(invalid("function operand must be a number").at(e.line, &self.name)),
        }
    }
    fn emit(&mut self, g: &mut Graph<'_>, e: &Expr, depth: usize) -> Result<Vec<usize>> {
        if depth > 64 {
            return Err(budget());
        }
        let line = e.line;
        let (code, a, b) = match &e.kind {
            Kind::Number(x) => (Code::Constant(finite(*x)?.num()?.to_bits()), 0, 0),
            Kind::Name(n) => {
                if let Some(i) = self.formals.iter().position(|s| s == n) {
                    return Ok(vec![i]);
                }
                if n != "pi" && !g.declared(n) {
                    return Err(Error::new("E_DEPENDENCY", format!("undefined name: {n}")));
                }
                (Code::Constant(g.resolve(n)?.num()?.to_bits()), 0, 0)
            }
            Kind::List(items) if (2..=3).contains(&items.len()) => {
                return items.iter().map(|v| self.scalar(g, v, depth + 1)).collect();
            }
            Kind::Binary(op, x, y) if *op != '|' => (
                Code::Binary(*op),
                self.scalar(g, x, depth + 1)?,
                self.scalar(g, y, depth + 1)?,
            ),
            Kind::Call(n, args)
                if !self.formals.contains(n) && args.iter().all(|(k, _)| k.is_empty()) =>
            {
                let mut slots = args
                    .iter()
                    .map(|(_, v)| self.scalar(g, v, depth + 1))
                    .collect::<Result<Vec<_>>>()?;
                if builtin(n) {
                    if args.len()
                        != if matches!(n.as_str(), "min" | "max") {
                            2
                        } else {
                            1
                        }
                    {
                        return Err(invalid("invalid math argument count"));
                    }
                    (Code::Math(n.clone()), slots[0], *slots.last().unwrap())
                } else {
                    if !g
                        .defs
                        .get(n)
                        .is_some_and(|d| d.decl == "let" && !d.formals.is_empty())
                    {
                        return Err(invalid(format!("expected a pure math function, got {n}")));
                    }
                    let Value::Function(f) = g.resolve(n)? else {
                        unreachable!()
                    };
                    if slots.len() != f.formals.len() {
                        return Err(invalid(format!("wrong argument count for {n}")));
                    }
                    self.depth = self.depth.max(f.depth + 1);
                    if self.depth > 32 {
                        return Err(budget());
                    }
                    for i in &f.code {
                        slots.push(self.push(Instruction {
                            code: i.code.clone(),
                            a: slots[i.a],
                            b: slots[i.b],
                            line: i.line,
                        })?);
                    }
                    return Ok(f.output.iter().map(|i| slots[*i]).collect());
                }
            }
            _ => {
                return Err(invalid(
                    "pure functions require numbers, a point or positional math calls only",
                ));
            }
        };
        Ok(vec![self.push(Instruction { code, a, b, line })?])
    }
}

pub(super) fn check_geometry(n: &str, args: &BTreeMap<String, Value>) -> Result<()> {
    let surface = n == "surface";
    let Value::Function(f) = &args[if surface { "f" } else { "points" }] else {
        if args.contains_key("t") || args.contains_key("tol") {
            return Err(invalid("t and tol require a function, not a point list"));
        }
        return Ok(());
    };
    let expected = match n {
        "profile" if f.dimension() != 2 => Some("(x,y)"),
        "path" if f.dimension() < 2 => Some("(x,y) or (x,y,z)"),
        "surface" if f.dimension() != 3 => Some("(x,y,z)"),
        _ => None,
    };
    if let Some(shape) = expected {
        return Err(invalid(format!("{n}: {} must return {shape}", f.name)));
    }
    let axes: &[&str] = if surface { &["u", "v"] } else { &["t"] };
    if f.formals.len() != axes.len() {
        return Err(invalid(format!(
            "{n}: {} must take {} arguments",
            f.name,
            axes.len()
        )));
    }
    for &s in axes {
        if !matches!(args.get(s),Some(Value::List(v)) if matches!(v.as_slice(),[Value::Num(a),Value::Num(b)] if a!=b && (b-a).is_finite()))
        {
            return Err(invalid(format!(
                "{n}: expected {s}=(start,end) with distinct finite bounds"
            )));
        }
    }
    if matches!(args.get("tol"),Some(Value::Num(t)) if *t<=0.) {
        return Err(invalid("tol must be positive in mm"));
    }
    if args.contains_key("thickness")
        && (args["thickness"].num()? == 0.
            || matches!(args.get("cap"),Some(Value::Symbol(s)) if s=="true"))
    {
        return Err(invalid("thickness must be nonzero and excludes cap=true"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pure_functions_have_lexical_parameters_and_precise_dependencies() {
        let src = "param t=900;part p=box(width(90),2,3,at=pos(3))
        let pos(t)=(t,scale(t,2),width(30));let width(t)=scale(radius,sin(t));
        let scale(a,b)=a*b;param radius=8";
        let d = compile(src.into()).unwrap();
        let p = d.parts["p"].call().unwrap();
        assert_eq!(p.num("w").unwrap(), 8.);
        assert_eq!(p.arg("at").unwrap().list().unwrap()[1], Value::Num(6.));
        let has = |a: &str, b: &str| d.graph.edges.iter().any(|e| e.from == a && e.to == b);
        assert!(
            has("width", "radius") && has("width", "scale") && has("p", "width") && has("p", "pos")
        );
        assert!(!has("width", "t") && !has("pos", "t"));
        let changed = set(src, &Params::from([("radius".into(), 12.)])).unwrap();
        assert_eq!(
            compile(changed).unwrap().parts["p"]
                .call()
                .unwrap()
                .num("w")
                .unwrap(),
            12.
        );
    }
    #[test]
    fn reject_invalid_functions_before_modeling() {
        for expr in [
            "let f(t)=f(t)",
            "let f(t)=b(t);let b(t)=f(t)",
            "let f(t)=dep;let dep=f(1)",
            "let f(a,a)=a",
            "let f()=1",
            "let sin(x)=x",
            "let box(t)=t",
            "let f(t)=box(t,1,1)",
            "let f(t)=a",
            "let f(t)=unknown",
            "let f(t)=(t,t,t,t)",
            "let f(x)=x;let z=f(1,2)",
            "let f(t)=sqrt(-t);let bad=f(1)",
            "let f(t)=(t,1,2);let bad=profile(f,t=(0,1))",
            "let f(t)=(t,1);let bad=path(f)",
            "let f(t)=(t,1);let bad=path(f,t=(0,0))",
            "let bad=profile([(1,1),(1,0),(0,0)],tol=1)",
            "let f(x,y)=(x,y,0);let bad=surface(f,u=(0,1),v=(0,1),cap=true,thickness=1)",
        ] {
            assert!(
                compile(format!("part a=box(1,1,1);{expr}")).is_err(),
                "{expr}"
            );
        }
        let mut src = "let f0(x)=x+1;part a=box(1,1,1)".to_owned();
        for n in 1..20 {
            src += &format!(";let f{n}(t)=f{}(t)+f{}(t)", n - 1, n - 1);
        }
        assert_eq!(compile(src).err().unwrap().code, "E_BUDGET");
    }
    #[test]
    fn function_patch_and_source_lookup_keep_original_bytes() {
        let source = "part block=box(10,10,5) # base";
        let patch = "let arch(t)=(t,4-t^2)\nextend block | pocket(profile(arch,t=(-2,2)),depth=1)";
        let result = apply_patch(source, patch, &mut PatchMap::default()).unwrap();
        assert_eq!(
            source_declaration(&result, "arch").unwrap().text,
            "let arch(t)=(t,4-t^2)"
        );
        assert!(compile(result).is_ok());
    }
}
