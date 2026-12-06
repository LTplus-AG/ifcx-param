// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Lowering and printing: every case of `spec/vectors/lowering.json`, and a print-and-relower
//! round trip of every expression in `docs/examples`.
//!
//! Both files are read at compile time, so the tests run on wasm32-wasip1 without file access.

use ifcx_param::expr::{lower, to_text, ErrorCode, NameKind, Node, Scope};
use ifcx_param::jcs::{canonical_string, parse, Value};

const VECTORS: &str = include_str!("../../../spec/vectors/lowering.json");

/// The repository's example documents, by file name.
macro_rules! examples {
    ($($file:literal),* $(,)?) => {
        &[$(($file, include_str!(concat!("../../../docs/examples/", $file)))),*]
    };
}

/// Every example document; `examples_are_all_listed` keeps this list complete.
const EXAMPLES: &[(&str, &str)] = examples![
    "casement-in-wall.ifcx",
    "casement-window.json",
    "catalog-products.ifcx",
    "interior-door-catalog.json",
    "interior-door.json",
    "lever-handle.json",
    "pipe-elbow-dims.json",
    "pipe-elbow.json",
    "railing.json",
    "splitter-silencer.json",
    "stair.json",
    "wall-basin-catalog.json",
    "wall-basin.json",
    "wall.json",
];

fn get<'a>(v: &'a Value, key: &str) -> Option<&'a Value> {
    match v {
        Value::Object(m) => m.get(key),
        _ => None,
    }
}

fn entries(v: Option<&Value>) -> Vec<(&String, &Value)> {
    match v {
        Some(Value::Object(m)) => m.iter().collect(),
        _ => Vec::new(),
    }
}

fn items(v: Option<&Value>) -> &[Value] {
    match v {
        Some(Value::Array(a)) => a,
        _ => &[],
    }
}

fn text(v: &Value) -> &str {
    match v {
        Value::String(s) => s,
        other => panic!("expected a string, got {other:?}"),
    }
}

fn canon(v: &Value) -> String {
    canonical_string(v).unwrap()
}

/// An enum's member ids: each a string or `{id, ...}`.
fn member_ids(members: &Value) -> Vec<String> {
    items(Some(members))
        .iter()
        .map(|m| text(get(m, "id").unwrap_or(m)).to_string())
        .collect()
}

/// Lowers `value`, prints the node, lowers the text again, and checks the two nodes are equal.
fn round_trip(node: &Node, scope: &Scope) -> Result<(), String> {
    let printed = to_text(node).map_err(|e| format!("does not print: {e}"))?;
    let back = lower(&Value::String(printed.clone()), scope)
        .map_err(|e| format!("prints as {printed}, which fails: {e}"))?;
    if back != *node {
        return Err(format!(
            "prints as {printed}, which lowers to {}",
            canon(&back.to_json())
        ));
    }
    Ok(())
}

// The vector file. A case lowers in a definition that declares the file's scope, with the case's
// own scope members replacing the file's, either in a check or at "$value" in a named host.

/// A scope declaring `names` and the enums of an `enums` member.
fn scope_of<'a>(
    names: impl IntoIterator<Item = (&'a str, NameKind)>,
    enums: Option<&Value>,
) -> Result<Scope, ifcx_param::expr::Error> {
    let mut scope = Scope::new();
    for (name, kind) in names {
        scope.declare(name, kind)?;
    }
    for (name, members) in entries(enums) {
        scope.declare_enum(name, member_ids(members))?;
    }
    Ok(scope)
}

fn vector_scope(file: &Value, case: &Value) -> Result<Scope, ifcx_param::expr::Error> {
    let member = |k: &str| {
        get(case, "scope")
            .and_then(|s| get(s, k))
            .or_else(|| get(get(file, "scope").unwrap(), k))
    };
    let inputs = entries(member("inputs"))
        .into_iter()
        .map(|(n, ty)| (n.as_str(), NameKind::input(text(ty))));
    let others = [
        ("derived", NameKind::Derived),
        ("tables", NameKind::Table),
        ("datums", NameKind::Datum),
        ("contexts", NameKind::Context),
    ]
    .into_iter()
    .flat_map(|(key, kind)| items(member(key)).iter().map(move |n| (text(n), kind)));
    scope_of(inputs.chain(others), member("enums"))
}

