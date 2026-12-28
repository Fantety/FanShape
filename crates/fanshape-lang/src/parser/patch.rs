//! Editing is a separate parser entry point. Never interpret a patch as a design.
use super::*;
use std::collections::BTreeSet;

#[derive(Debug)]
pub struct Edit {
    pub name: String,
    pub kind: String,
    pub patch_line: usize,
    pub fragment: Range<usize>,
    pub candidate: Range<usize>,
    pub line: usize,
    pub last_line: usize,
}

#[derive(Default, Debug)]
pub struct PatchMap {
    pub edits: Vec<Edit>,
    // Positions exist even if the worker rejects the candidate. Never infer a
    // unique operation from a line containing several declarations.
    declarations: Vec<(Range<usize>, String)>,
    composed: bool,
    parsing: Option<String>,
}
#[derive(Default, Serialize)]
pub struct Location<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub patch_line: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_line: Option<usize>,
}
impl PatchMap {
    pub fn locate(&self, error: &Error) -> Location<'_> {
        let line = error.line;
        if !self.composed {
            let mut matches = self.edits.iter().filter(|e| e.patch_line == line);
            return Location {
                target: self.parsing.as_deref().or_else(|| {
                    matches
                        .next()
                        .filter(|_| matches.next().is_none())
                        .map(|e| e.name.as_str())
                }),
                patch_line: (line > 0).then_some(line),
                source_line: None,
            };
        }
        let mut loc = Location {
            source_line: (line > 0).then_some(line),
            ..Default::default()
        };
        let mut decls = self
            .declarations
            .iter()
            .filter(|(lines, _)| lines.contains(&line));
        if let Some((_, name)) = decls.next() {
            if decls.next().is_some() {
                return loc;
            }
            loc.target = Some(name);
        }
        let mut edits = self
            .edits
            .iter()
            .filter(|e| (e.line..=e.last_line).contains(&line));
        if let Some(e) = edits.next()
            && edits.next().is_none()
        {
            loc.target = Some(&e.name);
            loc.patch_line = Some(e.patch_line + line - e.line);
        }
        loc
    }
}

/// Excludes separators and surrounding comments. The caller chooses a display budget.
pub struct SourceDeclaration<'a> {
    pub kind: String,
    pub line: usize,
    pub span: Range<usize>,
    pub text: &'a str,
}
pub fn source_declaration<'a>(source: &'a str, name: &str) -> Result<SourceDeclaration<'a>> {
    let mut defs = parse(source)?;
    let d = defs
        .remove(name)
        .filter(|d| matches!(d.decl.as_str(), "param" | "let" | "part" | "template"))
        .ok_or_else(|| {
            invalid(format!(
                "expected local param, let, template or part: {name}"
            ))
        })?;
    let span = d.start..d.expr.span.end;
    Ok(SourceDeclaration {
        kind: d.decl,
        line: d.line,
        text: &source[span.clone()],
        span,
    })
}

