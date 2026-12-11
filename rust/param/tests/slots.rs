// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Slot inputs and `use` by slot at load: the slot type, the load checks of a slot `default`
//! against the candidate it names (`spec/value-resolution.md`, Slots and nested values), the
//! bindings of a `use` naming a slot, and what a slot use counts at load (`spec/limits.md`).

use std::cell::Cell;
use std::collections::BTreeMap;

use ifcx_param::definition::Failure;
use ifcx_param::document::Document;

mod common;
use common::{load, load_counting, on_a_small_stack};

const ZEROS: &str = "sha256-0000000000000000000000000000000000000000000000000000000000000000";

/// A candidate `example.org/test/<name>@1.0.0` of class `class`, with a length input `w`, an
/// enum input `side`, a port `p`, and a block as its `Body`.
fn candidate(name: &str, class: &str) -> String {
    format!(
        r#"{{"form": "source", "kind": "definition", "id": "example.org/test/{name}",
        "version": "1.0.0", "language": "ifcx-param/1.0", "class": "{class}",
        "enums": {{"Side": ["left", "right"]}},
        "inputs": {{"w": {{"type": "length", "default": {{"q": "1", "u": "m"}}}},
            "side": {{"type": {{"enum": "Side"}}, "default": {{"enum": "Side", "member": "left"}}}}}},
        "interface": {{"ports": {{"p": {{"frame": {{}}}}}}}},
        "representations": [{{"identifier": "Body", "ops": [{{"op": "block",
            "x": "= [0 m, w]", "y": "= [0 m, 1 m]", "z": "= [0 m, 1 m]"}}]}}]}}"#
    )
}

