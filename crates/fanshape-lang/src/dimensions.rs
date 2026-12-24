//! Only the declarations are portable across builds. Folded values and host
//! geometry are deliberately absent from this input and the source text.
use super::*;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RadiusBinding {
    pub name: String,
    pub part: String,
    pub selector: String,
    pub line: usize,
}
impl RadiusBinding {
    pub fn valid(radius: f64) -> bool {
        radius > 0. && radius <= 1e9
    }
}

#[derive(Clone, Copy)]
pub struct Ready<'a> {
    pub source: &'a str,
    pub parts: &'a BTreeMap<String, Value>,
    pub assets: &'a BTreeMap<String, Asset>,
}
impl Design {
    pub fn ready(&self) -> Ready<'_> {
        Ready {
            source: &self.source,
            parts: &self.parts,
            assets: &self.assets,
        }
    }
}

impl<'a> Graph<'a> {
    pub(super) fn register(
        &mut self,
        inputs: &'a [RadiusBinding],
        assets: &BTreeMap<String, Asset>,
    ) -> Result<()> {
        if inputs.len() > 128 {
            return Err(Error::new("E_BUDGET", "maximum 128 radius bindings"));
        }
        for b in inputs {
            let bad = |reason| Error::new("E_DEPENDENCY", reason).at(b.line, &b.name);
            if b.line == 0
                || ![&b.name, &b.part, &b.selector].iter().all(|s| {
                    (1..=128).contains(&s.len())
                        && !s.as_bytes()[0].is_ascii_digit()
                        && s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
                })
            {
                return Err(bad(
                    "expected named definition, selector and radius with source position",
                ));
            }
            if self.declared(&b.name) {
                return Err(bad("duplicate radius or source declaration"));
            }
            if !self
                .defs
                .get(&b.part)
                .is_some_and(|d| matches!(d.decl.as_str(), "part" | "external"))
                || assets.get(&b.part).is_some_and(|a| a.assembly)
            {
                return Err(bad(
                    "radius requires a single part definition, not an instance or group",
                ));
            }
            if !self.defs.get(&b.selector).is_some_and(|d| d.decl == "let") {
                return Err(bad("radius requires a named faces selector"));
            }
            self.radii.insert(&b.name, b);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn radius() -> RadiusBinding {
        RadiusBinding {
            name: "span".into(),
            part: "stock".into(),
            selector: "wall".into(),
            line: 8,
        }
    }
    #[test]
    fn staged_values_preserve_aliases_math_and_literal_roles_without_new_syntax() {
        let source = "let alias=span; let width=2*sqrt(alias^2)-gap; param gap=0.25
part gauge=box(width,span,2,at=(0,0,span/2))
let wall=choice; let choice=faces(axis=z); part stock=cyl(5,10)
let f=datum((0,0,0),space=part,owner=gauge);instance x=place(gauge,axis=z)";
        assert!(compile(source.into()).is_err());
        assert!(compile("part p=box(2,3,4);let s=measure(p,faces(axis=z),radius)".into()).is_err());
        let mut calls = 0;
        let d = compile_with_radii(source.into(), &[radius()], |b, selector, ready| {
            calls += 1;
            assert_eq!(b, &radius());
            assert_eq!(selector.name, "faces");
            assert_eq!(ready.parts.len(), 1);
            assert_eq!(ready.parts["stock"].call()?.name, "cyl");
            Ok(5.)
        })
        .unwrap();
        assert_eq!(calls, 1);
        assert_eq!(d.source, source);
        assert_eq!(d.params, Params::from([("gap".into(), 0.25)]));
        let c = d.parts["gauge"].call().unwrap();
        assert_eq!(c.num("w").unwrap(), 9.75);
        assert_eq!(c.arg("at").unwrap().list().unwrap()[2], Value::Num(2.5));
        assert_eq!(c.references["l"], "span");
        let has = |a, b, k| {
            d.graph
                .edges
                .iter()
                .any(|e| e.from == a && e.to == b && e.kind == k)
        };
        assert!(has("alias", "span", "alias_of"));
        assert!(has("span", "stock", "depends_on"));
        assert!(has("span", "wall", "depends_on"));
        assert!(has("f", "gauge", "owned_by"));
        let z = RadiusBinding {
            name: "z".into(),
            ..radius()
        };
        let d = compile_with_radii(
            "part stock=cyl(4,8);let wall=faces(axis=z);part a=box(1,2,z)".into(),
            &[z],
            |_, _, _| Ok(4.),
        )
        .unwrap();
        assert_eq!(d.parts["a"].call().unwrap().num("h").unwrap(), 4.);
        assert!(
            !d.graph
                .edges
                .iter()
                .any(|e| e.from == "wall" && e.to == "z")
        );
    }
    #[test]
    fn reject_invalid_bindings_and_cycles_before_any_geometry() {
        let never = |_: &RadiusBinding, _: &Call, _: Ready<'_>| -> Result<f64> {
            panic!("geometry before preflight")
        };
        let source = "let wall=faces(axis=z);part stock=cyl(2,3);instance a=place(stock)";
        for (text, b) in [
            (source.replace("cyl(2,3)", "cyl(span,3)"), radius()),
            (source.replace("axis=z", "radius=span"), radius()),
            (
                format!("{source};let proxy=span;param hidden=proxy+1"),
                radius(),
            ),
            (
                format!("{source};instance b=place(stock,(0,0,span))"),
                radius(),
            ),
            (format!("{source};let span=2"), radius()),
            (
                source.into(),
                RadiusBinding {
                    part: "a".into(),
                    ..radius()
                },
            ),
            (
                source.into(),
                RadiusBinding {
                    selector: "absent".into(),
                    ..radius()
                },
            ),
            (
                source.into(),
                RadiusBinding {
                    name: "a/b".into(),
                    ..radius()
                },
            ),
            (
                source.into(),
                RadiusBinding {
                    line: 0,
                    ..radius()
                },
            ),
            (
                format!(
                    r#"external stock=asset("a.brep",assembly=true,sha256="{}");let wall=faces(axis=z);instance i=place(stock)"#,
                    "a".repeat(64)
                ),
                radius(),
            ),
        ] {
            let err = compile_with_radii(text.clone(), &[b], never).err().unwrap();
            assert_eq!(err.code, "E_DEPENDENCY", "{text}: {err:?}");
        }
        assert!(compile_with_radii(source.into(), &[radius(), radius()], never).is_err());
        let err = compile_with_radii(source.into(), &vec![radius(); 129], never)
            .err()
            .unwrap();
        assert_eq!(err.code, "E_BUDGET");
        let chain =
            "let wall=faces(axis=z);let a=span;part other=cyl(a,1);part stock=cyl(second,2)";
        let second = RadiusBinding {
            name: "second".into(),
            part: "other".into(),
            ..radius()
        };
        let err = compile_with_radii(chain.into(), &[radius(), second], never)
            .err()
            .unwrap();
        assert!(
            err.reason.contains("circular")
                && err.reason.contains("stock")
                && err.reason.contains("other")
        );
    }
    #[test]
    fn reject_bad_kernel_numbers_and_nonfinite_or_out_of_range_arithmetic() {
        let source = "let wall=faces(axis=z);part stock=cyl(2,3);part gauge=box(span,2,1)";
        for n in [0., -1., f64::INFINITY, f64::NAN, 1e9 + 1.] {
            let e = compile_with_radii(source.into(), &[radius()], |_, _, _| Ok(n))
                .err()
                .unwrap();
            assert_eq!(
                (e.code.as_str(), e.line, e.feature.as_str()),
                ("E_MEASUREMENT", 8, "span")
            );
        }
        assert!(
            compile_with_radii(
                source.replace("box(span", "box(sqrt((span*1e5)^2)"),
                &[radius()],
                |_, _, _| Ok(2.)
            )
            .is_ok()
        );
        for arg in ["1/(span-2)", "sqrt(span-3)", "span^1024", "span*1e9"] {
            let e = compile_with_radii(
                source.replace("box(span", &format!("box({arg}")),
                &[radius()],
                |_, _, _| Ok(2.),
            )
            .err()
            .unwrap();
            assert_eq!(e.code, "E_TYPE");
        }
    }
}