fn parse_edits(
    base: &mut BTreeMap<String, Def>,
    fragment: &str,
    map: &mut PatchMap,
) -> Result<Vec<usize>> {
    let mut p = Parser::new(fragment)?;
    let mut additions = BTreeSet::new();
    let mut extended = BTreeSet::new();
    let mut offsets = Vec::new();
    while !p.peek().is_empty() {
        let line = p.token().line;
        map.parsing = p
            .tokens
            .get(p.i + 1)
            .filter(|t| ident(t.s))
            .map(|t| t.s.to_owned());
        let (name, kind, start, offset, patch_line) = if p.eat("extend") {
            let name = p.name()?;
            let def = base
                .get(&name)
                .filter(|d| d.decl == "part" && !additions.contains(&name))
                .ok_or_else(|| {
                    invalid(format!("extend requires an existing local part: {name}"))
                        .at(line, &name)
                })?;
            if !extended.insert(name.clone()) {
                return Err(invalid(format!(
                    "combine repeated extensions of {name} into one pipeline"
                ))
                .at(line, &name));
            }
            let start = p.token().start;
            let pipe_line = p.token().line;
            loop {
                p.need("|")?;
                let op = p.token().clone();
                if !registry::lookup(op.s).is_some_and(|o| o.pipe()) || p.tokens[p.i + 1].s != "(" {
                    return Err(invalid("extend expects a registered pipeline call after |")
                        .at(op.line, &name));
                }
                if !matches!(p.expr(2)?.kind, Kind::Call(..)) {
                    return Err(Error::parse(op.line, "expected a pipeline call"));
                }
                if p.peek() != "|" {
                    break;
                }
            }
            (name, "extend".into(), start, def.expr.span.end, pipe_line)
        } else {
            if !matches!(p.peek(), "param" | "let" | "part" | "template") {
                return Err(Error::parse(
                    line,
                    "patch expects param, let, template, part or extend",
                ));
            }
            let (name, def) = p.declaration()?;
            if base.contains_key(&name) {
                return Err(Error::parse(line, format!("duplicate name: {name}")));
            }
            let start = def.start;
            let kind = def.decl.clone();
            additions.insert(name.clone());
            base.insert(name.clone(), def);
            (name, kind, start, usize::MAX, line)
        };
        offsets.push(offset);
        map.edits.push(Edit {
            name,
            kind,
            patch_line,
            fragment: start..p.end(),
            candidate: 0..0,
            line: 0,
            last_line: 0,
        });
        p.separator(line)?;
        map.parsing = None;
    }
    if offsets.is_empty() {
        return Err(Error::parse(1, "empty patch"));
    }
    if !additions.is_empty() {
        // Bind the OLD expressions against the enlarged namespace BEFORE adding
        // any pipelines. Thus only pre-existing uses can be captured, and IDs,
        // selector literals, axis aliases etc. follow normal compiler rules.
        for edge in SourceGraph::collect(&Graph::new(base)).edges {
            if additions.contains(&edge.to) && !additions.contains(&edge.from) {
                return Err(Error::new(
                    "E_DEPENDENCY",
                    format!(
                        "{} would change an existing reference in {} at source line {}",
                        edge.to, edge.from, edge.line
                    ),
                )
                .at(base[&edge.to].line, &edge.to)
                .with_suggestion("choose a new name that does not shadow an existing symbol"));
            }
        }
    }
    Ok(offsets)
}

