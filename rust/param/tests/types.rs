// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Typing and units beyond the vectors (`tests/conformance.rs` runs
//! `spec/vectors/numerics.json` and `spec/vectors/builtins.json`): the compound-unit grammar,
//! typing rules, declared types and registry codes.

use ifcx_param::expr::{
    input_literal, lower, typecheck, Column, ErrorCode, EvalErrorCode, Lit, NameKind, Node,
    NodeKind, Scope, Table, Type, TypeEnv,
};
use ifcx_param::jcs::{parse, parse_document, JcsError, Value};

mod common;
use common::canon;

// The unit grammar, beyond the vectors.

fn quantity(q: &str, u: &str) -> Result<(f64, String), ErrorCode> {
    let v = parse(&format!(r#"{{"q": "{q}", "u": "{u}"}}"#)).unwrap();
    match lower(&v, &Scope::new()).map_err(|e| e.code)?.kind {
        NodeKind::Lit(Lit::Quantity { value, dim }) => {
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
    // At most 64 unit names, `limitUnitNames`, on both sides of the `/` together. A string of
    // non-names is no unit, however long.
    let names = |u: &str, k: usize| vec![u; k].join(".");
    let m = quantity("1", &names("m", 64)).unwrap();
    assert_eq!(m, (1.0, r#"{"m":64}"#.to_string()));
    let ft = format!("{}/({})", names("ft", 32), names("ft", 32));
    assert_eq!(quantity("1", &ft).unwrap().0, 1.0);
    assert_eq!(
        quantity("1", &names("m", 65)),
        Err(ErrorCode::UnitNamesLimit)
    );
    let over = format!("m/({})", names("min", 64));
    assert_eq!(quantity("1", &over), Err(ErrorCode::UnitNamesLimit));
    assert_eq!(quantity("1", &names("x", 65)), Err(ErrorCode::InvalidValue));
}

#[test]
fn very_long_decimals_round_correctly() {
    // 400 digits, `limitDigits`, round correctly; 401 are a load error, as a `q` or a numeral.
    let long = format!("1.{}", "0".repeat(399));
    assert_eq!(quantity(&long, "m"), Ok((1.0, r#"{"m":1}"#.to_string())));
    let (v, _) = quantity(&long, "l/min").unwrap();
    assert_eq!(v, 1.0 / 60000.0);
    let tiny = format!("-0.{}1", "0".repeat(398));
    assert_eq!(quantity(&tiny, "m").unwrap().0, 0.0);
    let over = format!("{long}0");
    assert_eq!(quantity(&over, "m"), Err(ErrorCode::DigitsLimit));
    let text = lower(&Value::String(format!("= {over} m")), &Scope::new());
    assert_eq!(text.unwrap_err().code, ErrorCode::DigitsLimit);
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
        let NodeKind::Lit(Lit::Quantity { value, .. }) = node.kind else {
            panic!("{u}")
        };
        assert_eq!(value.to_bits(), from_json.0.to_bits(), "{u}");
    }
    // Old sketch units that are not in the table do not follow a numeral; compounds do.
    assert!(lower(&Value::String("= 2 degC".into()), &Scope::new()).is_err());
    for (text, u) in [("= 1 l/s", "l/s"), ("= 1 kg/m3", "kg/m3")] {
        let node = lower(&Value::String(text.into()), &Scope::new()).unwrap();
        let json = format!(r#"{{"q": "1", "u": "{u}"}}"#);
        let from_json = lower(&parse(&json).unwrap(), &Scope::new()).unwrap();
        assert_eq!(node, from_json, "{text}");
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
        ("= len([])", r#""integer""#),
        ("= switch(n, 1, [1], 2, [2.5], [3])", "[{}]"),
        ("= at([[1, len], [2.5, len]], n)", r#"[{},{"m":1}]"#),
        (
            "= flatten([[len], [n, flag]])",
            r#"[{"m":1},"integer","boolean"]"#,
        ),
    ];
    for &(text, want) in typed {
        assert_eq!(type_of(text), Ok(Some(want.to_string())), "{text}");
    }
    // Pending constructs leave the whole expression untyped (lowering rule 10).
    for text in [
        "= host.side + 1",
        "= profile",
        "= length(profile) + true",
        "= len(host.layers) + true",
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
        // Dimension exponents stop at ±(2^31 − 1), `limitExponent`: 16^8 = 2^32.
        (
            "= pow(pow(pow(pow(pow(pow(pow(pow(len, 16), 16), 16), 16), 16), 16), 16), 16)",
            ErrorCode::ExponentLimit,
        ),
        ("= len(1)", ErrorCode::Type),
        ("= sum([])", ErrorCode::Type),
        ("= at([1, flag], 0)", ErrorCode::Type),
        ("= flatten([1])", ErrorCode::Type),
        ("= switch(mat, 1, 2)", ErrorCode::Type),
        ("= switch(n, 1, 2, 1, 3)", ErrorCode::Type),
        ("= switch(n, n, 2)", ErrorCode::LiteralArgument),
        ("= switch(n, 1)", ErrorCode::Arity),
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
    for (name, dim) in [
        ("dimensionless", "{}"),
        ("pressure", r#"{"kg":1,"m":-1,"s":-2}"#),
        ("time", r#"{"s":1}"#),
        ("volumetricFlow", r#"{"m":3,"s":-1}"#),
        ("voltage", r#"{"A":-1,"kg":1,"m":2,"s":-3}"#),
        ("current", r#"{"A":1}"#),
    ] {
        let ty = Type::declared(&Value::String(name.into())).unwrap();
        assert_eq!(canon(&ty.to_json()), dim, "{name}");
    }
    for t in [
        "path",
        "layerSet",
        "profileSet",
        "point",
        "list",
        "Length",
        "ratio",
        "flow",
        "duration",
    ] {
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

#[test]
fn input_literals_of_the_types_of_item_65() {
    let (scope, _) = env();
    let lit = |json: &str, ty: &str| {
        let ty = Type::declared(&Value::String(ty.into())).unwrap();
        input_literal(&parse(json).unwrap(), &ty, &scope)
    };
    let si = |q: &str, u: &str, ty: &str| {
        let json = format!(r#"{{"q": "{q}", "u": "{u}"}}"#);
        match lit(&json, ty) {
            Ok(Lit::Quantity { value, .. }) => Ok(value),
            Ok(other) => panic!("{other:?}"),
            Err(e) => Err(e.code),
        }
    };
    for (q, u, ty, want) in [
        ("0.35", "1", "dimensionless", 0.35),
        ("2.5", "bar", "pressure", 250_000.0),
        ("250", "mbar", "pressure", 25_000.0),
        ("5", "kPa", "pressure", 5000.0),
        ("5", "Pa", "pressure", 5.0),
        ("1.5", "min", "time", 90.0),
        ("1", "h", "time", 3600.0),
        ("0.1", "s", "time", 0.1),
        ("36", "m3/h", "volumetricFlow", 0.01),
        ("2.1", "l/s", "volumetricFlow", 0.0021),
        ("1", "m3/s", "volumetricFlow", 1.0),
        ("230", "V", "voltage", 230.0),
        ("0.5", "A", "current", 0.5),
    ] {
        assert_eq!(si(q, u, ty), Ok(want), "{q} {u}");
    }
    // A named unit of another dimension is a type error, a string that is no unit of an input's
    // literal an invalid value.
    for (u, ty, code) in [
        ("m", "dimensionless", ErrorCode::Type),
        ("rad", "dimensionless", ErrorCode::Type),
        ("%", "dimensionless", ErrorCode::InvalidValue),
        ("m/m", "dimensionless", ErrorCode::InvalidValue),
        ("1", "length", ErrorCode::InvalidValue),
        ("kN", "pressure", ErrorCode::Type),
        ("N/mm2", "pressure", ErrorCode::InvalidValue),
        ("Hz", "time", ErrorCode::Type),
        ("m3", "volumetricFlow", ErrorCode::Type),
        ("l/min", "volumetricFlow", ErrorCode::InvalidValue),
        ("W", "voltage", ErrorCode::Type),
        ("W/A", "voltage", ErrorCode::InvalidValue),
        ("V", "current", ErrorCode::Type),
        ("mA", "current", ErrorCode::InvalidValue),
    ] {
        assert_eq!(si("1", u, ty), Err(code), "{u} for {ty}");
    }
    // Past the largest double in pascals, though not in bar.
    let over = format!("2{}", "0".repeat(303));
    assert!(si(&over, "bar", "pressure").is_err());
    // A bare number is an integer or no literal, and an integer input takes no `1` unit.
    for json in ["1", "0", "0.35"] {
        for ty in ["dimensionless", "pressure", "volumetricFlow"] {
            assert!(lit(json, ty).is_err(), "{json} for {ty}");
        }
    }
    assert!(lit(r#"{"q": "1", "u": "1"}"#, "integer").is_err());
    let hint = lit("0.35", "dimensionless").unwrap_err().to_string();
    assert!(hint.contains(r#"{"q": "0.35", "u": "1"}"#), "{hint}");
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
    // The codes `ErrorCode::registry_code`, `JcsError::registry_code` and
    // `EvalErrorCode::registry_code` return, kept in this list by hand, are rows of the registry.
    let registry = include_str!("../../../spec/error-codes.md");
    let jcs = JcsError::TooDeep { limit: 600 }.registry_code();
    let unsupported = EvalErrorCode::Unsupported.registry_code();
    for code in ["load", "limitPow", "limitAstDepth", jcs, unsupported] {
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
    // Every name of the shared namespace is an id: `[A-Za-z][A-Za-z0-9_]*`, not `true` or
    // `false` (Annex C item 46).
    let mut scope = Scope::new();
    for bad in ["_w", "1w", "w-1"] {
        for kind in [NameKind::Input, NameKind::Derived, NameKind::Table] {
            assert_eq!(
                scope.declare(bad, kind).unwrap_err().code,
                ErrorCode::InvalidId,
                "{bad} {kind:?}"
            );
        }
    }
    for good in ["w1", "Width", "DN", "w_1"] {
        scope.declare(good, NameKind::Input).unwrap();
    }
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
        Node::from(NodeKind::Lit(Lit::Quantity {
            value: 1.0,
            dim: [("m".to_string(), e)].into(),
        }))
    };
    let env = TypeEnv::new();
    let cases = [(1, i32::MIN), (i32::MIN, 1), (-2, i32::MAX), (-i32::MAX, 1)];
    for (a, b) in cases {
        let mut node = Node::from_json(&template).unwrap();
        if let NodeKind::Call { args, .. } = &mut node.kind {
            *args = vec![lit(a), lit(b)];
        }
        assert_eq!(
            typecheck(&node, &env).unwrap_err().code,
            ErrorCode::ExponentLimit,
            "{a} / {b}"
        );
    }
    // pow reaching exactly -2^31, outside the bound too.
    let pow =
        parse(r#"{"op": "pow", "args": [{"op": "lit", "args": [1, {"m": -134217728}]}, {"op": "lit", "args": [16]}]}"#)
            .unwrap();
    let node = Node::from_json(&pow).unwrap();
    assert_eq!(
        typecheck(&node, &env).unwrap_err().code,
        ErrorCode::ExponentLimit
    );
    // A `lit` exponent past the bound is `limitExponent`; one that is no integer is malformed.
    let lit = |e: &str| {
        let json = parse(&format!(r#"{{"op": "lit", "args": [1, {{"m": {e}}}]}}"#)).unwrap();
        Node::from_json(&json).map(|_| ()).map_err(|e| e.code)
    };
    assert_eq!(lit("2147483647"), Ok(()));
    assert_eq!(lit("-2147483648"), Err(ErrorCode::ExponentLimit));
    assert_eq!(lit("1e300"), Err(ErrorCode::ExponentLimit));
    assert_eq!(lit("1.5"), Err(ErrorCode::MalformedNode));
    // A malformed object stays malformed whatever its exponents and their order.
    assert_eq!(lit(r#"2147483648, "x": 1"#), Err(ErrorCode::MalformedNode));
}

#[test]
fn type_errors_carry_the_span_of_their_node_and_name_the_unit() {
    let mut scope = Scope::new();
    let mut env = TypeEnv::new();
    for (name, ty) in [("a", "length"), ("b", "area"), ("m", "material")] {
        scope.declare(name, NameKind::Input).unwrap();
        env.input(name, Type::declared(&Value::String(ty.into())));
    }
    let error = |text: &str| {
        let node = lower(&Value::String(text.into()), &scope).unwrap();
        typecheck(&node, &env).unwrap_err()
    };
    let e = error("= 1 + (a + b)");
    assert_eq!(e.code, ErrorCode::Type);
    assert_eq!(e.span.map(|s| (s.start, s.end)), Some((6, 13)));
    assert!(e.message.contains("length (m), area (m2)"), "{e}");
    let e = error("= [a * a / 1 s] == [b]");
    assert!(e.message.contains("quantity (m2/s)"), "{e}");
    // A material input read as a value: the error stands at the name.
    let e = error("= [1, m]");
    assert_eq!(e.span.map(|s| (s.start, s.end)), Some((6, 7)));
}
