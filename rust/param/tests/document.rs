// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The document API: source-form loading against the reference lowering, describe, flex, and
//! diagnostics with spans in the expression text.

use std::collections::BTreeMap;

use ifcx_param::definition::{Context, Failure, Handedness, Resolve};
use ifcx_param::document::{digest, report, report_within, Diagnostic, Document, Form};
use ifcx_param::jcs::{canonical_string, parse, Value};

const BASIN: &str = include_str!("../../../docs/examples/wall-basin.json");
const LEVER: &str = include_str!("../../../docs/examples/lever-handle.json");
const CATALOG: &str = include_str!("../../../docs/examples/catalog-products.ifcx");

/// The canonical definition `id` the example catalog embeds, which the reference tools lowered.
fn embedded(id: &str) -> String {
    let carrier = parse(CATALOG).unwrap();
    let Some(Value::Array(nodes)) = get(&carrier, "data") else {
        panic!("data")
    };
    nodes
        .iter()
        .find_map(
            |n| match get(n, "attributes").and_then(|a| get(a, "ifcxparam::definition")) {
                Some(Value::String(t)) if t.contains(&format!("\"{id}\"")) => Some(t.clone()),
                _ => None,
            },
        )
        .expect("the catalog embeds it")
}

fn get<'a>(v: &'a Value, k: &str) -> Option<&'a Value> {
    match v {
        Value::Object(m) => m.get(k),
        _ => None,
    }
}

fn json(text: &str) -> Value {
    parse(text).expect("test JSON")
}

fn values(text: &str) -> BTreeMap<String, Value> {
    match json(text) {
        Value::Object(m) => m,
        _ => panic!("an object"),
    }
}

fn load(text: &str) -> Document {
    Document::load(text).unwrap_or_else(|d| panic!("loads: {d:?}"))
}

fn errors(text: &str) -> Vec<Diagnostic> {
    match Document::load(text) {
        Err(d) => d.into_iter().collect(),
        Ok(_) => panic!("loads"),
    }
}

/// The resolver of a document that pins nothing.
fn nowhere(_: &str, _: &str) -> Option<String> {
    None
}

/// A source document with a length input `w`, a material input `mat` and the given members.
fn source(extra: &str) -> String {
    format!(
        r#"{{"form": "source", "kind": "definition", "id": "example.org/test/box",
        "version": "1.0.0", "language": "ifcx-param/1.0",
        "inputs": {{"w": {{"type": "length", "default": {{"q": "1", "u": "m"}}}},
            "mat": {{"type": "material", "default": {{"uri": "https://example.org/steel"}}}}}},
        {extra}}}"#
    )
}

fn block(x: &str) -> String {
    format!(
        r#""representations": [{{"identifier": "Body", "ops": [{{"op": "block",
        "material": "=mat", "x": {x}, "y": ["=0 m", "=1 m"], "z": ["=0 m", "=1 m"]}}]}}]"#
    )
}

#[test]
fn the_basin_source_lowers_to_the_canonical_form_the_reference_tools_write() {
    let doc = load(BASIN);
    assert_eq!(doc.form(), Form::Source);
    assert_eq!(doc.canonical(), embedded("example.org/sanitary/wall-basin"));
}

#[test]
fn a_canonical_document_loads_in_any_bytes() {
    let pretty = format!("\n{}\n", LEVER.trim().replace(",\"", ", \""));
    let doc = load(&pretty);
    assert_eq!(doc.form(), Form::Canonical);
    assert_eq!(doc.canonical(), LEVER.trim());
}

