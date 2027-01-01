// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The evaluator beyond the vectors: which error wins when several could, what a mismatch
//! between the values and the types gives, and the field path a caller sets.

use std::collections::BTreeMap;

use ifcx_param::expr::{
    evaluate, evaluate_metered, lower, typecheck, Column, EvalError, EvalErrorCode, LookupMeter,
    NameKind, Row, Scope, Table, Type, TypeEnv, Val, Values,
};
use ifcx_param::jcs::Value;
use ifcx_param::math;

fn length() -> Type {
    Type::declared(&Value::String("length".into())).unwrap()
}

/// Inputs `n` (integer, 7), `len` (length, 2 m) and `opt` (length, unset), and the table `t`
/// keyed by the length `w` with rows 1 m and 2 m.
fn setup() -> (Scope, TypeEnv, Values) {
    let mut scope = Scope::new();
    let mut env = TypeEnv::new();
    let mut values = Values::new();
    for (name, ty, v) in [
        ("n", Type::Integer, Some(Val::Integer(7))),
        ("len", length(), Some(Val::Number(2.0))),
        ("opt", length(), None),
    ] {
        scope.declare(name, NameKind::Input).unwrap();
        env.input(name, Some(ty));
        values.input(name, v);
    }
    scope.declare("t", NameKind::Table).unwrap();
    let columns = BTreeMap::from([
        ("w".to_string(), Column::new(true, Some(length()))),
        ("k".to_string(), Column::new(true, Some(Type::Integer))),
    ]);
    let table = Table::new(vec!["w".into()], columns);
    let row = |w: f64, k: i64| {
        Row::from([
            ("w".to_string(), Val::Number(w)),
            ("k".to_string(), Val::Integer(k)),
        ])
    };
    values.table("t", &table, vec![row(1.0, 1), row(2.0, 2)]);
    env.table("t", table);
    (scope, env, values)
}

fn eval_in(text: &str, scope: &Scope, env: &TypeEnv, values: &Values) -> Result<Val, EvalError> {
    let node = lower(&Value::String(text.into()), scope).unwrap();
    let typed = typecheck(&node, env).unwrap().unwrap();
    evaluate(&typed, values)
}

fn eval(text: &str) -> Result<Val, EvalError> {
    let (scope, env, values) = setup();
    eval_in(text, &scope, &env, &values)
}

fn code(text: &str) -> EvalErrorCode {
    eval(text).unwrap_err().code
}

