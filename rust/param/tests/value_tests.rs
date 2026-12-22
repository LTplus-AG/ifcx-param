// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Value tests (`spec/value-resolution.md`, Range, step and allowed): the load checks on `range`,
//! `step`, `allowed` and `steps`, the exact step test, and where a failing value is reported: a
//! `default` at load, a flex value at `#/inputs/<id>`. `tests/uses.rs` tests a bound value.

use std::collections::BTreeMap;

use ifcx_param::document::Document;
use ifcx_param::jcs::{parse, Value};

/// A source definition `example.org/test/<name>@1.0.0` with the given inputs, a material input
/// `mat`, and `ops` as its `Body`.
fn definition(name: &str, inputs: &str, ops: &str) -> String {
    format!(
        r#"{{"form": "source", "kind": "definition", "id": "example.org/test/{name}",
        "version": "1.0.0", "language": "ifcx-param/1.0", "class": "IfcBuildingElementProxy",
        "inputs": {{{inputs}, "mat": {{"type": "material", "default": {{"uri": "https://example.org/steel"}}}}}},
        "representations": [{{"identifier": "Body", "ops": {ops}}}]}}"#
    )
}

const BLOCK: &str = r#"[{"op": "block", "material": "= mat", "x": "= [0 m, 1 m]", "y": "= [0 m, 1 m]", "z": "= [0 m, 1 m]"}]"#;