/// The scope at "$value" in a host's ops: a repeat's index is in scope in its `key` and `body`.
/// `None` when `x` holds no "$value".
fn host_scope(x: &Value, scope: &Scope) -> Option<Result<Scope, ifcx_param::expr::Error>> {
    match x {
        Value::String(s) if s == "$value" => Some(Ok(scope.clone())),
        Value::Array(a) => a.iter().find_map(|v| host_scope(v, scope)),
        Value::Object(m) => m.iter().find_map(|(k, v)| match repeat_index(x) {
            Some(i) if k == "key" || k == "body" => match scope.with_repeat_index(i) {
                Ok(inner) => host_scope(v, &inner),
                Err(e) => host_scope(v, scope).map(|_| Err(e)),
            },
            _ => host_scope(v, scope),
        }),
        _ => None,
    }
}

/// The index name of a repeat op.
fn repeat_index(x: &Value) -> Option<&str> {
    match (get(x, "op"), get(x, "index")) {
        (Some(Value::String(op)), Some(Value::String(i))) if op == "repeat" => Some(i),
        _ => None,
    }
}

/// A case's value and the scope it lowers in; an error where building them is the load error.
fn vector_input(file: &Value, case: &Value) -> Result<(Value, Scope), String> {
    let value = if let Some(t) = get(case, "text") {
        t.clone()
    } else if let Some(json) = get(case, "valueJson") {
        parse(text(json)).map_err(|e| format!("valueJson: {e}"))?
    } else {
        get(case, "value")
            .expect("a case has text, value or valueJson")
            .clone()
    };
    let mut scope = vector_scope(file, case).map_err(|e| format!("scope: {e}"))?;
    if let Some(host) = get(case, "host") {
        let ops = get(get(file, "hosts").unwrap(), text(host))
            .unwrap_or_else(|| panic!("no host {host:?}"));
        scope = host_scope(ops, &scope)
            .expect("the host holds \"$value\"")
            .map_err(|e| format!("host: {e}"))?;
    }
    Ok((value, scope))
}