/// A slot value naming `example.org/test/<name>@1.0.0`, with `values` when given.
fn slot_value(name: &str, values: &str) -> String {
    let values = if values.is_empty() {
        String::new()
    } else {
        format!(r#", "values": {values}"#)
    };
    format!(r#"{{"definition": "example.org/test/{name}@1.0.0", "digest": "{ZEROS}"{values}}}"#)
}

/// A definition `example.org/test/<name>@1.0.0` with a length input `w`, a slot input `s` of
/// type `slot` and default `default` (none when empty), and `ops` as its `Body`.
fn holder(name: &str, slot: &str, default: &str, ops: &str) -> String {
    let default = if default.is_empty() {
        r#""optional": true"#.to_string()
    } else {
        format!(r#""default": {default}"#)
    };
    format!(
        r#"{{"form": "source", "kind": "definition", "id": "example.org/test/{name}",
        "version": "1.0.0", "language": "ifcx-param/1.0", "class": "IfcWall",
        "inputs": {{"w": {{"type": "length", "default": {{"q": "2", "u": "m"}}}},
            "s": {{"type": {slot}, {default}}}}},
        "representations": [{{"identifier": "Body", "ops": {ops}}}]}}"#
    )
}

/// A slot of class `IfcDoor` that requires a length input `w` and the port `p`.
const DOOR: &str =
    r#"{"slot": {"class": "IfcDoor", "requires": {"inputs": {"w": "length"}, "ports": ["p"]}}}"#;

fn errors(root: &str, bundle: &[(&str, String)]) -> Vec<String> {
    load(root, bundle).err().unwrap_or_default()
}

fn door() -> (&'static str, String) {
    ("door", candidate("door", "IfcDoor"))
}

#[test]
fn a_slot_input_and_a_use_by_slot_load() {
    let ops = r#"[{"op": "use", "id": "u", "slot": "s", "values": {"w": "= w / 2"}}]"#;
    let root = holder(
        "root",
        DOOR,
        &slot_value("door", r#"{"side": {"enum": "Side", "member": "right"}}"#),
        ops,
    );
    load(&root, &[door()]).expect("loads");
    // An optional slot with no default, used or not.
    load(&holder("root", DOOR, "", ops), &[]).expect("loads");
    load(&holder("root", DOOR, "", "[]"), &[]).expect("loads");
}

#[test]
fn a_slot_type_requires_value_types() {
    let slot = r#"{"slot": {"class": "IfcDoor", "requires": {"inputs": {"x": {"slot": {"class": "IfcDoor", "requires": {}}}}}}}"#;
    assert_eq!(
        errors(&holder("root", slot, "", "[]"), &[]),
        ["load #/inputs/s/type/slot/requires/inputs/x"]
    );
}

/// A type of release 1.2 in `requires.inputs` is a construct later than the document's
/// language. A use of a slot input that failed to load reports nothing more.
#[test]
fn a_later_required_type_is_reported_once() {
    let slot = r#"{"slot": {"class": "IfcDoor", "requires": {"inputs": {"x": "path"}}}}"#;
    let ops = r#"[{"op": "use", "id": "u", "slot": "s"}]"#;
    assert_eq!(
        errors(&holder("root", slot, "", ops), &[]),
        ["load #/inputs/s/type/slot/requires/inputs/x"]
    );
}

#[test]
fn a_slot_default_is_a_slot_value() {
    let root = holder("root", DOOR, r#"{"q": "1", "u": "m"}"#, "[]");
    assert_eq!(errors(&root, &[]), ["load #/inputs/s/default"]);
}

/// The carrier checks of a slot default are load checks of the definition that declares it,
/// read from the candidate document without loading it.
#[test]
fn a_slot_default_is_checked_against_its_candidate() {
    let with = |default: &str, ops: &str, bundle: &[(&str, String)]| {
        errors(&holder("root", DOOR, default, ops), bundle)
    };
    let at = "#/inputs/s/default";
    assert_eq!(
        with(&slot_value("door", ""), "[]", &[door()]),
        Vec::<String>::new()
    );
    let window = ("window", candidate("window", "IfcWindow"));
    assert_eq!(
        with(&slot_value("window", ""), "[]", &[window]),
        [format!("slotClass {at}")]
    );
    // A slot that requires an input the candidate lacks, or has with another type.
    for requires in [
        r#"{"inputs": {"h": "length"}}"#,
        r#"{"inputs": {"w": "angle"}}"#,
        r#"{"ports": ["q"]}"#,
    ] {
        let slot = format!(r#"{{"slot": {{"class": "IfcDoor", "requires": {requires}}}}}"#);
        let root = holder("root", &slot, &slot_value("door", ""), "[]");
        assert_eq!(
            errors(&root, &[door()]),
            [format!("slotRequires {at}")],
            "{requires}"
        );
    }
    // Each member of `values`, in input id order.
    let values =
        r#"{"zz": 1, "w": {"q": "1", "u": "s"}, "side": {"enum": "Side", "member": "up"}}"#;
    assert_eq!(
        with(&slot_value("door", values), "[]", &[door()]),
        [
            format!("enumMember {at}/values/side"),
            format!("valueType {at}/values/w"),
            format!("undeclaredKey {at}/values/zz"),
        ]
    );
    // A literal of an enum other than the input's is of another type.
    assert_eq!(
        with(
            &slot_value("door", r#"{"side": {"enum": "Nope", "member": "up"}}"#),
            "[]",
            &[door()]
        ),
        [format!("valueType {at}/values/side")]
    );
    // A member a use naming the slot binds, in any branch.
    let ops =
        r#"[{"op": "use", "id": "u", "slot": "s", "when": "= false", "values": {"w": "= w"}}]"#;
    assert_eq!(
        with(
            &slot_value("door", r#"{"w": {"q": "1", "u": "m"}}"#),
            ops,
            &[door()]
        ),
        [format!("slotBound {at}/values/w")]
    );
}

/// A slot default whose candidate does not resolve, or resolves to another definition, is not
/// checked at load: evaluation resolves it again.
#[test]
fn an_unresolved_candidate_waits_for_evaluation() {
    let root = holder("root", DOOR, &slot_value("door", r#"{"zz": 1}"#), "[]");
    load(&root, &[]).expect("loads");
    load(&root, &[("door", candidate("other", "IfcDoor"))]).expect("loads");
}

/// A candidate is read, not loaded, so a cycle through slot defaults does not recurse at load,
/// and each candidate resolves once per root load.
#[test]
fn a_cycle_through_slot_defaults_does_not_recurse_at_load() {
    let slot = r#"{"slot": {"class": "IfcWall", "requires": {}}}"#;
    let ops = r#"[{"op": "use", "id": "u", "slot": "s"}]"#;
    let a = holder("a", slot, &slot_value("b", ""), ops);
    let b = ("b", holder("b", slot, &slot_value("a", ""), ops));
    let calls = Cell::new(0);
    load_counting(&a, &[b, ("a", a.clone())], &calls).expect("loads");
    assert_eq!(calls.get(), 1);
}

#[test]
fn a_use_by_slot_names_a_slot_input_and_binds_its_required_inputs() {
    let at = "#/representations/0/ops/0";
    let with = |op: &str| errors(&holder("root", DOOR, "", &format!("[{op}]")), &[]);
    assert_eq!(
        with(r#"{"op": "use", "id": "u", "slot": "w"}"#),
        [format!("load {at}/slot")]
    );
    assert_eq!(
        with(r#"{"op": "use", "id": "u", "slot": "s", "values": {"side": "= 1"}}"#),
        [format!("load {at}/values/side")]
    );
    assert_eq!(
        with(r#"{"op": "use", "id": "u", "slot": "s", "values": {"w": "= 1"}}"#),
        [format!("load {at}/values/w")]
    );
    // A shared use waits, by slot as by ref.
    assert_eq!(
        with(r#"{"op": "use", "id": "u", "slot": "s", "shared": true}"#),
        [format!("unsupported {at}/shared")]
    );
}

/// At load a slot use counts Uses 0 and no candidate's Cost (`spec/limits.md`): a thousand of
/// them pass neither `limitUseCount` nor `limitCost`, however costly the default candidate.
#[test]
fn a_slot_use_counts_no_candidate_at_load() {
    let costly = format!(
        r#"{{"form": "source", "kind": "definition", "id": "example.org/test/costly",
        "version": "1.0.0", "language": "ifcx-param/1.0", "class": "IfcDoor",
        "inputs": {{"w": {{"type": "length", "default": {{"q": "1", "u": "m"}}}}}},
        "interface": {{"ports": {{"p": {{"frame": {{}}}}}}}},
        "representations": [{{"identifier": "Body", "ops": [{}]}}]}}"#,
        repeat(
            10_000,
            r#"{"op": "block", "x": "= [0 m, w]", "y": "= [0 m, 1 m]", "z": "= [0 m, 1 m]"}"#
        )
    );
    let ops = format!(
        "[{}]",
        repeat(1000, r#"{"op": "use", "id": "u", "slot": "s"}"#)
    );
    let root = holder("root", DOOR, &slot_value("costly", ""), &ops);
    load(&root, &[("costly", costly)]).expect("loads");
}

/// A slot input's value and its `sourceHash` form wait for the evaluation of slots, so a
/// definition with a slot input does not evaluate yet, used by `ref` or at the root, and
/// whether or not a use of the slot runs.
#[test]
fn a_definition_with_a_slot_input_does_not_evaluate_yet() {
    let unsupported_at = |doc: &Document| match doc.definition().evaluate(&BTreeMap::new(), &[]) {
        Err(Failure::Unsupported { path, .. }) => path,
        other => panic!("{other:?}"),
    };
    for ops in ["[]", r#"[{"op": "use", "id": "u", "slot": "s"}]"#] {
        let root = holder("root", DOOR, &slot_value("door", ""), ops);
        let doc = load(&root, &[door()]).expect("loads");
        assert_eq!(unsupported_at(&doc), "#/inputs/s");
    }
    let nested = (
        "inner",
        holder("inner", DOOR, &slot_value("door", ""), "[]"),
    );
    let root = format!(
        r#"{{"form": "source", "kind": "definition", "id": "example.org/test/root",
        "version": "1.0.0", "language": "ifcx-param/1.0", "class": "IfcWall",
        "representations": [{{"identifier": "Body", "ops": [{{"op": "use", "id": "u",
            "ref": {{"definition": "example.org/test/inner@1.0.0", "digest": "{ZEROS}"}}}}]}}]}}"#
    );
    let doc = load(&root, &[nested, door()]).expect("loads");
    assert_eq!(unsupported_at(&doc), "#/representations/0/ops/0");
}

/// A keyed repeat of `max` iterations, keyed by index, over `body`.
fn repeat(max: u32, body: &str) -> String {
    format!(
        r#"{{"op": "repeat", "id": "r", "index": "i", "count": {max}, "max": {max}, "key": "= format(i, \"0\")", "keyKind": "ordinal", "body": {body}}}"#
    )
}

/// A slot default's `values` member nested to near `limitJsonDepth` is held, checked against
/// its candidate and dropped on a 1 MB stack.
#[test]
fn a_deep_slot_default_value_loads_on_a_small_stack() {
    let mut deep = "1".to_string();
    for _ in 0..590 {
        deep = format!("[{deep}]");
    }
    let root = holder(
        "root",
        DOOR,
        &slot_value("door", &format!(r#"{{"w": {deep}}}"#)),
        "[]",
    );
    on_a_small_stack(|| {
        assert_eq!(
            errors(&root, &[door()]),
            ["valueType #/inputs/s/default/values/w"]
        );
    });
}

/// An inline table's `input` column of a slot input waits, as one of a material input does.
#[test]
fn a_slot_input_column_is_unsupported() {
    let table = format!(
        r#""tables": {{"t": {{"columns": {{"s": {{"role": "input"}}}}, "rows": {{"A": {{"s": {}}}}}}}}}, "representations""#,
        slot_value("door", "")
    );
    let root = holder("root", DOOR, "", "[]").replacen(r#""representations""#, &table, 1);
    assert_eq!(
        errors(&root, &[door()]),
        ["unsupported #/tables/t/columns/s"]
    );
}