/// One input `w`, declared as `decl` (its default included), on a plain block.
fn one(decl: &str) -> String {
    definition("one", &format!(r#""w": {{{decl}}}"#), BLOCK)
}

fn m(q: &str) -> String {
    format!(r#"{{"q": "{q}", "u": "m"}}"#)
}

/// The load error paths of `text`, or `None` when it loads.
fn load_paths(text: &str) -> Option<Vec<String>> {
    Document::load(text).err().map(|errors| {
        errors
            .iter()
            .map(|d| d.path.clone().unwrap_or_default())
            .collect()
    })
}

/// The code and path a flex case of `text` with `given` fails with, or `None` when it evaluates.
fn flex(text: &str, given: &str) -> Option<(&'static str, String)> {
    let doc = Document::load(text).expect("loads");
    let values: BTreeMap<String, Value> = match parse(given).expect("test JSON") {
        Value::Object(m) => m.into_iter().collect(),
        _ => panic!("values are an object"),
    };
    let flex = doc.flex(&values, &[]);
    if flex.evaluation().is_some() {
        return None;
    }
    let d = &flex.diagnostics()[0];
    Some((d.code.expect("a code"), d.path.clone().expect("a path")))
}

fn fails(code: &'static str, path: &str) -> Option<(&'static str, String)> {
    Some((code, path.to_string()))
}

#[test]
fn a_bad_value_test_is_a_load_error_at_its_member() {
    let cases = [
        (
            format!(r#""type": "length", "default": {}, "range": [{}, {}]"#, m("1"), m("2"), m("0.5")),
            "#/inputs/w/range",
        ),
        (
            format!(r#""type": "length", "default": {}, "step": {}"#, m("1"), m("0")),
            "#/inputs/w/step",
        ),
        (
            format!(r#""type": "length", "default": {}, "step": {}"#, m("1"), m("-0.1")),
            "#/inputs/w/step",
        ),
        (
            r#""type": "angle", "default": {"q": "0", "u": "deg"}, "range": [{"q": "0", "u": "deg"}, {"q": "1", "u": "rad"}]"#.into(),
            "#/inputs/w",
        ),
        (
            format!(r#""type": "length", "default": {}, "allowed": [{}, {{"q": "600", "u": "mm"}}]"#, m("0.6"), m("0.6")),
            "#/inputs/w/allowed/1",
        ),
        (
            format!(
                r#""type": "length", "default": {}, "steps": [{{"range": [{}, {}], "step": {}}}, {{"range": [{}, {}], "step": {}}}]"#,
                m("0.6"), m("0.3"), m("0.7"), m("0.1"), m("0.6"), m("1.2"), m("0.1")
            ),
            "#/inputs/w/steps/1/range",
        ),
        // A default that fails its own test.
        (
            format!(r#""type": "length", "default": {}, "range": [{}, {}]"#, m("1"), m("0"), m("0.5")),
            "#/inputs/w/default",
        ),
        (
            format!(r#""type": "length", "default": {}, "step": {}"#, m("1.05"), m("0.1")),
            "#/inputs/w/default",
        ),
        (
            format!(r#""type": "length", "default": {}, "allowed": [{}]"#, m("1"), m("0.6")),
            "#/inputs/w/default",
        ),
        (
            r#""type": "integer", "default": 4, "range": [1, 9], "step": 2"#.into(),
            "#/inputs/w/default",
        ),
    ];
    for (decl, path) in cases {
        assert_eq!(
            load_paths(&one(&decl)),
            Some(vec![path.to_string()]),
            "{decl}"
        );
    }
    // Bounds are inclusive, and two segments may share a bound.
    for decl in [
        format!(
            r#""type": "length", "default": {}, "range": [{}, {}], "step": {}"#,
            m("2"),
            m("0.5"),
            m("2"),
            m("0.1")
        ),
        format!(
            r#""type": "length", "default": {}, "steps": [{{"range": [{}, {}], "step": {}}}, {{"range": [{}, {}], "step": {}}}]"#,
            m("0.6"),
            m("0.3"),
            m("0.6"),
            m("0.05"),
            m("0.6"),
            m("1.2"),
            m("0.1")
        ),
    ] {
        assert_eq!(load_paths(&one(&decl)), None, "{decl}");
    }
}

/// The step test takes the exact base + k × step, so a quotient a binary64 division leaves
/// short of an integer still finds its multiple; a value whose difference or quotient overflows
/// is off its step.
#[test]
fn the_step_test_is_exact() {
    let stepped = |step: &str, range: &str| {
        one(&format!(
            r#""type": "length", "default": {}, "step": {step}{range}"#,
            m("0")
        ))
    };
    let fifth = stepped(&m("0.2"), "");
    // 1.4 / 0.2 is 6.999999999999999 in binary64; k is 7 and 7 × 0.2 is 1.4.
    assert_eq!(flex(&fifth, &format!(r#"{{"w": {}}}"#, m("1.4"))), None);
    assert_eq!(flex(&fifth, &format!(r#"{{"w": {}}}"#, m("-1.4"))), None);
    assert_eq!(
        flex(&fifth, &format!(r#"{{"w": {}}}"#, m("1.5"))),
        fails("step", "#/inputs/w")
    );
    // A quotient midway between two integers is off the step, even for an exact multiple:
    // 407403776787755.4 / 0.1 is 4074037767877553.5 in binary64.
    let tenth = stepped(&m("0.1"), "");
    assert_eq!(
        flex(&tenth, &format!(r#"{{"w": {}}}"#, m("407403776787755.4"))),
        fails("step", "#/inputs/w")
    );
    // A step in mm with a base in m: 1 m + 3 × 25 mm.
    let mixed = one(&format!(
        r#""type": "length", "default": {}, "range": [{}, {}], "step": {{"q": "25", "u": "mm"}}"#,
        m("1"),
        m("1"),
        m("2")
    ));
    assert_eq!(flex(&mixed, &format!(r#"{{"w": {}}}"#, m("1.075"))), None);
    assert_eq!(
        flex(&mixed, &format!(r#"{{"w": {}}}"#, m("1.07"))),
        fails("step", "#/inputs/w")
    );
    // In deg the sum is taken in degrees.
    let angle = one(
        r#""type": "angle", "default": {"q": "0", "u": "deg"}, "step": {"q": "15", "u": "deg"}"#,
    );
    assert_eq!(flex(&angle, r#"{"w": {"q": "45", "u": "deg"}}"#), None);
    assert_eq!(
        flex(&angle, r#"{"w": {"q": "50", "u": "deg"}}"#),
        fails("step", "#/inputs/w")
    );
    // Integers compare integers, from the range's lower bound.
    let count = one(r#""type": "integer", "default": 1, "range": [1, 9], "step": 2"#);
    assert_eq!(flex(&count, r#"{"w": 5}"#), None);
    assert_eq!(flex(&count, r#"{"w": 4}"#), fails("step", "#/inputs/w"));
    assert_eq!(flex(&count, r#"{"w": 11}"#), fails("range", "#/inputs/w"));
    // An overflowing difference or quotient.
    let big = format!("1{}", "0".repeat(308));
    let tiny = format!("0.{}1", "0".repeat(99));
    let far = stepped(
        &m(&big),
        &format!(r#", "range": [{}, {}]"#, m(&format!("-{big}")), m(&big)),
    );
    assert_eq!(
        flex(&far, &format!(r#"{{"w": {}}}"#, m(&big))),
        fails("step", "#/inputs/w")
    );
    let fine = stepped(
        &m(&tiny),
        &format!(r#", "range": [{}, {}]"#, m("0"), m(&big)),
    );
    assert_eq!(
        flex(&fine, &format!(r#"{{"w": {}}}"#, m(&big))),
        fails("step", "#/inputs/w")
    );
}

#[test]
fn allowed_and_steps_test_flex_values() {
    let allowed = one(&format!(
        r#""type": "length", "default": {}, "allowed": [{}, {}]"#,
        m("0.6"),
        m("0.6"),
        m("0.9")
    ));
    assert_eq!(flex(&allowed, r#"{"w": {"q": "900", "u": "mm"}}"#), None);
    assert_eq!(
        flex(&allowed, &format!(r#"{{"w": {}}}"#, m("0.7"))),
        fails("allowed", "#/inputs/w")
    );
    // The spec sketch's segments: 550 mm and 700 mm are allowed, 650 mm is not.
    let steps = one(
        r#""type": "length", "default": {"q": "600", "u": "mm"}, "steps": [
            {"range": [{"q": "300", "u": "mm"}, {"q": "600", "u": "mm"}], "step": {"q": "50", "u": "mm"}},
            {"range": [{"q": "600", "u": "mm"}, {"q": "1200", "u": "mm"}], "step": {"q": "100", "u": "mm"}}]"#,
    );
    let mm = |q: &str| format!(r#"{{"w": {{"q": "{q}", "u": "mm"}}}}"#);
    assert_eq!(flex(&steps, &mm("550")), None);
    assert_eq!(flex(&steps, &mm("700")), None);
    assert_eq!(flex(&steps, &mm("650")), fails("step", "#/inputs/w"));
    assert_eq!(flex(&steps, &mm("1300")), fails("range", "#/inputs/w"));
    // 100 mm ends the first segment off its step and starts the second; 250 mm is in none.
    let seg = |lo: &str, hi: &str, step: &str| {
        let q = |q: &str| format!(r#"{{"q": "{q}", "u": "mm"}}"#);
        let (lo, hi, step) = (q(lo), q(hi), q(step));
        format!(r#"{{"range": [{lo}, {hi}], "step": {step}}}"#)
    };
    let steps = one(&format!(
        r#""type": "length", "default": {{"q": "0", "u": "mm"}}, "steps": [{}, {}, {}]"#,
        seg("0", "100", "30"),
        seg("100", "200", "50"),
        seg("300", "400", "100")
    ));
    for q in ["0", "90", "100", "150", "200", "300", "400"] {
        assert_eq!(flex(&steps, &mm(q)), None, "{q}");
    }
    for q in ["95", "160", "350"] {
        assert_eq!(flex(&steps, &mm(q)), fails("step", "#/inputs/w"), "{q}");
    }
    for q in ["-1", "250", "401"] {
        assert_eq!(flex(&steps, &mm(q)), fails("range", "#/inputs/w"), "{q}");
    }
}

/// Flex values are tested in input id order, and a value outside its range and off its step is
/// `range`.
#[test]
fn flex_values_are_tested_in_input_id_order() {
    let text = definition(
        "two",
        &format!(
            r#""a": {{"type": "length", "default": {}, "range": [{}, {}], "step": {}}},
            "b": {{"type": "length", "default": {}, "step": {}}}"#,
            m("0.5"),
            m("0"),
            m("1"),
            m("0.1"),
            m("0"),
            m("0.1")
        ),
        BLOCK,
    );
    let both = format!(r#"{{"b": {}, "a": {}}}"#, m("0.05"), m("1.05"));
    assert_eq!(flex(&text, &both), fails("range", "#/inputs/a"));
    assert_eq!(
        flex(&text, &format!(r#"{{"b": {}}}"#, m("0.05"))),
        fails("step", "#/inputs/b")
    );
}

/// A reversed range and a zero step are both reported, at the input and in a segment: a source
/// document is checked before its schema, which would reject the step.
#[test]
fn a_bad_range_and_step_are_both_reported() {
    let both = format!(
        r#""type": "length", "default": {}, "range": [{}, {}], "step": {}"#,
        m("1"),
        m("3"),
        m("1"),
        m("0")
    );
    assert_eq!(
        load_paths(&one(&both)),
        Some(vec![
            "#/inputs/w/range".to_string(),
            "#/inputs/w/step".to_string()
        ])
    );
    let segment = format!(
        r#""type": "length", "default": {}, "steps": [{{"range": [{}, {}], "step": {}}}]"#,
        m("1"),
        m("3"),
        m("1"),
        m("0")
    );
    assert_eq!(
        load_paths(&one(&segment)),
        Some(vec![
            "#/inputs/w/steps/0/range".to_string(),
            "#/inputs/w/steps/0/step".to_string()
        ])
    );
}

/// Each load error of `text` as `<path>: <message>`.
fn load_messages(text: &str) -> Vec<String> {
    match Document::load(text) {
        Err(errors) => errors
            .iter()
            .map(|d| format!("{}: {}", d.path.as_deref().unwrap_or(""), d.message))
            .collect(),
        Ok(_) => Vec::new(),
    }
}

/// `allowed` finds a value given twice in another unit or as `-0`, reports every bad item, and
/// loads a long list.
#[test]
fn allowed_finds_a_value_twice_in_any_unit() {
    for twice in [
        format!(r#"[{}, {{"q": "600", "u": "mm"}}]"#, m("0.6")),
        format!(r#"[{}, {{"q": "-0", "u": "mm"}}]"#, m("0")),
    ] {
        let decl = format!(
            r#""type": "length", "default": {}, "allowed": {twice}"#,
            m("0")
        );
        let messages = load_messages(&one(&decl));
        assert!(
            matches!(&messages[..], [only] if only.starts_with("#/inputs/w/allowed/1: ") && only.contains("twice")),
            "{messages:?}"
        );
    }
    let bad = format!(
        r#""type": "length", "default": {}, "allowed": [{}, {{"q": "1", "u": "s"}}, {}, {{"q": "1", "u": "kg"}}]"#,
        m("0"),
        m("0"),
        m("0")
    );
    assert_eq!(
        load_paths(&one(&bad)),
        Some(
            [
                "#/inputs/w/allowed/1",
                "#/inputs/w/allowed/2",
                "#/inputs/w/allowed/3"
            ]
            .map(String::from)
            .to_vec()
        )
    );
    let many: Vec<String> = (0..50_000).map(|i| m(&i.to_string())).collect();
    let decl = format!(
        r#""type": "length", "default": {}, "allowed": [{}]"#,
        m("0"),
        many.join(", ")
    );
    assert_eq!(load_paths(&one(&decl)), None);
}

/// Every bad segment of `steps` is reported, and one that starts before the loaded segment
/// before it ends; a segment after one that failed is not compared with it.
#[test]
fn every_bad_segment_is_reported() {
    let seg = |a: &str, b: &str, s: &str| {
        format!(r#"{{"range": [{}, {}], "step": {}}}"#, m(a), m(b), m(s))
    };
    let decl = format!(
        r#""type": "length", "default": {}, "steps": [{}, {}, {}, {}, {}]"#,
        m("0"),
        seg("0", "1", "0.1"),
        seg("3", "2", "0.1"),
        seg("0.5", "3", "0"),
        seg("2", "4", "0.5"),
        seg("3.5", "5", "0.5")
    );
    assert_eq!(
        load_paths(&one(&decl)),
        Some(
            [
                "#/inputs/w/steps/1/range",
                "#/inputs/w/steps/2/step",
                "#/inputs/w/steps/4/range"
            ]
            .map(String::from)
            .to_vec()
        )
    );
}

/// A stored `-0` is `+0` in the `sourceHash` preimage's values (`spec/types-numerics.md`, T3;
/// CodeRabbit on #58).
#[test]
fn a_stored_negative_zero_reads_as_zero() {
    let doc = Document::load(&one(
        r#""type": "length", "default": {"q": "0.5", "u": "m"}"#,
    ))
    .expect("loads");
    let values = BTreeMap::from([("w".to_string(), Value::Number(-0.0))]);
    let flex = doc.flex(&values, &[]);
    let eval = flex.evaluation().expect("evaluates");
    let Some(Value::Object(preimage)) = Some(eval.source_preimage()) else {
        panic!("an object")
    };
    let Some(Value::Object(stored)) = preimage.get("values") else {
        panic!("values")
    };
    match stored.get("w") {
        Some(Value::Number(w)) => assert_eq!(w.to_bits(), 0.0f64.to_bits()),
        other => panic!("w is {other:?}"),
    }
}
