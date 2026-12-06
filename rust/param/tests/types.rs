// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Typing and units: every case of `spec/vectors/numerics.json` and `spec/vectors/builtins.json`
//! that needs no evaluator, and the compound-unit grammar.
//!
//! Each case lowers and typechecks in a scope built from the file's `scope`. A `result` case must
//! type to its `type`, and when it lowers to a literal its value must be the expected binary64,
//! bit for bit. A load error case must fail to lower or to type, and a `typing: true` case must
//! lower and then fail to type. An evaluation error case must lower and type, since its error
//! belongs to evaluation. Values that need evaluating are not checked: the evaluator comes later.
//! The files are read at compile time, so the tests run on wasm32-wasip1 without file access.

use ifcx_param::expr::{
    input_literal, lower, typecheck, Column, ErrorCode, Lit, NameKind, Node, Scope, Table, Type,
    TypeEnv,
};
use ifcx_param::jcs::{parse, parse_document, JcsError, Value};

mod common;
use common::{canon, entries, get, member_ids, text};

const NUMERICS: &str = include_str!("../../../spec/vectors/numerics.json");
const BUILTINS: &str = include_str!("../../../spec/vectors/builtins.json");

/// The scope and type environment of a case: the file's `scope`, with the case's own `scope`
/// members replacing the file's. An error where a declaration is the load error.
fn environment(file: &Value, case: &Value) -> Result<(Scope, TypeEnv), String> {
    let member = |k: &str| {
        get(case, "scope")
            .and_then(|s| get(s, k))
            .or_else(|| get(get(file, "scope").unwrap(), k))
    };
    let mut scope = Scope::new();
    let mut env = TypeEnv::new();
    let e = |e: ifcx_param::expr::Error| e.to_string();
    for (name, members) in entries(member("enums")) {
        scope.declare_enum(name, member_ids(members)).map_err(e)?;
    }
    let inputs = entries(member("inputs"));
    for &(name, decl) in &inputs {
        let ty_json = get(decl, "type").unwrap();
        let kind = match ty_json {
            Value::String(t) => NameKind::input(t),
            _ => NameKind::Input,
        };
        scope.declare(name, kind).map_err(e)?;
        env.input(name, Type::declared(ty_json));
    }
    // Defaults once every name is declared, since an enum default names an enum. A material or
    // slot default has no literal form; the loader checks it, so it goes untested here.
    for (name, decl) in inputs {
        let ty = Type::declared(get(decl, "type").unwrap());
        if let (Some(default), Some(ty)) = (
            get(decl, "default"),
            ty.filter(|t| !matches!(t, Type::Material | Type::Slot)),
        ) {
            input_literal(default, &ty, &scope).map_err(|err| format!("{name}: {err}"))?;
        }
    }
    for (name, t) in entries(member("tables")) {
        scope.declare(name, NameKind::Table).map_err(e)?;
        let keys = match get(t, "keys") {
            Some(Value::Array(k)) => k.iter().map(|k| text(k).to_string()).collect(),
            _ => Vec::new(),
        };
        let columns = entries(get(t, "columns"))
            .into_iter()
            .map(|(id, c)| {
                let column = Column::new(
                    get(c, "role").map(text) == Some("lookup"),
                    get(c, "type").and_then(Type::declared),
                );
                (id.clone(), column)
            })
            .collect();
        env.table(name, Table::new(keys, columns));
    }
    Ok((scope, env))
}

/// What a case came to: the type of the whole expression and the lowered node.
enum Outcome {
    Typed(Type, Node),
    LoadError(String),
    /// A declaration in the case's own `scope` fails to load.
    DeclarationError(String),
    /// A typing failure, always [`ErrorCode::Type`] or [`ErrorCode::Lookup`].
    TypeError(String),
}