#[test]
fn the_left_operand_raises_first() {
    assert_eq!(
        code("= div(1, 0) + sqrt(-1)"),
        EvalErrorCode::DivisionByZero
    );
    assert_eq!(code("= sqrt(-1) + div(1, 0)"), EvalErrorCode::SqrtNegative);
    assert_eq!(code("= opt / (0 m * 1)"), EvalErrorCode::UnsetInput);
    // roundTo evaluates both arguments before it tests the step.
    assert_eq!(code("= roundTo(1 / 0, 0)"), EvalErrorCode::DivisionByZero);
    assert_eq!(code("= roundTo(1, sqrt(-1))"), EvalErrorCode::SqrtNegative);
    // A lookup's keys are evaluated before the table is searched.
    assert_eq!(
        code(r#"= lookup(t, [opt], "k", "exact")"#),
        EvalErrorCode::UnsetInput
    );
    assert_eq!(
        code("= concat(\"a\", format(1 / 0, \"0\"))"),
        EvalErrorCode::DivisionByZero
    );
}

#[test]
fn lazy_constructs_skip_what_they_do_not_select() {
    assert_eq!(eval("= if(n > 0, n, div(1, 0))"), Ok(Val::Integer(7)));
    assert_eq!(
        code("= if(n < 0, n, div(1, 0))"),
        EvalErrorCode::DivisionByZero
    );
    assert_eq!(eval("= isSet(opt) && opt > 1 m"), Ok(Val::Boolean(false)));
    assert_eq!(eval("= !isSet(opt) || opt > 1 m"), Ok(Val::Boolean(true)));
}

#[test]
fn lookups_on_values() {
    assert_eq!(
        eval(r#"= lookup(t, [1.4 m], "k", "nearest")"#),
        Ok(Val::Integer(1))
    );
    assert_eq!(
        eval(r#"= lookup(t, [1.5 m], "k", "nearest")"#),
        Ok(Val::Integer(1))
    );
    assert_eq!(
        eval(r#"= lookup(t, [1.9 m], "k", "range")"#),
        Ok(Val::Integer(1))
    );
    assert_eq!(
        code(r#"= lookup(t, [0.5 m], "k", "range")"#),
        EvalErrorCode::LookupMiss
    );
    // A bad key cell fails the lookup whatever the row order.
    let (scope, env, mut values) = setup();
    let table = Table::new(vec!["w".into()], BTreeMap::new());
    let row = |w: Val| Row::from([("w".to_string(), w), ("k".to_string(), Val::Integer(1))]);
    for rows in [
        vec![row(Val::Number(f64::NAN)), row(Val::Number(1.0))],
        vec![row(Val::Number(1.0)), row(Val::Number(f64::NAN))],
    ] {
        values.table("t", &table, rows);
        let e = eval_in(r#"= lookup(t, [1 m], "k", "exact")"#, &scope, &env, &values);
        assert_eq!(e.unwrap_err().code, EvalErrorCode::Unsupported);
    }
}

#[test]
fn integer_bounds_are_exact() {
    assert_eq!(
        eval("= -9007199254740991 - 0"),
        Ok(Val::Integer(-9007199254740991))
    );
    assert_eq!(
        code("= -9007199254740991 - 1"),
        EvalErrorCode::IntegerOverflow
    );
    assert_eq!(
        code("= round(-9007199254740992.0)"),
        EvalErrorCode::IntegerOverflow
    );
    assert_eq!(
        eval("= div(-9007199254740991, 9007199254740991)"),
        Ok(Val::Integer(-1))
    );
    assert_eq!(
        eval("= mod(-1, 9007199254740991)"),
        Ok(Val::Integer(9007199254740990))
    );
}

#[test]
fn elementary_functions_are_the_pinned_ones() {
    // 6381956970095103 × 2^797, the hard reduction case of the maths vectors.
    let hard = f64::from_bits(((849 + 1023) << 52) | (6381956970095103 - (1 << 52)));
    let (scope, env, values) = setup();
    for x in [0.5, 1.0, 3.0, 1e6, 1e300, -2.5, hard] {
        // Rust prints the shortest decimal that reads back as `x`, with no exponent.
        let at = |f: &str| eval_in(&format!("= {f}({x} rad)"), &scope, &env, &values);
        assert_eq!(at("sin"), Ok(Val::Number(math::sin(x))), "sin {x}");
        assert_eq!(at("cos"), Ok(Val::Number(math::cos(x))), "cos {x}");
        assert_eq!(at("tan"), Ok(Val::Number(math::tan(x))), "tan {x}");
    }
    assert_eq!(
        eval("= atan2(1 m, 1 m)"),
        Ok(Val::Number(math::atan2(1.0, 1.0)))
    );
}

#[test]
fn negative_zero_reads_as_positive_zero() {
    let (scope, env, mut values) = setup();
    values.input("len", Some(Val::Number(-0.0)));
    let got = eval_in("= len", &scope, &env, &values).unwrap();
    assert_eq!(got, Val::Number(0.0));
    let Val::Number(z) = got else { unreachable!() };
    assert!(z.is_sign_positive());
}

#[test]
fn values_that_do_not_match_the_types_are_unsupported() {
    let (scope, env, mut values) = setup();
    values.input("n", Some(Val::String("seven".into())));
    let e = eval_in("= n + 1", &scope, &env, &values).unwrap_err();
    assert_eq!(e.code, EvalErrorCode::Unsupported);
    assert_eq!(e.code.registry_code(), "unsupported");
    // A name the values lack, for a read and for isSet.
    let missing = Values::new();
    for text in [
        "= len",
        "= isSet(opt)",
        r#"= lookup(t, [1 m], "k", "exact")"#,
    ] {
        let e = eval_in(text, &scope, &env, &missing).unwrap_err();
        assert_eq!(e.code, EvalErrorCode::Unsupported, "{text}");
    }
}

#[test]
fn a_null_result_cell_is_unset_cell() {
    let (scope, env, mut values) = setup();
    let row = Row::from([("w".to_string(), Val::Number(1.0))]);
    values.table(
        "t",
        &Table::new(vec!["w".into()], BTreeMap::new()),
        vec![row],
    );
    for mode in ["exact", "nearest", "range"] {
        let text = format!(r#"= lookup(t, [1 m], "k", "{mode}")"#);
        let e = eval_in(&text, &scope, &env, &values).unwrap_err();
        assert_eq!(e.code, EvalErrorCode::UnsetCell, "{mode}");
    }
    // A branch not taken does not use the cell; a row that is not selected does not either.
    let untaken = r#"= if(false, lookup(t, [1 m], "k", "exact"), 3)"#;
    assert_eq!(eval_in(untaken, &scope, &env, &values), Ok(Val::Integer(3)));
    let miss = r#"= lookup(t, [2 m], "k", "exact")"#;
    let e = eval_in(miss, &scope, &env, &values).unwrap_err();
    assert_eq!(e.code, EvalErrorCode::LookupMiss);
}

#[test]
fn the_list_builtins_and_switch_have_codes_of_their_own() {
    for (text, code) in [
        ("= switch(n, 1, 2 m)", EvalErrorCode::SwitchMiss),
        ("= at([1, 2], 2)", EvalErrorCode::ListIndex),
        ("= at([1, 2], -1)", EvalErrorCode::ListIndex),
        (
            "= sum([9007199254740991, 1])",
            EvalErrorCode::IntegerOverflow,
        ),
    ] {
        assert_eq!(eval(text).unwrap_err().code, code, "{text}");
    }
}

#[test]
fn the_caller_sets_the_field_path() {
    let e = eval("= opt + 1 m").unwrap_err();
    assert_eq!(e.path, None);
    let e = e.with_path("/derived/area/expr");
    assert_eq!(e.path.as_deref(), Some("/derived/area/expr"));
    assert!(e
        .to_string()
        .starts_with("unsetInput at /derived/area/expr: "));
}

#[test]
fn handedness_is_normal_unless_set() {
    let (scope, env, mut values) = setup();
    let text = "= handedness == \"normal\"";
    assert_eq!(eval_in(text, &scope, &env, &values), Ok(Val::Boolean(true)));
    values.value("handedness", Val::String("mirrored".into()));
    assert_eq!(
        eval_in(text, &scope, &env, &values),
        Ok(Val::Boolean(false))
    );
}

#[test]
fn values_past_their_kind_are_unsupported_not_a_panic() {
    let (scope, env, mut values) = setup();
    values.input("n", Some(Val::Integer(i64::MIN)));
    for text in ["= -n", "= abs(n)", "= div(n, -1)", "= min(n, 1)"] {
        let e = eval_in(text, &scope, &env, &values).unwrap_err();
        assert_eq!(e.code, EvalErrorCode::Unsupported, "{text}");
    }
    values.input("len", Some(Val::Number(f64::INFINITY)));
    let e = eval_in("= format(len / 1 m, \"0\")", &scope, &env, &values).unwrap_err();
    assert_eq!(e.code, EvalErrorCode::Unsupported);
}

#[test]
fn is_set_reads_a_material_input() {
    let mut scope = Scope::new();
    let mut env = TypeEnv::new();
    let mut values = Values::new();
    for (name, set) in [("finish", true), ("lining", false)] {
        scope.declare(name, NameKind::Input).unwrap();
        env.input(name, Some(Type::Material));
        values.input(name, set.then_some(Val::Boolean(true)));
    }
    assert_eq!(
        eval_in("= isSet(finish)", &scope, &env, &values),
        Ok(Val::Boolean(true))
    );
    assert_eq!(
        eval_in("= isSet(lining)", &scope, &env, &values),
        Ok(Val::Boolean(false))
    );
}

#[test]
fn a_list_of_another_length_is_unsupported() {
    let (mut scope, mut env, mut values) = setup();
    scope.declare("pair", NameKind::Derived).unwrap();
    env.value("pair", Type::List(vec![Type::Integer, length()].into()));
    let three = Val::List(vec![Val::Integer(1), Val::Integer(2), Val::Integer(3)]);
    values.value("pair", three);
    let e = eval_in("= pair", &scope, &env, &values).unwrap_err();
    assert_eq!(e.code, EvalErrorCode::Unsupported);
}

/// `wrap` around `leaf` `n` times, closed with `close` as often.
fn nested(wrap: &str, leaf: &str, close: &str, n: usize) -> String {
    format!("= {}{leaf}{}", wrap.repeat(n), close.repeat(n))
}

/// Runs `f` on a thread with `size` bytes of stack. wasm32-wasip1 has no threads, so there `f`
/// runs on the caller's stack, which is 1 MiB.
fn on_stack<T: Send>(size: usize, f: impl FnOnce() -> T + Send) -> T {
    if cfg!(target_family = "wasm") {
        return f();
    }
    std::thread::scope(|s| {
        let t = std::thread::Builder::new().stack_size(size);
        let joined = t.spawn_scoped(s, f).unwrap().join();
        joined.unwrap_or_else(|e| std::panic::resume_unwind(e))
    })
}

/// Every shape at the deepest depth that lowers evaluates on a 1 MiB stack in a debug build, so
/// evaluation reaches as deep as lowering and typing do. Typing gets 1.5 MiB, since a document loads
/// on a thread of 2 MiB, and lowering natively more, so each size is that step's alone. This is the
/// tripwire for the frame sizes of both, and CI also runs it on wasm32-wasip1.
#[test]
fn the_deepest_expressions_evaluate_on_a_small_stack() {
    let n = ifcx_param::expr::MAX_AST_DEPTH - 1;
    let deep = i64::try_from(n).unwrap();
    // 0.5^n, exactly.
    let tiny = f64::from_bits((1023 - n as u64) << 52);
    let list = (0..n).fold(Val::Integer(7), |v, _| Val::List(vec![v]));
    let deepest = |wrap, leaf, close| nested(wrap, leaf, close, n);
    let cases = [
        (deepest("abs(", "n", ")"), Val::Integer(7)),
        (deepest("floor(", "1.5", ")"), Val::Integer(1)),
        (deepest("-(", "n", ")"), Val::Integer([7, -7][n % 2])),
        (deepest("!(", "true", ")"), Val::Boolean(n % 2 == 0)),
        (deepest("1 + (", "n", ")"), Val::Integer(7 + deep)),
        (deepest("0.5 * (", "1", ")"), Val::Number(tiny)),
        (deepest("true == (", "true", ")"), Val::Boolean(true)),
        (deepest("if(true, ", "len", ", 1 m)"), Val::Number(2.0)),
        (deepest("if(false, 1 m, ", "len", ")"), Val::Number(2.0)),
        (deepest("min(n, ", "1", ")"), Val::Integer(1)),
        (deepest("true && (", "true", ")"), Val::Boolean(true)),
        (deepest("false || (", "true", ")"), Val::Boolean(true)),
        (
            deepest("concat(\"\", ", "\"x\"", ")"),
            Val::String("x".into()),
        ),
        (deepest("[", "n", "]"), list),
        (deepest("switch(n, 7, ", "len", ", 1 m)"), Val::Number(2.0)),
        (deepest("switch(n, 1, 1 m, ", "len", ")"), Val::Number(2.0)),
        // A list adds a level here too.
        (nested("at([", "abs(len)", "], 0)", n / 2), Val::Number(2.0)),
        (nested("sum([", "abs(len)", "])", n / 2), Val::Number(2.0)),
        // The key list adds a level, so half as many lookups, and `abs` fills the last level.
        (
            nested("lookup(t, [", "abs(len)", r#"], "w", "exact")"#, n / 2),
            Val::Number(2.0),
        ),
    ];
    let (scope, env, values) = setup();
    for (text, want) in cases {
        let got = on_stack(64 << 20, || {
            let node = lower(&Value::String(text.clone()), &scope).unwrap();
            let typed = on_stack(3 << 19, || typecheck(&node, &env))
                .unwrap()
                .unwrap();
            on_stack(1 << 20, || evaluate(&typed, &values))
        });
        assert_eq!(got, Ok(want), "{text:.20}");
    }
    let text = nested("abs(", "n", ")", n + 1);
    assert!(
        lower(&Value::String(text), &scope).is_err(),
        "one deeper does not lower"
    );
}

/// One meter across an instance's expressions: each lookup of `t` (2 rows, 1 key column, no
/// string key) charges 2 units before it scans, so a skipped branch charges nothing.
#[test]
fn lookups_charge_one_meter() {
    let (scope, env, values) = setup();
    let run = |text: &str, meter: &mut LookupMeter| {
        let node = lower(&Value::String(text.into()), &scope).unwrap();
        let typed = typecheck(&node, &env).unwrap().unwrap();
        evaluate_metered(&typed, &values, meter)
    };
    let one = r#"= lookup(t, [1 m], "k", "exact")"#;
    let mut meter = LookupMeter::new(5);
    assert_eq!(run(one, &mut meter), Ok(Val::Integer(1)));
    assert_eq!(run(one, &mut meter), Ok(Val::Integer(1)));
    assert_eq!(meter.left(), 1);
    let e = run(one, &mut meter).unwrap_err();
    assert_eq!(e.code, EvalErrorCode::LimitLookup);
    assert_eq!(e.code.registry_code(), "limitLookup");
    assert_eq!(meter.left(), 0, "spent");
    let lazy = format!("= if(false, {}, 0)", &one[2..]);
    assert_eq!(run(&lazy, &mut LookupMeter::new(0)), Ok(Val::Integer(0)));
    // A miss is charged too: the charge comes before the scan.
    let mut meter = LookupMeter::new(2);
    let e = run(r#"= lookup(t, [3 m], "k", "exact")"#, &mut meter).unwrap_err();
    assert_eq!((e.code, meter.left()), (EvalErrorCode::LookupMiss, 0));
}

#[test]
fn strings_read_are_capped() {
    // A string read from an input or a lookup is capped, alone or in a list; key cells a lookup
    // only compares are not.
    let long = "é".repeat(4097);
    let mut scope = Scope::new();
    let mut env = TypeEnv::new();
    let mut values = Values::new();
    for (name, ty, v) in [
        ("s", Type::String, Val::String(long.clone())),
        ("ok", Type::String, Val::String("é".repeat(4096))),
        (
            "l",
            Type::List(vec![Type::String].into()),
            Val::List(vec![Val::String(long.clone())]),
        ),
    ] {
        scope.declare(name, NameKind::Input).unwrap();
        env.input(name, Some(ty));
        values.input(name, Some(v));
    }
    scope.declare("t", NameKind::Table).unwrap();
    let columns = BTreeMap::from([
        ("k".to_string(), Column::new(true, Some(Type::String))),
        ("v".to_string(), Column::new(true, Some(Type::String))),
    ]);
    let table = Table::new(vec!["k".into()], columns);
    let row = |k: &str, v: &str| {
        Row::from([
            ("k".to_string(), Val::String(k.into())),
            ("v".to_string(), Val::String(v.into())),
        ])
    };
    values.table("t", &table, vec![row(&long, "short"), row("a", &long)]);
    env.table("t", table);
    let code = |text: &str| eval_in(text, &scope, &env, &values).map_err(|e| e.code);
    assert_eq!(code("= s"), Err(EvalErrorCode::LimitString));
    assert_eq!(code("= l"), Err(EvalErrorCode::LimitString));
    assert_eq!(code("= ok"), Ok(Val::String("é".repeat(4096))));
    assert_eq!(
        code(r#"= lookup(t, ["a"], "v", "exact")"#),
        Err(EvalErrorCode::LimitString)
    );
    let first = format!(r#"= lookup(t, ["{long}"], "v", "exact")"#);
    assert_eq!(code(&first), Ok(Val::String("short".into())));
}

#[test]
fn a_value_of_another_kind_is_unsupported() {
    // `n` is typed as an integer; a stored string is not read as one.
    let (scope, env, _) = setup();
    for v in [
        Val::String("seven".into()),
        Val::Number(7.0),
        Val::Boolean(true),
    ] {
        let mut values = Values::new();
        values.input("n", Some(v));
        let e = eval_in("= n", &scope, &env, &values).unwrap_err();
        assert_eq!(e.code, EvalErrorCode::Unsupported);
    }
    let mut values = Values::new();
    values.input("len", Some(Val::Integer(2)));
    assert_eq!(
        eval_in("= len", &scope, &env, &values),
        Ok(Val::Number(2.0))
    );
}

#[test]
fn errors_carry_the_span_of_their_node() {
    let (scope, env, values) = setup();
    let span = |text: &str| {
        let e = eval_in(text, &scope, &env, &values).unwrap_err();
        (e.code, e.span.map(|s| (s.start, s.end)))
    };
    // The innermost node that fails, its parentheses included; UTF-16 code units.
    assert_eq!(
        span("= 1 + 1 / (n - n)"),
        (EvalErrorCode::DivisionByZero, Some((6, 17)))
    );
    assert_eq!(
        span("= 1 m + opt"),
        (EvalErrorCode::UnsetInput, Some((8, 11)))
    );
    assert_eq!(
        span("= concat(\"\u{1F600}\", \"x\") == \"y\" || sqrt(-len * len) > 0 m"),
        (EvalErrorCode::SqrtNegative, Some((30, 46)))
    );
    // A node read from JSON has no span.
    let json = ifcx_param::jcs::parse(
        r#"{"op":"/","args":[{"op":"lit","args":[1]},{"op":"lit","args":[0]}]}"#,
    )
    .unwrap();
    let node = lower(&json, &scope).unwrap();
    let e = evaluate(&typecheck(&node, &env).unwrap().unwrap(), &values).unwrap_err();
    assert_eq!((e.code, e.span), (EvalErrorCode::DivisionByZero, None));
}
