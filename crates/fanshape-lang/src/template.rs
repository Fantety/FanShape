//! Restricted early binding. No retained closures, script interpreter, late
//! references to solved instances, or separate geometry execution path.
use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowStep {
    Member,
    Join,
}
#[derive(Debug, Clone, PartialEq)]
pub struct Site {
    name: String,
    line: usize,
    row: Option<usize>,
    step: Option<RowStep>,
}
impl Call {
    /// The validation at a row boundary affects cache eligibility; its source
    /// location and ordinal alone do not change the geometry.
    pub fn row_step(&self) -> Option<RowStep> {
        self.expansion.as_ref().and_then(|site| site.step)
    }
}
impl Site {
    pub fn context(&self, e: &mut Error) {
        let row = self.row.map_or_else(String::new, |n| format!(", row {n}"));
        e.reason = format!(
            "template {} called at line {}{row}: {}",
            self.name, self.line, e.reason
        )
        .into();
    }
}
pub(super) struct Scope {
    pub(super) locals: BTreeMap<String, Value>,
    pub(super) site: Arc<Site>,
}

impl Graph<'_> {
    pub(super) fn check_template(&self, name: &str) -> Result<()> {
        use registry::Output::*;
        let d = &self.defs[name];
        // Check even unused declarations; reject hidden operations and any
        // template nesting. Argument types are bound at the actual call site.
        let mut base = &d.expr;
        while let Kind::Binary('|', input, step) = &base.kind {
            if !matches!(&step.kind, Kind::Call(n, _) if registry::lookup(n).is_some_and(|op| op.output == Feature))
            {
                return Err(
                    invalid("expected a registered feature in template pipeline")
                        .at(step.line, name),
                );
            }
            base = input;
        }
        if !matches!(&base.kind, Kind::Call(n, _) if registry::lookup(n).is_some_and(|op| op.output == Solid))
        {
            return Err(invalid("template requires a solid constructor").at(d.line, name));
        }
        let mut stack = vec![&d.expr];
        while let Some(e) = stack.pop() {
            match &e.kind {
                Kind::Call(n, args) => {
                    let allowed = registry::lookup(n).is_some_and(|op| {
                        matches!(
                            op.output,
                            Solid
                                | Feature
                                | Profile
                                | Path
                                | Segment
                                | Section
                                | Station
                                | Pattern
                                | Selector
                                | FaceSelector
                                | Keepout
                        )
                    }) || function::builtin(n)
                        || self
                            .defs
                            .get(n)
                            .is_some_and(|def| def.decl == "let" && !def.formals.is_empty());
                    if !allowed || n == "fuse_rows" {
                        return Err(invalid(format!("unsupported template operation: {n}"))
                            .at(e.line, name));
                    }
                    stack.extend(args.iter().map(|(_, expr)| expr));
                }
                Kind::Binary(_, a, b) => {
                    stack.push(a);
                    stack.push(b);
                }
                Kind::List(v) => stack.extend(v),
                Kind::Text(_) => {
                    return Err(
                        invalid("template arguments cannot be file paths or text").at(e.line, name)
                    );
                }
                _ => (),
            }
        }
        Ok(())
    }
    pub(super) fn instantiate(
        &mut self,
        name: &str,
        args: &[Value],
        line: usize,
        row: Option<usize>,
    ) -> Result<Value> {
        let Some(d) = self.defs.get(name).filter(|d| d.decl == "template") else {
            return Err(invalid(format!("expected solid template: {name}")));
        };
        if self.scope.is_some() {
            return Err(invalid("nested templates are not allowed"));
        }
        let site = Arc::new(Site {
            name: name.into(),
            line,
            row,
            step: None,
        });
        let numeric = |v: &Value| {
            matches!(v, Value::Num(_))
                || matches!(v,Value::List(ns) if (2..=3).contains(&ns.len()) && ns.iter().all(|x|matches!(x,Value::Num(_))))
        };
        if args.len() != d.formals.len() || !args.iter().all(numeric) {
            let mut e = invalid(format!(
                "expected {} numeric, pair or triple arguments",
                d.formals.len()
            ));
            site.context(&mut e);
            return Err(e.at(line, name));
        }
        let locals = d
            .formals
            .iter()
            .cloned()
            .zip(args.iter().cloned())
            .collect();
        self.scope = Some(Scope {
            locals,
            site: site.clone(),
        });
        let result = self.eval(&d.expr);
        self.scope = None;
        result
            .and_then(|mut v| {
                if !v.is_solid() {
                    return Err(invalid("expected a solid"));
                }
                // Only the completed row must be connected. Nested operations
                // inside the template retain ordinary intermediate semantics.
                if row.is_some()
                    && let Value::Call(root) = &mut v
                {
                    Arc::make_mut(root).expansion = Some(Arc::new(Site {
                        step: Some(RowStep::Member),
                        ..(*site).clone()
                    }));
                }
                Ok(v)
            })
            .map_err(|mut e| {
                site.context(&mut e);
                e.at(line, name)
            })
    }
    pub(super) fn fuse_rows(&mut self, name: &str, rows: &[Value], line: usize) -> Result<Value> {
        if !(1..=64).contains(&rows.len()) {
            return Err(Error::new(
                "E_BUDGET",
                "fuse_rows requires 1..64 explicit rows",
            ));
        }
        let mut combined = None;
        for (i, row) in rows.iter().enumerate() {
            let fields = row
                .list()
                .map_err(|_| invalid(format!("{name} row {}: expected argument list", i + 1)))?;
            let tool = self.instantiate(name, fields, line, Some(i + 1))?;
            combined = Some(if let Some(prev) = combined {
                Value::Call(Arc::new(Call {
                    expansion: Some(Arc::new(Site {
                        name: name.into(),
                        line,
                        row: Some(i + 1),
                        step: Some(RowStep::Join),
                    })),
                    datum_depth: 0,
                    references: BTreeMap::new(),
                    name: "add".into(),
                    line,
                    args: BTreeMap::from([("tool".into(), tool)]),
                    input: Some(prev),
                }))
            } else {
                tool
            });
        }
        Ok(combined.unwrap())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn templates_are_lexical_early_bound_and_source_addressable() {
        let legacy =
            compile("param k=3;let fuse_rows(x,y)=x+y;part p=cyl(fuse_rows(k,2),5)".into())
                .unwrap();
        assert_eq!(legacy.parts["p"].call().unwrap().num("r").unwrap(), 5.);
        let src = "part a=post(2,(1,2,3));param r=100;param scale=2;let twice(t)=scale*t;\n\
            template post(r,p)=cyl(r,twice(r),at=p) | hole(d=r);\n\
            let rows=[(1,(0,0,0)),(2,(1,0,0))];part b=fuse_rows(post,rows)";
        let d = compile(src.into()).unwrap();
        let a = d.parts["a"].call().unwrap();
        assert_eq!(a.num("d").unwrap(), 2.);
        assert_eq!(
            a.input.as_ref().unwrap().call().unwrap().num("h").unwrap(),
            4.
        );
        let b = d.parts["b"].call().unwrap();
        assert_eq!(b.name, "add");
        assert_eq!(b.expansion.as_ref().unwrap().row, Some(2));
        assert_eq!(b.arg("tool").unwrap().call().unwrap().num("d").unwrap(), 2.);
        let edge = |x: &str, y: &str| d.graph.edges.iter().any(|e| e.from == x && e.to == y);
        assert!(edge("a", "post") && edge("b", "post") && edge("b", "rows"));
        assert!(edge("post", "twice") && edge("twice", "scale") && !edge("post", "r"));
        assert_eq!(d.parts, compile(src.into()).unwrap().parts);
        assert_eq!(source_declaration(src, "post").unwrap().kind, "template");
        let next = set(src, &Params::from([("scale".into(), 3.)])).unwrap();
        assert_ne!(d.parts, compile(next).unwrap().parts);
        let patched = apply_patch(
            "part block=box(20,20,5)",
            "template drill(d)=cyl(d=d,h=10);extend block | cut(drill(4))",
            &mut PatchMap::default(),
        )
        .unwrap();
        assert_eq!(
            compile(patched).unwrap().parts["block"]
                .call()
                .unwrap()
                .name,
            "cut"
        );
    }
    #[test]
    fn templates_cannot_escape_to_other_declarations_or_arbitrary_execution() {
        for src in [
            "template block(r)=box(r,r,r);part p=block(r=1)",
            "template block(r)=box(r,r,r);part p=block(box(1,1,1))",
            "template block(r)=box(r,r,r);let f(x)=block(x);part p=block(2)",
            "template block(r)=box(r,r,r);template tube(t)=block(t);part p=box(1,1,1)",
            "template bad(r)=box(r,r,r)|add(bad(r));part p=bad(1)",
            "template bad(r)=box(r,r,r)|add(asset(\"secret\"));part p=box(1,1,1)",
            "template bad(r)=place(r);part p=box(1,1,1)",
            "template bad(r)=q|move(1,2,r);part q=box(1,2,3)",
            "template bad(r)=box(1,2,r)|add(q);part q=box(1,2,3);part p=bad(4)",
            "template bad(r,r)=box(1,2,r);part p=box(1,1,1)",
            "template bad(a,b,c,d,e,f,g,h,i,j,k,l,m)=cyl(a,b);part p=box(1,1,1)",
            "part p=fuse_rows(missing,[[1]])",
            "let scalar(t)=t*2;part p=fuse_rows(scalar,[[1]])",
        ] {
            assert!(compile(src.into()).is_err(), "{src}");
        }
    }
    #[test]
    fn explicit_tables_are_bounded_and_identify_bad_rows() {
        let rows = |n| vec!["[1,2]"; n].join(",");
        let table =
            |data: &str| format!("template post(r,h)=cyl(r,h)\npart p=fuse_rows(post,[{data}])");
        let err = compile(table("[1,2],[3]")).err().unwrap();
        assert!(
            err.reason.contains("post called at line 2, row 2"),
            "{err:?}"
        );
        for n in [0, 65] {
            assert_eq!(compile(table(&rows(n))).err().unwrap().code, "E_BUDGET");
        }
        assert!(compile(table(&rows(64))).is_ok());
        // An inexpensive syntax tree must not expand without limit across many calls.
        let body = (0..24).fold("cyl(r,h)".to_string(), |expr, _| {
            format!("{expr}|move(r,h,r)")
        });
        let mut src = format!("template post(r,h)={body};let rows=[{}]", rows(64));
        for i in 0..15 {
            src.push_str(&format!(";part p{i}=fuse_rows(post,rows)"));
        }
        let err = compile(src).err().unwrap();
        assert_eq!(err.code, "E_BUDGET");
        assert!(err.reason.contains("expression visits"));
    }
}