#[test]
fn lowering_vectors() {
    let file = parse(VECTORS).unwrap();
    let cases = items(get(&file, "cases"));
    assert!(cases.len() >= 220, "vector file looks truncated");
    let mut failures = Vec::new();
    for case in cases {
        let id = text(get(case, "id").unwrap());
        let lowered = vector_input(&file, case).and_then(|(value, scope)| {
            lower(&value, &scope)
                .map(|n| (n, scope))
                .map_err(|e| e.to_string())
        });
        match (get(case, "ast"), lowered) {
            (Some(want), Ok((node, scope))) => {
                let got = canon(&node.to_json());
                if got != canon(want) {
                    failures.push(format!("{id}: lowers to {got}, expected {}", canon(want)));
                } else if let Err(e) = round_trip(&node, &scope) {
                    failures.push(format!("{id}: {e}"));
                }
            }
            (Some(_), Err(e)) => failures.push(format!("{id}: {e}")),
            (None, Ok((node, _))) => failures.push(format!(
                "{id}: lowers to {}, expected a load error",
                canon(&node.to_json())
            )),
            (None, Err(_)) => {}
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {} vectors failed:\n{}",
        failures.len(),
        cases.len(),
        failures.join("\n")
    );
}

// Error codes and positions the vectors do not pin.

fn error(text: &str) -> ifcx_param::expr::Error {
    let mut scope = Scope::new();
    scope.declare("a", NameKind::Input).unwrap();
    scope.declare("host", NameKind::Context).unwrap();
    scope.declare_enum("DN", ["dn15", "dn25"]).unwrap();
    match lower(&Value::String(text.into()), &scope) {
        Ok(n) => panic!("{text:?} lowered to {}", canon(&n.to_json())),
        Err(e) => e,
    }
}

#[test]
fn error_codes_and_offsets() {
    let cases: &[(&str, ErrorCode, usize)] = &[
        ("= a & a", ErrorCode::UnexpectedCharacter, 4),
        ("= 012", ErrorCode::LeadingZero, 2),
        ("= \"abc", ErrorCode::InvalidString, 6),
        ("= \"\\ud800\"", ErrorCode::InvalidString, 3),
        ("= a a", ErrorCode::UnexpectedToken, 4),
        ("=", ErrorCode::UnexpectedToken, 1),
        ("= 9007199254740992", ErrorCode::IntegerRange, 2),
        ("= nope + 1", ErrorCode::UndeclaredName, 2),
        ("= a + DN", ErrorCode::BareEnum, 6),
        ("= DN.dn99", ErrorCode::UnknownMember, 5),
        ("= a.x", ErrorCode::FieldPath, 2),
        ("= host.true", ErrorCode::ReservedName, 7),
        ("= foo(a)", ErrorCode::UnknownFunction, 2),
        ("= 1 + sin()", ErrorCode::Arity, 6),
        ("= pow(a, a)", ErrorCode::LiteralArgument, 2),
        ("= [v => v]", ErrorCode::LambdaPosition, 2),
        ("= map([a], (v => v) + 1)", ErrorCode::LambdaPosition, 20),
    ];
    for &(text, code, at) in cases {
        let e = error(text);
        assert_eq!((e.code, e.at), (code, Some(at)), "{text:?}: {e}");
    }
}

#[test]
fn source_json_errors() {
    // A typed enum literal is checked against the scope, which declares only names and
    // members in their grammars. Inside a wire node the same value fails the node's shape check
    // first (wire_nodes_round_trip_and_reject_bad_shapes).
    let mut scope = Scope::new();
    scope.declare_enum("DN", ["dn15"]).unwrap();
    for (json, code) in [
        (r#"{"enum":"DN","member":"Dn15"}"#, ErrorCode::UnknownMember),
        (
            r#"{"enum":"D N","member":"dn15"}"#,
            ErrorCode::UnknownMember,
        ),
        (
            r#"{"op":"lit","args":[1,{"mm":1}]}"#,
            ErrorCode::MalformedNode,
        ),
    ] {
        let e = lower(&parse(json).unwrap(), &scope).unwrap_err();
        assert_eq!(e.code, code, "{json}: {e}");
    }
}

#[test]
fn depth_limits() {
    let deep = |n: usize| format!("= {}a", "-".repeat(n));
    let nest =
        |open: &str, close: &str, n: usize| format!("= {}a{}", open.repeat(n), close.repeat(n));
    let mut scope = Scope::new();
    scope.declare("a", NameKind::Input).unwrap();
    let lowers = |v: Value| lower(&v, &scope).is_ok();
    // A too-deep expression is reported at its start, after `= `, on every path: prefixes,
    // operators, calls, lists, lambdas, and text inside JSON arrays, at the limit and past it.
    let too_deep = |v: Value| {
        let e = lower(&v, &scope).unwrap_err();
        assert_eq!((e.code, e.at), (ErrorCode::TooDeep, Some(2)), "{e}");
    };
    // 255 negations and a ref are 256 nodes deep: the limit.
    assert!(lowers(Value::String(deep(255))));
    too_deep(Value::String(deep(256)));
    too_deep(Value::String(deep(100_000)));
    // A long left-associative chain is deep too.
    too_deep(Value::String(format!("= a{}", " + a".repeat(300))));
    // Parentheses add no node, so the spec allows any number; they cost no stack.
    for n in [257, 100_000] {
        let node = lower(&Value::String(nest("(", ")", n)), &scope).unwrap();
        assert_eq!(canon(&node.to_json()), r#"{"args":["a"],"op":"ref"}"#);
    }
    // Each group closed by `) + a` adds a node: 255 of them are at the limit.
    let chain = |n: usize| format!("= {}a{}", "(".repeat(n), ") + a".repeat(n));
    assert!(lowers(Value::String(chain(255))));
    too_deep(Value::String(chain(256)));
    too_deep(Value::String(chain(1000)));
    // So does each operator a group is the right operand of.
    let right = |n: usize| format!("= {}a{}", "a + (".repeat(n), ")".repeat(n));
    assert!(lowers(Value::String(right(255))));
    too_deep(Value::String(right(256)));
    too_deep(Value::String(right(100_000)));
    // Prefix operators before parentheses add a node each.
    assert!(lowers(Value::String(nest("-(", ")", 255))));
    too_deep(Value::String(nest("-(", ")", 256)));
    too_deep(Value::String(nest("-(", ")", 100_000)));
    // Calls and lists nest and add a node each: 255 of them around a ref are at the limit.
    for open in ["abs(", "["] {
        let close = if open == "[" { "]" } else { ")" };
        assert!(lowers(Value::String(nest(open, close, 255))));
        for n in [256, 257, 300, 100_000] {
            too_deep(Value::String(nest(open, close, n)));
        }
    }
    // Parentheses between calls, and around lambdas, do not count toward the limit.
    assert!(lowers(Value::String(nest("((abs(", ")))", 255))));
    let lambdas = |n: usize| format!("= map([a], {}a{})", "((v => ".repeat(n), "))".repeat(n));
    assert!(lowers(Value::String(lambdas(254))));
    too_deep(Value::String(lambdas(255)));
    too_deep(Value::String(lambdas(300)));
    // JSON arrays count toward the AST depth of the text inside them.
    let in_arrays = |t: String| (0..5).fold(Value::String(t), |v, _| Value::Array(vec![v]));
    assert!(lowers(in_arrays(deep(250))));
    too_deep(Value::Array(vec![in_arrays(deep(250))]));
    assert!(lowers(in_arrays(nest("abs(", ")", 250))));
    too_deep(in_arrays(nest("abs(", ")", 251)));
    too_deep(in_arrays(nest("abs(", ")", 300)));
    // A first group with no prefix and no pending operator adds no node, at the top or directly
    // inside a call, list, lambda or array-nested string.
    let core = |open: &str, close: &str, n: usize, core: &str| {
        format!("= {}{core}{}", open.repeat(n), close.repeat(n))
    };
    assert!(lowers(Value::String(core("abs(", ")", 255, "(a)"))));
    assert!(lowers(Value::String(core("[", "]", 255, "(a)"))));
    assert!(lowers(Value::String(core("abs(", ")", 254, "(a + (a))"))));
    assert!(lowers(Value::String(format!("= ({})", &right(255)[2..]))));
    assert!(lowers(Value::String(format!(
        "= ({})",
        &nest("-(", ")", 255)[2..]
    ))));
    assert!(lowers(Value::String(format!(
        "= map([a], {}(a){})",
        "((v => ".repeat(254),
        "))".repeat(254)
    ))));
    assert!(lowers(in_arrays(core("abs(", ")", 250, "(a)"))));
    too_deep(Value::String(core("abs(", ")", 256, "(a)")));
    // Once the nesting proves the depth, too-deep wins over a later syntax error.
    too_deep(Value::String(format!(
        "= {}a{} a",
        "a + (".repeat(300),
        ")".repeat(10)
    )));
    too_deep(Value::String(format!("= {})", "-(".repeat(300))));
    // The start is the first token, wherever it is.
    let e = error(&format!("=   {}", &deep(256)[2..]));
    assert_eq!((e.code, e.at), (ErrorCode::TooDeep, Some(4)));
    // An unclosed group fails at the end of the text.
    let e = error("= ((a");
    assert_eq!((e.code, e.at), (ErrorCode::UnexpectedToken, Some(5)));
}

#[test]
fn runs_of_parentheses_close_one_at_a_time() {
    // A run of `(` shares one group record; fields, operators and prefixes between its `)`
    // still apply to the right group.
    let mut scope = Scope::new();
    scope.declare("a", NameKind::Input).unwrap();
    let same = |text: &str, plain: &str| {
        let low = |t: &str| canon(&lower(&Value::String(t.into()), &scope).unwrap().to_json());
        assert_eq!(low(text), low(plain), "{text}");
    };
    same("= ((a).x)", "= (a).x");
    same("= ((a)).x", "= (a).x");
    same("= ((a).x + a)", "= (a).x + a");
    same("= -((a) + a)", "= -(a + a)");
    same("= -(((a).x).y)", "= -((a).x.y)");
    same("= !((a) == (a)) && a", "= !(a == a) && a");
    same("= map([a], ((v => v)))", "= map([a], v => v)");
}

#[test]
fn wire_nodes_round_trip_and_reject_bad_shapes() {
    let ok = r#"{"op":"if","args":[{"op":"<","args":[{"op":"ref","args":["a"]},{"op":"lit","args":[0.5,{"m":1}]}]},{"op":"lit","args":["x"]},{"op":"lit","args":[{"enum":"DN","member":"dn15"}]}]}"#;
    let wire = parse(ok).unwrap();
    let node = Node::from_json(&wire).unwrap();
    assert_eq!(canon(&node.to_json()), canon(&wire));
    assert_eq!(to_text(&node).unwrap(), "= if(a < 0.5 m, \"x\", DN.dn15)");
    for (bad, code) in [
        (r#"{"op":"lit","args":[1.5]}"#, ErrorCode::MalformedNode),
        (
            r#"{"op":"lit","args":[1,{"m":0}]}"#,
            ErrorCode::MalformedNode,
        ),
        (r#"{"op":"ref","args":[]}"#, ErrorCode::MalformedNode),
        (
            r#"{"op":"+","args":["a",{"op":"lit","args":[1]}]}"#,
            ErrorCode::MalformedNode,
        ),
        (r#"{"op":"foo","args":[]}"#, ErrorCode::UnknownFunction),
        (r#"{"op":"neg","args":[]}"#, ErrorCode::Arity),
        (r#"{"op":"lit","args":[1],"x":1}"#, ErrorCode::MalformedNode),
        (
            r#"{"op":"lambda","args":["v",{"op":"ref","args":["v"]}]}"#,
            ErrorCode::LambdaPosition,
        ),
        (
            r#"{"op":"list","args":[{"op":"lambda","args":["v",{"op":"lit","args":[1]}]}]}"#,
            ErrorCode::LambdaPosition,
        ),
        // Dimension keys are base units only; enum names and members follow their grammars.
        (
            r#"{"op":"lit","args":[1,{"mm":1}]}"#,
            ErrorCode::MalformedNode,
        ),
        (
            r#"{"op":"lit","args":[{"enum":"D N","member":"dn15"}]}"#,
            ErrorCode::MalformedNode,
        ),
        (
            r#"{"op":"lit","args":[{"enum":"DN","member":"Dn15"}]}"#,
            ErrorCode::MalformedNode,
        ),
    ] {
        assert_eq!(
            Node::from_json(&parse(bad).unwrap()).unwrap_err().code,
            code,
            "{bad}"
        );
    }
    // A dimension no unit of factor 1 names has no literal text form.
    let lps =
        Node::from_json(&parse(r#"{"op":"lit","args":[0.005,{"m":3,"s":-1}]}"#).unwrap()).unwrap();
    assert_eq!(to_text(&lps).unwrap_err().code, ErrorCode::NoTextForm);
    // Inside a lambda whose variable is DN, `DN.dn25` would read a field of the variable,
    // anywhere in the body: directly, under a get, an operator, a nested lambda.
    let dn = r#"{"op":"lit","args":[{"enum":"DN","member":"dn25"}]}"#;
    for body in [
        dn.to_string(),
        format!(r#"{{"op":"get","args":[{dn},"code"]}}"#),
        format!(r#"{{"op":"==","args":[{{"op":"ref","args":["DN"]}},{dn}]}}"#),
        format!(r#"{{"op":"lambda","args":["w",{dn}]}}"#),
    ] {
        let wire = format!(
            r#"{{"op":"map","args":[{{"op":"ref","args":["xs"]}},{{"op":"lambda","args":["DN",{body}]}}]}}"#
        );
        let node = Node::from_json(&parse(&wire).unwrap()).unwrap();
        assert_eq!(
            to_text(&node).unwrap_err().code,
            ErrorCode::NoTextForm,
            "{wire}"
        );
    }
}

#[test]
fn printer_parenthesises_where_text_would_fold_or_rebind() {
    let mut scope = Scope::new();
    for n in ["a", "b", "c"] {
        scope.declare(n, NameKind::Input).unwrap();
    }
    scope.declare("host", NameKind::Context).unwrap();
    scope.declare_enum("DN", ["dn15"]).unwrap();
    for (src, want) in [
        ("= -(2)", "= -(2)"),
        ("= - -2", "= -(-2)"),
        ("= (a).x", "= (a).x"),
        ("= -2.x", "= (-2).x"),
        ("= (DN.dn15).code", "= (DN.dn15).code"),
        ("= \"s\".len", "= \"s\".len"),
        ("= a - (b - c)", "= a - (b - c)"),
        ("= (a - b) - c", "= a - b - c"),
        ("= -(a * b)", "= -(a * b)"),
        ("= !(a == b)", "= !(a == b)"),
        ("= map([a], v => w => v)", "= map([a], v => w => v)"),
        ("= 1.0", "= 1.0"),
        ("= 2 mm2", "= 0.000002 m2"),
        ("= 90 deg", "= 1.5707963267948966 rad"),
        ("= host.cut.height", "= host.cut.height"),
    ] {
        let node = lower(&Value::String(src.into()), &scope).unwrap();
        assert_eq!(to_text(&node).unwrap(), want, "{src}");
        round_trip(&node, &scope).unwrap();
    }
}

#[test]
fn scope_rejects_reserved_and_duplicate_names() {
    let mut scope = Scope::new();
    scope.declare("a", NameKind::Input).unwrap();
    assert_eq!(
        scope.declare("a", NameKind::Derived).unwrap_err().code,
        ErrorCode::DuplicateName
    );
    assert_eq!(
        scope
            .declare("handedness", NameKind::Input)
            .unwrap_err()
            .code,
        ErrorCode::ReservedName
    );
    assert_eq!(
        scope.declare("true", NameKind::Input).unwrap_err().code,
        ErrorCode::ReservedName
    );
    assert_eq!(
        scope.declare("1x", NameKind::Input).unwrap_err().code,
        ErrorCode::InvalidId
    );
    assert_eq!(
        scope.declare_enum("E", ["Upper"]).unwrap_err().code,
        ErrorCode::InvalidId
    );
    assert_eq!(
        scope.with_repeat_index("a").unwrap_err().code,
        ErrorCode::DuplicateName
    );
    assert_eq!(
        scope.with_repeat_index("handedness").unwrap_err().code,
        ErrorCode::DuplicateName
    );
    let inner = scope.with_repeat_index("i").unwrap();
    assert_eq!(inner.get("i"), Some(NameKind::RepeatIndex));
    assert!(inner.with_repeat_index("i").is_ok());
    assert_eq!(scope.get("i"), None);
}

// The examples. Each document's expressions lower in a scope built from its declarations; a
// repeat's index joins it in the repeat's `key` and `body`.

/// Document members that can hold an expression (lower.mjs `WALKED`, less `inputs`).
const WALKED: &[&str] = &[
    "representations",
    "derived",
    "checks",
    "datums",
    "properties",
    "ifc",
    "interface",
];

fn document_scope(doc: &Value) -> Scope {
    let inputs = entries(get(doc, "inputs")).into_iter().map(|(n, input)| {
        let ty = match get(input, "type") {
            Some(Value::String(t)) => t.as_str(),
            _ => "",
        };
        (n.as_str(), NameKind::input(ty))
    });
    let others = [
        ("derived", NameKind::Derived),
        ("tables", NameKind::Table),
        ("datums", NameKind::Datum),
        ("context", NameKind::Context),
    ]
    .into_iter()
    .flat_map(|(key, kind)| {
        entries(get(doc, key))
            .into_iter()
            .map(move |(n, _)| (n.as_str(), kind))
    });
    scope_of(inputs.chain(others), get(doc, "enums")).unwrap()
}

/// Calls `f` with every expression value under `x` and its scope: expression text in a source
/// document, an AST node in a canonical one.
fn expressions<'a>(
    x: &'a Value,
    canonical: bool,
    scope: &Scope,
    f: &mut dyn FnMut(&'a Value, &Scope),
) {
    let is_node = |v: &Value| matches!(v, Value::Object(m) if m.len() == 2 && m.contains_key("op") && m.contains_key("args"));
    match x {
        Value::String(s) if !canonical && s.starts_with('=') => f(x, scope),
        Value::Object(_) if canonical && is_node(x) => f(x, scope),
        Value::Array(a) => a.iter().for_each(|v| expressions(v, canonical, scope, f)),
        Value::Object(m) => {
            let index = repeat_index(x);
            for (k, v) in m {
                match index {
                    Some(i) if k == "key" || k == "body" => {
                        expressions(v, canonical, &scope.with_repeat_index(i).unwrap(), f)
                    }
                    _ => expressions(v, canonical, scope, f),
                }
            }
        }
        _ => {}
    }
}

fn documents() -> Vec<(String, Value)> {
    let mut out = Vec::new();
    for (name, src) in EXAMPLES {
        let v = parse(src).unwrap();
        if name.ends_with(".ifcx") {
            for n in items(get(&v, "data")) {
                if let Some(Value::String(def)) =
                    get(n, "attributes").and_then(|a| get(a, "ifcxparam::definition"))
                {
                    out.push((
                        format!("{name} {}", text(get(n, "path").unwrap())),
                        parse(def).unwrap(),
                    ));
                }
            }
        } else {
            out.push((name.to_string(), v));
        }
    }
    out
}

#[test]
fn examples_round_trip() {
    let mut failures = Vec::new();
    let mut count = 0;
    let docs = documents();
    for (name, doc) in &docs {
        let canonical = matches!(get(doc, "form"), Some(Value::String(f)) if f == "canonical");
        let scope = document_scope(doc);
        let mut check = |value: &Value, scope: &Scope| {
            count += 1;
            let result = lower(value, scope)
                .map_err(|e| e.to_string())
                .and_then(|node| {
                    // A canonical document's node lowers to itself.
                    if canonical && canon(&node.to_json()) != canon(value) {
                        return Err(format!("lowers to {}", canon(&node.to_json())));
                    }
                    round_trip(&node, scope)
                });
            if let Err(e) = result {
                failures.push(format!("{name}: {}: {e}", canon(value)));
            }
        };
        let walked = WALKED.iter().filter_map(|k| get(doc, k));
        let ui = entries(get(doc, "inputs"))
            .into_iter()
            .filter_map(|(_, i)| get(i, "ui"));
        let ui_exprs = ui.flat_map(|u| {
            ["enabled", "visible"]
                .into_iter()
                .filter_map(move |k| get(u, k))
        });
        for x in walked.chain(ui_exprs) {
            expressions(x, canonical, &scope, &mut check);
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {count} round trips failed:\n{}",
        failures.len(),
        failures.join("\n")
    );
    assert_eq!(docs.len(), 18, "every example document");
    assert!(count > 600, "only {count} expressions found");
}

#[cfg(not(target_os = "wasi"))]
#[test]
fn examples_are_all_listed() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/examples");
    let mut on_disk: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|f| f.ends_with(".json") || f.ends_with(".ifcx"))
        .collect();
    on_disk.sort();
    let listed: Vec<String> = EXAMPLES.iter().map(|(n, _)| n.to_string()).collect();
    assert_eq!(listed, on_disk);
}
