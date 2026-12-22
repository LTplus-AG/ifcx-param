// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Slot inputs and `use` by slot at load: the slot type, the load checks of a slot `default`
//! against the candidate it names (`spec/value-resolution.md`, Slots and nested values), the
//! bindings of a `use` naming a slot, and what a slot use counts at load (`spec/limits.md`).

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

use ifcx_param::definition::{Evaluation, Failure, Resolve, ValidationError};
use ifcx_param::jcs::{canonical_string, parse, Value};

mod common;
use common::{
    evaluate, load, load_counting, object, on_a_small_stack, resolver, slot_value, ZEROS,
};

/// A candidate `example.org/test/<name>@1.0.0` of class `class`, with a length input `w`, an
/// enum input `side`, a port `p`, and a block as its `Body`.
fn candidate(name: &str, class: &str) -> String {
    format!(
        r#"{{"form": "source", "kind": "definition", "id": "example.org/test/{name}",
        "version": "1.0.0", "language": "ifcx-param/1.0", "class": "{class}",
        "enums": {{"Side": ["left", "right"]}},
        "inputs": {{"w": {{"type": "length", "default": {{"q": "1", "u": "m"}}}},
            "side": {{"type": {{"enum": "Side"}}, "default": {{"enum": "Side", "member": "left"}}}}}},
        "interface": {{"ports": {{"p": {{"frame": {{}}, "domain": "CABLE", "flow": "SINK", "phases": "= 1"}}}}}},
        "representations": [{{"identifier": "Body", "ops": [{{"op": "block",
            "x": "= [0 m, w]", "y": "= [0 m, 1 m]", "z": "= [0 m, 1 m]"}}]}}]}}"#
    )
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