fn run(file: &Value, case: &Value) -> Outcome {
    let (scope, env) = match environment(file, case) {
        Ok(x) => x,
        Err(e) if get(case, "scope").is_some() => return Outcome::DeclarationError(e),
        Err(e) => panic!("the file's scope fails to load: {e}"),
    };
    let value = get(case, "text")
        .or_else(|| get(case, "value"))
        .expect("a case has text or value");
    let node = match lower(value, &scope) {
        Ok(n) => n,
        Err(e) => return Outcome::LoadError(format!("lowering: {e}")),
    };
    match typecheck(&node, &env) {
        Ok(Some(t)) => Outcome::Typed(t.ty, node),
        Ok(None) => panic!("no vector reads a construct typing leaves pending"),
        Err(e) => {
            assert!(
                matches!(e.code, ErrorCode::Type | ErrorCode::Lookup),
                "typing failed with {e}"
            );
            Outcome::TypeError(e.to_string())
        }
    }
}

/// The expected value of a literal result, when the node is one; `None` when it needs evaluating.
fn literal_mismatch(node: &Node, want: &Value) -> Option<String> {
    let Node::Lit(lit) = node else { return None };
    let ok = match (lit, want) {
        (Lit::Integer(n), Value::String(s)) => n.to_string() == *s,
        (Lit::Quantity { value, .. }, Value::String(s)) => {
            let expected: f64 = s.parse().expect("a quantity value is a decimal");
            value.to_bits() == expected.to_bits()
        }
        (Lit::Bool(b), Value::Bool(w)) => b == w,
        (Lit::String(s), Value::String(w)) => s == w,
        (Lit::Enum { member, .. }, Value::String(w)) => member == w,
        _ => false,
    };
    (!ok).then(|| {
        format!(
            "lowers to {}, expected {}",
            canon(&node.to_json()),
            canon(want)
        )
    })
}

/// The cases whose load error is a declaration in their own `scope`.
fn declared_error(id: &str) -> bool {
    id == "compound-input-default"
}

