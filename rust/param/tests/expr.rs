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

/// Every example document; `examples_are_all_listed` keeps this list complete.
const EXAMPLES: &[(&str, &str)] = &[
    (
        "casement-in-wall.ifcx",
        include_str!("../../../docs/examples/casement-in-wall.ifcx"),
    ),
    (
        "casement-window.json",
        include_str!("../../../docs/examples/casement-window.json"),
    ),
    (
        "catalog-products.ifcx",
        include_str!("../../../docs/examples/catalog-products.ifcx"),
    ),
    (
        "interior-door-catalog.json",
        include_str!("../../../docs/examples/interior-door-catalog.json"),
    ),
    (
        "interior-door.json",
        include_str!("../../../docs/examples/interior-door.json"),
    ),
    (
        "lever-handle.json",
        include_str!("../../../docs/examples/lever-handle.json"),
    ),
    (
        "pipe-elbow-dims.json",
        include_str!("../../../docs/examples/pipe-elbow-dims.json"),
    ),
    (
        "pipe-elbow.json",
        include_str!("../../../docs/examples/pipe-elbow.json"),
    ),
    (
        "railing.json",
        include_str!("../../../docs/examples/railing.json"),
    ),
    (
        "splitter-silencer.json",
        include_str!("../../../docs/examples/splitter-silencer.json"),
    ),
    (
        "stair.json",
        include_str!("../../../docs/examples/stair.json"),
    ),
    (
        "wall-basin-catalog.json",
        include_str!("../../../docs/examples/wall-basin-catalog.json"),
    ),
    (
        "wall-basin.json",
        include_str!("../../../docs/examples/wall-basin.json"),
    ),
    (
        "wall.json",
        include_str!("../../../docs/examples/wall.json"),
    ),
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

fn vector_scope(file: &Value, case: &Value) -> Result<Scope, ifcx_param::expr::Error> {
    let member = |k: &str| {
        get(case, "scope")
            .and_then(|s| get(s, k))
            .or_else(|| get(get(file, "scope").unwrap(), k))
    };
    let mut scope = Scope::new();
    for (name, ty) in entries(member("inputs")) {
        scope.declare(name, NameKind::input(text(ty)))?;
    }
    for (key, kind) in [
        ("derived", NameKind::Derived),
        ("tables", NameKind::Table),
        ("datums", NameKind::Datum),
        ("contexts", NameKind::Context),
    ] {
        for name in items(member(key)) {
            scope.declare(text(name), kind)?;
        }
    }
    for (name, members) in entries(member("enums")) {
        scope.declare_enum(name, member_ids(members))?;
    }
    Ok(scope)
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
        ("= \"abc", ErrorCode::InvalidString, 2),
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
fn depth_limits() {
    let deep = |n: usize| format!("= {}a", "-".repeat(n));
    let mut scope = Scope::new();
    scope.declare("a", NameKind::Input).unwrap();
    // 255 negations and a ref are 256 nodes deep: the limit.
    assert!(lower(&Value::String(deep(255)), &scope).is_ok());
    assert_eq!(
        lower(&Value::String(deep(256)), &scope).unwrap_err().code,
        ErrorCode::TooDeep
    );
    // A long left-associative chain is deep too, and parentheses nest without adding depth.
    let chain = format!("= a{}", " + a".repeat(300));
    assert_eq!(
        lower(&Value::String(chain), &scope).unwrap_err().code,
        ErrorCode::TooDeep
    );
    let nest =
        |open: &str, close: &str, n: usize| format!("= {}a{}", open.repeat(n), close.repeat(n));
    assert!(lower(&Value::String(nest("(", ")", 256)), &scope).is_ok());
    assert_eq!(
        lower(&Value::String(nest("(", ")", 257)), &scope)
            .unwrap_err()
            .code,
        ErrorCode::TooDeep
    );
    assert_eq!(
        lower(&Value::String(nest("(", ")", 100_000)), &scope)
            .unwrap_err()
            .code,
        ErrorCode::TooDeep
    );
    // Calls and lists nest and add a node each: 255 of them around a ref are at both limits.
    assert!(lower(&Value::String(nest("abs(", ")", 255)), &scope).is_ok());
    assert!(lower(&Value::String(nest("[", "]", 255)), &scope).is_ok());
    assert_eq!(
        lower(&Value::String(nest("abs(", ")", 256)), &scope)
            .unwrap_err()
            .code,
        ErrorCode::TooDeep
    );
    // JSON arrays count toward the AST depth of the text inside them.
    let mut v = Value::String(deep(250));
    for _ in 0..5 {
        v = Value::Array(vec![v]);
    }
    assert!(lower(&v, &scope).is_ok());
    assert_eq!(
        lower(&Value::Array(vec![v]), &scope).unwrap_err().code,
        ErrorCode::TooDeep
    );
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
    let mut scope = Scope::new();
    for (name, input) in entries(get(doc, "inputs")) {
        let ty = match get(input, "type") {
            Some(Value::String(t)) => t.as_str(),
            _ => "",
        };
        scope.declare(name, NameKind::input(ty)).unwrap();
    }
    for (key, kind) in [
        ("derived", NameKind::Derived),
        ("tables", NameKind::Table),
        ("datums", NameKind::Datum),
        ("context", NameKind::Context),
    ] {
        for (name, _) in entries(get(doc, key)) {
            scope.declare(name, kind).unwrap();
        }
    }
    for (name, members) in entries(get(doc, "enums")) {
        scope.declare_enum(name, member_ids(members)).unwrap();
    }
    scope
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