/// Source and canonical forms of one definition give the same records, partition and
/// `sourceHash`.
#[test]
fn source_and_canonical_forms_evaluate_alike() {
    let from_source = load(BASIN);
    let from_canonical = load(&embedded("example.org/sanitary/wall-basin"));
    let given = values(r#"{"width": {"q": "550", "u": "mm"}, "depth": {"q": "420", "u": "mm"}}"#);
    let body = ["Clearance".to_string()];
    let a = from_source.flex(&given, &body);
    let b = from_canonical.flex(&given, &body);
    assert!(a.evaluation().is_some(), "{:?}", a.diagnostics());
    assert_eq!(a.evaluation(), b.evaluation());
}

#[test]
fn describe_lists_inputs_derived_values_and_checks() {
    let d = load(BASIN).describe();
    let width = get(get(&d, "inputs").unwrap(), "width").unwrap();
    assert_eq!(get(width, "type"), Some(&json(r#""length""#)));
    assert_eq!(
        get(width, "range"),
        Some(&json(
            r#"[{"q": "400", "u": "mm"}, {"q": "900", "u": "mm"}]"#
        ))
    );
    assert_eq!(get(width, "ui"), None, "ui holds ASTs, not for display");
    let waste = get(get(&d, "derived").unwrap(), "wasteY").unwrap();
    assert_eq!(waste, &json(r#"{"type": "length"}"#));
    let check = get(get(&d, "checks").unwrap(), "wasteFits").unwrap();
    assert_eq!(get(check, "severity"), Some(&json(r#""error""#)));
    assert_eq!(get(check, "expr"), None);
    assert_eq!(get(&d, "representations"), Some(&json(r#"["Body"]"#)));
    assert_eq!(get(&d, "form"), Some(&json(r#""source""#)));
}

/// The basin's flex cases, through [`Document::flex`]: derived values and check outcomes as
/// the cases expect them.
#[test]
fn flex_runs_the_basin_cases() {
    let doc = load(BASIN);
    let first = doc.flex(
        &values(r#"{"width": {"q": "500", "u": "mm"}, "depth": {"q": "400", "u": "mm"}}"#),
        &[],
    );
    assert_eq!(first.derived()["wasteY"], Value::Number(-0.2));
    assert_eq!(
        first.derived()["tailBottom"],
        Value::Number(-0.45999999999999996)
    );
    assert!(first.checks().values().all(|holds| *holds));
    let json = first.to_json();
    assert!(get(&json, "sourceHash").is_some());
    assert!(get(&json, "records").is_some());
    assert_eq!(
        get(&json, "checks"),
        Some(&json_of(r#"{"tapHoleOnRim": "pass", "wasteFits": "pass"}"#))
    );

    // A failed error check: no records, the check's diagnostic, and every check's outcome.
    let second = doc.flex(
        &values(r#"{"depth": {"q": "300", "u": "mm"}, "wasteDiameter": {"q": "90", "u": "mm"}}"#),
        &[],
    );
    assert!(second.evaluation().is_none());
    assert_eq!(
        second.to_json(),
        json_of(
            r##"{"checks": {"tapHoleOnRim": "pass", "wasteFits": "fail"},
            "derived": {"tailBottom": -0.45999999999999996, "wasteY": -0.15},
            "diagnostics": [{"diagnostic": {"check": "#/checks/wasteFits", "kind": "evaluation"},
                "message": "check wasteFits failed"}],
            "ui": {}, "unsupported": []}"##
        )
    );
}

fn json_of(text: &str) -> Value {
    json(text)
}

#[test]
fn flex_rejects_values_as_validation_diagnostics() {
    let doc = load(BASIN);
    let flex = doc.flex(
        &values(r#"{"width": {"q": "2", "u": "s"}, "nope": 1, "depth": null}"#),
        &[],
    );
    let codes: Vec<(Option<&str>, Option<String>)> = flex
        .diagnostics()
        .into_iter()
        .map(|d| (d.code, d.attribute))
        .collect();
    assert_eq!(
        codes,
        [
            (Some("undeclaredKey"), Some("nope".into())),
            (Some("nullValue"), Some("depth".into())),
            (Some("valueType"), Some("width".into())),
        ]
    );
    assert!(flex.derived().is_empty() && flex.checks().is_empty());
}

#[test]
fn a_stored_value_flexes_as_given() {
    let doc = load(BASIN);
    let typed = doc.flex(&values(r#"{"width": {"q": "550", "u": "mm"}}"#), &[]);
    let stored = doc.flex(&values(r#"{"width": 0.55}"#), &[]);
    assert_eq!(typed.evaluation(), stored.evaluation());
}

#[test]
fn a_lowering_error_points_at_the_item_of_an_array() {
    let text = source(&block(r#"["=0 m", "=w + zz"]"#));
    let d = errors(&text);
    assert_eq!(d.len(), 1, "{d:?}");
    let json = d[0].to_json();
    assert_eq!(
        get(&json, "diagnostic"),
        Some(&json_of(
            r##"{"code": "load", "kind": "load", "path": "#/representations/0/ops/0/x"}"##
        ))
    );
    assert_eq!(
        get(&json, "pointer"),
        Some(&json_of(r#""/representations/0/ops/0/x/1""#))
    );
    // `zz` in `=w + zz`.
    assert_eq!(get(&json, "start"), Some(&Value::Number(5.0)));
    assert_eq!(get(&json, "end"), Some(&Value::Number(7.0)));
}

#[test]
fn a_typing_error_points_at_the_item_of_an_array() {
    // The first item types; the second adds an integer to a length.
    let text = source(&block(r#"["=w", "=w + 1"]"#));
    let d = errors(&text);
    assert_eq!(d.len(), 1, "{d:?}");
    let s = d[0].source.as_ref().expect("a span");
    assert_eq!(s.pointer, "/representations/0/ops/0/x/1");
    assert_eq!((s.span.start, s.span.end), (1, 6));
}

/// A material alone types as an input, but an array reads it as a value.
/// Preserve the 1.0 diagnostic at the array, with offsets in the item.
#[test]
fn a_bare_material_in_an_array_keeps_its_source_position() {
    for items in [r#"["= mat"]"#, r#"["=w", "= mat"]"#] {
        let d = errors(&source(&block(items)));
        assert_eq!(d.len(), 1, "{d:?}");
        let s = d[0].source.as_ref().expect("a span");
        assert_eq!(s.pointer, "/representations/0/ops/0/x");
        assert_eq!((s.span.start, s.span.end), (2, 5));
    }
}

/// The items of an array are one expression, whose `flatten` calls may pass `limitListLength` only
/// together: no item holds the error then, so it has a path and no span.
#[test]
fn an_error_of_a_whole_array_has_no_span() {
    let item = |n: usize| format!("= len(flatten([[{}]])) * w", vec!["0"; n].join(", "));
    let of = |lengths: &[usize]| {
        let items: Vec<_> = lengths.iter().map(|&n| format!("{:?}", item(n))).collect();
        let text = source(&block(&format!("[{}]", items.join(", "))));
        errors(&text.replace("ifcx-param/1.0", "ifcx-param/1.1"))
    };
    // Nor does a later one that passes the limit by itself.
    for lengths in [
        &[6_000, 6_000][..],
        &[5_000, 5_000, 1],
        &[6_000, 6_000, 10_001],
    ] {
        let d = of(lengths);
        assert_eq!(d.len(), 1, "{d:?}");
        assert_eq!(d[0].code, Some("limitListLength"));
        assert_eq!(d[0].path.as_deref(), Some("#/representations/0/ops/0/x"));
        assert_eq!(d[0].source, None);
    }
    let d = of(&[1, 10_001]);
    let s = d[0].source.as_ref().expect("a span");
    assert_eq!(s.pointer, "/representations/0/ops/0/x/1");
    assert!(s.span.end > s.span.start);
}

/// A call to a builtin of a later release is that error, whatever arguments it has.
#[test]
fn a_builtin_of_a_later_release_is_reported_before_its_arguments() {
    for call in [
        "len(1, 2)",
        "switch(w, 7)",
        "switch(1, w, 2)",
        "isBound(1, 2)",
    ] {
        let text = source(&block(&format!(r#"["=0 m", "=1 + {call}"]"#)));
        let d = errors(&text);
        assert_eq!(d.len(), 1, "{d:?}");
        let name = call.split('(').next().unwrap();
        let message = format!("{name} is not in release 1.0");
        assert!(d[0].message.contains(&message), "{:?}", d[0].message);
        let s = d[0].source.as_ref().expect("a span");
        assert_eq!(s.pointer, "/representations/0/ops/0/x/1");
        assert_eq!((s.span.start, s.span.end), (1, 5 + call.len()));
    }
    // A canonical document has the same order.
    let canonical = load(&source(&block(r#"["=0 m", "=1 m"]"#)));
    let (read, call) = (
        r#"{"args":["mat"],"op":"ref"}"#,
        r#"{"args":[],"op":"len"}"#,
    );
    let text = canonical.canonical().to_string();
    assert!(text.contains(read), "{text}");
    let d = errors(&text.replace(read, call));
    assert!(d[0].message.contains("len is not in release 1.0"), "{d:?}");
}

#[test]
fn embedded_calls_have_the_same_release_errors_in_both_forms() {
    let doc = load(&source(&block(r#"["=0 m", "=1 m"]"#)));
    let read = r#"{"args":["mat"],"op":"ref"}"#;
    for (call, expected) in [
        (r#"{"op":"len","args":[]}"#, "len is not in release 1.0"),
        (
            r#"{"op":"isBound","args":[{"op":"lit","args":[0]}]}"#,
            "isBound is not in release 1.0",
        ),
        (
            r#"{"op":"list","args":[{"op":"sum","args":[]}]}"#,
            "sum is not in release 1.0",
        ),
        (r#"{"op":"min","args":[]}"#, "min takes 2 or more arguments"),
        (
            r#"{"op":"isSet","args":[{"op":"lit","args":[0]}]}"#,
            "isSet takes a name",
        ),
    ] {
        let canonical = doc.canonical().replace(read, call);
        let embedded = canonical.replace(r#""form":"canonical""#, r#""form":"source""#);
        assert_ne!(embedded, canonical);
        let a = errors(&canonical);
        let b = errors(&embedded);
        assert_eq!(a.len(), 1, "{a:?}");
        assert_eq!(b.len(), 1, "{b:?}");
        assert!(a[0].message.contains(expected), "{a:?}");
        assert_eq!(b[0].message, a[0].message);
        assert_eq!(b[0].path, a[0].path);
        assert_eq!(b[0].code, a[0].code);
    }
    // An error in source text belongs to that item, even beside a later builtin.
    let text = source(&block(r#"["= min(1)", {"op":"len","args":[]}]"#));
    let d = errors(&text);
    assert!(
        d[0].message.contains("min takes 2 or more arguments"),
        "{d:?}"
    );
    assert_eq!(
        d[0].source.as_ref().unwrap().pointer,
        "/representations/0/ops/0/x/0"
    );
}

#[test]
fn array_call_errors_belong_to_the_failing_item_in_both_forms() {
    let doc = load(&source(&block(r#"["=0 m", "=1 m"]"#)));
    let read = r#"{"args":["mat"],"op":"ref"}"#;
    let min = r#"{"op":"min","args":[]}"#;
    let len = r#"{"op":"len","args":[]}"#;
    let ok = r#"{"op":"lit","args":[0]}"#;
    let list = |items: &str| format!(r#"{{"op":"list","args":[{items}]}}"#);
    for (items, expected) in [
        (format!("{min},{len}"), "min takes 2 or more arguments"),
        (format!("{ok},{len}"), "len is not in release 1.0"),
        (format!("{ok},{min},{len}"), "min takes 2 or more arguments"),
        (format!("{len},{min}"), "len is not in release 1.0"),
    ] {
        for nested in [false, true] {
            let (array, node) = if nested {
                (
                    format!("[{ok},[{items}]]"),
                    list(&format!("{ok},{}", list(&items))),
                )
            } else {
                (format!("[{items}]"), list(&items))
            };
            let canonical = doc.canonical().replace(read, &node);
            let embedded = doc
                .canonical()
                .replace(read, &array)
                .replace(r#""form":"canonical""#, r#""form":"source""#);
            let a = errors(&canonical);
            let b = errors(&embedded);
            assert_eq!(a.len(), 1, "{a:?}");
            assert_eq!(b.len(), 1, "{b:?}");
            assert!(a[0].message.contains(expected), "{a:?}");
            assert_eq!(b[0].message, a[0].message);
            assert_eq!(b[0].code, a[0].code);
            assert_eq!(b[0].path, a[0].path);
        }
    }
    // Only text has a span. The first unsupported call supplies both its name and its pointer.
    for (items, suffix) in [
        (r#"["=len(w)", "=isBound(w)"]"#, "/0"),
        (r#"["=w", "=len(w)", "=isBound(w)"]"#, "/1"),
        (r#"["=w", ["=len(w)", "=isBound(w)"]]"#, "/1/0"),
    ] {
        let d = errors(&source(&block(items)));
        assert!(d[0].message.contains("len is not in release 1.0"), "{d:?}");
        assert_eq!(
            d[0].source.as_ref().unwrap().pointer,
            format!("/representations/0/ops/0/x{suffix}")
        );
    }
}

#[test]
fn a_pending_ui_expression_cannot_leave_flatten_uncounted() {
    let ui = |release: &str, expression: &str| {
        format!(
            r#"{{"form":"source","kind":"definition","id":"example.org/test/window",
            "version":"1.0.0","language":"ifcx-param/{release}",
            "inputs":{{"w":{{"type":"integer","default":1,"ui":{{"visible":"={expression}"}}}}}}}}"#
        )
    };
    let expr = "len(flatten([[0]])) == (1).x";
    // Field access after a value lowers to get, introduced in 1.2.
    let earlier = errors(&ui("1.1", expr));
    assert_eq!(earlier[0].code, Some("load"));
    assert!(
        earlier[0].message.contains("get is not in release 1.1"),
        "{earlier:?}"
    );
    load(&ui("1.1", "len(flatten([[0]])) == 1"));
    load(&ui("1.2", "1 == (1).x"));
    let d = errors(&ui("1.2", expr));
    assert_eq!(d.len(), 1, "{d:?}");
    assert_eq!(d[0].code, Some("unsupported"));
    assert_eq!(d[0].path.as_deref(), Some("#/inputs/w/ui/visible"));
    assert!(d[0].message.contains("flatten"), "{d:?}");
}

/// The elements that a `flatten` gives count in Cost, in an untaken branch too: each evaluation
/// of the expression may type it anew.
#[test]
fn the_elements_a_flatten_gives_count_in_cost() {
    let list = format!("[{}]", vec!["0"; 125].join(", "));
    let inner = (0..79).fold(format!("flatten([{list}])"), |f, _| {
        format!("flatten([{f}])")
    });
    let of = |max: usize| {
        let when = format!("= false && len({inner}) == 0");
        let text = format!(
            r#""representations": [{{"identifier": "Body", "ops": [{{"op": "repeat", "index": "i",
            "count": {max}, "max": {max}, "body": {{"op": "group", "when": "{when}", "ops": []}}}}]}}]"#
        );
        source(&text).replace("ifcx-param/1.0", "ifcx-param/1.1")
    };
    let d = errors(&of(1_000));
    assert_eq!(d[0].code, Some("limitCost"), "{d:?}");
    assert!(load(&of(900))
        .flex(&BTreeMap::new(), &[])
        .diagnostics()
        .is_empty());
}

#[test]
fn a_typing_error_in_a_derived_value_has_its_span() {
    let text = source(
        r#""derived": {"area": {"type": "area", "expr": "=w * w + w"}},
        "representations": []"#,
    );
    let d = errors(&text);
    assert_eq!(d.len(), 1, "{d:?}");
    assert_eq!(d[0].path.as_deref(), Some("#/derived/area/expr"));
    let s = d[0].source.as_ref().expect("a span");
    assert_eq!(s.pointer, "/derived/area/expr");
    assert_eq!((s.span.start, s.span.end), (1, 10));
}

#[test]
fn a_property_object_points_at_its_expr() {
    let text = source(
        r#""properties": {"Width": {"expr": "=w + true", "displayUnit": "mm"}},
        "representations": []"#,
    );
    let d = errors(&text);
    assert_eq!(d.len(), 1, "{d:?}");
    assert_eq!(d[0].path.as_deref(), Some("#/properties/Width"));
    let s = d[0].source.as_ref().expect("a span");
    assert_eq!(s.pointer, "/properties/Width/expr");
}

/// An evaluation error inside the second item of an interval: the field path is the member,
/// the pointer the item. Both items have a node at the error's span; the one that fails is the
/// second.
#[test]
fn an_evaluation_error_points_at_the_item_of_an_array() {
    let text = source(&block(r#"["=w / ((w + w) / w)", "=w / ((w - w) / w)"]"#));
    let flex = load(&text).flex(&BTreeMap::new(), &[]);
    let d = flex.diagnostics();
    assert_eq!(d.len(), 1, "{d:?}");
    assert_eq!(d[0].code, Some("divisionByZero"));
    assert_eq!(d[0].path.as_deref(), Some("#/representations/0/ops/0/x"));
    let s = d[0].source.as_ref().expect("a span");
    assert_eq!(s.pointer, "/representations/0/ops/0/x/1");
    assert_eq!((s.span.start, s.span.end), (1, 18));
}

/// A canonical document has no text, so no spans.
#[test]
fn a_canonical_document_has_no_spans() {
    let text = source(&block(r#"["=0 m", "=w / ((w - w) / w)"]"#));
    let canonical = load(&text).canonical().to_string();
    let flex = load(&canonical).flex(&BTreeMap::new(), &[]);
    let d = flex.diagnostics();
    assert_eq!(d[0].code, Some("divisionByZero"));
    assert_eq!(d[0].source, None);
}

#[test]
fn an_unsupported_member_is_reported_apart() {
    let text = source(
        r#""representations": [{"identifier": "Body", "ops": [{"op": "extrude", "depth": "= 1 m",
            "profile": {"op": "circle", "radius": "= 1 m"}, "clips": "= true"}]}]"#,
    )
    .replace("ifcx-param/1.0", "ifcx-param/1.2");
    let report = report(&errors(&text));
    assert_eq!(get(&report, "diagnostics"), Some(&json_of("[]")));
    let Some(Value::Array(unsupported)) = get(&report, "unsupported") else {
        panic!("unsupported")
    };
    assert_eq!(
        get(&unsupported[0], "diagnostic"),
        Some(&json_of(
            r##"{"code": "unsupported", "path": "#/representations/0/ops/0/clips"}"##
        ))
    );
}

#[test]
fn json_that_does_not_parse_is_one_diagnostic() {
    let d = errors("{");
    assert_eq!(d.len(), 1);
    assert_eq!(d[0].kind, Some("load"));
}

/// String enum members load in source form and are written as `{id}`; text and literals
/// outside expression positions are normalised to NFC, expression text is not.
#[test]
fn source_normalisation() {
    let text = source(
        r#""enums": {"Hand": ["left", "right"]},
        "label": {"en": "Café"},
        "derived": {"s": {"type": "string", "expr": "=\"Café\""}},
        "representations": []"#,
    );
    let doc = load(&text);
    let canonical = json(doc.canonical());
    assert_eq!(
        get(&canonical, "enums"),
        Some(&json_of(r#"{"Hand": [{"id": "left"}, {"id": "right"}]}"#))
    );
    assert_eq!(
        get(&canonical, "label"),
        Some(&json_of(r#"{"en": "Café"}"#))
    );
    let flex = doc.flex(&BTreeMap::new(), &[]);
    assert_eq!(flex.derived()["s"], Value::String("Caf\u{e9}".into()));
    assert_eq!(
        canonical_string(&canonical).unwrap(),
        doc.canonical(),
        "stored in canonical bytes"
    );
}

/// Every source example of v1.0 loads. One of a later release loads, or stops only at members the crate
/// does not evaluate.
#[test]
fn source_examples_load_or_are_unsupported() {
    for (name, text) in [
        (
            "casement-window",
            include_str!("../../../docs/examples/casement-window.json"),
        ),
        (
            "interior-door",
            include_str!("../../../docs/examples/interior-door.json"),
        ),
        (
            "pipe-elbow",
            include_str!("../../../docs/examples/pipe-elbow.json"),
        ),
        (
            "railing",
            include_str!("../../../docs/examples/railing.json"),
        ),
        (
            "splitter-silencer",
            include_str!("../../../docs/examples/splitter-silencer.json"),
        ),
        ("stair", include_str!("../../../docs/examples/stair.json")),
        ("wall", include_str!("../../../docs/examples/wall.json")),
        ("wall-basin", BASIN),
    ] {
        let resolver = |pin: &str, _: &str| {
            (pin == "example.org/pipe/copper-elbow-dims@1.0.0")
                .then(|| include_str!("../../../docs/examples/pipe-elbow-dims.json").to_string())
        };
        let result = Document::load_with(text, &resolver);
        if text.contains(r#""language": "ifcx-param/1.0""#) {
            result.expect(name);
        } else if let Err(d) = result {
            let failures: Vec<_> = d.iter().filter(|d| d.kind.is_some()).collect();
            assert!(failures.is_empty(), "{name}: {failures:#?}");
        }
    }
}

/// Review probes of the source loader.
#[test]
fn source_review_probes() {
    // A null frame is a load error, not an unsupported expression (G3).
    let op = r#""representations": [{"identifier": "Body", "ops": [{"op": "block", "at": null,
        "material": "=mat", "x": ["=0 m", "=1 m"], "y": ["=0 m", "=1 m"], "z": ["=0 m", "=1 m"]}]}]"#;
    let d = errors(&source(op));
    assert_eq!(d.len(), 1, "{d:?}");
    assert_eq!(d[0].kind, Some("load"));
    assert_eq!(d[0].path.as_deref(), Some("#/representations/0/ops/0/at"));

    // A broken enum is reported once, not again at each reader of its members that are ids.
    let text = source(
        r#""enums": {"E": ["a", "1b"]},
        "checks": {"c": {"expr": "=E.a == E.a", "severity": "error", "message": {"en": "m"}}},
        "representations": []"#,
    );
    let d = errors(&text);
    assert_eq!(d.len(), 1, "{d:?}");
    assert_eq!(d[0].path.as_deref(), Some("#/enums/E"));

    // A member of the wrong type has the span of its whole text.
    let text = source(
        r#""checks": {"c": {"expr": "=1 m", "severity": "error", "message": {"en": "m"}}},
        "representations": []"#,
    );
    let d = errors(&text);
    let s = d[0].source.as_ref().expect("a span");
    assert_eq!(s.pointer, "/checks/c/expr");
    assert_eq!((s.span.start, s.span.end), (1, 4));

    // A builtin of a later release, in one item of an array: that item's text.
    let text = source(
        r#""checks": {"c": {"expr": ["=true", "=isBound(w)"], "severity": "error",
            "message": {"en": "m"}}},
        "representations": []"#,
    );
    let d = errors(&text);
    let s = d[0].source.as_ref().expect("a span");
    assert_eq!(s.pointer, "/checks/c/expr/1");
    assert_eq!((s.span.start, s.span.end), (1, 11));
}

/// A typed enum literal naming no member is `enumMember`, as its stored form is.
#[test]
fn a_typed_enum_literal_outside_the_enum_is_enum_member() {
    let doc = load(
        r#"{"form": "source", "kind": "definition", "id": "example.org/test/hand",
        "version": "1.0.0", "language": "ifcx-param/1.0",
        "enums": {"Hand": ["left", "right"]},
        "inputs": {"hand": {"type": {"enum": "Hand"}, "default": {"enum": "Hand", "member": "left"}}}}"#,
    );
    for v in [
        r#"{"hand": {"enum": "Hand", "member": "zz"}}"#,
        r#"{"hand": "zz"}"#,
    ] {
        let codes: Vec<_> = doc
            .flex(&values(v), &[])
            .diagnostics()
            .iter()
            .map(|d| d.code)
            .collect();
        assert_eq!(codes, [Some("enumMember")], "{v}");
    }
    let ok = doc.flex(
        &values(r#"{"hand": {"enum": "Hand", "member": "right"}}"#),
        &[],
    );
    assert!(ok.evaluation().is_some(), "{:?}", ok.diagnostics());
}

/// A flex case has no `missingMaterial` (`spec/value-resolution.md`, Flex cases): an optional
/// material input it leaves out, with no default, is unset, and a solid that reads it is
/// `unsetInput`; `Definition::evaluate`, which takes a node's values, still requires it.
#[test]
fn a_flex_case_leaves_an_optional_material_unset() {
    let text = source(&block(r#"["=0 m", "=1 m"]"#)).replace(
        r#""mat": {"type": "material", "default": {"uri": "https://example.org/steel"}}"#,
        r#""mat": {"type": "material", "optional": true}"#,
    );
    let doc = load(&text);
    let d = doc.flex(&BTreeMap::new(), &[]).diagnostics();
    assert_eq!(d.len(), 1, "{d:?}");
    assert_eq!(d[0].code, Some("unsetInput"));
    assert_eq!(
        d[0].path.as_deref(),
        Some("#/representations/0/ops/0/material")
    );
    // Nothing reads it: the instance evaluates, and `sourceHash` holds it as null.
    let guarded = load(&text.replace(
        r#""op": "block","#,
        r#""op": "block", "when": "=w < 1.5 m","#,
    ));
    let unread = guarded.flex(&values(r#"{"w": {"q": "2", "u": "m"}}"#), &[]);
    let eval = unread.evaluation().expect("evaluates");
    let hashed = get(eval.source_preimage(), "values").and_then(|v| get(v, "mat"));
    assert_eq!(hashed, Some(&Value::Null));
    let Err(Failure::Validation(errors)) = doc.definition().evaluate(&BTreeMap::new(), &[]) else {
        panic!("not a validation failure");
    };
    let got: Vec<(&str, &str)> = errors.iter().map(|e| (e.code, e.input.as_str())).collect();
    assert_eq!(got, [("missingMaterial", "mat")]);
}

/// Case 0 of a source document with a property `w` and the given flex case.
fn case(case: &str) -> Value {
    let doc = load(&source(&format!(
        r#""derived": {{"half": {{"type": "length", "expr": "= w / 2"}}}},
        "checks": {{"small": {{"expr": "= w < 2 m", "severity": "error", "message": {{"en": "small"}}}}}},
        "properties": {{"org.example::prop::W": "= w"}}, "flex": [{case}]"#
    )));
    assert_eq!(doc.case_count(), 1);
    assert_eq!(doc.run_case(1, &nowhere, usize::MAX), None);
    doc.run_case(0, &nowhere, usize::MAX).unwrap()
}

#[test]
fn a_flex_case_passes_only_bit_for_bit() {
    let pass = case(
        r#"{"values": {"w": {"q": "500", "u": "mm"}}, "expect": {
        "derived": {"half": {"q": "0.25", "u": "m"}}, "checks": {"small": "pass"},
        "properties": {"org.example::prop::W": {"q": "0.5", "u": "m"}}}}"#,
    );
    assert_eq!(get(&pass, "pass"), Some(&Value::Bool(true)), "{pass:?}");
    assert_eq!(get(&pass, "mismatches"), Some(&Value::Array(vec![])));

    // One unit in the last place off, an id that is not declared, and a check with the wrong
    // outcome each count.
    let fail = case(
        r#"{"values": {}, "expect": {"derived": {"half": {"q": "0.5000000000000001", "u": "m"},
        "gone": {"q": "1", "u": "m"}}, "checks": {"small": "fail"}}}"#,
    );
    assert_eq!(get(&fail, "pass"), Some(&Value::Bool(false)));
    let at = ["/derived/gone", "/derived/half", "/checks/small"];
    let at = at.map(|p| Value::String(p.into())).to_vec();
    assert_eq!(get(&fail, "mismatches"), Some(&Value::Array(at)));
}

/// A bare number is an integer, never a quantity (`spec/types-numerics.md`, Units of an input's
/// literals).
#[test]
fn a_flex_case_expects_a_quantity_as_a_literal_with_its_unit() {
    let text = |expect: &str| {
        source(&format!(
            r#""derived": {{"r": {{"type": "dimensionless", "expr": "= 0.35"}},
                "one": {{"type": "dimensionless", "expr": "= 1.0"}},
                "l": {{"type": "length", "expr": "= 2 m"}}, "n": {{"type": "integer", "expr": "= 1"}}}},
            "properties": {{"org.example::prop::R": "= r", "org.example::prop::One": "= one",
                "org.example::prop::L": "= l", "org.example::prop::N": "= n"}},
            "representations": [], "flex": [{{"values": {{}}, "expect": {expect}}}]"#
        ))
    };
    let mismatches = |expect: &str| {
        let r = load(&text(expect)).run_case(0, &nowhere, usize::MAX);
        let r = r.unwrap();
        let Some(Value::Array(at)) = get(&r, "mismatches") else {
            panic!("{expect}: {r:?}")
        };
        assert_eq!(
            get(&r, "pass"),
            Some(&Value::Bool(at.is_empty())),
            "{expect}"
        );
        at.clone()
    };
    for right in [
        r#"{"derived": {"r": {"q": "0.35", "u": "1"}, "one": {"q": "1", "u": "1"},
            "l": {"q": "2000", "u": "mm"}, "n": 1}}"#,
        r#"{"properties": {"org.example::prop::R": {"q": "0.35", "u": "1"},
            "org.example::prop::One": {"q": "1", "u": "1"},
            "org.example::prop::L": {"q": "2", "u": "m"}, "org.example::prop::N": 1}}"#,
        // An expected quantity takes every unit of its dimension, compounds included.
        r#"{"derived": {"r": {"q": "0.35", "u": "m/m"}}}"#,
    ] {
        assert_eq!(mismatches(right), [], "{right}");
    }
    for (member, id, wrong) in [
        ("derived", "one", "1"),
        ("derived", "l", "2"),
        ("derived", "n", r#"{"q": "1", "u": "1"}"#),
        ("properties", "org.example::prop::One", "1"),
        ("properties", "org.example::prop::L", "2"),
    ] {
        let expect = format!(r#"{{"{member}": {{"{id}": {wrong}}}}}"#);
        let at = Value::String(format!("/{member}/{id}"));
        assert_eq!(mismatches(&expect), [at], "{expect}");
    }
    // A bare fraction and an AST node are literals of no type, so the document does not load.
    for (member, id) in [("derived", "r"), ("properties", "org.example::prop::R")] {
        for wrong in ["0.35", r#"{"op": "lit", "args": [0.35, {}]}"#] {
            let d = errors(&text(&format!(r#"{{"{member}": {{"{id}": {wrong}}}}}"#)));
            assert_eq!(
                (d.len(), d[0].code),
                (1, Some("load")),
                "{member} {wrong}: {d:?}"
            );
            let at = format!("#/flex/0/expect/{member}/{id}");
            assert_eq!(d[0].path.as_deref(), Some(&*at), "{wrong}");
        }
    }
}

#[test]
fn a_flex_case_that_fails_a_check_has_no_geometry() {
    let values = r#""values": {"w": {"q": "3", "u": "m"}}"#;
    let right =
        format!(r#"{{{values}, "expect": {{"checks": {{"small": "fail"}}, "geometry": "none"}}}}"#);
    assert_eq!(get(&case(&right), "pass"), Some(&Value::Bool(true)));
    let silent = format!(r#"{{{values}, "expect": {{"checks": {{"small": "fail"}}}}}}"#);
    let at = Value::Array(vec![Value::String("/geometry".into())]);
    assert_eq!(get(&case(&silent), "mismatches"), Some(&at));
}

/// A check that an evaluation error reaches fails as one that is false does. Its diagnostic also has
/// the error's code, paths and place in the text, and a flex case expects no `error` for it.
#[test]
fn a_check_that_cannot_be_computed_names_its_error() {
    let text = |case: &str| {
        source(&format!(
            r#""derived": {{"share": {{"type": "dimensionless", "expr": "= 1 m / (w - 2 m)"}}}},
            "checks": {{"small": {{"expr": "= share < 2", "severity": "error", "message": {{"en": "small"}}}}}},
            "flex": [{case}]"#
        ))
    };
    let given = r#""values": {"w": {"q": "2", "u": "m"}}"#;
    let right =
        format!(r#"{{{given}, "expect": {{"checks": {{"small": "fail"}}, "geometry": "none"}}}}"#);
    let doc = load(&text(&right));
    let flex = doc.flex(&values(r#"{"w": {"q": "2", "u": "m"}}"#), &[]);
    assert_eq!(flex.checks().get("small"), Some(&false));
    let [d] = &flex.diagnostics()[..] else {
        panic!("one diagnostic")
    };
    let members = [&d.path, &d.at, &d.check].map(|m| m.as_deref().unwrap_or_default());
    assert_eq!(
        (d.kind, d.code),
        (Some("evaluation"), Some("divisionByZero"))
    );
    assert_eq!(
        members,
        ["#/derived/share/expr", "#/checks/small", "#/checks/small"]
    );
    let source = d.source.as_ref().expect("the place in the text");
    assert_eq!(source.pointer, "/derived/share/expr");
    assert_eq!(
        d.message,
        "check small cannot be computed: divisionByZero at #/derived/share/expr, read at #/checks/small"
    );
    let result = doc.run_case(0, &nowhere, usize::MAX).unwrap();
    assert_eq!(get(&result, "pass"), Some(&Value::Bool(true)), "{result:?}");
    let coded = right.replace(r#""checks""#, r#""error": "divisionByZero", "checks""#);
    let result = load(&text(&coded)).run_case(0, &nowhere, usize::MAX);
    let at = Value::Array(vec![Value::String("/error".into())]);
    assert_eq!(get(&result.unwrap(), "mismatches"), Some(&at));
}

#[test]
fn a_flex_case_value_the_definition_rejects_never_passes() {
    let r = case(
        r#"{"values": {"w": {"q": "1", "u": "s"}}, "expect": {"error": "valueType", "geometry": "none"}}"#,
    );
    assert_eq!(get(&r, "pass"), Some(&Value::Bool(false)), "{r:?}");
}

/// A case takes typed literals only; `flex` takes stored values too.
#[test]
fn a_flex_case_takes_no_stored_value() {
    let doc = load(
        r#"{"form": "source", "kind": "definition", "id": "example.org/test/stored",
        "version": "1.0.0", "language": "ifcx-param/1.0", "class": "IfcBuildingElementProxy",
        "enums": {"E": ["x", "y"]},
        "inputs": {"w": {"type": "length", "default": {"q": "1", "u": "m"}},
            "e": {"type": {"enum": "E"}, "default": {"enum": "E", "member": "x"}}},
        "flex": [{"values": {"w": 2}, "expect": {}}, {"values": {"w": 0}, "expect": {}},
            {"values": {"e": "y"}, "expect": {}},
            {"values": {"w": {"q": "2", "u": "m"}, "e": {"enum": "E", "member": "y"}}, "expect": {}}]}"#,
    );
    for (i, pass) in [(0, false), (1, false), (2, false), (3, true)] {
        let r = doc.run_case(i, &nowhere, usize::MAX).unwrap();
        assert_eq!(get(&r, "pass"), Some(&Value::Bool(pass)), "{r:?}");
        if !pass {
            let error = get(&r, "actual").and_then(|a| get(a, "error"));
            assert_eq!(error, Some(&Value::String("valueType".into())), "{r:?}");
        }
    }
    for given in [r#"{"w": 2}"#, r#"{"w": 0}"#, r#"{"e": "y"}"#] {
        assert!(
            doc.flex(&values(given), &[]).evaluation().is_some(),
            "{given}"
        );
    }
}

#[test]
fn a_canonical_document_prints_to_source_that_loads_back() {
    for text in [BASIN, LEVER] {
        let doc = load(text);
        let canonical = load(doc.canonical());
        let source = canonical.to_source(&nowhere).expect("prints");
        let again = load(&canonical_string(&source).unwrap());
        assert_eq!(again.form(), Form::Source);
        assert_eq!(again.canonical(), doc.canonical());
    }
}

#[test]
fn a_digest_is_over_the_canonical_bytes() {
    let doc = load(BASIN);
    let pretty = doc.canonical().replace(",\"", ", \"");
    assert_ne!(pretty, doc.canonical());
    assert_eq!(digest(&pretty), digest(doc.canonical()));
    let broken = digest("{").unwrap_err();
    assert_eq!(broken[0].code, Some("load"));
}

#[test]
fn flex_gives_properties_partition_and_ports() {
    let flex = load(BASIN).flex(&BTreeMap::new(), &[]).to_json();
    let width = get(&flex, "properties").and_then(|p| get(p, "bsi::ifc::prop::Width"));
    assert_eq!(width, Some(&Value::Number(0.6)));
    assert!(get(&flex, "ports").is_some_and(|p| get(p, "waste").is_some()));
    assert!(get(&flex, "partition").is_some_and(|p| get(p, "Body").is_some()));
    let none = load(&source(r#""properties": {}"#))
        .flex(&BTreeMap::new(), &[])
        .to_json();
    assert_eq!(get(&none, "ports"), None);
}

/// A source document whose inputs `a`, `b` and `c` have `ui` expressions, with a check that `w` is under 3 m.
fn steered() -> Document {
    load(
        r#"{"form": "source", "kind": "definition", "id": "example.org/test/ui",
        "version": "1.0.0", "language": "ifcx-param/1.0",
        "inputs": {
            "w": {"type": "length", "default": {"q": "2", "u": "m"}, "ui": {"group": "size", "order": 1}},
            "a": {"type": "integer", "default": 1, "ui": {"visible": "=wide", "enabled": "=w > 0.5 m"}},
            "b": {"type": "integer", "default": 1, "ui": {"visible": "=ratio > 1", "enabled": "=!wide"}},
            "c": {"type": "integer", "default": 1, "ui": {"visible": "=true"}}},
        "derived": {"wide": {"type": "boolean", "expr": "=w > 1.5 m"},
            "ratio": {"type": "dimensionless", "expr": "=1 m / (w - 1 m)"}},
        "checks": {"small": {"expr": "=w < 3 m", "severity": "error", "message": {"en": "Too wide"}}},
        "representations": []}"#,
    )
}

#[test]
fn flex_gives_what_ui_comes_to() {
    let doc = steered();
    let at = |w: &str| {
        let flex = doc.flex(&values(&format!(r#"{{"w": {w}}}"#)), &[]);
        (flex.evaluation().is_some(), flex.ui().cloned())
    };
    let ui = |text: &str| Some(values(text));
    // An input that declares neither is not listed. At 2 m the ratio is 1, not above it.
    assert_eq!(
        at(r#"{"q": "2", "u": "m"}"#),
        (
            true,
            ui(r#"{"a": {"enabled": true, "visible": true},
                "b": {"enabled": false, "visible": false}, "c": {"visible": true}}"#)
        )
    );
    // At 1 m the ratio divides by zero: that member is left out, and the instance evaluates.
    assert_eq!(
        at(r#"{"q": "1", "u": "m"}"#),
        (
            true,
            ui(r#"{"a": {"enabled": true, "visible": false},
                "b": {"enabled": true}, "c": {"visible": true}}"#)
        )
    );
    // A failed check changes nothing.
    assert_eq!(
        at(r#"{"q": "4", "u": "m"}"#),
        (
            false,
            ui(r#"{"a": {"enabled": true, "visible": true},
                "b": {"enabled": false, "visible": false}, "c": {"visible": true}}"#)
        )
    );
    // With rejected values nothing is evaluated.
    assert_eq!(at("true"), (false, None));
    let rejected = doc.flex(&values(r#"{"w": true}"#), &[]);
    assert_eq!(get(&rejected.to_json(), "ui"), None);
    assert_eq!(get(&rejected.values_json(usize::MAX), "ui"), None);
}

#[test]
fn a_cut_ui_keeps_the_inputs_it_hides_or_disables() {
    let flex = steered().flex(&BTreeMap::new(), &[]);
    let whole = flex.values_json(usize::MAX);
    assert_eq!(get(&whole, "ui"), get(&flex.to_json(), "ui"));
    assert_eq!(get(&flex.geometry_json(usize::MAX), "ui"), None);
    // `b` has the largest entry and the only `false`.
    let cut = flex.values_json(1);
    assert_eq!(
        get(&cut, "ui"),
        Some(&json(r#"{"b": {"enabled": false, "visible": false}}"#))
    );
    let total = get(&cut, "truncated").and_then(|t| get(t, "/ui"));
    assert_eq!(total, Some(&Value::Number(3.0)));
}

/// A host whose watchdog has tripped.
struct Stopped;

impl Resolve for Stopped {
    fn resolve(&self, _: &str, _: &str) -> Option<String> {
        None
    }

    fn exhausted(&self) -> bool {
        true
    }
}

#[test]
fn a_pending_instance_has_no_outcome_of_ui() {
    let flex = steered().flex_with(&BTreeMap::new(), &[], &Stopped);
    assert!(flex.diagnostics()[0].pending);
    assert_eq!(flex.ui(), None);
}

/// A fastener with a length `l` and both members of `ifc`, that fails its check from 1 m.
fn fastener() -> Document {
    load(
        r#"{"form": "source", "kind": "definition", "id": "example.org/test/bolt",
        "version": "1.0.0", "language": "ifcx-param/1.0", "class": "IfcMechanicalFastener",
        "inputs": {"l": {"type": "length", "default": {"q": "0.1", "u": "m"}}},
        "checks": {"short": {"expr": "=l < 1 m", "severity": "error", "message": {"en": "Too long"}}},
        "ifc": {"type": {"PredefinedType": "ANCHORBOLT"}, "occurrence": {"NominalLength": "=l"}},
        "representations": []}"#,
    )
}

#[test]
fn flex_gives_the_ifc_attributes_of_an_instance() {
    let bolt = fastener();
    let flex = bolt.flex(&BTreeMap::new(), &[]);
    // `ifc.type` belongs on the type node, which `flex` does not write.
    let own = json(r#"{"occurrence": {"NominalLength": 0.1}}"#);
    assert_eq!(get(&flex.to_json(), "ifc"), Some(&own));
    assert_eq!(get(&flex.values_json(usize::MAX), "ifc"), Some(&own));
    assert_eq!(get(&flex.geometry_json(usize::MAX), "ifc"), None);
    assert_eq!(flex.evaluation().and_then(|e| e.ifc()), Some(own));
    let failed = bolt.flex(&values(r#"{"l": 2}"#), &[]);
    assert_eq!(get(&failed.to_json(), "ifc"), None);
    let none = steered().flex(&BTreeMap::new(), &[]);
    assert_eq!(get(&none.to_json(), "ifc"), None);

    // A generated child has no type node, so it carries both.
    let text = bolt.canonical().to_string();
    let pinned = |_: &str, _: &str| Some(text.clone());
    let rail = format!(
        r#"{{"form": "source", "kind": "definition", "id": "example.org/test/rail",
        "version": "1.0.0", "language": "ifcx-param/1.0", "class": "IfcBuildingElementProxy",
        "inputs": {{"w": {{"type": "length", "default": {{"q": "0.2", "u": "m"}}, "ui": {{"visible": "=w > 0 m"}}}}}},
        "representations": [{{"identifier": "Body", "ops": [{{"op": "use", "id": "bolt", "shared": true,
            "ref": {{"definition": "example.org/test/bolt@1.0.0", "digest": "{}"}}, "values": {{"l": "=w"}}}}]}}]}}"#,
        digest(&text).unwrap()
    );
    let rail = Document::load_with(&rail, &pinned).unwrap_or_else(|d| panic!("loads: {d:?}"));
    let flex = rail.flex_with(&BTreeMap::new(), &[], &pinned).to_json();
    let child = get(&flex, "sharedChildren").and_then(|c| get(c, "bolt"));
    assert_eq!(
        child.and_then(|c| get(c, "ifc")),
        Some(&json(
            r#"{"occurrence": {"NominalLength": 0.2}, "type": {"PredefinedType": "ANCHORBOLT"}}"#
        ))
    );
    assert_eq!(get(&flex, "ifc"), None);
    // The check of the child fails the instance, and the `ui` of the root still comes out.
    let failed = rail.flex_with(&values(r#"{"w": 2}"#), &[], &pinned);
    assert!(failed.evaluation().is_none());
    assert_eq!(failed.ui(), Some(&values(r#"{"w": {"visible": true}}"#)));
}

#[test]
fn describe_gives_each_property_its_type() {
    let doc = load(&source(
        r#""enums": {"Hand": ["left", "right"]},
        "properties": {"a::Width": {"expr": "=w", "displayUnit": "mm", "when": "=w > 0 m"},
            "a::Count": "=2", "a::Hand": "=Hand.left", "a::Side": "=handedness", "a::Inverse": "=1 m / (w * w)"},
        "representations": []"#,
    ));
    // `1 m / (w * w)` has the dimension of no declared type.
    assert_eq!(
        get(&doc.describe(), "properties"),
        Some(&json(
            r#"{"a::Count": {"type": "integer"}, "a::Hand": {"type": {"enum": "Hand"}}, "a::Inverse": {},
            "a::Side": {"type": "string"}, "a::Width": {"displayUnit": "mm", "type": "length"}}"#
        ))
    );
}

#[test]
fn flex_in_binds_handedness() {
    let doc = load(&source(
        r#""properties": {"org.example::prop::Side": "= handedness"}"#,
    ));
    let side = |handedness| {
        let context = Context {
            handedness,
            ..Context::default()
        };
        let flex = doc.flex_in(&BTreeMap::new(), &[], &context, &nowhere);
        let evaluation = flex.evaluation().expect("evaluates");
        evaluation.properties()["org.example::prop::Side"].clone()
    };
    assert_eq!(side(Handedness::Normal), Value::String("normal".into()));
    assert_eq!(side(Handedness::Mirrored), Value::String("mirrored".into()));
}

/// A source document that turns a circle fully around an axis `count` times: 1,024 points a step.
fn rings(count: usize) -> Document {
    let ring = r#"{"op": "revolve", "angle": "= 360 deg",
        "profile": {"op": "circle", "radius": "= 1 mm", "origin": "= [2 mm, 0 mm]"}}"#;
    load(&source(&format!(
        r#""representations": [{{"identifier": "Body", "ops": [{{"op": "repeat", "count": "= {count}",
        "max": 10000, "index": "i", "body": {ring}}}]}}]"#
    )))
}

#[test]
fn the_vertices_of_limit_output_are_counted_without_a_kernel() {
    // 976 steps make 999,424 points and one more 1,000,448.
    let under = rings(976).flex(&BTreeMap::new(), &[]);
    assert!(get(&under.geometry_json(usize::MAX), "records").is_some());
    let over = rings(977).flex(&BTreeMap::new(), &[]);
    let json = over.geometry_json(usize::MAX);
    assert_eq!(get(&json, "records"), None);
    let Some(Value::Array(d)) = get(&json, "diagnostics") else {
        panic!("{json:?}");
    };
    let code = get(&d[0], "diagnostic").and_then(|d| get(d, "code"));
    assert_eq!(code, Some(&Value::String("limitOutput".into())));
}

#[test]
fn a_report_is_cut_with_its_totals() {
    let derived: Vec<String> = (0..50)
        .map(|i| format!(r#""d{i}": {{"type": "length", "expr": "= ?"}}"#))
        .collect();
    let text = source(&format!(r#""derived": {{{}}}"#, derived.join(", ")));
    let all = Document::load(&text).unwrap_err();
    let cut = report_within(&all, 1_000);
    let Some(Value::Array(kept)) = get(&cut, "diagnostics") else {
        panic!("{cut:?}");
    };
    assert!((1..50).contains(&kept.len()));
    let totals = BTreeMap::from([("/diagnostics".to_string(), Value::Number(50.0))]);
    assert_eq!(get(&cut, "truncated"), Some(&Value::Object(totals)));
    assert_eq!(get(&report_within(&all, usize::MAX), "truncated"), None);
}
