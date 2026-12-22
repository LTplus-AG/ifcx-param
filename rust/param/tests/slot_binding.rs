// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A `use` by `ref` that binds a nested slot input (ruled 2026-12-11,
//! `spec/value-resolution.md`, Slots and nested values): the binding is a bare reference to a
//! parent slot input and passes that slot's value in effect, whole.

mod common;

use common::{evaluate, get, items, load, pair, slot_value, text, ZEROS};
use ifcx_param::definition::{Evaluation, Failure, ValidationError};

const ACCESSORY: &str = r#"{"slot": {"class": "IfcDiscreteAccessory",
    "requires": {"inputs": {"projection": "length"}}}}"#;

/// `example.org/test/handle@1.0.0`: a length `projection`, 65 mm by default, in 40 to 100 mm on
/// a 5 mm step, and a block whose `y` extent is `projection`.
fn handle() -> String {
    r#"{"form": "source", "kind": "definition", "id": "example.org/test/handle",
    "version": "1.0.0", "language": "ifcx-param/1.0", "class": "IfcDiscreteAccessory",
    "inputs": {"projection": {"type": "length", "default": {"q": "65", "u": "mm"},
        "range": [{"q": "40", "u": "mm"}, {"q": "100", "u": "mm"}], "step": {"q": "5", "u": "mm"}}},
    "representations": [{"identifier": "Body", "ops": [{"id": "lever", "op": "block",
        "x": "= [0 m, 120 mm]", "y": "= [0 m, projection]", "z": "= [0 m, 20 mm]"}]}]}"#
        .to_string()
}

/// A slot input's `default` member, or `optional` when `default` is empty.
fn default_member(default: &str) -> String {
    match default {
        "" => r#""optional": true"#.to_string(),
        d => format!(r#""default": {d}"#),
    }
}

/// `example.org/test/relay@1.0.0`: a slot `inner` of type `inner_type` with `default`
/// (optional when empty), expanded as `k`.
fn relay(inner_type: &str, default: &str) -> String {
    let default = default_member(default);
    format!(
        r#"{{"form": "source", "kind": "definition", "id": "example.org/test/relay",
        "version": "1.0.0", "language": "ifcx-param/1.0", "class": "IfcDoor",
        "inputs": {{"inner": {{"type": {inner_type}, {default}}}}},
        "representations": [{{"identifier": "Body", "ops": [{{"id": "k", "op": "use", "slot": "inner"}}]}}]}}"#
    )
}

/// `example.org/test/root@1.0.0`: a slot `frame`, with `default` (optional when empty), and a
/// length `w`; the use `r` of `relay` binds `inner` to `binding`.
fn root(default: &str, binding: &str) -> String {
    let default = default_member(default);
    format!(
        r#"{{"form": "source", "kind": "definition", "id": "example.org/test/root",
        "version": "1.0.0", "language": "ifcx-param/1.0", "class": "IfcDoor",
        "inputs": {{"frame": {{"type": {ACCESSORY}, {default}}},
            "w": {{"type": "length", "default": {{"q": "1", "u": "m"}}}}}},
        "representations": [{{"identifier": "Body", "ops": [{{"id": "r", "op": "use",
            "ref": {{"definition": "example.org/test/relay@1.0.0", "digest": "{ZEROS}"}},
            "values": {{"inner": "{binding}"}}}}]}}]}}"#
    )
}

