//! Bounded Pratt parser. Keep byte offsets for non-destructive parameter edits.
pub(crate) mod patch;
use super::*;
use std::ops::Range;
#[derive(Clone, Debug)]
pub struct Expr {
    pub line: usize,
    pub span: Range<usize>,
    pub kind: Kind,
}
#[derive(Clone, Debug)]
pub enum Kind {
    Text(String),
    Number(f64),
    Name(String),
    List(Vec<Expr>),
    Binary(char, Box<Expr>, Box<Expr>),
    Call(String, Vec<(String, Expr)>),
}
pub struct Def {
    pub formals: Vec<String>,
    pub start: usize,
    pub line: usize,
    pub decl: String,
    pub expr: Expr,
}
#[derive(Clone)]
struct Token<'a> {
    s: &'a str,
    line: usize,
    start: usize,
}
struct Parser<'a> {
    tokens: Vec<Token<'a>>,
    i: usize,
    depth: usize,
    datum_depth: usize,
}
fn lex(s: &str) -> Result<Vec<Token<'_>>> {
    // Keep byte offsets in the original source for edits, pins and diagnostics.
    let mut i = if s.starts_with('\u{feff}') { 3 } else { 0 };
    let mut line = 1;
    let mut out = vec![];
    let b = s.as_bytes();
    while i < b.len() {
        let start = i;
        let c = b[i];
        i += 1;
        match c {
            b'\n' => {
                line += 1;
                continue;
            }
            b' ' | b'\r' | b'\t' => continue,
            b'"' => {
                while i < b.len() && b[i] != b'"' {
                    if b[i] == b'\\' {
                        i += 1;
                    }
                    if i >= b.len() || b[i] < 32 {
                        return Err(Error::parse(line, "invalid string literal"));
                    }
                    i += 1;
                }
                if i == b.len() {
                    return Err(Error::parse(line, "unterminated string"));
                }
                i += 1;
            }
            b'#' => {
                while i < b.len() && b[i] != b'\n' {
                    i += 1
                }
                continue;
            }
            b'a'..=b'z' | b'A'..=b'Z' | b'_' => {
                while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                    i += 1
                }
            }
            b'0'..=b'9' | b'.' => {
                while i < b.len() && (b[i].is_ascii_digit() || b[i] == b'.') {
                    i += 1
                }
                if matches!(b.get(i), Some(b'e' | b'E')) {
                    i += 1;
                    if matches!(b.get(i), Some(b'-' | b'+')) {
                        i += 1
                    }
                    while i < b.len() && b[i].is_ascii_digit() {
                        i += 1
                    }
                }
            }
            b'<' | b'>' => {
                if b.get(i) == Some(&b'=') {
                    i += 1
                }
            }
            _ if b"=|+-*/^()[],;".contains(&c) => (),
            _ => return Err(Error::parse(line, "unexpected character")),
        };
        out.push(Token {
            s: &s[start..i],
            line,
            start,
        });
        if out.len().is_power_of_two() || out.len().is_multiple_of(4096) {
            let b = ResourceBudget::current();
            b.check(
                "parse",
                "tokens",
                out.len().saturating_mul(std::mem::size_of::<Token>()),
                b.bytes() / 16,
            )?;
        }
    }
    out.push(Token {
        s: "",
        line,
        start: s.len(),
    });
    Ok(out)
}
fn ident(s: &str) -> bool {
    s.as_bytes()
        .first()
        .is_some_and(|c| c.is_ascii_alphabetic() || *c == b'_')
}
impl<'a> Parser<'a> {
    fn token(&self) -> &Token<'a> {
        &self.tokens[self.i]
    }
    fn peek(&self) -> &'a str {
        self.token().s
    }
    fn eat(&mut self, s: &str) -> bool {
        if self.peek() == s {
            self.i += 1;
            true
        } else {
            false
        }
    }
    fn need(&mut self, s: &str) -> Result<()> {
        if self.eat(s) {
            Ok(())
        } else {
            Err(Error::parse(
                self.token().line,
                format!("expected {s}, got '{}'", self.peek()),
            ))
        }
    }
    fn name(&mut self) -> Result<String> {
        let t = self.peek();
        if !ident(t) {
            return Err(Error::parse(self.token().line, "expected identifier"));
        }
        self.i += 1;
        Ok(t.into())
    }
    fn end(&self) -> usize {
        let t = &self.tokens[self.i - 1];
        t.start + t.s.len()
    }
    fn expr(&mut self, min: u8) -> Result<Expr> {
        let Token { s, line, start } = self.token().clone();
        // Keep the original general expression limit independent of the
        // datum budget (including when a consumer wraps the whole chain).
        let datum = ident(s) && self.tokens[self.i + 1].s == "(" && datum_op(s);
        if datum {
            self.datum_depth += 1;
            if self.datum_depth > MAX_DATUM_DEPTH {
                return Err(datum_depth_error(line, s));
            }
        } else {
            self.depth += 1;
        }
        if self.depth > 64 || s.is_empty() {
            return Err(Error::parse(
                line,
                "expected expression or too deeply nested",
            ));
        }
        self.i += 1;
        let kind = match s {
            _ if s.starts_with('"') => Kind::Text(
                serde_json::from_str(s).map_err(|_| Error::parse(line, "invalid string escape"))?,
            ),
            "(" | "[" => {
                let close = if s == "(" { ")" } else { "]" };
                let mut a = vec![];
                while self.peek() != close {
                    a.push(self.expr(0)?);
                    if !self.eat(",") {
                        break;
                    }
                }
                self.need(close)?;
                if s == "(" && a.len() == 1 {
                    a.remove(0).kind
                } else {
                    Kind::List(a)
                }
            }
            "-" | "+" => Kind::Binary(
                s.chars().next().unwrap(),
                Box::new(Expr {
                    line,
                    span: start..start,
                    kind: Kind::Number(0.),
                }),
                Box::new(self.expr(6)?),
            ),
            _ if ident(s) => {
                if self.eat("(") {
                    let mut args = vec![];
                    while self.peek() != ")" {
                        let mut key = String::new();
                        if ident(self.peek())
                            && matches!(self.tokens[self.i + 1].s, "=" | "<" | ">" | "<=" | ">=")
                        {
                            key = self.name()?;
                            let cmp = self.peek();
                            if cmp != "=" {
                                key.push_str(cmp)
                            }
                            self.i += 1;
                        }
                        args.push((key, self.expr(0)?));
                        if !self.eat(",") {
                            break;
                        }
                    }
                    self.need(")")?;
                    Kind::Call(s.into(), args)
                } else {
                    Kind::Name(s.into())
                }
            }
            _ => Kind::Number(
                s.parse()
                    .map_err(|_| Error::parse(line, format!("unexpected token {s}")))?,
            ),
        };
        let mut left = Expr {
            line,
            span: start..self.end(),
            kind,
        };
        let mut ops = 0;
        loop {
            let (l, r) = match self.peek() {
                "|" => (1, 2),
                "+" | "-" => (2, 3),
                "*" | "/" => (4, 5),
                "^" => (7, 7),
                _ => break,
            };
            if l < min {
                break;
            }
            ops += 1;
            if ops > 128 {
                return Err(Error::parse(line, "expression too long"));
            }
            let c = self.peek().chars().next().unwrap();
            self.i += 1;
            let right = self.expr(r)?;
            left = Expr {
                line,
                span: start..self.end(),
                kind: Kind::Binary(c, Box::new(left), Box::new(right)),
            };
        }
        if datum {
            self.datum_depth -= 1;
        } else {
            self.depth -= 1;
        }
        Ok(left)
    }
}
impl<'a> Parser<'a> {
    fn new(s: &'a str) -> Result<Self> {
        ResourceBudget::current().check_source(s.len())?;
        Ok(Self {
            tokens: lex(s)?,
            i: 0,
            depth: 0,
            datum_depth: 0,
        })
    }
    fn declaration(&mut self) -> Result<(String, Def)> {
        let (line, start) = (self.token().line, self.token().start);
        let decl = self.name()?;
        if !matches!(
            decl.as_str(),
            "param" | "let" | "part" | "external" | "instance" | "mate" | "template"
        ) {
            return Err(Error::parse(
                line,
                "expected param, let, template, part, external, instance or mate",
            ));
        }
        let name = self.name()?;
        let mut formals = Vec::new();
        if decl == "template" {
            self.need("(")?;
        }
        if decl == "template" || (decl == "let" && self.eat("(")) {
            // This spelling was a valid numeric function before explicit tables.
            let legacy_function = decl == "let" && name == "fuse_rows";
            if (!legacy_function && registry::lookup(&name).is_some())
                || function::builtin(&name)
                || name == "pi"
            {
                return Err(Error::parse(
                    line,
                    format!("cannot redefine built-in {name}"),
                ));
            }
            formals.push(self.name()?);
            while self.eat(",") {
                if formals.len() >= if decl == "template" { 12 } else { 2 } {
                    return Err(Error::parse(
                        line,
                        "too many parameters (function: 2, template: 12)",
                    ));
                }
                let next = self.name()?;
                if formals.contains(&next) {
                    return Err(Error::parse(line, "duplicate function parameter"));
                }
                formals.push(next);
            }
            self.need(")")?;
        }
        self.need("=")?;
        let expr = self.expr(0)?;
        Ok((
            name,
            Def {
                formals,
                start,
                decl,
                expr,
                line,
            },
        ))
    }
    fn separator(&mut self, line: usize) -> Result<()> {
        if !self.eat(";")
            && !self.peek().is_empty()
            && self.token().line == self.tokens[self.i - 1].line
        {
            return Err(Error::parse(
                line,
                "separate declarations with newline or ;",
            ));
        }
        Ok(())
    }
}
pub fn parse(s: &str) -> Result<BTreeMap<String, Def>> {
    let mut p = Parser::new(s)?;
    let mut defs = BTreeMap::new();
    while !p.peek().is_empty() {
        let (name, def) = p.declaration()?;
        let line = def.line;
        if defs.insert(name.clone(), def).is_some() {
            return Err(Error::parse(line, format!("duplicate name: {name}")));
        }
        p.separator(line)?;
    }
    Ok(defs)
}
