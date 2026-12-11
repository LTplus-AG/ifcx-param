// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Composition (`spec/ops.md`, Structure): the ops that expand others load into the op graph,
//! and evaluation expands them in the canonical order into flat records, each carrying the
//! frames that enclose it.

mod common;

use std::collections::BTreeMap;

use common::{canon, get};
use ifcx_param::definition::{Definition, Evaluation, Failure};
use ifcx_param::document::Document;
use ifcx_param::jcs::{parse, Value};

/// A source definition with a length input `w` (1 m), an enum input `side` (`left`), a material
/// input `mat`, and `ops` as its one `Body` entry.
fn source(ops: &str) -> String {
    format!(
        r#"{{"form": "source", "kind": "definition", "id": "example.org/test/compose",
        "version": "1.0.0", "language": "ifcx-param/1.0", "class": "IfcBuildingElementProxy",
        "enums": {{"Side": ["left", "right"]}},
        "inputs": {{"w": {{"type": "length", "default": {{"q": "1", "u": "m"}}}},
            "side": {{"type": {{"enum": "Side"}}, "default": {{"enum": "Side", "member": "left"}}}},
            "mat": {{"type": "material", "default": {{"uri": "https://example.org/steel"}}}}}},
        "representations": [{{"identifier": "Body", "ops": {ops}}}]}}"#
    )
}

/// A unit block with the given extra members.
fn block(extra: &str) -> String {
    format!(
        r#"{{"op": "block", "material": "= mat"{extra}, "x": "= [0 m, w]", "y": "= [0 m, 1 m]", "z": "= [0 m, 1 m]"}}"#
    )
}

fn load(ops: &str) -> Definition {
    Document::load(&source(ops))
        .expect("loads")
        .definition()
        .clone()
}

/// Every load error of the document, `<code> <path>`.
fn load_errors(ops: &str) -> Vec<String> {
    let Err(errors) = Document::load(&source(ops)) else {
        panic!("loads")
    };
    errors
        .iter()
        .map(|d| {
            format!(
                "{} {}",
                d.code.unwrap_or("-"),
                d.path.as_deref().unwrap_or("")
            )
        })
        .collect()
}

