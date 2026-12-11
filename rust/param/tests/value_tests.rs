// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Value tests (`spec/value-resolution.md`, Range, step and allowed): the load checks on `range`,
//! `step`, `allowed` and `steps`, the exact step test, and where a failing value is reported: a
//! `default` at load, a flex value at `#/inputs/<id>`, a binding at the nested input.

use std::collections::BTreeMap;

use ifcx_param::definition::Failure;
use ifcx_param::document::Document;
use ifcx_param::jcs::{parse, Value};

const ZEROS: &str = "sha256-0000000000000000000000000000000000000000000000000000000000000000";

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
    let mixed = stepped(
        r#"{"q": "25", "u": "mm"}"#,
        &format!(r#", "range": [{}, {}]"#, m("1"), m("2")),
    );
    let mixed = mixed.replace(
        &format!(r#""default": {}"#, m("0")),
        &format!(r#""default": {}"#, m("1")),
    );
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

/// A bound value is tested at the nested input, under the use site, read at its binding; every
/// binding evaluates first, so a later binding's error comes before it.
#[test]
fn a_bound_value_is_tested_at_the_nested_input() {
    let leaf = definition(
        "leaf",
        &format!(
            r#""n": {{"type": "integer", "default": 1, "range": [1, 3]}},
            "w": {{"type": "length", "default": {}}}"#,
            m("1")
        ),
        BLOCK,
    );
    let root = |values: &str| {
        definition(
            "root",
            &format!(r#""w": {{"type": "length", "default": {}}}"#, m("1")),
            &format!(
                r#"[{{"op": "use", "id": "u", "ref": {{"definition": "example.org/test/leaf@1.0.0", "digest": "{ZEROS}"}}, "values": {values}}}]"#
            ),
        )
    };
    let run = |root: &str| {
        let resolve =
            |pin: &str, _: &str| (pin == "example.org/test/leaf@1.0.0").then(|| leaf.clone());
        let doc = Document::load_with(root, &resolve).expect("loads");
        let given = BTreeMap::from([("mat".to_string(), parse(r#"{"ref": "steel"}"#).unwrap())]);
        match doc.definition().evaluate(&given, &[]) {
            Ok(_) => None,
            Err(Failure::Evaluation { code, path, at, .. }) => Some((code, path, at)),
            Err(other) => panic!("{other:?}"),
        }
    };
    assert_eq!(run(&root(r#"{"n": "= 3", "mat": "= mat"}"#)), None);
    assert_eq!(
        run(&root(r#"{"n": "= 4", "mat": "= mat"}"#)),
        Some((
            "range",
            "u#/inputs/n".to_string(),
            Some("#/representations/0/ops/0/values/n".to_string())
        ))
    );
    // `n` fails its test, then the binding of `w`, which sorts after it, fails as it evaluates.
    let (code, path, _) =
        run(&root(r#"{"n": "= 4", "w": "= w / 0", "mat": "= mat"}"#)).expect("fails");
    assert_ne!(code, "range");
    assert_eq!(path, "#/representations/0/ops/0/values/w");
}