/// Every member of an enum of the parent that a use of the slot passes, in any branch, is a member of
/// the candidate's: at load for a slot default, and at the key for a value given (Annex C item 150).
#[test]
fn a_candidate_takes_each_enum_member_a_use_passes() {
    let slot =
        r#"{"slot": {"class": "IfcDoor", "requires": {"inputs": {"side": {"enum": "Side"}}}}}"#;
    let root = |members: &str, default: &str, binding: &str| {
        let ops = format!(
            r#"[{{"op": "use", "id": "u", "slot": "s", "when": "= w > 5 m", "values": {{"side": "{binding}"}}}}]"#
        );
        holder("root", slot, default, &ops).replacen(
            r#""inputs""#,
            &format!(r#""enums": {{"Way": {members}}}, "inputs""#),
            1,
        )
    };
    let (narrow, wide) = (r#"["right"]"#, r#"["right", "up"]"#);
    let default = slot_value("door", "");
    let bundle = [door()];
    assert_eq!(
        errors(&root(narrow, &default, "= Way.right"), &bundle),
        [""; 0]
    );
    assert_eq!(
        errors(&root(wide, &default, "= Way.right"), &bundle),
        ["slotRequires #/inputs/s/default"]
    );
    // Without a default the binding loads, and one of another type does not.
    assert_eq!(errors(&root(wide, "", "= Way.right"), &bundle), [""; 0]);
    assert_eq!(
        errors(&root(narrow, "", "= 1"), &bundle),
        ["load #/representations/0/ops/0/values/side"]
    );
    let given = format!(r#"{{"s": {}}}"#, slot_value("door", ""));
    evaluate(&root(narrow, "", "= Way.right"), &bundle, &given).expect("evaluates");
    assert_eq!(
        evaluate(&root(wide, "", "= Way.right"), &bundle, &given).err(),
        Some(Failure::Validation(vec![invalid(
            "slotRequires",
            "s",
            None
        )]))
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
    load(
        &holder(
            "root",
            DOOR,
            "",
            r#"[{"op":"use","id":"u","slot":"s","shared":true}]"#,
        ),
        &[],
    )
    .expect("shared use by slot");
}

/// At load a slot use counts Uses 0 and no candidate's Cost (`spec/limits.md`): a thousand of
/// them pass neither `limitUseCount` nor `limitCost`, however costly the default candidate.
#[test]
fn a_slot_use_counts_no_candidate_at_load() {
    let costly = format!(
        r#"{{"form": "source", "kind": "definition", "id": "example.org/test/costly",
        "version": "1.0.0", "language": "ifcx-param/1.0", "class": "IfcDoor",
        "inputs": {{"w": {{"type": "length", "default": {{"q": "1", "u": "m"}}}}}},
        "interface": {{"ports": {{"p": {{"frame": {{}}, "domain": "CABLE", "flow": "SINK", "phases": "= 1"}}}}}},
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

/// A cell of a slot input's column holds a slot value, whose candidate the load does not read:
/// here no bundle has it. Anything else is a load error.
#[test]
fn a_cell_holds_a_slot_value() {
    let with = |cell: &str| {
        let table = format!(
            r#""tables": {{"t": {{"columns": {{"s": {{"role": "input"}}}}, "rows": {{"A": {{"s": {cell}}}}}}}}}, "representations""#
        );
        holder("root", DOOR, "", "[]").replacen(r#""representations""#, &table, 1)
    };
    for values in ["", r#"{"none": 1}"#] {
        let loaded = load(&with(&slot_value("missing", values)), &[]);
        assert!(loaded.is_ok(), "{values}");
    }
    let extra = slot_value("door", r#"{}, "extra": 1"#);
    for cell in [
        "1",
        r#""door""#,
        r#"{"uri": "https://example.org/a"}"#,
        &extra,
    ] {
        let found = errors(&with(cell), &[]);
        assert_eq!(found, ["load #/tables/t/rows/A/s"], "{cell}");
    }
    // Its `values` hold scalar literals only, as a slot default's do, so no pin nests in a cell.
    let nested = slot_value("door", &format!(r#"{{"s": {}}}"#, slot_value("door", "")));
    let found = errors(&with(&nested), &[]);
    let at = "load #/tables/t/rows/A/s/values/s";
    assert!(found.len() == 1 && found[0].starts_with(at), "{found:?}");
}

// Step 4: the slot values in effect, their candidates, and what they count.

/// The `sourceHash` `values` member of input `id`, canonical.
fn source_value(eval: &Evaluation, id: &str) -> String {
    match eval.source_preimage() {
        Value::Object(m) => match &m["values"] {
            Value::Object(values) => canonical_string(&values[id]).unwrap(),
            _ => panic!("no values"),
        },
        _ => panic!("no preimage"),
    }
}

fn invalid(code: &'static str, input: &str, pointer: Option<&str>) -> ValidationError {
    ValidationError {
        code,
        input: input.into(),
        pointer: pointer.map(str::to_string),
    }
}

/// A [`Failure::Slot`] at `slot` whose pin the instance's slot `key` holds, or else the member
/// at `path`.
fn slot_failure(code: &'static str, slot: &str, key: Option<&str>, path: Option<&str>) -> Failure {
    Failure::Slot {
        code,
        slot: slot.into(),
        key: key.map(str::to_string),
        pointer: None,
        path: path.map(str::to_string),
    }
}

/// The slot value in effect, the instance's or the `default`, names a candidate that resolves
/// and loads; its `sourceHash` form is the candidate's id and `values` stored, a `default`'s
/// typed literals in their stored form (`spec/hashes-records.md`, sourceHash `values`).
#[test]
fn a_slot_value_in_effect_resolves_its_candidate() {
    let default = slot_value(
        "door",
        r#"{"side": {"enum": "Side", "member": "right"}, "w": {"q": "50", "u": "cm"}}"#,
    );
    let root = holder("root", DOOR, &default, "[]");
    let eval = evaluate(&root, &[door()], "{}").expect("evaluates");
    assert_eq!(
        source_value(&eval, "s"),
        r#"{"definition":"example.org/test/door","values":{"side":"right","w":0.5}}"#
    );
    // Without a resolver the candidate is found nowhere.
    let doc = load(&root, &[door()]).expect("loads");
    assert_eq!(
        doc.definition().evaluate(&BTreeMap::new(), &[]).err(),
        Some(slot_failure(
            "unresolved",
            "s",
            None,
            Some("/inputs/s/default")
        ))
    );
    let given = format!(r#"{{"s": {}}}"#, slot_value("door", r#"{"side": "left"}"#));
    let eval = evaluate(&root, &[door()], &given).expect("evaluates");
    assert_eq!(
        source_value(&eval, "s"),
        r#"{"definition":"example.org/test/door","values":{"side":"left"}}"#
    );
    // An optional slot left unset.
    let eval = evaluate(&holder("root", DOOR, "", "[]"), &[], "{}").expect("evaluates");
    assert_eq!(source_value(&eval, "s"), "null");
}

/// The carrier checks of a slot value the instance gives are validation errors on its input,
/// a `values` member's with its pointer, merged with the other validation errors in input id
/// order. Its `values` hold stored values.
#[test]
fn the_instances_slot_values_are_checked_against_their_candidates() {
    let root = holder("root", DOOR, "", "[]");
    let window = ("window", candidate("window", "IfcWindow"));
    let given = format!(r#"{{"s": {}}}"#, slot_value("window", ""));
    assert_eq!(
        evaluate(&root, &[window], &given).err(),
        Some(Failure::Validation(vec![invalid("slotClass", "s", None)]))
    );
    let values = r#"{"zz": 1, "w": {"q": "1", "u": "m"}, "side": "up"}"#;
    let given = format!(r#"{{"w": null, "s": {}}}"#, slot_value("door", values));
    assert_eq!(
        evaluate(&root, &[door()], &given).err(),
        Some(Failure::Validation(vec![
            invalid("enumMember", "s", Some("/values/side")),
            invalid("valueType", "s", Some("/values/w")),
            invalid("undeclaredKey", "s", Some("/values/zz")),
            invalid("nullValue", "w", None),
        ]))
    );
}

/// A candidate that does not resolve, resolves to another definition or fails to load leaves
/// the instance not evaluable, with that code, at the slot path of the slot that names it.
#[test]
fn a_candidate_that_is_not_evaluable_fails_the_instance() {
    let root = holder("root", DOOR, "", "[]");
    let given = format!(r#"{{"s": {}}}"#, slot_value("door", ""));
    let with = |bundle: &[(&str, String)]| evaluate(&root, bundle, &given).err();
    assert_eq!(
        with(&[]),
        Some(slot_failure("unresolved", "s", Some("s"), None))
    );
    let other = ("door", candidate("other", "IfcDoor"));
    assert_eq!(
        with(&[other]),
        Some(slot_failure("pinMismatch", "s", Some("s"), None))
    );
    let broken = (
        "door",
        candidate("door", "IfcDoor").replace(r#""x": "= [0 m, w]","#, ""),
    );
    assert_eq!(
        with(&[broken]),
        Some(slot_failure("load", "s", Some("s"), None))
    );
    // A slot `default` of a definition a `use` reaches by `ref` is in effect too.
    let inner = (
        "inner",
        holder("inner", DOOR, &slot_value("door", ""), "[]"),
    );
    let root = format!(
        r#"{{"form": "source", "kind": "definition", "id": "example.org/test/root",
        "version": "1.0.0", "language": "ifcx-param/1.0", "class": "IfcWall",
        "representations": [{{"identifier": "Body", "ops": [{{"op": "use", "id": "u",
            "ref": {{"definition": "example.org/test/inner@1.0.0", "digest": "{ZEROS}"}}}}]}}]}}"#
    );
    let doc = load(&root, &[inner]).expect("loads");
    let found = doc
        .definition()
        .evaluate_with(&BTreeMap::new(), &[], &resolver(&[]));
    assert_eq!(
        found.err(),
        Some(slot_failure("unresolved", "u/s", None, None))
    );
}

/// A slot `default` whose candidate did not resolve when its definition loaded is checked once
/// it does: a failed check is a load check of that definition, kind `load`.
#[test]
fn a_default_checked_only_at_evaluation_fails_as_a_load_check() {
    let root = holder("root", DOOR, &slot_value("door", ""), "[]");
    let doc = load(&root, &[]).expect("loads");
    let bundle = [("door", candidate("door", "IfcWindow"))];
    let found = doc
        .definition()
        .evaluate_with(&BTreeMap::new(), &[], &resolver(&bundle));
    assert_eq!(
        found.err(),
        Some(slot_failure(
            "slotClass",
            "s",
            None,
            Some("/inputs/s/default")
        ))
    );
}

/// An enum literal of a slot `default` is checked against the members its candidate declares, also
/// beside a member id outside the grammar. That id is a load error of the candidate, not of the
/// definition with the default, so it is found when the candidate loads.
#[test]
fn a_member_id_outside_the_grammar_fails_the_candidate_and_not_the_default() {
    let door = candidate("door", "IfcDoor").replace(
        r#"["left", "right"]"#,
        r#"["left", "right", "to the right"]"#,
    );
    assert_eq!(errors(&door, &[]), ["load #/enums/Side"]);
    let bundle = [("door", door)];
    let with = |member: &str| {
        let values = format!(r#"{{"side": {{"enum": "Side", "member": "{member}"}}}}"#);
        holder("root", DOOR, &slot_value("door", &values), "[]")
    };
    let at = Some("/inputs/s/default");
    assert_eq!(
        evaluate(&with("right"), &bundle, "{}").err(),
        Some(slot_failure("load", "s", None, at))
    );
    assert_eq!(
        errors(&with("up"), &bundle),
        ["enumMember #/inputs/s/default/values/side"]
    );
}

/// A frame candidate of class `IfcDoor` with a slot `bracket` of its own, and a bracket of
/// `version`.
fn frame_and_bracket(version: &str) -> [(String, String); 2] {
    let frame = r#"{"form": "source", "kind": "definition", "id": "example.org/test/frame",
        "version": "1.0.0", "language": "ifcx-param/1.0", "class": "IfcDoor",
        "inputs": {"w": {"type": "length", "default": {"q": "1", "u": "m"}},
            "bracket": {"type": {"slot": {"class": "IfcDiscreteAccessory", "requires": {}}},
                "optional": true}},
        "interface": {"ports": {"p": {"frame": {}, "domain": "CABLE", "flow": "SINK", "phases": "= 1"}}},
        "representations": [{"identifier": "Body", "ops": []}]}"#.to_string();
    let bracket = format!(
        r#"{{"form": "source", "kind": "definition", "id": "example.org/test/bracket",
        "version": "{version}", "language": "ifcx-param/1.0", "class": "IfcDiscreteAccessory",
        "representations": [{{"identifier": "Body", "ops": []}}]}}"#
    );
    [("frame".into(), frame), ("bracket".into(), bracket)]
}

/// Ruling 2: every pin inside a slot value's `values`, at any depth, is reduced to its id in the
/// `sourceHash` preimage, so a metadata-only repin of a nested candidate keeps the hash. The
/// nested slot value is checked against its own candidate.
#[test]
fn nested_slot_values_reduce_their_pins() {
    let root = holder("root", DOOR, "", "[]");
    let hash = |version: &str, nested: &str| {
        let docs = frame_and_bracket(version);
        // The bracket resolves by its own pin, whatever its version.
        let pins: BTreeMap<String, String> = docs
            .iter()
            .map(|(n, d)| {
                let v = if n == "bracket" { version } else { "1.0.0" };
                (format!("example.org/test/{n}@{v}"), d.clone())
            })
            .collect();
        let resolve = move |pin: &str, _: &str| pins.get(pin).cloned();
        let bracket = format!(
            r#"{{"definition": "example.org/test/bracket@{version}", "digest": "{ZEROS}", "values": {nested}}}"#
        );
        let given = format!(
            r#"{{"s": {{"definition": "example.org/test/frame@1.0.0", "digest": "{ZEROS}", "values": {{"bracket": {bracket}}}}}}}"#
        );
        let doc = load(&root, &[]).expect("loads");
        doc.definition()
            .evaluate_with(&object(&given), &[], &resolve)
    };
    let first = hash("1.0.0", "{}").expect("evaluates");
    assert_eq!(
        source_value(&first, "s"),
        r#"{"definition":"example.org/test/frame","values":{"bracket":{"definition":"example.org/test/bracket","values":{}}}}"#
    );
    let repinned = hash("1.0.1", "{}").expect("evaluates");
    assert_eq!(first.source_hash(), repinned.source_hash());
    assert_eq!(
        hash("1.0.0", r#"{"zz": 1}"#).err(),
        Some(Failure::Validation(vec![invalid(
            "undeclaredKey",
            "s",
            Some("/values/bracket/values/zz")
        )]))
    );
}

/// A slot of IFC class `IfcWall` that requires nothing.
const WALL: &str = r#"{"slot": {"class": "IfcWall", "requires": {}}}"#;

/// A chain of uses that returns to a definition through a slot value is `slotCycle`, with the
/// instance's slot key that selects the chain; slot values that no use reads close no cycle.
#[test]
fn a_cycle_through_a_slot_value_is_slot_cycle() {
    let ops = r#"[{"op": "use", "id": "u", "slot": "s"}]"#;
    let a = holder("a", WALL, &slot_value("b", ""), ops);
    let b = ("b", holder("b", WALL, &slot_value("a", ""), ops));
    let bundle = [b, ("a", a.clone())];
    assert_eq!(
        evaluate(&a, &bundle, "{}").err(),
        Some(Failure::SlotCycle {
            slot: "s.s".into(),
            key: None
        })
    );
    // The instance's key `s` selects the chain, though a `default` closes it.
    let given = format!(r#"{{"s": {}}}"#, slot_value("b", ""));
    assert_eq!(
        evaluate(&a, &bundle, &given).err(),
        Some(Failure::SlotCycle {
            slot: "s.s".into(),
            key: Some("s".into())
        })
    );
    let a = holder("a", WALL, &slot_value("b", ""), "[]");
    let b = ("b", holder("b", WALL, &slot_value("a", ""), "[]"));
    let bundle = [b, ("a", a.clone())];
    evaluate(&a, &bundle, "{}").expect("evaluates");
}

/// Two slots of the root select one candidate, so they share its node; the cycle's slot path
/// is the chain's own, through the slot a use reads.
#[test]
fn a_cycle_names_the_slot_path_of_its_own_chain() {
    let b = format!(r#"{{"type": {WALL}, "default": {}}}"#, slot_value("b", ""));
    let root = format!(
        r#"{{"form": "source", "kind": "definition", "id": "example.org/test/root",
        "version": "1.0.0", "language": "ifcx-param/1.0", "class": "IfcWall",
        "inputs": {{"a": {b}, "b": {b}}},
        "representations": [{{"identifier": "Body", "ops": [{{"op": "use", "id": "u", "slot": "b"}}]}}]}}"#
    );
    let ops = r#"[{"op": "use", "id": "u", "slot": "s"}]"#;
    let bundle = [
        ("b", holder("b", WALL, &slot_value("root", ""), ops)),
        ("root", root.clone()),
    ];
    assert_eq!(
        evaluate(&root, &bundle, "{}").err(),
        Some(Failure::SlotCycle {
            slot: "b.s".into(),
            key: None
        })
    );
}

/// A chain of `n` definitions `c0`, `c1`, ..., each with a use of a slot whose default names
/// the next; the last uses nothing. Depth(c0) in step 4 is `n - 1`.
fn slot_chain(n: usize) -> Vec<(String, String)> {
    let ops = r#"[{"op": "use", "id": "u", "slot": "s"}]"#;
    (0..n)
        .map(|i| {
            let name = format!("c{i}");
            let doc = match i + 1 < n {
                true => holder(&name, WALL, &slot_value(&format!("c{}", i + 1), ""), ops),
                false => holder(&name, WALL, "", "[]"),
            };
            (name, doc)
        })
        .collect()
}

/// Step 4 counts each slot use with the candidate in effect (`spec/limits.md`): Depth through a
/// chain of candidates, past which the instance fails with `limitUseDepth`.
#[test]
fn a_chain_of_candidates_counts_toward_limit_use_depth() {
    let at_given = |n: usize, given: &str| {
        let chain = slot_chain(n);
        let bundle: Vec<(&str, String)> =
            chain.iter().map(|(n, d)| (n.as_str(), d.clone())).collect();
        evaluate(&chain[0].1, &bundle, given).err()
    };
    let at = |n: usize| at_given(n, "{}");
    assert_eq!(
        at(10),
        Some(Failure::Charge {
            code: "limitUseDepth",
            key: None
        })
    );
    // Given by the instance, the slot value carries the charge: its key is the attribute.
    let given = format!(r#"{{"s": {}}}"#, slot_value("c1", ""));
    assert_eq!(
        at_given(10, &given),
        Some(Failure::Charge {
            code: "limitUseDepth",
            key: Some("s".into())
        })
    );
    // At the limit, step 4 passes and the chain expands, one level per candidate, on a 1 MB
    // stack.
    on_a_small_stack(|| assert_eq!(at(9), None));
}

/// A candidate the instance gives, passed down by a `use` by `ref` to a nested slot, carries
/// the depth charge through that `use`: its key is still the attribute.
#[test]
fn a_passed_candidate_carries_its_key_into_the_charge() {
    let relay = holder(
        "relay",
        WALL,
        "",
        r#"[{"op": "use", "id": "k", "slot": "s"}]"#,
    );
    let root = format!(
        r#"{{"form": "source", "kind": "definition", "id": "example.org/test/root",
        "version": "1.0.0", "language": "ifcx-param/1.0", "class": "IfcWall",
        "inputs": {{"frame": {{"type": {WALL}, "optional": true}}}},
        "representations": [{{"identifier": "Body", "ops": [{{"op": "use", "id": "r",
            "ref": {{"definition": "example.org/test/relay@1.0.0", "digest": "{ZEROS}"}},
            "values": {{"s": "= frame"}}}}]}}]}}"#
    );
    let at = |n: usize| {
        let chain = slot_chain(n);
        let mut bundle: Vec<(&str, String)> =
            chain.iter().map(|(n, d)| (n.as_str(), d.clone())).collect();
        bundle.push(("relay", relay.clone()));
        let given = format!(r#"{{"frame": {}}}"#, slot_value("c0", ""));
        evaluate(&root, &bundle, &given).err()
    };
    assert_eq!(
        at(8),
        Some(Failure::Charge {
            code: "limitUseDepth",
            key: Some("frame".into())
        })
    );
    assert_eq!(at(7), None);
}

/// A cycle through a candidate the instance gives, passed down by a `use` by `ref`, names the
/// key that selects it.
#[test]
fn a_cycle_through_a_passed_candidate_names_its_key() {
    let relay = holder(
        "relay",
        WALL,
        "",
        r#"[{"op": "use", "id": "k", "slot": "s"}]"#,
    );
    let back = format!(
        r#"[{{"op": "use", "id": "b", "ref": {{"definition": "example.org/test/relay@1.0.0", "digest": "{ZEROS}"}}}}]"#
    );
    let root = format!(
        r#"{{"form": "source", "kind": "definition", "id": "example.org/test/root",
        "version": "1.0.0", "language": "ifcx-param/1.0", "class": "IfcWall",
        "inputs": {{"frame": {{"type": {WALL}, "optional": true}}}},
        "representations": [{{"identifier": "Body", "ops": [{{"op": "use", "id": "r",
            "ref": {{"definition": "example.org/test/relay@1.0.0", "digest": "{ZEROS}"}},
            "values": {{"s": "= frame"}}}}]}}]}}"#
    );
    let bundle = [("relay", relay), ("lp", holder("lp", WALL, "", &back))];
    let given = format!(r#"{{"frame": {}}}"#, slot_value("lp", ""));
    match evaluate(&root, &bundle, &given).err() {
        Some(Failure::SlotCycle { key, .. }) => assert_eq!(key.as_deref(), Some("frame")),
        other => panic!("{other:?}"),
    }
}

/// A slot value that a `use` by `ref` passes on takes the enum members that the nested definition's own
/// use binds: `slotRequires` on the key that holds it (Annex C item 150).
#[test]
fn a_passed_candidate_takes_each_enum_member_the_nested_use_passes() {
    let slot =
        r#"{"slot": {"class": "IfcDoor", "requires": {"inputs": {"side": {"enum": "Side"}}}}}"#;
    let relay = |members: &str| {
        let ops = r#"[{"op": "use", "id": "u", "slot": "s", "values": {"side": "= Way.right"}}]"#;
        let enums = format!(r#""enums": {{"Way": {members}}}, "inputs""#);
        holder("relay", slot, "", ops).replacen(r#""inputs""#, &enums, 1)
    };
    let ops = format!(
        r#"[{{"op": "use", "id": "r", "values": {{"s": "= s"}},
            "ref": {{"definition": "example.org/test/relay@1.0.0", "digest": "{ZEROS}"}}}}]"#
    );
    let root = holder("root", slot, "", &ops);
    let given = format!(r#"{{"s": {}}}"#, slot_value("door", ""));
    let with = |members: &str| {
        let bundle = [door(), ("relay", relay(members))];
        evaluate(&root, &bundle, &given).err()
    };
    assert_eq!(with(r#"["right"]"#), None);
    let lacks = Failure::Validation(vec![invalid("slotRequires", "s", None)]);
    assert_eq!(with(r#"["right", "up"]"#), Some(lacks));
}

/// A slot value nested in a member of another is a value of its own: its `slotClass` at the
/// member's pointer stands beside the member's own `slotBound`.
#[test]
fn a_nested_value_keeps_its_own_diagnostic_beside_its_members() {
    let needs_s = r#"{"slot": {"class": "IfcWall", "requires": {"inputs": {"s": "length"}}}}"#;
    let door = r#"{"slot": {"class": "IfcDoor", "requires": {}}}"#;
    let ops = r#"[{"op": "use", "id": "u", "slot": "s", "values": {"s": "= w"}}]"#;
    let root = holder("root", needs_s, "", ops);
    let bundle = [
        ("mid", holder("mid", door, "", "[]")),
        ("window", holder("window", WALL, "", "[]")),
    ];
    let inner = format!(r#"{{"s": {}}}"#, slot_value("window", ""));
    let given = format!(r#"{{"s": {}}}"#, slot_value("mid", &inner));
    assert_eq!(
        evaluate(&root, &bundle, &given).err(),
        Some(Failure::Validation(vec![
            invalid("slotRequires", "s", None),
            invalid("slotBound", "s", Some("/values/s")),
            invalid("slotClass", "s", Some("/values/s")),
        ]))
    );
}

/// Uses and Cost count a slot use as 1 + Uses(c) and its own nodes + Cost(c).
#[test]
fn a_slot_use_counts_its_candidate_in_step_4() {
    let block = r#"{"op": "block", "x": "= [0 m, 1 m]", "y": "= [0 m, 1 m]", "z": "= [0 m, 1 m]"}"#;
    let wall = |name: &str, ops: &str| {
        format!(
            r#"{{"form": "source", "kind": "definition", "id": "example.org/test/{name}",
            "version": "1.0.0", "language": "ifcx-param/1.0", "class": "IfcWall",
            "representations": [{{"identifier": "Body", "ops": [{ops}]}}]}}"#
        )
    };
    let leaf = ("leaf", wall("leaf", block));
    let leaf_use = format!(
        r#"{{"op": "use", "id": "l", "ref": {{"definition": "example.org/test/leaf@1.0.0", "digest": "{ZEROS}"}}}}"#
    );
    let many = ("many", wall("many", &repeat(4, &leaf_use)));
    let costly = ("costly", wall("costly", &repeat(10_000, block)));
    let bundle = [leaf, many, costly];
    // `max` uses of slot `s`, its value the `default` or, `given`, the instance's.
    let uses = |candidate: &str, max: u32, given: bool| {
        let ops = format!(
            "[{}]",
            repeat(max, r#"{"op": "use", "id": "u", "slot": "s"}"#)
        );
        let value = slot_value(candidate, "");
        let (root, values) = match given {
            false => (holder("root", WALL, &value, &ops), "{}".to_string()),
            true => (
                holder("root", WALL, "", &ops),
                format!(r#"{{"s": {value}}}"#),
            ),
        };
        evaluate(&root, &bundle, &values).err()
    };
    let charge = |code, key: Option<&str>| {
        Some(Failure::Charge {
            code,
            key: key.map(str::to_string),
        })
    };
    // 1000 × (1 + 4) uses pass limitUseCount; at load the root counted none of them.
    assert_eq!(uses("many", 1000, false), charge("limitUseCount", None));
    assert_eq!(uses("many", 1000, true), charge("limitUseCount", Some("s")));
    assert_eq!(uses("many", 800, true), None);
    // 1000 × a candidate of about 6 × 10^5 units passes limitCost.
    assert_eq!(uses("costly", 1000, false), charge("limitCost", None));
    assert_eq!(uses("costly", 1000, true), charge("limitCost", Some("s")));
    // Slot `a` alone fails the depth charge; unset, the instance still fails, on Uses through
    // the `default` of `b`. The depth charge is `a`'s.
    let uses_b = repeat(1000, r#"{"op": "use", "id": "u", "slot": "b"}"#);
    let root = format!(
        r#"{{"form": "source", "kind": "definition", "id": "example.org/test/root",
        "version": "1.0.0", "language": "ifcx-param/1.0", "class": "IfcWall",
        "inputs": {{"a": {{"type": {WALL}, "optional": true}},
            "b": {{"type": {WALL}, "default": {}}}}},
        "representations": [{{"identifier": "Body", "ops": [
            {{"op": "use", "id": "v", "slot": "a"}}, {uses_b}]}}]}}"#,
        slot_value("many", "")
    );
    let chain = slot_chain(10);
    let mut both: Vec<(&str, String)> =
        chain.iter().map(|(n, d)| (n.as_str(), d.clone())).collect();
    both.extend(bundle.iter().cloned());
    let given = format!(r#"{{"a": {}}}"#, slot_value("c0", ""));
    assert_eq!(
        evaluate(&root, &both, &given).err(),
        charge("limitUseDepth", Some("a"))
    );
}

/// A slot value nested near `limitJsonDepth`, each level setting the next candidate's slot, is
/// walked, reduced for `sourceHash` and dropped on a 1 MB stack.
#[test]
fn a_deep_slot_value_evaluates_on_a_small_stack() {
    let mut value = slot_value("nest", "");
    for _ in 0..190 {
        value = slot_value("nest", &format!(r#"{{"s": {value}}}"#));
    }
    let root = holder("root", WALL, "", "[]");
    let bundle = [("nest", holder("nest", WALL, "", "[]"))];
    let given = format!(r#"{{"s": {value}}}"#);
    on_a_small_stack(|| {
        let eval = evaluate(&root, &bundle, &given).expect("evaluates");
        assert_eq!(
            source_value(&eval, "s")
                .matches("example.org/test/nest\"")
                .count(),
            191
        );
    });
}

/// Two slot inputs given the same slot value each get the errors of its nested checks.
#[test]
fn the_same_slot_value_on_two_inputs_reports_on_each() {
    let root = format!(
        r#"{{"form": "source", "kind": "definition", "id": "example.org/test/root",
        "version": "1.0.0", "language": "ifcx-param/1.0", "class": "IfcWall",
        "inputs": {{"a": {{"type": {DOOR}, "optional": true}},
            "b": {{"type": {DOOR}, "optional": true}}}},
        "representations": [{{"identifier": "Body", "ops": []}}]}}"#
    );
    let bracket = slot_value("bracket", r#"{"zz": 1}"#);
    let v = slot_value("frame", &format!(r#"{{"bracket": {bracket}}}"#));
    let given = format!(r#"{{"a": {v}, "b": {v}}}"#);
    let bundle = frame_and_bracket("1.0.0");
    let bundle: Vec<(&str, String)> = bundle
        .iter()
        .map(|(n, d)| (n.as_str(), d.clone()))
        .collect();
    assert_eq!(
        evaluate(&root, &bundle, &given).err(),
        Some(Failure::Validation(vec![
            invalid("undeclaredKey", "a", Some("/values/bracket/values/zz")),
            invalid("undeclaredKey", "b", Some("/values/bracket/values/zz")),
        ]))
    );
}

/// A value set on a slot that is not a slot value leaves the slot unset: the `default` it
/// overrides is not resolved, and only the validation error is reported. A nested pin that does
/// not resolve fails at the instance's slot key that holds it, with its pointer.
#[test]
fn a_value_that_is_not_a_slot_value_keeps_the_default_out() {
    let missing =
        format!(r#"{{"definition": "example.org/test/missing@1.0.0", "digest": "{ZEROS}"}}"#);
    let [(_, frame), _] = frame_and_bracket("1.0.0");
    let frame = frame.replace(r#""optional": true"#, &format!(r#""default": {missing}"#));
    let root = holder("root", DOOR, "", "[]");
    let given = format!(r#"{{"s": {}}}"#, slot_value("frame", r#"{"bracket": 42}"#));
    assert_eq!(
        evaluate(&root, &[("frame", frame.clone())], &given).err(),
        Some(Failure::Validation(vec![invalid(
            "valueType",
            "s",
            Some("/values/bracket")
        )]))
    );
    let root = holder("root", DOOR, &missing, "[]");
    for given in [r#"{"s": 42}"#, r#"{"s": null}"#] {
        let code = if given.contains("null") {
            "nullValue"
        } else {
            "valueType"
        };
        assert_eq!(
            evaluate(&root, &[], given).err(),
            Some(Failure::Validation(vec![invalid(code, "s", None)]))
        );
    }
    let root = holder("root", DOOR, "", "[]");
    let at = |nested: &str| {
        let given = format!(r#"{{"s": {}}}"#, slot_value("frame", nested));
        match evaluate(&root, &[("frame", frame.clone())], &given).err() {
            Some(Failure::Slot {
                code: "unresolved",
                key,
                pointer,
                ..
            }) => (key, pointer),
            other => panic!("{other:?}"),
        }
    };
    // The frame's own `default` holds the pin, so no slot key of the instance does.
    assert_eq!(at(""), (None, None));
    let nested = format!(r#"{{"bracket": {missing}}}"#);
    assert_eq!(
        at(&nested),
        (Some("s".into()), Some("/values/bracket".into()))
    );
}

/// A slot `default` holds scalar literals only (`spec/hashes-records.md`): a slot value inside
/// its `values`, even for a slot input of the candidate, is `valueType`; the wire schema rejects
/// it too, when the candidate does not resolve.
#[test]
fn a_slot_default_holds_no_nested_slot_value() {
    let bracket = slot_value("bracket", "");
    let default = slot_value("frame", &format!(r#"{{"bracket": {bracket}}}"#));
    let root = holder("root", DOOR, &default, "[]");
    let [(_, frame), (_, bracket)] = frame_and_bracket("1.0.0");
    let at = "#/inputs/s/default/values/bracket";
    // The candidate resolves, so its carrier checks run before the wire schema's.
    assert_eq!(
        errors(&root, &[("frame", frame), ("bracket", bracket)]),
        [format!("valueType {at}")]
    );
    let found = errors(&root, &[]);
    assert!(
        found.len() == 1 && found[0].starts_with(&format!("load {at}")),
        "{found:?}"
    );
}

/// A slot value's pin and digest take the wire schema's forms, as an `ifcxparam::ref`'s do: a
/// malformed one is `valueType`, at any depth, not a candidate that does not resolve.
#[test]
fn a_malformed_pin_or_digest_is_value_type() {
    let root = holder("root", DOOR, "", "[]");
    let pins = [
        ("example.org/test/door@1.0.0", "bad"),
        ("example.org/test/door@1.0.0", &ZEROS.replace('0', "A")),
        ("door", ZEROS),
        ("example.org/test/door@1", ZEROS),
    ];
    for (definition, digest) in pins {
        let given = format!(r#"{{"s": {{"definition": "{definition}", "digest": "{digest}"}}}}"#);
        assert_eq!(
            evaluate(&root, &[door()], &given).err(),
            Some(Failure::Validation(vec![invalid("valueType", "s", None)])),
            "{given}"
        );
    }
    let bracket = r#"{"definition": "example.org/test/bracket@1.0.0", "digest": "bad"}"#;
    let given = format!(
        r#"{{"s": {}}}"#,
        slot_value("frame", &format!(r#"{{"bracket": {bracket}}}"#))
    );
    let bundle = frame_and_bracket("1.0.0");
    let bundle: Vec<(&str, String)> = bundle
        .iter()
        .map(|(n, d)| (n.as_str(), d.clone()))
        .collect();
    assert_eq!(
        evaluate(&root, &bundle, &given).err(),
        Some(Failure::Validation(vec![invalid(
            "valueType",
            "s",
            Some("/values/bracket")
        )]))
    );
}

/// A source-form slot `default` whose pin is not of the wire schema's form fails to load at the
/// member that breaks the rule, as in canonical form.
#[test]
fn a_malformed_default_pin_fails_at_its_member() {
    let default = format!(r#"{{"definition": "example.org/test/c@1", "digest": "{ZEROS}"}}"#);
    assert_eq!(
        errors(&holder("root", WALL, &default, "[]"), &[]),
        ["load #/inputs/s/default/definition"]
    );
}

/// A candidate valid as far as the crate checks it, using what the crate does not implement
/// yet, is unsupported at its member under the slot path, as a nested definition is, and
/// `Document` reports it apart from the diagnostics. With a load error as well, the candidate
/// is not evaluable.
#[test]
fn an_unsupported_candidate_is_unsupported() {
    let later = |text: String| text.replace("ifcx-param/1.0", "ifcx-param/1.2");
    let clipped = r#"{"op":"extrude","id":"u","depth":"=1 m","profile":{"op":"circle","radius":"=1 m"},"clips":"=true"}"#;
    let waits = ("c", later(holder("c", WALL, "", &format!("[{clipped}]"))));
    let root = later(holder("root", WALL, "", "[]"));
    let given = format!(r#"{{"s": {}}}"#, slot_value("c", ""));
    match evaluate(&root, std::slice::from_ref(&waits), &given).err() {
        Some(Failure::Unsupported { path, .. }) => {
            assert_eq!(path, "s#/representations/0/ops/0/clips")
        }
        other => panic!("{other:?}"),
    }
    let doc = load(&root, &[]).expect("loads");
    let flex = doc.flex_with(&object(&given), &[], &resolver(&[waits]));
    let found: Vec<_> = flex
        .diagnostics()
        .iter()
        .map(|d| (d.kind, d.code))
        .collect();
    assert_eq!(found, [(None, Some("unsupported"))]);
    let broken = r#"{"op": "use", "id": "v", "slot": "zz"}"#;
    let ops = format!("[{clipped}, {broken}]");
    let broken = ("c", later(holder("c", WALL, "", &ops)));
    assert_eq!(
        evaluate(&root, &[broken], &given).err(),
        Some(slot_failure("load", "s", Some("s"), None))
    );
}

/// The bundle by name, and how often a load or an evaluation asked for the watchdog.
struct Asked<'b> {
    bundle: &'b [(&'b str, String)],
    asks: Cell<usize>,
}

impl Resolve for Asked<'_> {
    fn resolve(&self, definition: &str, digest: &str) -> Option<String> {
        resolver(self.bundle)(definition, digest)
    }

    fn exhausted(&self) -> bool {
        self.asks.set(self.asks.get() + 1);
        false
    }
}

/// Uses of `names` by `ref`, with ids `u0` and on and the members `more`.
fn uses_of<'n>(names: impl IntoIterator<Item = &'n str>, more: &str) -> String {
    let uses = names.into_iter().enumerate().map(|(i, name)| {
        format!(
            r#"{{"op": "use", "id": "u{i}", "ref": {{"definition": "example.org/test/{name}@1.0.0", "digest": "{ZEROS}"}}{more}}}"#
        )
    });
    uses.collect::<Vec<_>>().join(", ")
}

/// A root, and below it `levels` levels of `n` definitions, each with uses of the next level. The
/// last ones hold `ops` and declare `inputs`.
fn layers(n: usize, levels: usize, inputs: &str, ops: &str) -> (String, Vec<(String, String)>) {
    let definition = |name: &str, level: usize| {
        let (inputs, ops) = match level == levels {
            true => (inputs, ops.to_string()),
            false => {
                let next: Vec<String> = (0..n).map(|i| layer(level, i)).collect();
                let uses = uses_of(next.iter().map(String::as_str), "");
                ("", repeat(0, &format!("[{uses}]")))
            }
        };
        format!(
            r#"{{"form": "source", "kind": "definition", "id": "example.org/test/{name}",
            "version": "1.0.0", "language": "ifcx-param/1.0", "class": "IfcWall",
            "inputs": {{{inputs}}},
            "representations": [{{"identifier": "Body", "ops": [{ops}]}}]}}"#
        )
    };
    let below = (0..levels).flat_map(|level| (0..n).map(move |i| (level, i)));
    let bundle = below.map(|(level, i)| {
        let name = layer(level, i);
        let text = definition(&name, level + 1);
        (name, text)
    });
    (definition("root", 0), bundle.collect())
}

/// The name of definition `i` of `level` in [`layers`].
fn layer(level: usize, i: usize) -> String {
    format!("l{level}x{i}")
}

fn named(bundle: &[(String, String)]) -> Vec<(&str, String)> {
    let named = bundle.iter().map(|(n, d)| (n.as_str(), d.clone()));
    named.collect()
}

/// A body key visits no nested definition that leads to no slot, since what it reads of one is found
/// where that loads: the walk asks for the watchdog at each visit, and more levels of definitions add
/// no ask. A walk of each definition once would add `n`.
#[test]
fn a_body_key_visits_no_definition_without_a_slot() {
    let block = r#"{"op": "block", "x": "= [0 m, 1 m]", "y": "= [0 m, 1 m]", "z": "= [0 m, 1 m]"}"#;
    let asks = |n, levels| {
        let (root, bundle) = layers(n, levels, "", block);
        let bundle = named(&bundle);
        let doc = load(&root, &bundle).expect("loads");
        let host = Asked {
            bundle: &bundle,
            asks: Cell::new(0),
        };
        let evaluated = doc
            .definition()
            .evaluate_with(&BTreeMap::new(), &[], &host)
            .expect("evaluates");
        assert!(evaluated.body_key("Body").is_some());
        host.asks.get()
    };
    for n in 2..=4 {
        for levels in [2, 7] {
            assert_eq!(asks(n, levels + 1), asks(n, levels), "{n} at {levels}");
        }
    }
}

/// The slots by path of a body key count against `limitSlotBytes`, whatever a `max`, each its path
/// and 77 bytes. A definition past it makes the one that uses it pass it too, reported once, also where
/// the use is shared.
#[test]
fn the_slots_by_path_of_a_body_key_are_bounded() {
    let block = r#"{"op": "block", "x": "= [0 m, 1 m]", "y": "= [0 m, 1 m]", "z": "= [0 m, 1 m]"}"#;
    let inputs = format!(
        r#""s": {{"type": {WALL}, "default": {}}}"#,
        slot_value("plain", "")
    );
    let ops = r#"{"op": "use", "id": "v", "slot": "s"}"#;
    let reaching = |levels| {
        let (root, mut bundle) = layers(8, levels, &inputs, ops);
        let plain = holder("plain", WALL, "", &format!("[{block}]"));
        bundle.push(("plain".to_string(), plain));
        (root, bundle)
    };
    let (root, bundle) = reaching(4);
    let bundle = named(&bundle);
    let doc = load(&root, &bundle).expect("loads");
    let host = Asked {
        bundle: &bundle,
        asks: Cell::new(0),
    };
    let evaluated = doc
        .definition()
        .evaluate_with(&BTreeMap::new(), &[], &host)
        .expect("evaluates");
    let paths = slot_paths(&evaluated);
    assert_eq!(paths.len(), 4096);
    assert_eq!(paths[0], "u0/u0/u0/u0/s");
    // One for each path, slot and definition on the way.
    assert!(host.asks.get() < 3 * 4096, "{}", host.asks.get());
    let (root, bundle) = reaching(5);
    assert_eq!(errors(&root, &named(&bundle)), [""; 0]);
    for levels in [6, 8] {
        let (root, bundle) = reaching(levels);
        assert_eq!(errors(&root, &named(&bundle)), ["limitSlotBytes #"]);
    }
    let (_, bundle) = reaching(7);
    let used = |more: &str| {
        let ops = format!("[{}]", uses_of(["l0x0"], more));
        errors(&holder("root", WALL, "", &ops), &named(&bundle))
    };
    assert_eq!(used(""), ["limitSlotBytes #"]);
    assert_eq!(used(r#", "shared": true"#), ["limitSlotBytes #"]);
    // In the entry of another identifier the root does not reach the paths.
    let mut clearance = bundle.clone();
    for (_, d) in clearance.iter_mut().filter(|(n, _)| n != "plain") {
        *d = d.replace(r#""identifier": "Body""#, r#""identifier": "Clearance""#);
    }
    let ops = format!("[{}]", uses_of(["l0x0"], ""));
    assert_eq!(
        errors(&holder("root", WALL, "", &ops), &named(&clearance)),
        ["limitSlotBytes #/representations/0/ops/0/ref"]
    );
}

/// Every shared child has body keys of its own, so its slots by path count at each placement: here
/// 4,096 of 13 bytes and 77 more, 368,640 bytes for each child.
#[test]
fn the_slots_by_path_of_shared_children_add_up() {
    let slot = r#"{"op": "use", "id": "v", "slot": "s"}"#;
    let inputs = format!(r#""s": {{"type": {WALL}, "optional": true}}"#);
    let (_, bundle) = layers(8, 5, &inputs, slot);
    let placed = |n| {
        let ops = uses_of(vec!["l0x0"; n], r#", "shared": true"#);
        errors(
            &holder("root", WALL, "", &format!("[{ops}]")),
            &named(&bundle),
        )
    };
    assert_eq!(placed(45), [""; 0]);
    assert_eq!(placed(46), ["limitSlotBytes #"]);
}

/// The slot paths in the `Body` key of `evaluated`.
fn slot_paths(evaluated: &Evaluation) -> Vec<String> {
    let Some(Value::Object(preimage)) = evaluated.body_key_preimage("Body") else {
        panic!("a Body key");
    };
    match preimage.get("slots") {
        Some(Value::Object(slots)) => slots.keys().cloned().collect(),
        _ => Vec::new(),
    }
}

/// A definition reached by two paths has its slots in the key under both.
#[test]
fn a_body_key_holds_a_slot_under_every_path() {
    let block = r#"{"op": "block", "x": "= [0 m, 1 m]", "y": "= [0 m, 1 m]", "z": "= [0 m, 1 m]"}"#;
    let slot = r#"[{"op": "use", "id": "v", "slot": "s"}]"#;
    let bundle = [
        ("plain", holder("plain", WALL, "", &format!("[{block}]"))),
        ("leaf", holder("leaf", WALL, &slot_value("plain", ""), slot)),
        (
            "mid",
            holder("mid", WALL, "", &format!("[{}]", uses_of(["leaf"], ""))),
        ),
    ];
    let ops = format!("[{}]", uses_of(["mid", "leaf", "mid"], ""));
    let root = holder("root", WALL, "", &ops);
    let evaluated = evaluate(&root, &bundle, "{}").expect("evaluates");
    assert_eq!(slot_paths(&evaluated), ["u0/u0/s", "u1/s", "u2/u0/s"]);
}

/// A definition with slot input `s` that passes it to `n` uses of `to`, none expanded.
fn passing(name: &str, n: usize, to: &str) -> String {
    let uses = uses_of(vec![to; n], r#", "values": {"s": "= s"}"#);
    let ops = format!("[{}]", repeat(0, &format!("[{uses}]")));
    holder(name, WALL, "", &ops)
}

/// The candidates below, and `leaf`, which reads its slot `s`.
fn passed_to() -> Vec<(&'static str, String)> {
    let slot = r#"[{"op": "use", "id": "v", "slot": "s"}]"#;
    vec![
        ("plain", holder("plain", WALL, "", "[]")),
        ("frame", holder("frame", WALL, "", "[]")),
        ("leaf", holder("leaf", WALL, "", slot)),
        ("mid", passing("mid", 64, "leaf")),
        ("top", passing("top", 64, "mid")),
    ]
}

/// `{"s": ...}`: a frame with `n` slot values nested in it, one in the other.
fn nested_values(n: usize) -> String {
    let value = (0..n).fold(slot_value("frame", ""), |inner, _| {
        slot_value("frame", &format!(r#"{{"s": {inner}}}"#))
    });
    format!(r#"{{"s": {value}}}"#)
}

fn past_slot_bytes() -> Failure {
    Failure::Charge {
        code: "limitSlotBytes",
        key: Some("s".to_string()),
    }
}

/// In step 4 the slot values nested in one count with it, at each path: 64 × 64 paths to a slot
/// value with 33 nested are within the limit, and with 34 the instance fails on the key that
/// gives it.
#[test]
fn nested_slot_values_count_by_path_in_step_4() {
    let given = |n| evaluate(&passing("root", 64, "mid"), &passed_to(), &nested_values(n));
    let paths = slot_paths(&given(1).expect("evaluates"));
    assert_eq!(paths.len(), 2 * 4096);
    assert_eq!(given(33).err(), None);
    assert_eq!(given(34).err(), Some(past_slot_bytes()));
}

/// How many slot values an instance gives does not alone keep a failed charge from naming its key:
/// here 100, nested ones included, over a few hundred ops. The vectors `slot-key-*` hold the bound.
#[test]
fn a_charge_names_its_key_whatever_the_slot_values_alone() {
    let root = passing("root", 64, "mid");
    let given = evaluate(&root, &passed_to(), &nested_values(99));
    assert_eq!(given.err(), Some(past_slot_bytes()));
}

/// The slots of shared children add up in step 4 too, each with the slot values in effect: two
/// children pass the limit together that neither passes, which only their nested values show.
#[test]
fn nested_slot_values_count_in_shared_children() {
    let more = r#", "shared": true, "values": {"s": "= s"}"#;
    let ops = format!("[{}]", uses_of(["top", "top"], more));
    let root = holder("root", WALL, "", &ops);
    let given = |n| evaluate(&root, &passed_to(), &nested_values(n)).err();
    assert_eq!(given(18), None);
    assert_eq!(given(19), Some(past_slot_bytes()));
}

/// A candidate that only a non-shared use reaches has no body key of its own, so the paths below it
/// count nothing: the parent's key holds the digest of the slot value and stops there.
#[test]
fn a_non_shared_candidate_counts_no_paths_of_its_own() {
    let given = format!(r#"{{"s": {}}}"#, slot_value("top", &nested_values(34)));
    let used = |more: &str| {
        let ops = format!(r#"[{{"op": "use", "id": "v", "slot": "s"{more}}}]"#);
        evaluate(&holder("root", WALL, "", &ops), &passed_to(), &given)
    };
    let evaluated = used("").expect("evaluates");
    let paths: Vec<String> = (1..=36).map(|n| vec!["s"; n].join(".")).collect();
    assert_eq!(slot_paths(&evaluated), paths);
    assert_eq!(used(r#", "shared": true"#).err(), Some(past_slot_bytes()));
}

/// Step 4 adds at most `limitUseCount` nodes below the root, and fewer where they hold more than
/// `limitNodeOps`. The walk stops at the limit and not at a watchdog.
#[test]
fn the_nodes_of_step_4_are_bounded() {
    let level = |l: usize, m: usize| {
        let held = (0..m).map(|j| format!("c{j}"));
        let set = (0..l).map(|i| format!("s{i}"));
        let inputs: Vec<String> = held.chain(set).collect();
        let ops = if l == 7 {
            String::new()
        } else {
            let pass: Vec<String> = inputs
                .iter()
                .map(|i| format!(r#""{i}": "= {i}""#))
                .collect();
            let uses = (0..m).map(|u| {
                format!(
                    r#"{{"op": "use", "id": "u{u}", "ref": {{"definition": "example.org/test/n{}@1.0.0", "digest": "{ZEROS}"}}, "values": {{{}, "s{l}": "= c{u}"}}}}"#,
                    l + 1,
                    pass.join(", ")
                )
            });
            repeat(0, &format!("[{}]", uses.collect::<Vec<_>>().join(", ")))
        };
        let inputs = inputs
            .iter()
            .map(|i| format!(r#""{i}": {{"type": {WALL}, "optional": true}}"#));
        format!(
            r#"{{"form": "source", "kind": "definition", "id": "example.org/test/n{l}",
            "version": "1.0.0", "language": "ifcx-param/1.0", "class": "IfcWall",
            "inputs": {{{}}}, "representations": [{{"identifier": "Body", "ops": [{ops}]}}]}}"#,
            inputs.collect::<Vec<_>>().join(", ")
        )
    };
    let run = |m: usize| {
        let mut bundle: Vec<_> = (1..=7).map(|l| (format!("n{l}"), level(l, m))).collect();
        bundle.push(("plain".into(), holder("plain", WALL, "", "[]")));
        let bundle = named(&bundle);
        let doc = load(&level(0, m), &bundle).expect("loads");
        let values: Vec<String> = (0..m)
            .map(|j| format!(r#""c{j}": {}"#, slot_value("plain", "")))
            .collect();
        let values = parse(&format!("{{{}}}", values.join(", "))).expect("JSON");
        let Value::Object(values) = values else {
            panic!("an object")
        };
        let host = Asked {
            bundle: &bundle,
            asks: Cell::new(0),
        };
        let evaluated = doc.definition().evaluate_with(&values, &[], &host);
        (evaluated.err(), host.asks.get())
    };
    // 2 + 4 + ... + 128 and the 2 candidates.
    assert_eq!(run(2).0, None);
    let limits = [
        (4, "limitUseCount"),
        (8, "limitUseCount"),
        (16, "limitNodeOps"),
    ];
    for (m, code) in limits {
        let (failure, asks) = run(m);
        assert_eq!(failure, Some(Failure::Charge { code, key: None }), "{m}");
        // One for each use and slot value followed.
        assert!(asks < 5 * 4096, "{m}: {asks}");
    }
}

/// Every op of each node of step 4 counts: 100 nodes of 10,000 ops pass `limitNodeOps`, and 99 do
/// not.
#[test]
fn the_ops_of_the_nodes_of_step_4_are_bounded() {
    let group = |i| format!(r#"{{"op": "group", "id": "g{i}", "ops": []}}"#);
    let groups: Vec<String> = (0..10_000).map(group).collect();
    let bundle = [
        ("plain", holder("plain", WALL, "", "[]")),
        (
            "full",
            holder("full", WALL, "", &format!("[{}]", groups.join(", "))),
        ),
    ];
    let run = |n: usize| {
        let inputs = (0..n).map(|j| format!(r#""c{j}": {{"type": {WALL}, "optional": true}}"#));
        let uses = (0..n).map(|j| {
            uses_of(["full"], &format!(r#", "values": {{"s": "= c{j}"}}"#))
                .replace("u0", &format!("u{j}"))
        });
        let root = format!(
            r#"{{"form": "source", "kind": "definition", "id": "example.org/test/root",
            "version": "1.0.0", "language": "ifcx-param/1.0", "class": "IfcWall",
            "inputs": {{{}}}, "representations": [{{"identifier": "Body", "ops": [{}]}}]}}"#,
            inputs.collect::<Vec<_>>().join(", "),
            repeat(0, &format!("[{}]", uses.collect::<Vec<_>>().join(", ")))
        );
        let values = (0..n).map(|j| format!(r#""c{j}": {}"#, slot_value("plain", "")));
        let values = values.collect::<Vec<_>>().join(", ");
        evaluate(&root, &bundle, &format!("{{{values}}}")).err()
    };
    assert_eq!(run(99), None);
    let past = Failure::Charge {
        code: "limitNodeOps",
        key: None,
    };
    assert_eq!(run(100), Some(past));
}

/// Equal slot values passed on from the `default`s of two definitions lead to one node, whichever
/// holds them, and unequal ones to two, whose 50 uses are each followed. An absent `values` equals `{}`.
#[test]
fn equal_slot_values_from_two_defaults_give_one_node() {
    let of = |name: &str, values: &str| {
        let ops = format!("[{}]", uses_of(["leaf"], r#", "values": {"s": "= s"}"#));
        holder(name, WALL, &slot_value("plain", values), &ops)
    };
    let asks = |a: &str, b: &str| {
        let below = format!("[{}]", uses_of(["empty"; 50], ""));
        let bundle = [
            ("plain", holder("plain", WALL, "", "[]")),
            ("empty", holder("empty", WALL, "", "[]")),
            ("leaf", holder("leaf", WALL, "", &below)),
            ("a", of("a", a)),
            ("b", of("b", b)),
        ];
        let root = holder("root", WALL, "", &format!("[{}]", uses_of(["a", "b"], "")));
        let host = Asked {
            bundle: &bundle,
            asks: Cell::new(0),
        };
        let doc = load(&root, &bundle).expect("loads");
        let evaluated = doc.definition().evaluate_with(&BTreeMap::new(), &[], &host);
        evaluated.expect("evaluates");
        host.asks.get()
    };
    let [two_m, three_m] = [2, 3].map(|w| format!(r#"{{"w": {{"q": "{w}", "u": "m"}}}}"#));
    let (one, two) = (asks(&two_m, &two_m), asks(&two_m, &three_m));
    assert!(two >= one + 50, "{one} {two}");
    assert_eq!(asks("", "{}"), asks("", ""));
}

/// A root of class `IfcWall` with the optional slot inputs `c0` to `c<n - 1>` and no op.
fn slots_only(n: usize) -> String {
    let inputs = (0..n).map(|j| format!(r#""c{j}": {{"type": {WALL}, "optional": true}}"#));
    format!(
        r#"{{"form": "source", "kind": "definition", "id": "example.org/test/root",
        "version": "1.0.0", "language": "ifcx-param/1.0", "class": "IfcWall",
        "inputs": {{{}}}, "representations": [{{"identifier": "Body", "ops": []}}]}}"#,
        inputs.collect::<Vec<_>>().join(", ")
    )
}

/// Three candidates use one definition, which uses another: step 4 resolves each document once.
#[test]
fn step_4_loads_each_definition_once() {
    let using = |name: &str, used: &str| {
        let ops = format!("[{}]", uses_of([used], ""));
        (name.to_string(), holder(name, WALL, "", &ops))
    };
    let mut bundle: Vec<_> = (0..3).map(|j| using(&format!("k{j}"), "leaf")).collect();
    bundle.push(using("leaf", "inner"));
    bundle.push(("inner".into(), holder("inner", WALL, "", "[]")));
    let bundle = named(&bundle);
    let resolved = RefCell::new(BTreeMap::new());
    let resolve = |definition: &str, digest: &str| {
        *resolved
            .borrow_mut()
            .entry(definition.to_string())
            .or_insert(0) += 1;
        resolver(&bundle)(definition, digest)
    };
    let given = (0..3).map(|j| format!(r#""c{j}": {}"#, slot_value(&format!("k{j}"), "")));
    let given = format!("{{{}}}", given.collect::<Vec<_>>().join(", "));
    let doc = load(&slots_only(3), &[]).expect("loads");
    let evaluated = doc
        .definition()
        .evaluate_with(&object(&given), &[], &resolve);
    evaluated.expect("evaluates");
    let resolved = resolved.into_inner();
    assert_eq!(resolved.len(), 5, "{resolved:?}");
    assert!(resolved.values().all(|&n| n == 1), "{resolved:?}");
}

/// A cycle is found over `<id>@<version>`, whatever the digests. Under one digest `x` uses nothing and
/// under the other it uses `y`, which uses the first: a candidate that reaches both is on a cycle,
/// also when a candidate before it loaded the first `x`.
#[test]
fn a_definition_loaded_for_one_candidate_hides_no_cycle_of_another() {
    let ones = format!("sha256-{}", "1".repeat(64));
    let using = |name: &str, used: &str, digest: &str| {
        let ops = uses_of([used], "").replace(ZEROS, digest);
        holder(name, WALL, "", &format!("[{ops}]"))
    };
    let resolve = |definition: &str, digest: &str| match definition {
        "example.org/test/x@1.0.0" if digest == ZEROS => Some(holder("x", WALL, "", "[]")),
        "example.org/test/x@1.0.0" => Some(using("x", "y", ZEROS)),
        "example.org/test/y@1.0.0" => Some(using("y", "x", ZEROS)),
        "example.org/test/plain@1.0.0" => Some(using("plain", "x", ZEROS)),
        "example.org/test/cyclic@1.0.0" => Some(using("cyclic", "x", &ones)),
        _ => None,
    };
    let doc = load(&slots_only(2), &[]).expect("loads");
    let failure = |given: &str| {
        let given = object(given);
        doc.definition().evaluate_with(&given, &[], &resolve).err()
    };
    let (plain, cyclic) = (slot_value("plain", ""), slot_value("cyclic", ""));
    assert_eq!(failure(&format!(r#"{{"c0": {plain}}}"#)), None);
    let alone = failure(&format!(r#"{{"c1": {cyclic}}}"#));
    assert!(
        matches!(&alone, Some(Failure::Slot { slot, .. }) if slot == "c1"),
        "{alone:?}"
    );
    let both = failure(&format!(r#"{{"c0": {plain}, "c1": {cyclic}}}"#));
    assert_eq!(both, alone);
}
