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

/// A source definition with a length input `w` (1 m), an enum input `side` (`left`), an integer
/// input `n` (2), a material input `mat`, and `ops` as its one `Body` entry.
fn source(ops: &str) -> String {
    format!(
        r#"{{"form": "source", "kind": "definition", "id": "example.org/test/compose",
        "version": "1.0.0", "language": "ifcx-param/1.0", "class": "IfcBuildingElementProxy",
        "enums": {{"Side": ["left", "right"]}},
        "inputs": {{"w": {{"type": "length", "default": {{"q": "1", "u": "m"}}}},
            "side": {{"type": {{"enum": "Side"}}, "default": {{"enum": "Side", "member": "left"}}}},
            "n": {{"type": "integer", "default": 2}},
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
    let records = eval.records();
    let Some(Value::Object(reps)) = get(&records, "representations") else {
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

/// A `repeat` op `id` over `index` with the given `max`, other members and `body`.
fn repeat(id: &str, index: &str, max: u32, members: &str, body: &str) -> String {
    format!(
        r#"{{"op": "repeat", "id": "{id}", "index": "{index}", "max": {max}{members}, "body": {body}}}"#
    )
}

/// The usual repeat: `r` over `i` up to 3.
fn rows(members: &str, body: &str) -> String {
    format!("[{}]", repeat("r", "i", 3, members, body))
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

/// A `repeat` expands its body once per index, in index order, the index bound in `key` and
/// `body`; its `at` encloses every iteration.
#[test]
fn a_repeat_expands_its_body_per_index() {
    let body = block(r#", "id": "b", "at": {"origin": "= [i * 1 m, 0 m, 0 m]"}"#);
    let ops = rows(
        r#", "count": "= n", "key": "= concat(\"k\", format(i, \"0\"))", "at": {"origin": "= [0 m, 5 m, 0 m]"}"#,
        &body,
    );
    let def = load(&ops);
    let o = |x: u8, y: u8| format!(r#"{{"origin":[{x},{y},0]}}"#);
    let path = "#/representations/0/ops/0/body";
    assert_eq!(
        records(&evaluate(&def, "{}").expect("evaluates")),
        [0, 1].map(|i| format!("{path} [{},{}]", o(i, 0), o(0, 5)))
    );
    assert_eq!(
        records(&evaluate(&def, r#"{"n": 3}"#).expect("evaluates")).len(),
        3
    );
    assert!(records(&evaluate(&def, r#"{"n": 0}"#).expect("evaluates")).is_empty());
    // Nested repeats, the inner index read beside the outer one.
    let cell = block(r#", "id": "c", "at": {"origin": "= [i * 1 m, j * 1 m, 0 m]"}"#);
    let inner = repeat("s", "j", 3, r#", "count": "= i + 1""#, &cell);
    let frames: Vec<String> =
        records(&evaluate(&load(&rows(r#", "count": "= n""#, &inner)), "{}").expect("evaluates"))
            .into_iter()
            .map(|r| r.rsplit(' ').next().unwrap().to_string())
            .collect();
    assert_eq!(
        frames,
        [(0, 0), (1, 0), (1, 1)].map(|(x, y)| format!("[{}]", o(x, y)))
    );
}

/// `count` is checked against `0..max` and each key for its form and against the keys before it,
/// at `count` and `key`. The repeat's `at` comes first, so it fails even when `count` is 0 (E4).
#[test]
fn a_repeat_checks_its_count_and_keys() {
    let one = block(r#", "id": "b""#);
    let fails = |members: &str, values: &str| {
        let f = evaluate(&load(&rows(members, &one)), values).expect_err("fails");
        let (code, path) = evaluation_code(&f);
        format!(
            "{code} {}",
            path.trim_start_matches("#/representations/0/ops/0/")
        )
    };
    assert_eq!(
        fails(r#", "count": "= n""#, r#"{"n": 4}"#),
        "repeatCount count"
    );
    assert_eq!(
        fails(r#", "count": "= n""#, r#"{"n": -1}"#),
        "repeatCount count"
    );
    let keyed = |key: &str| format!(r#", "count": "= n", "key": "{key}""#);
    assert_eq!(fails(&keyed(r#"= \"k\""#), "{}"), "duplicateKey key");
    assert_eq!(
        fails(&keyed(r#"= if(i == 0, \"a\", \"b/\")"#), "{}"),
        "malformedKey key"
    );
    assert_eq!(fails(&keyed(r#"= \"\""#), "{}"), "malformedKey key");
    let long = "a".repeat(65);
    assert_eq!(
        fails(&keyed(&format!(r#"= \"{long}\""#)), r#"{"n": 1}"#),
        "malformedKey key"
    );
    let bad_at = r#", "at": {"axis": "= [0, 0, 0]", "refDirection": "= [1, 0, 0]"}"#;
    assert_eq!(
        fails(&format!(r#"{bad_at}, "count": "= n""#), r#"{"n": 0}"#),
        "frameAxis at/axis"
    );
}

/// `count`, `max` and `key` are typed at load, computed or not (Annex C item 58); `max` is at most
/// `limitRepeat`. The index is in scope in `key` and `body` only, and may not equal a declared
/// name or an enclosing repeat's index (Annex C item 46).
#[test]
fn a_repeat_is_checked_at_load() {
    let one = block(r#", "id": "b""#);
    let errors = |ops: &str| -> Vec<String> {
        load_errors(ops)
            .into_iter()
            .map(|e| e.replace("#/representations/0/ops/", ""))
            .collect()
    };
    assert_eq!(
        errors(&rows(r#", "count": "= 1 m""#, &one)),
        ["load 0/count"]
    );
    assert_eq!(
        errors(&rows(r#", "count": 1, "key": "= 1""#, &one)),
        ["load 0/key"]
    );
    let max = |max: u32| format!("[{}]", repeat("r", "i", max, r#", "count": 1"#, &one));
    assert_eq!(errors(&max(10_001)), ["limitRepeat 0/max"]);
    load(&max(10_000));
    let fraction = rows(r#", "count": 1"#, &one).replace(r#""max": 3"#, r#""max": 1.5"#);
    assert_eq!(errors(&fraction), ["load 0/max"]);
    // The index outside its repeat, and an index that is a declared name or an enclosing one.
    let after = block(r#", "id": "c", "at": {"origin": "= [i * 1 m, 0 m, 0 m]"}"#);
    let after = format!(
        "[{}, {after}]",
        repeat("r", "i", 3, r#", "count": 1"#, &one)
    );
    assert_eq!(errors(&after), ["load 1/at/origin"]);
    let clash = format!("[{}]", repeat("r", "w", 3, r#", "count": 1"#, &one));
    assert_eq!(errors(&clash), ["load 0/index"]);
    let inner = repeat("s", "i", 3, r#", "count": 1"#, &one);
    assert_eq!(
        errors(&rows(r#", "count": 1"#, &inner)),
        ["load 0/body/index"]
    );
}

/// A `use` or `element` in the body of a repeat without `key`, at any depth, is a load error at
/// its `op`, and with a key it loads (here its pin resolves nowhere); `keyKind` takes `ordinal` and nothing else (Annex C item 42).
#[test]
fn a_keyless_repeat_holds_plain_geometry_only() {
    let use_op = r#"{"op": "use", "id": "u", "ref": {"definition": "example.org/x@1.0.0", "digest": "sha256-0000000000000000000000000000000000000000000000000000000000000000"}}"#;
    let group = format!(r#"{{"op": "group", "id": "g", "ops": [{use_op}]}}"#);
    assert_eq!(
        load_errors(&rows(r#", "count": 1"#, &group)),
        ["load #/representations/0/ops/0/body/ops/0/op"]
    );
    assert_eq!(
        load_errors(&rows(r#", "count": 1, "key": "= \"k\"""#, &group)),
        ["unresolved #/representations/0/ops/0/body/ops/0/ref"]
    );
    let one = block(r#", "id": "b""#);
    load(&rows(r#", "count": 1, "keyKind": "ordinal""#, &one));
    for other in [r#""serial""#, r#""""#, "1"] {
        assert_eq!(
            load_errors(&rows(&format!(r#", "count": 1, "keyKind": {other}"#), &one)),
            ["load #/representations/0/ops/0/keyKind"]
        );
    }
}

/// One instance emits at most `limitRecords` records; past it the instance fails with the limit,
/// which carries no path.
#[test]
fn records_past_the_limit_fail_the_instance() {
    let inner = repeat(
        "s",
        "j",
        1000,
        r#", "count": 1000"#,
        &block(r#", "id": "b""#),
    );
    let def = load(&format!(
        "[{}]",
        repeat("r", "i", 101, r#", "count": "= n""#, &inner)
    ));
    assert_eq!(
        records(&evaluate(&def, r#"{"n": 100}"#).expect("evaluates")).len(),
        100_000
    );
    let f = evaluate(&def, r#"{"n": 101}"#).expect_err("fails");
    assert!(
        matches!(
            f,
            Failure::Limit {
                code: "limitRecords"
            }
        ),
        "{f:?}"
    );
}

/// Cost(d) bounds the work no record meters: nested repeats over ops that emit nothing fail to
/// load with `limitCost`; a document just under the bound loads.
#[test]
fn work_past_limit_cost_fails_to_load() {
    let empty = r#"{"op": "group", "id": "g", "ops": []}"#;
    // The outermost repeat holds `outer` as well.
    let nest = |maxes: &[u32], outer: &str| {
        let mut op = empty.to_string();
        for (i, max) in maxes.iter().enumerate().rev() {
            let members = match i {
                0 => format!(r#", "count": 1{outer}"#),
                _ => r#", "count": 1"#.to_string(),
            };
            op = repeat(&format!("r{i}"), &format!("i{i}"), *max, &members, &op);
        }
        op
    };
    assert_eq!(
        load_errors(&format!("[{}]", nest(&[10_000; 3], ""))),
        ["limitCost #"]
    );
    // A group and a repeat weigh 1: 2 + a × (2 + b) for the two repeats; the entry adds nothing outside its ops.
    load(&format!("[{}]", nest(&[1000, 9997], "")));
    assert_eq!(
        load_errors(&format!("[{}]", nest(&[1000, 9998], ""))),
        ["limitCost #"]
    );
    // A string literal of n code points counts 1 + n / 64: three nodes more fit, 1,003 do not.
    let when = |n| format!(r#", "when": "= \"{}\" == \"\"""#, "x".repeat(n));
    load(&format!("[{}]", nest(&[1000, 9997], &when(63))));
    assert_eq!(
        load_errors(&format!("[{}]", nest(&[1000, 9997], &when(64_000)))),
        ["limitCost #"]
    );
    // A cutOut costs its `extrude`, 1, its `circle`, 668, and its two lengths: 671 of the 998 units left.
    // The `when` costs 3 and its string's n / 64, so 324 more fit beside the envelope and 995 without.
    let hole = r#""interface": {"envelopes": {"e": {"kind": "cutOut", "op": "extrude",
        "depth": "= 0.1 m", "profile": {"op": "circle", "radius": "= 0.1 m"}}}}, "representations""#;
    let fits = |units: usize, envelope: bool| {
        let mut text = source(&format!("[{}]", nest(&[1000, 9997], &when(units * 64))));
        if envelope {
            text = text.replace(r#""representations""#, hole);
        }
        match Document::load(&text) {
            Ok(_) => true,
            Err(errors) => {
                let codes: Vec<_> = errors.iter().map(|d| d.code).collect();
                assert_eq!(codes, [Some("limitCost")]);
                false
            }
        }
    };
    assert_eq!([995, 996].map(|n| fits(n, false)), [true, false]);
    assert_eq!([324, 325].map(|n| fits(n, true)), [true, false]);
    // Reported next to the document's other load errors.
    let bad = r#"{"op": "group", "id": "bad", "when": "= w", "ops": []}"#;
    assert_eq!(
        load_errors(&format!("[{}, {bad}]", nest(&[10_000; 3], ""))),
        ["limitCost #", "load #/representations/0/ops/1/when"]
    );
    // An op that failed weighs one op: a key that `max` 0 never charges does not count.
    let key = format!(r#", "count": "= w", "key": "= \"{}\"""#, "x".repeat(64_000));
    let failed = repeat("bad", "j", 0, &key, "[]");
    assert_eq!(
        load_errors(&format!("[{}, {failed}]", nest(&[1000, 9997], ""))),
        ["load #/representations/0/ops/1/count"]
    );
}

/// The scopes of many repeats share the namespace (`expr::Scope`): 10,000 inputs under 10,000
/// sibling repeats load at once, where a copy per repeat held 10^8 names.
#[test]
fn many_repeats_under_many_inputs_load() {
    let inputs: Vec<String> = (0..10_000)
        .map(|i| format!(r#""in{i}": {{"type": "integer", "default": 0}}"#))
        .collect();
    let ops: Vec<String> = (0..10_000)
        .map(|k| repeat(&format!("r{k}"), "i", 1, r#", "count": 1"#, "[]"))
        .collect();
    let doc = source(&format!("[{}]", ops.join(", "))).replacen(
        r#""inputs": {"#,
        &format!(r#""inputs": {{{}, "#, inputs.join(", ")),
        1,
    );
    let started = std::time::Instant::now();
    Document::load(&doc).expect("loads");
    assert!(started.elapsed().as_secs() < 30, "{:?}", started.elapsed());
}