fn vectors(source: &str, min_cases: usize) -> (usize, usize) {
    let file = parse(source).unwrap();
    let Some(Value::Array(cases)) = get(&file, "cases") else {
        panic!("no cases")
    };
    assert!(cases.len() >= min_cases, "vector file looks truncated");
    let mut failures = Vec::new();
    let mut values = 0;
    for case in cases {
        let id = text(get(case, "id").unwrap());
        let typing = get(case, "typing") == Some(&Value::Bool(true));
        let outcome = run(&file, case);
        let problem = match (get(case, "result"), get(case, "error").map(text), outcome) {
            (Some(result), _, Outcome::Typed(ty, node)) => {
                let want = get(result, "type").unwrap();
                if canon(&ty.to_json()) != canon(want) {
                    Some(format!(
                        "types as {}, expected {}",
                        canon(&ty.to_json()),
                        canon(want)
                    ))
                } else {
                    let mismatch = literal_mismatch(&node, get(result, "value").unwrap());
                    values += usize::from(matches!(node, Node::Lit(_)) && mismatch.is_none());
                    mismatch
                }
            }
            (
                Some(_),
                _,
                Outcome::LoadError(e) | Outcome::TypeError(e) | Outcome::DeclarationError(e),
            ) => Some(e),
            (None, Some("evaluation"), Outcome::Typed(..)) => None,
            (
                None,
                Some("evaluation"),
                Outcome::LoadError(e) | Outcome::TypeError(e) | Outcome::DeclarationError(e),
            ) => Some(format!("an evaluation error case fails at load: {e}")),
            (None, Some("load"), Outcome::TypeError(_)) => None,
            (None, Some("load"), Outcome::DeclarationError(e)) => (!declared_error(id))
                .then(|| format!("fails in its scope, not its expression: {e}")),
            (None, Some("load"), Outcome::LoadError(e)) if typing => Some(format!(
                "a typing case must lower and fail to type, but fails earlier: {e}"
            )),
            (None, Some("load"), Outcome::LoadError(_)) => None,
            (None, Some("load"), Outcome::Typed(ty, _)) => Some(format!(
                "types as {}, expected a load error",
                canon(&ty.to_json())
            )),
            (None, other, _) => panic!("{id}: unknown error kind {other:?}"),
        };
        if let Some(p) = problem {
            failures.push(format!("{id}: {p}"));
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {} cases failed:\n{}",
        failures.len(),
        cases.len(),
        failures.join("\n")
    );
    (cases.len(), values)
}

#[test]
fn numerics_vectors() {
    let (cases, values) = vectors(NUMERICS, 170);
    // Literal results whose value lowering alone decides: the unit and deg cases among them.
    assert!(
        values >= 39,
        "{values} literal values of {cases} cases checked"
    );
}

#[test]
fn builtins_vectors() {
    vectors(BUILTINS, 101);
}

// The unit grammar, beyond the vectors.

fn quantity(q: &str, u: &str) -> Result<(f64, String), ErrorCode> {
    let v = parse(&format!(r#"{{"q": "{q}", "u": "{u}"}}"#)).unwrap();
    match lower(&v, &Scope::new()).map_err(|e| e.code)? {
        Node::Lit(Lit::Quantity { value, dim }) => {
            Ok((value, canon(&Type::Quantity(dim).to_json())))
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn compound_units() {
    let ok: &[(&str, &str, f64, &str)] = &[
        ("1", "kg/m3", 1.0, r#"{"kg":1,"m":-3}"#),
        ("1", "W/(m2.K)", 1.0, r#"{"K":-1,"kg":1,"s":-3}"#),
        ("1", "l/s", 0.001, r#"{"m":3,"s":-1}"#),
        ("1", "l/min", 1.0 / 60000.0, r#"{"m":3,"s":-1}"#),
        ("1", "N.m", 1.0, r#"{"kg":1,"m":2,"s":-2}"#),
        ("1", "kWh/h", 1000.0, r#"{"kg":1,"m":2,"s":-3}"#),
        ("1", "m/m", 1.0, "{}"),
        ("1", "m.m.m", 1.0, r#"{"m":3}"#),
        ("1", "mol/(m3.s)", 1.0, r#"{"m":-3,"mol":1,"s":-1}"#),
        ("2", "cd/m2", 2.0, r#"{"cd":1,"m":-2}"#),
        ("1", "m/in", 5000.0 / 127.0, "{}"),
        ("1", "mm/ft", 10.0 / 3048.0, "{}"),
    ];
    for &(q, u, value, dim) in ok {
        assert_eq!(quantity(q, u), Ok((value, dim.to_string())), "{q} {u}");
    }
    let bad = [
        "kg/furlong",
        "m/s/s",
        "W/m2.K",
        "deg/s",
        "s/deg",
        "kg / m3",
        "kg/",
        "/m",
        "m.",
        ".m",
        "m..m",
        "(m)",
        "m/(s",
        "m/s)",
        "m/()",
        "m/(s/K)",
        "m/((s))",
        "rad.deg",
        "degC",
        "M",
        "",
    ];
    for u in bad {
        assert_eq!(quantity("1", u), Err(ErrorCode::InvalidValue), "{u:?}");
    }
    // Any number of names with a power-of-ten factor; at most 64 of in, ft, min, h, Wh and kWh
    // on each side of the `/`, an implementation limit.
    let names = |u: &str, k: usize| vec![u; k].join(".");
    let m = quantity("1", &names("m", 100_000)).unwrap();
    assert_eq!(m, (1.0, r#"{"m":100000}"#.to_string()));
    let ft = format!("{}/({})", names("ft", 64), names("ft", 64));
    assert_eq!(quantity("1", &ft).unwrap().0, 1.0);
    assert_eq!(
        quantity("1", &names("ft", 65)),
        Err(ErrorCode::InvalidValue)
    );
    let over = format!("m/({})", names("min", 65));
    assert_eq!(quantity("1", &over), Err(ErrorCode::InvalidValue));
}

#[test]
fn very_long_decimals_round_correctly() {
    // Far more digits than the float parser reads in an exponent.
    let long = format!("1.{}", "0".repeat(700_000));
    assert_eq!(quantity(&long, "m"), Ok((1.0, r#"{"m":1}"#.to_string())));
    let (v, _) = quantity(&long, "l/min").unwrap();
    assert_eq!(v, 1.0 / 60000.0);
    let tiny = format!("0.{}1", "0".repeat(700_000));
    assert_eq!(quantity(&tiny, "m").unwrap().0, 0.0);
}

#[test]
fn every_named_unit_lowers_in_text_and_json() {
    let names = [
        "m", "cm", "mm", "in", "ft", "m2", "cm2", "mm2", "m3", "cm3", "mm3", "l", "kg", "g", "t",
        "s", "min", "h", "Hz", "A", "K", "mol", "cd", "N", "kN", "Pa", "kPa", "mbar", "bar", "J",
        "kJ", "Wh", "kWh", "W", "kW", "V", "rad", "deg",
    ];
    for u in names {
        let from_json = quantity("2.5", u).unwrap();
        let node = lower(&Value::String(format!("= 2.5 {u}")), &Scope::new()).unwrap();
        let Node::Lit(Lit::Quantity { value, .. }) = node else {
            panic!("{u}")
        };
        assert_eq!(value.to_bits(), from_json.0.to_bits(), "{u}");
    }
    // Old sketch units that are not in the table, and compounds, do not follow a numeral.
    for text in ["= 1 l/s", "= 2 degC", "= 1 kg/m3"] {
        assert!(
            lower(&Value::String(text.into()), &Scope::new()).is_err(),
            "{text}"
        );
    }
}

// Typing beyond the vectors.

fn env() -> (Scope, TypeEnv) {
    let mut scope = Scope::new();
    let mut env = TypeEnv::new();
    for (name, ty) in [
        ("len", "length"),
        ("n", "integer"),
        ("flag", "boolean"),
        ("mat", "material"),
    ] {
        scope.declare(name, NameKind::Input).unwrap();
        env.input(name, Type::declared(&Value::String(ty.into())));
    }
    scope.declare("profile", NameKind::SetInput).unwrap();
    env.input("profile", None);
    scope.declare("host", NameKind::Context).unwrap();
    env.context("host");
    scope.declare("rows", NameKind::Table).unwrap();
    env.table("rows", Table::default());
    scope.declare("cat", NameKind::Table).unwrap();
    let length = Type::declared(&Value::String("length".into()));
    let columns = [("w".to_string(), Column::new(true, length))].into();
    env.table("cat", Table::new(vec!["w".into()], columns).catalog());
    (scope, env)
}

fn type_of(text: &str) -> Result<Option<String>, ErrorCode> {
    let (scope, env) = env();
    let node = lower(&Value::String(text.into()), &scope).map_err(|e| e.code)?;
    let typed = typecheck(&node, &env).map_err(|e| e.code)?;
    Ok(typed.map(|t| canon(&t.ty.to_json())))
}

#[test]
fn nested_list_types_are_shared() {
    // 200 singleton lists around 1000 metres: each list's type must share its child's, or the
    // typed tree holds 200 copies of the inner list.
    let leaves = vec![r#"{"op":"lit","args":[1,{"m":1}]}"#; 1000].join(",");
    let mut text = format!(r#"{{"op":"list","args":[{leaves}]}}"#);
    for _ in 0..200 {
        text = format!(r#"{{"op":"list","args":[{text}]}}"#);
    }
    let node = Node::from_json(&parse_document(&text).unwrap()).unwrap();
    let mut typed = &typecheck(&node, &TypeEnv::new()).unwrap().unwrap();
    while let [child] = typed.args.as_slice() {
        let (Type::List(outer), Type::List(inner)) = (&typed.ty, &child.ty) else {
            break;
        };
        let Type::List(shared) = &outer[0] else {
            unreachable!()
        };
        assert!(std::sync::Arc::ptr_eq(shared, inner));
        typed = child;
    }
    assert_eq!(typed.args.len(), 1000);
    // Unifying two equal lists built apart keeps the first one's allocation.
    let list = |t: Type| Type::List(vec![t].into());
    let (a, b) = (list(list(Type::Integer)), list(list(Type::Integer)));
    let (Some(Type::List(u)), Type::List(a_items)) = (a.unify(&b), &a) else {
        unreachable!()
    };
    assert!(std::sync::Arc::ptr_eq(&u, a_items));
    assert_eq!(
        a.unify(&list(list(Type::dimensionless()))),
        Some(list(list(Type::dimensionless())))
    );
}

#[test]
fn deeply_shared_list_types_stay_cheap() {
    // 8 copies of one list, 16 levels deep: 8^16 leaves if walked as a tree.
    let deep = || (0..16).fold(Type::Integer, |t, _| Type::List(vec![t; 8].into()));
    let (p, q) = (deep(), deep());
    // `assert!`, not `assert_eq!`: a failure must not print the expanded types.
    assert!(p.unify(&q) == Some(p.clone()));
    assert!(p.fits(&q));
    let mut env = TypeEnv::new();
    env.value("p", p);
    env.value("q", q);
    let node = |text: &str| Node::from_json(&parse(text).unwrap()).unwrap();
    let refs = r#"{"op":"ref","args":["p"]},{"op":"ref","args":["q"]}"#;
    let pick = node(&format!(
        r#"{{"op":"if","args":[{{"op":"lit","args":[true]}},{refs}]}}"#
    ));
    assert!(typecheck(&pick, &env).is_ok());
    for bad in [
        format!(r#"{{"op":"==","args":[{refs}]}}"#),
        r#"{"op":"+","args":[{"op":"ref","args":["p"]},{"op":"lit","args":[1]}]}"#.to_string(),
        format!(
            r#"{{"op":"max","args":[{}]}}"#,
            vec![r#"{"op":"ref","args":["p"]}"#; 2000].join(",")
        ),
    ] {
        let err = typecheck(&node(&bad), &env).unwrap_err().to_string();
        assert!(err.len() < 400, "{err}");
        assert!(
            !bad.starts_with(r#"{"op":"max""#) || err.ends_with("... 1998 more"),
            "{err}"
        );
    }
}

#[test]
fn errors_quote_at_most_32_characters_of_a_document_string() {
    let mut scope = Scope::new();
    scope.declare_enum("DN", ["dn25"]).unwrap();
    let member = "x".repeat(5000);
    let v = parse(&format!(r#"{{"enum": "DN", "member": "{member}"}}"#)).unwrap();
    let err = lower(&v, &scope).unwrap_err();
    assert_eq!(err.code, ErrorCode::UnknownMember);
    assert!(err.to_string().len() < 200, "{err}");
}

#[test]
fn quantity_errors_quote_at_most_32_characters() {
    let long = vec!["bar"; 250_000].join(".");
    let nines = "9".repeat(5000);
    let bad_q = format!("{nines}x");
    let inches = vec!["in"; 65].join(".");
    let junk = "x".repeat(5000);
    for (q, u) in [
        ("1", long.as_str()),
        ("1", junk.as_str()),
        ("1", inches.as_str()),
        (bad_q.as_str(), "m"),
        ("1.e", long.as_str()),
    ] {
        let v = parse(&format!(r#"{{"q": "{q}", "u": "{u}"}}"#)).unwrap();
        let err = lower(&v, &Scope::new()).unwrap_err().to_string();
        assert!(err.len() < 200, "{}", &err[..200.min(err.len())]);
    }
}

#[test]
fn typing_beyond_the_vectors() {
    let typed: &[(&str, &str)] = &[
        ("= mat", r#""material""#),
        ("= isSet(mat)", r#""boolean""#),
        ("= isSet(profile)", r#""boolean""#),
        ("= isBound(host)", r#""boolean""#),
        ("= handedness == \"mirrored\"", r#""boolean""#),
        ("= pow(len, 16)", r#"{"m":16}"#),
        ("= sqrt(pow(len, 2) * 1 m2)", r#"{"m":2}"#),
        ("= len * 1 rad / 1 rad", r#"{"m":1}"#),
        ("= -len", r#"{"m":1}"#),
        ("= [len, n, [flag]]", r#"[{"m":1},"integer",["boolean"]]"#),
        ("= if(flag, [1], [1.5])", r#"[{}]"#),
        ("= min(n, 1, 2.5, n)", "{}"),
        ("= round(n / 2)", r#""integer""#),
        ("= format(n / 3, \"0.0\")", r#""string""#),
        ("= 1 J / 1 s == 1 W", r#""boolean""#),
        // An untaken branch is typed too, and an error there is a load error (below).
        ("= if(true, 1, 2)", r#""integer""#),
    ];
    for &(text, want) in typed {
        assert_eq!(type_of(text), Ok(Some(want.to_string())), "{text}");
    }
    // Pending constructs leave the whole expression untyped (lowering rule 10).
    for text in [
        "= host.side + 1",
        "= profile",
        "= len(1) + true",
        "= (len).x",
        "= isBound(host) && host.depth > 0 m",
    ] {
        assert_eq!(type_of(text), Ok(None), "{text}");
    }
    let errors: &[(&str, ErrorCode)] = &[
        ("= if(false, 1, 1 + true)", ErrorCode::Type),
        ("= mat == mat", ErrorCode::Type),
        ("= if(flag, mat, mat)", ErrorCode::Type),
        ("= [mat]", ErrorCode::Type),
        ("= isSet(rows)", ErrorCode::Type),
        ("= isBound(len)", ErrorCode::Type),
        ("= rows", ErrorCode::Type),
        ("= sin(1 deg * 1 m)", ErrorCode::Type),
        ("= len < len < len", ErrorCode::Type),
        ("= flag + flag", ErrorCode::Type),
        ("= concat(\"a\", flag)", ErrorCode::Type),
        ("= lookup(rows, [], \"x\", \"exact\")", ErrorCode::Lookup),
        ("= lookup(len, [1], \"x\", \"exact\")", ErrorCode::Lookup),
        ("= lookup(cat, [1 m], \"w\", \"exact\")", ErrorCode::Lookup),
        // Dimension exponents stop at ±(2^31 − 1), an implementation limit: 16^8 = 2^32.
        (
            "= pow(pow(pow(pow(pow(pow(pow(pow(len, 16), 16), 16), 16), 16), 16), 16), 16)",
            ErrorCode::Type,
        ),
        ("= pow(len, 17)", ErrorCode::PowLimit),
        ("= pow(len, -1)", ErrorCode::LiteralArgument),
    ];
    for &(text, code) in errors {
        assert_eq!(type_of(text), Err(code), "{text}");
    }
}

#[test]
fn declared_types_and_fit() {
    let length = Type::declared(&Value::String("length".into())).unwrap();
    assert!(Type::Integer.fits(&Type::Integer));
    assert!(Type::Integer.fits(&Type::dimensionless()));
    assert!(!Type::dimensionless().fits(&Type::Integer));
    assert!(!Type::Integer.fits(&length));
    assert!(length.fits(&length));
    assert!(Type::Material.fits(&Type::Material));
    assert!(Type::Slot.fits(&Type::Slot));
    assert!(!Type::Material.fits(&Type::Slot));
    for t in ["path", "layerSet", "profileSet", "point", "list", "Length"] {
        assert_eq!(Type::declared(&Value::String(t.into())), None, "{t}");
    }
}

#[test]
fn input_literals_take_named_units_of_their_type() {
    let (scope, _) = env();
    let length = Type::declared(&Value::String("length".into())).unwrap();
    let lit = |json: &str, ty: &Type| input_literal(&parse(json).unwrap(), ty, &scope);
    assert!(lit(r#"{"q": "600", "u": "mm"}"#, &length).is_ok());
    assert_eq!(
        lit(r#"{"q": "1", "u": "mm.m/m"}"#, &length)
            .unwrap_err()
            .code,
        ErrorCode::InvalidValue
    );
    assert_eq!(
        lit(r#"{"q": "1", "u": "kg"}"#, &length).unwrap_err().code,
        ErrorCode::Type
    );
    assert_eq!(lit("2", &length).unwrap_err().code, ErrorCode::Type);
    assert_eq!(lit("\"= 1 m\"", &length).unwrap_err().code, ErrorCode::Type);
    assert!(lit("7", &Type::Integer).is_ok());
    // Literal-only: a string beginning with `=` is a string, and an AST node is no literal.
    assert_eq!(
        lit("\"=x\"", &Type::String).unwrap(),
        Lit::String("=x".into())
    );
    assert_eq!(
        lit(r#"{"op": "lit", "args": [5]}"#, &Type::Integer)
            .unwrap_err()
            .code,
        ErrorCode::Type
    );
    assert_eq!(
        lit("7.5", &Type::Integer).unwrap_err().code,
        ErrorCode::Type
    );
    assert_eq!(
        lit(r#"{"uri": "https://example.org/m"}"#, &Type::Material)
            .unwrap_err()
            .code,
        ErrorCode::InvalidValue
    );
    let err = lit(r#"{"uri": "https://example.org/m"}"#, &Type::Slot).unwrap_err();
    assert!(
        err.to_string()
            .ends_with(": a slot input has no literal form"),
        "{err}"
    );
}

// The error model.

#[test]
fn registry_codes() {
    let (scope, _) = env();
    let code = |text: &str| {
        lower(&Value::String(text.into()), &scope)
            .unwrap_err()
            .code
            .registry_code()
    };
    assert_eq!(code("= pow(len, 17)"), Some("limitPow"));
    assert_eq!(code("= pow(len, n)"), Some("load"));
    assert_eq!(code("= 012"), Some("load"));
    let deep = format!("= {}1{}", "abs(".repeat(300), ")".repeat(300));
    assert_eq!(code(&deep), Some("limitAstDepth"));
    assert_eq!(ErrorCode::NoTextForm.registry_code(), None);
    assert_eq!(ErrorCode::Type.registry_code(), Some("load"));
    // The codes `ErrorCode::registry_code` and `JcsError::registry_code` return, kept in this list
    // by hand, are rows of the registry.
    let registry = include_str!("../../../spec/error-codes.md");
    let jcs = JcsError::TooDeep { limit: 600 }.registry_code();
    for code in ["load", "limitPow", "limitAstDepth", jcs] {
        assert!(registry.contains(&format!("| `{code}` |")), "{code}");
    }
}

#[test]
fn document_depth_limit_is_600() {
    let nested = |n: usize| format!("{}{}", "[".repeat(n), "]".repeat(n));
    assert!(parse_document(&nested(600)).is_ok());
    let err = parse_document(&nested(601)).unwrap_err();
    assert_eq!(err, JcsError::TooDeep { limit: 600 });
    assert_eq!(err.registry_code(), "limitJsonDepth");
    // `parse` keeps the canonicaliser's own guard.
    assert!(parse(&nested(601)).is_ok());
}

#[test]
fn input_ids_follow_the_id_grammar() {
    let mut scope = Scope::new();
    for bad in ["Width", "_w", "w_1"] {
        assert_eq!(
            scope.declare(bad, NameKind::Input).unwrap_err().code,
            ErrorCode::InvalidId,
            "{bad}"
        );
        // Other names keep the identifier grammar while their patterns are open (item 46).
        scope.declare(bad, NameKind::Derived).unwrap();
    }
    scope.declare("w1", NameKind::Input).unwrap();
}

#[test]
fn exponent_overflow_is_a_load_error() {
    // A dimension exponent of i32::MIN cannot come from lowering or from_json, which bound it to
    // ±(2^31 − 1), but a node built by hand can hold one: dividing by it must not overflow.
    let template = parse(
        r#"{"op": "/", "args": [{"op": "lit", "args": [1, {"m": 1}]},
                               {"op": "lit", "args": [1, {"m": 1}]}]}"#,
    )
    .unwrap();
    let lit = |e: i32| {
        Node::Lit(Lit::Quantity {
            value: 1.0,
            dim: [("m".to_string(), e)].into(),
        })
    };
    let env = TypeEnv::new();
    let cases = [(1, i32::MIN), (i32::MIN, 1), (-2, i32::MAX), (-i32::MAX, 1)];
    for (a, b) in cases {
        let mut node = Node::from_json(&template).unwrap();
        if let Node::Call { args, .. } = &mut node {
            *args = vec![lit(a), lit(b)];
        }
        assert_eq!(
            typecheck(&node, &env).unwrap_err().code,
            ErrorCode::Type,
            "{a} / {b}"
        );
    }
    // pow reaching exactly -2^31, outside the bound too.
    let pow =
        parse(r#"{"op": "pow", "args": [{"op": "lit", "args": [1, {"m": -134217728}]}, {"op": "lit", "args": [16]}]}"#)
            .unwrap();
    let node = Node::from_json(&pow).unwrap();
    assert_eq!(typecheck(&node, &env).unwrap_err().code, ErrorCode::Type);
}
