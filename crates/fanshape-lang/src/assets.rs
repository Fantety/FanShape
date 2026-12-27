//! Asset identity must be literal: changing a parameter cannot change which file is read.
use super::*;
use std::ops::Range;
#[derive(Debug, Clone, Serialize)]
pub struct Asset {
    pub path: String,
    pub sha256: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub member: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub part: Option<String>,
    pub assembly: bool,
    pub line: usize,
    #[serde(skip)]
    pub spans: BTreeMap<String, Range<usize>>,
}
impl Asset {
    pub fn format(&self) -> &'static str {
        match self
            .path
            .rsplit('.')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str()
        {
            "step" | "stp" => "step",
            "brep" => "brep",
            "iforge" => "iforge",
            _ => "",
        }
    }
    pub fn key(&self) -> String {
        format!(
            "{}:{}:{}",
            self.format(),
            self.sha256,
            self.member
                .map(|i| i.to_string())
                .or_else(|| self.part.clone())
                .unwrap_or_else(|| "*".into())
        )
    }
    fn parse(expr: &Expr) -> Result<Self> {
        let Kind::Call(op, args) = &expr.kind else {
            return Err(invalid("expected asset(...)"));
        };
        if op != "asset" {
            return Err(invalid("expected external name = asset(...)"));
        }
        let mut a = Self {
            path: String::new(),
            sha256: String::new(),
            member: None,
            part: None,
            assembly: false,
            line: expr.line,
            spans: BTreeMap::new(),
        };
        for (i, (name, v)) in args.iter().enumerate() {
            let key = if name.is_empty() && i == 0 {
                "path"
            } else {
                name.as_str()
            };
            if a.spans.insert(key.into(), v.span.clone()).is_some() {
                return Err(invalid("duplicate asset argument"));
            }
            match (key, &v.kind) {
                ("path", Kind::Text(s)) => a.path = s.clone(),
                ("sha256", Kind::Text(s)) => a.sha256 = s.to_ascii_lowercase(),
                ("member", Kind::Number(n))
                    if n.fract() == 0. && (1.0..=f64::from(u32::MAX)).contains(n) =>
                {
                    a.member = Some(*n as u32)
                }
                ("part", Kind::Text(s))
                    if !s.is_empty()
                        && s.len() <= 128
                        && s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_') =>
                {
                    a.part = Some(s.clone())
                }
                ("assembly", Kind::Name(s)) if s == "true" => a.assembly = true,
                _ => return Err(invalid(format!("asset: invalid literal argument {key}"))),
            }
        }
        if a.path.contains('\0')
            || a.path.len() > 32768
            || a.format().is_empty()
            || a.sha256.len() != 64
            || !a.sha256.bytes().all(|c| c.is_ascii_hexdigit())
        {
            return Err(invalid(
                "asset requires STEP/STP/BREP/iforge path and 64 hex sha256",
            ));
        }
        registry::lookup("asset")
            .expect("registered asset")
            .check(&a.spans)?;
        if !a.assembly && (a.format() == "iforge") != a.part.is_some() {
            return Err(invalid("asset: selector does not match file format")
                .with_suggestion("use member for CAD, part for .iforge, or assembly=true for a rigid group (topic=assets)"));
        }
        Ok(a)
    }
}
pub fn assets(source: &str) -> Result<BTreeMap<String, Asset>> {
    validate(&parser::parse(source)?)
}
pub(super) fn validate(defs: &BTreeMap<String, Def>) -> Result<BTreeMap<String, Asset>> {
    let mut out = BTreeMap::new();
    for (name, d) in defs {
        if d.decl == "external" {
            out.insert(
                name.clone(),
                Asset::parse(&d.expr).map_err(|e| e.at(d.line, name))?,
            );
            continue;
        }
        let mut stack = vec![&d.expr];
        while let Some(e) = stack.pop() {
            match &e.kind {
                Kind::Call(op, args) => {
                    if op == "asset" {
                        return Err(
                            invalid("asset requires an external declaration").at(e.line, name)
                        );
                    }
                    stack.extend(args.iter().map(|(_, v)| v));
                }
                Kind::List(v) => stack.extend(v),
                Kind::Binary(_, a, b) => {
                    stack.push(a);
                    stack.push(b);
                }
                _ => (),
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn external_identity_is_literal_and_geometry_is_read_only() {
        let lock = "a1".repeat(32);
        let source =
            format!(r#"external a=asset("部件 A/\\quoted\" #.stp",member=1,sha256="{lock}");"#);
        let refs = assets(&source).unwrap();
        assert_eq!(refs["a"].path, "部件 A/\\quoted\" #.stp");
        assert_eq!(refs["a"].format(), "step");
        compile(source.clone() + "instance pin=place(a)").unwrap();
        for tail in [
            "part b=a",
            "part b=a|move(1,0,0)",
            "part b=box(1,1,1)|cut(a)",
            "let alias=a;part b=box(1,1,1)|add(alias)",
            "let alias=a;instance x=place(alias)",
            "part b=a|fillet(vertical,1)",
            "part b=a|hole(d=3)",
        ] {
            assert!(compile(source.clone() + tail).is_err(), "{tail}");
        }
        for bad in [
            source.replace("member=1", "member=0"),
            source.replace("member=1", "member=1.5"),
            source.replace("member=1", "member=1+0"),
            source.replace("member=1", "member=1,assembly=true"),
            source.replace(".stp", ".iforge"),
            source.replace(".stp", ".stl"),
            source.replace(&lock, "abc"),
            source.replace(&lock, &"g".repeat(64)),
            source.replace("external", "let"),
        ] {
            assert!(compile(bad.clone() + "part b=cyl(2,3)").is_err(), "{bad}");
        }
    }
}