/// Compose byte ranges in one pass. A failed edit never mutates `source`.
/// `map` is also useful for mapping diagnostics after a rejected build.
pub fn apply_patch(source: &str, fragment: &str, map: &mut PatchMap) -> Result<String> {
    *map = PatchMap::default();
    let mut base = parse(source)?;
    let offsets = parse_edits(&mut base, fragment, map)?;
    drop(base);
    let newline = if source.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let mut result = String::with_capacity(source.len() + fragment.len());
    let mut order: Vec<_> = (0..offsets.len()).collect();
    order.sort_by_key(|&i| offsets[i]);
    let mut cursor = 0;
    let mut line = 1;
    let lines = |s: &str| s.bytes().filter(|b| *b == b'\n').count();
    for i in order {
        let e = &mut map.edits[i];
        let end = offsets[i].min(source.len());
        let fixed = &source[cursor..end];
        result.push_str(fixed);
        line += lines(fixed);
        cursor = end;
        if e.kind == "extend" {
            result.push(' ');
        } else if !result.ends_with('\n') {
            result.push_str(newline);
            line += 1;
        }
        let start = result.len();
        let text = &fragment[e.fragment.clone()];
        let normalized = text.replace("\r\n", "\n");
        result.push_str(&normalized.replace('\n', newline));
        e.candidate = start..result.len();
        e.line = line;
        line += lines(text);
        e.last_line = line;
    }
    result.push_str(&source[cursor..]);
    if source.ends_with('\n') && !result.ends_with('\n') {
        result.push_str(newline);
    }
    map.composed = true;
    let defs = parse(&result)?;
    for (name, d) in &defs {
        let end = d.line + lines(&result[d.start..d.expr.span.end]);
        map.declarations.push((d.line..end + 1, name.clone()));
    }
    assets::validate(&defs)?;
    let bindings = Graph::new(&defs);
    SourceGraph::collect(&bindings).order(None, &bindings)?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn edit(source: &str, patch: &str) -> Result<String> {
        apply_patch(source, patch, &mut PatchMap::default())
    }
    #[test]
    fn splice_before_delimiters_and_keep_trivia_and_original_order() {
        let src = "# 中文 | ;\r\npart zed=(box(4,\r\n 5,6)); part a=box(1,1,1) # 尾注";
        let mut map = PatchMap::default();
        let next=apply_patch(src,"extend a|move(0,0,d);let d=w/2\nextend zed | hole(\n d=1) | chamfer(top_outer,0.1)\nparam w=8",&mut map).unwrap();
        let expected = "# 中文 | ;\r\npart zed=(box(4,\r\n 5,6)) | hole(\r\n d=1) | chamfer(top_outer,0.1); part a=box(1,1,1) |move(0,0,d) # 尾注\r\nlet d=w/2\r\nparam w=8";
        assert_eq!(next, expected);
        assert_eq!(
            compile(next.clone()).unwrap().parts,
            compile(expected.into()).unwrap().parts
        );
        assert_eq!(map.edits[0].line, 4);
        assert_eq!(&next[map.edits[0].candidate.clone()], "|move(0,0,d)");
        let d = source_declaration(&next, "a").unwrap();
        assert_eq!(d.text, "part a=box(1,1,1) |move(0,0,d)");
        assert_eq!(d.line, 4);
        assert_eq!(d.text, &next[d.span]);
        assert_eq!(
            edit("part p=box(1,2,3)\n", "let a=1;let b=2").unwrap(),
            "part p=box(1,2,3)\nlet a=1\nlet b=2\n"
        );
    }
    #[test]
    fn bindings_are_preserved_not_just_names() {
        for (src, patch) in [
            ("part p=box(10*pi,1,2)", "param pi=2"),
            (
                "part p=box(1,2,3)|hole(d=1,depth=through)",
                "param through=1",
            ),
            (
                "let f=datum((0,0,0),u=x);part p=box(1,2,3)",
                "let x=(0,1,0)",
            ),
        ] {
            assert_eq!(edit(src, patch).unwrap_err().code, "E_DEPENDENCY");
        }
        let src = "part p=box(10,20,5) | hole(d=1,tag=label)\nlet f=datum((0,0,0),u=z)";
        let next = edit(src, "param label=1;param z=2;extend p | move(label,0,z)").unwrap();
        assert!(compile(next).is_ok());
        assert!(compile("param extend=1;part p=box(extend,2,3)".into()).is_ok());
        assert!(compile("part p=box(1,2,3)\nextend p | move(1,2,3)".into()).is_err());
    }
    #[test]
    fn rejects_unsupported_edits_and_checks_both_budgets() {
        let src = "param d=2;let r=d/2;part p=cyl(r,5);instance i=place(p)";
        for invalid in [
            "",
            "# note",
            "extend missing | move(0,1,2)",
            "extend i | move(0,1,2)",
            "extend p",
            "extend p |",
            "extend p | box(2,3,4)",
            "extend p | move(0,1,2)+1",
            "extend p | move(0,1,2);extend p | move(0,1,2)",
            "part n=box(1,1,1);extend n | hole(d=1)",
            "part p=cyl(1,3)",
            "let d=1",
            "let x=y;let y=x",
            "extend p | cut(p)",
            "external x=asset(1)",
            "instance a=place(p)",
            "mate a=ground(i)",
            "extend r | move(0,1,2)",
            "let x=asset(1)",
        ] {
            assert!(edit(src, invalid).is_err(), "{invalid}");
        }
        assert!(source_declaration(src, "i").is_err());
        crate::ResourceBudget {
            memory_mb: 64,
            ..Default::default()
        }
        .scoped(|| {
            assert!(edit(src, &"#".repeat(1 << 20)).is_err());
            assert!(edit(src, &format!("let x=1{}", " ".repeat(1 << 20))).is_err());
            let big = format!("{src} #{}", "a".repeat((1 << 20) - src.len() - 4));
            assert!(edit(&big, "param a=1").is_err());
        });
    }
    #[test]
    fn maps_candidate_error_and_keeps_pinned_literals() {
        let src = format!(
            "external e=asset(\"部件 #;|.step\",member=1,sha256=\"{}\")\npart p=box(5,5,5)\n",
            "ab".repeat(32)
        );
        let mut map = PatchMap::default();
        let next = apply_patch(&src, "let a=3\nextend p | hole(\n d=missing)", &mut map).unwrap();
        assert_eq!(
            assets(&src).unwrap()["e"].path,
            assets(&next).unwrap()["e"].path
        );
        let e = compile(next).err().unwrap();
        let l = map.locate(&e);
        assert_eq!(
            (l.target, l.patch_line, l.source_line),
            (Some("p"), Some(3), Some(3))
        );
        assert!(edit(&src, "extend e | move(0,0,1)").is_err());
        assert!(source_declaration(&src, "e").is_err());
    }
}