fn evaluate(def: &Definition, values: &str) -> Result<Evaluation, Failure> {
    let mut given: BTreeMap<String, Value> = match parse(values).expect("values") {
        Value::Object(m) => m,
        _ => panic!("values are an object"),
    };
    given
        .entry("mat".into())
        .or_insert_with(|| parse(r#"{"ref": "steel"}"#).unwrap());
    def.evaluate(&given, &[])
}

/// The `Body` records, each as `<path> <frames>`.
fn records(eval: &Evaluation) -> Vec<String> {
    let Some(Value::Object(reps)) = get(eval.records(), "representations") else {
        panic!("no representations")
    };
    let Some(Value::Array(body)) = reps.get("Body") else {
        return Vec::new();
    };
    body.iter()
        .map(|r| {
            let field = |k| get(r, k).expect(k);
            let Value::String(path) = field("path") else {
                panic!("a path")
            };
            format!("{path} {}", canon(field("frames")))
        })
        .collect()
}

fn evaluation_code(f: &Failure) -> (&str, &str) {
    match f {
        Failure::Evaluation { code, path, .. } => (code, path),
        other => panic!("not an evaluation error: {other:?}"),
    }
}

/// A `group` places its ops in its frame: each record's frames are its own `at`, then each
/// enclosing `at`, innermost first; an op or group without `at` adds none.
#[test]
fn a_group_places_its_ops_in_its_frame() {
    let at = |x: &str| format!(r#", "at": {{"origin": "= [{x}, 0 m, 0 m]"}}"#);
    let ops = format!(
        r#"[{{"op": "group", "id": "outer"{}, "ops": [{}, {{"op": "group", "id": "inner", "ops": [{}]}}, {{"op": "group", "id": "placed"{}, "ops": [{}]}}]}}, {}]"#,
        at("1 m"),
        block(&at("2 m")),
        block(""),
        at("3 m"),
        block(&at("4 m")),
        block("")
    );
    let eval = evaluate(&load(&ops), "{}").expect("evaluates");
    let o = |x: f64| format!(r#"{{"origin":[{x},0,0]}}"#);
    assert_eq!(
        records(&eval),
        [
            format!("#/representations/0/ops/0/ops/0 [{},{}]", o(2.0), o(1.0)),
            format!("#/representations/0/ops/0/ops/1/ops/0 [{}]", o(1.0)),
            format!(
                "#/representations/0/ops/0/ops/2/ops/0 [{},{},{}]",
                o(4.0),
                o(3.0),
                o(1.0)
            ),
            "#/representations/0/ops/1 []".to_string(),
        ]
    );
}

/// A `switch` expands only the case `on` selects; a member without a case gives nothing. Its
/// `at` is evaluated after `when` and before `on`, whether or not a case is selected.
#[test]
fn a_switch_expands_the_selected_case() {
    let ops = format!(
        r#"[{{"op": "switch", "id": "s", "on": "= side", "cases": {{"left": [{}, {}], "right": {}}}}}]"#,
        block(""),
        block(r#", "id": "second""#),
        block(r#", "id": "only""#)
    );
    let def = load(&ops);
    let left = evaluate(&def, "{}").expect("evaluates");
    assert_eq!(
        records(&left),
        [
            "#/representations/0/ops/0/cases/left/0 []",
            "#/representations/0/ops/0/cases/left/1 []"
        ]
    );
    let right = evaluate(&def, r#"{"side": "right"}"#).expect("evaluates");
    assert_eq!(
        records(&right),
        ["#/representations/0/ops/0/cases/right []"]
    );

    // No case for `right`; the bad `at` fails before `on` and whether or not a case is taken.
    let bad_at = r#", "at": {"axis": "= [0, 0, 0]", "refDirection": "= [1, 0, 0]"}"#;
    let ops = format!(
        r#"[{{"op": "switch", "id": "s"{bad_at}, "on": "= side", "cases": {{"left": {}}}}}]"#,
        block("")
    );
    let def = load(&ops);
    for side in ["left", "right"] {
        let f = evaluate(&def, &format!(r#"{{"side": "{side}"}}"#)).expect_err("fails");
        assert_eq!(
            evaluation_code(&f),
            ("frameAxis", "#/representations/0/ops/0/at/axis")
        );
    }
    let ops = format!(
        r#"[{{"op": "switch", "id": "s", "on": "= side", "cases": {{"left": {}}}}}]"#,
        block("")
    );
    let none = evaluate(&load(&ops), r#"{"side": "right"}"#).expect("evaluates");
    assert!(records(&none).is_empty());
}

/// Every case is checked at load, taken or not; a case key that is not a member, and an `on`
/// of another type, are load errors.
#[test]
fn a_switch_is_checked_at_load() {
    let ops = format!(
        r#"[{{"op": "switch", "id": "s", "on": "= side", "cases": {{"left": {}, "up": {}}}}}]"#,
        r#"{"op": "block", "material": "= mat", "x": "= [0 m, 1]", "y": "= [0 m, 1 m]", "z": "= [0 m, 1 m]"}"#,
        block("")
    );
    assert_eq!(
        load_errors(&ops),
        [
            "load #/representations/0/ops/0/cases/left/x",
            "load #/representations/0/ops/0/cases/up"
        ]
    );
    let ops = format!(
        r#"[{{"op": "switch", "id": "s", "on": "= w", "cases": {{"left": {}}}}}]"#,
        block("")
    );
    assert_eq!(load_errors(&ops), ["load #/representations/0/ops/0/on"]);
}

/// A profile op anywhere but a `profile` member is a load error (O5).
#[test]
fn a_profile_op_outside_a_profile_is_a_load_error() {
    let rect = r#"{"op": "rectangle", "x": "= 1 m", "y": "= 1 m"}"#;
    assert_eq!(
        load_errors(&format!("[{rect}]")),
        ["load #/representations/0/ops/0/op"]
    );
    // Its id still takes part in the uniqueness check.
    let named = rect.replace(r#""op""#, r#""id": "a", "op""#);
    assert_eq!(
        load_errors(&format!("[{named}, {}]", block(r#", "id": "a""#))),
        [
            "load #/representations/0/ops/0/op",
            "load #/representations/0/ops/1/id"
        ]
    );
    assert_eq!(
        load_errors(&format!(
            r#"[{{"op": "group", "id": "g", "ops": [{rect}]}}]"#
        )),
        ["load #/representations/0/ops/0/ops/0/op"]
    );
}

/// An `extrude` whose profile's `when` is false gives an empty result (O1); the profile's
/// `when` follows `depth` in the canonical order.
#[test]
fn a_profile_whose_when_is_false_gives_nothing() {
    let extrude = |depth: &str| {
        format!(
            r#"[{{"op": "extrude", "material": "= mat", "depth": "{depth}", "profile": {{"op": "rectangle", "when": "= side == Side.left", "x": "= w", "y": "= 1 m"}}}}]"#
        )
    };
    let def = load(&extrude("= 1 m"));
    assert_eq!(
        records(&evaluate(&def, "{}").expect("evaluates")),
        ["#/representations/0/ops/0 []"]
    );
    let right = evaluate(&def, r#"{"side": "right"}"#).expect("evaluates");
    assert!(records(&right).is_empty());
    let f = evaluate(&load(&extrude("= 0 m")), r#"{"side": "right"}"#).expect_err("fails");
    assert_eq!(
        evaluation_code(&f),
        ("nonPositiveSize", "#/representations/0/ops/0/depth")
    );
}

/// An op id is unique across the whole graph, nested ops included.
#[test]
fn op_ids_are_unique_through_groups() {
    let ops = format!(
        r#"[{}, {{"op": "group", "id": "g", "ops": [{}]}}]"#,
        block(r#", "id": "a""#),
        block(r#", "id": "a""#)
    );
    assert_eq!(
        load_errors(&ops),
        ["load #/representations/0/ops/1/ops/0/id"]
    );
    // A group's own members follow the schema: an unknown member is a load error.
    let ops = r#"[{"op": "group", "id": "g", "material": "= mat", "ops": []}]"#;
    let errors = load_errors(ops);
    assert!(
        errors
            .iter()
            .all(|e| e.starts_with("load #/representations/0/ops/0")),
        "{errors:?}"
    );
}