/// `handle`, and `relay` with `inner` defaulting to `handle` at 50 mm, which a binding
/// overrides.
fn bundle() -> Vec<(&'static str, String)> {
    let default = slot_value("handle", r#"{"projection": {"q": "50", "u": "mm"}}"#);
    vec![("handle", handle()), ("relay", relay(ACCESSORY, &default))]
}

/// Each `Body` record's `path` and the upper end of its block's `y` extent, to 1 nm.
fn body(eval: &Evaluation) -> Vec<(String, f64)> {
    let records = eval.records();
    items(get(&records, "representations").and_then(|r| get(r, "Body")))
        .iter()
        .map(|r| {
            let y = pair(get(r, "block").and_then(|b| get(b, "y")));
            let path = text(get(r, "path").expect("a path")).to_string();
            (path, (y[1] * 1e9).round() / 1e9)
        })
        .collect()
}

fn evaluation(code: &'static str, path: &str, at: Option<&str>) -> Failure {
    Failure::Evaluation {
        code,
        path: path.into(),
        at: at.map(str::to_string),
        source: None,
    }
}

/// A binding of a nested slot input is a bare reference to a parent slot input; anything else
/// there is a load error at the binding.
#[test]
fn a_nested_slot_binding_is_a_bare_slot_reference() {
    assert!(load(&root("", "= frame"), &bundle()).is_ok());
    for binding in ["= w", "= if(true, frame, frame)"] {
        assert_eq!(
            load(&root("", binding), &bundle()).err(),
            Some(vec![
                "load #/representations/0/ops/0/values/inner".to_string()
            ]),
            "{binding}"
        );
    }
}

/// The parent's slot value passes whole, over the nested `default`; the candidate expands under
/// both sites.
#[test]
fn a_bound_slot_passes_the_parents_slot_value() {
    let given = format!(
        r#"{{"frame": {}}}"#,
        slot_value("handle", r#"{"projection": 0.075}"#)
    );
    let eval = evaluate(&root("", "= frame"), &bundle(), &given).expect("evaluates");
    assert_eq!(
        body(&eval),
        [("r/k#/representations/0/ops/0".to_string(), 0.075)]
    );
    // The parent's `default`, when the instance gives none.
    let default = slot_value("handle", r#"{"projection": {"q": "80", "u": "mm"}}"#);
    let eval = evaluate(&root(&default, "= frame"), &bundle(), "{}").expect("evaluates");
    assert_eq!(
        body(&eval),
        [("r/k#/representations/0/ops/0".to_string(), 0.08)]
    );
}

/// A member of a passed slot value is tested where the nested use expands, reported as the
/// parent's: on its slot key with the pointer, or `at` the parent's `default` member.
#[test]
fn a_passed_member_is_tested_as_the_parents() {
    let given = format!(
        r#"{{"frame": {}}}"#,
        slot_value("handle", r#"{"projection": 0.072}"#)
    );
    assert_eq!(
        evaluate(&root("", "= frame"), &bundle(), &given).err(),
        Some(Failure::SlotMember {
            code: "step",
            path: "r/k#/inputs/projection".into(),
            key: "frame".into(),
            pointer: "/values/projection".into(),
        })
    );
    let default = slot_value("handle", r#"{"projection": {"q": "120", "u": "mm"}}"#);
    assert_eq!(
        evaluate(&root(&default, "= frame"), &bundle(), "{}").err(),
        Some(evaluation(
            "range",
            "r/k#/inputs/projection",
            Some("#/inputs/frame/default/values/projection")
        ))
    );
}

/// A parent slot left unset makes the binding `unsetInput` when the use expands; the nested
/// `default` does not stand in.
#[test]
fn an_unset_parent_slot_is_unset_input_at_the_binding() {
    match evaluate(&root("", "= frame"), &bundle(), "{}").err() {
        Some(Failure::Evaluation {
            code: "unsetInput",
            path,
            at: None,
            ..
        }) => assert_eq!(path, "#/representations/0/ops/0/values/inner"),
        other => panic!("{other:?}"),
    }
}

/// The passed value is checked against the nested slot's type, on the instance's key that
/// holds it.
#[test]
fn a_passed_value_is_checked_against_the_nested_slot() {
    let wall = r#"{"slot": {"class": "IfcWall", "requires": {}}}"#;
    let bundle = [("handle", handle()), ("relay", relay(wall, ""))];
    let given = format!(r#"{{"frame": {}}}"#, slot_value("handle", ""));
    assert_eq!(
        evaluate(&root("", "= frame"), &bundle, &given).err(),
        Some(Failure::Validation(vec![ValidationError {
            code: "slotClass",
            input: "frame".into(),
            pointer: None,
        }]))
    );
}

/// A given value that fails the parent's slot and the nested one alike gets one diagnostic on
/// its key: the key gets at most one of `slotClass` and `slotRequires`.
#[test]
fn a_passed_value_failing_both_slots_is_reported_once() {
    let wall = r#"{"form": "source", "kind": "definition", "id": "example.org/test/wall",
        "version": "1.0.0", "language": "ifcx-param/1.0", "class": "IfcWall",
        "representations": [{"identifier": "Body", "ops": []}]}"#;
    let bundle = [
        ("handle", handle()),
        ("relay", relay(ACCESSORY, "")),
        ("wall", wall.to_string()),
    ];
    let given = format!(r#"{{"frame": {}}}"#, slot_value("wall", ""));
    assert_eq!(
        evaluate(&root("", "= frame"), &bundle, &given).err(),
        Some(Failure::Validation(vec![ValidationError {
            code: "slotClass",
            input: "frame".into(),
            pointer: None,
        }]))
    );
}

/// Of the diagnostics two slots give one key, the first in table order stands, whichever slot
/// step 4 reaches first: the nested slot's `slotClass` over the parent's `slotRequires`.
#[test]
fn a_passed_value_takes_the_first_diagnostic_in_table_order() {
    let bare = r#"{"form": "source", "kind": "definition", "id": "example.org/test/bare",
        "version": "1.0.0", "language": "ifcx-param/1.0", "class": "IfcDiscreteAccessory",
        "representations": [{"identifier": "Body", "ops": []}]}"#;
    let wall = r#"{"slot": {"class": "IfcWall", "requires": {}}}"#;
    let bundle = [
        ("handle", handle()),
        ("relay", relay(wall, "")),
        ("bare", bare.to_string()),
    ];
    let given = format!(r#"{{"frame": {}}}"#, slot_value("bare", ""));
    assert_eq!(
        evaluate(&root("", "= frame"), &bundle, &given).err(),
        Some(Failure::Validation(vec![ValidationError {
            code: "slotClass",
            input: "frame".into(),
            pointer: None,
        }]))
    );
}

/// Passed on twice, through `relay2`'s own slot `mid` to `relay`, a member of the root's
/// `default` is still reported `at` the root's member, and a given value on the root's key.
#[test]
fn a_slot_passed_twice_reports_at_the_root() {
    let relay2 = format!(
        r#"{{"form": "source", "kind": "definition", "id": "example.org/test/relay2",
        "version": "1.0.0", "language": "ifcx-param/1.0", "class": "IfcDoor",
        "inputs": {{"mid": {{"type": {ACCESSORY}, "optional": true}}}},
        "representations": [{{"identifier": "Body", "ops": [{{"id": "m", "op": "use",
            "ref": {{"definition": "example.org/test/relay@1.0.0", "digest": "{ZEROS}"}},
            "values": {{"inner": "= mid"}}}}]}}]}}"#
    );
    let mut bundle = bundle();
    bundle.push(("relay2", relay2));
    let root = root("", "= frame")
        .replace(
            "example.org/test/relay@1.0.0",
            "example.org/test/relay2@1.0.0",
        )
        .replace(r#""inner": "= frame""#, r#""mid": "= frame""#);
    let default = slot_value("handle", r#"{"projection": {"q": "120", "u": "mm"}}"#);
    let with_default = root.replace(r#""optional": true"#, &format!(r#""default": {default}"#));
    assert_eq!(
        evaluate(&with_default, &bundle, "{}").err(),
        Some(evaluation(
            "range",
            "r/m/k#/inputs/projection",
            Some("#/inputs/frame/default/values/projection")
        ))
    );
    let given = format!(
        r#"{{"frame": {}}}"#,
        slot_value("handle", r#"{"projection": 0.072}"#)
    );
    assert_eq!(
        evaluate(&root, &bundle, &given).err(),
        Some(Failure::SlotMember {
            code: "step",
            path: "r/m/k#/inputs/projection".into(),
            key: "frame".into(),
            pointer: "/values/projection".into(),
        })
    );
    let ok = format!(
        r#"{{"frame": {}}}"#,
        slot_value("handle", r#"{"projection": 0.085}"#)
    );
    let eval = evaluate(&root, &bundle, &ok).expect("evaluates");
    assert_eq!(
        body(&eval),
        [("r/m/k#/representations/0/ops/0".to_string(), 0.085)]
    );
}
