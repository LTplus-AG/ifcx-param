// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Expanding a `use` through a slot (`spec/evaluation.md`, step 6;
//! `spec/value-resolution.md`, Resolution table, Use site): the candidate in effect expands at
//! the use site, its inputs from the binding, then the slot value's `values`, then their
//! defaults. The definitions are those of `spec/vectors/resolution.json`: `gate` holds the slot
//! `handleModel` with a `default`, and the optional `spareModel`, which the use `extra` binds.

mod common;

use common::{evaluate, get, items, load, object, pair, resolver, slot_value, text, ZEROS};
use ifcx_param::definition::{Evaluation, Failure};

/// `example.org/test/handle@1.0.0`: a length `projection`, 65 mm by default, in 40 to 100 mm on
/// a 5 mm step, an enum `grip`, and a block whose `y` extent is `projection`.
fn handle() -> String {
    r#"{"form": "source", "kind": "definition", "id": "example.org/test/handle",
    "version": "1.0.0", "language": "ifcx-param/1.0", "class": "IfcDiscreteAccessory",
    "enums": {"Grip": ["round", "flat"]},
    "inputs": {"projection": {"type": "length", "default": {"q": "65", "u": "mm"},
        "range": [{"q": "40", "u": "mm"}, {"q": "100", "u": "mm"}], "step": {"q": "5", "u": "mm"}},
        "grip": {"type": {"enum": "Grip"}, "default": {"enum": "Grip", "member": "round"}}},
    "representations": [{"identifier": "Body", "ops": [{"id": "lever", "op": "block",
        "x": "= [0 m, 120 mm]", "y": "= [0 m, projection]", "z": "= [0 m, 20 mm]"}]}]}"#
        .to_string()
}

/// `example.org/test/gate@1.0.0` with `handleModel` defaulting to `handle` at `projection`
/// `default_mm`, and the ops `latch` (through `handleModel`) and `extra` (through `spareModel`,
/// when `spare`, binding `projection` to `extra_binding`, or nothing when empty).
fn gate(default_mm: &str, extra_binding: &str) -> String {
    let values = match extra_binding {
        "" => String::new(),
        b => format!(r#", "values": {{"projection": "{b}"}}"#),
    };
    format!(
        r#"{{"form": "source", "kind": "definition", "id": "example.org/test/gate",
        "version": "1.0.0", "language": "ifcx-param/1.0", "class": "IfcDoor",
        "inputs": {{"handleModel": {{"type": {{"slot": {{"class": "IfcDiscreteAccessory",
                "requires": {{"inputs": {{"projection": "length"}}}}}}}},
            "default": {{"definition": "example.org/test/handle@1.0.0", "digest": "{ZEROS}",
                "values": {{"projection": {{"q": "{default_mm}", "u": "mm"}}}}}}}},
            "spareModel": {{"type": {{"slot": {{"class": "IfcDiscreteAccessory",
                "requires": {{"inputs": {{"projection": "length"}}}}}}}},
                "scope": "instance", "optional": true}},
            "spare": {{"type": "boolean", "scope": "instance", "default": false}},
            "gz": {{"type": "integer", "scope": "instance", "default": 1, "range": [0, 4]}}}},
        "representations": [{{"identifier": "Body", "ops": [
            {{"id": "latch", "op": "use", "slot": "handleModel"}},
            {{"id": "extra", "op": "use", "slot": "spareModel", "when": "= spare"{values}}}]}}]}}"#
    )
}

/// `handle` and `frame`, which resolve every candidate below.
fn bundle() -> [(&'static str, String); 2] {
    [("handle", handle()), ("frame", frame())]
}

/// `root` evaluated with `json`, the candidates of [`bundle`] resolving.
fn run(root: &str, json: &str) -> Result<Evaluation, Failure> {
    evaluate(root, &bundle(), json)
}

/// Each `Body` record's `path` and the upper end of its block's `y` extent, to 1 nm.
fn body(eval: &Evaluation) -> Vec<(String, f64)> {
    let records = eval.records();
    items(get(&records, "representations").and_then(|r| get(r, "Body")))
        .iter()
        .map(|r| {
            let y = pair(get(r, "block").and_then(|b| get(b, "y")));
            let y = (y[1] * 1e9).round() / 1e9;
            (text(get(r, "path").expect("a path")).to_string(), y)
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

/// The slot value given sets `projection`; the candidate expands at `latch`, its record under
/// the use site (`slot-value-ok`).
#[test]
fn a_use_through_a_slot_expands_the_candidate_given() {
    let given = format!(
        r#"{{"handleModel": {}}}"#,
        slot_value("handle", r#"{"projection": 0.075}"#)
    );
    let eval = run(&gate("70", ""), &given).expect("evaluates");
    let found = body(&eval);
    assert_eq!(
        found,
        [("latch#/representations/0/ops/0".to_string(), 0.075)]
    );
}

/// With no slot value given, the `default` expands, its `values` over the candidate's
/// defaults.
#[test]
fn a_use_through_a_slot_expands_the_default() {
    let eval = run(&gate("70", ""), "{}").expect("evaluates");
    let found = body(&eval);
    assert_eq!(
        found,
        [("latch#/representations/0/ops/0".to_string(), 0.07)]
    );
}

/// A slot value without `values` leaves the candidate's own defaults.
#[test]
fn an_input_the_slot_value_does_not_set_reads_its_default() {
    let given = format!(r#"{{"handleModel": {}}}"#, slot_value("handle", ""));
    let eval = run(&gate("70", ""), &given).expect("evaluates");
    let found: Vec<_> = body(&eval).into_iter().map(|(_, y)| y).collect();
    assert_eq!(found, [0.065]);
}

/// A binding wins over the candidate's default: `extra` binds `projection` to 50 mm.
#[test]
fn a_binding_sets_the_candidates_input() {
    let given = format!(
        r#"{{"handleModel": {}, "spareModel": {}, "spare": true}}"#,
        slot_value("handle", ""),
        slot_value("handle", "")
    );
    let eval = run(&gate("70", "= 50 mm"), &given).expect("evaluates");
    let found = body(&eval);
    assert_eq!(
        found,
        [
            ("latch#/representations/0/ops/0".to_string(), 0.065),
            ("extra#/representations/0/ops/0".to_string(), 0.05)
        ]
    );
}

/// A value from the slot `default`'s `values` is tested when the use expands, at the nested
/// input, `at` the `default` member (`slot-default-range`).
#[test]
fn a_slot_default_value_is_tested_at_the_use() {
    assert_eq!(
        run(&gate("120", ""), "{}").err(),
        Some(evaluation(
            "range",
            "latch#/inputs/projection",
            Some("#/inputs/handleModel/default/values/projection")
        ))
    );
}

/// A value from a slot value the instance gives is tested when the use expands, on the slot key
/// with the pointer to the member (`slot-value-step`).
#[test]
fn a_given_slot_value_member_is_tested_at_the_use() {
    let given = format!(
        r#"{{"handleModel": {}}}"#,
        slot_value("handle", r#"{"projection": 0.072}"#)
    );
    assert_eq!(
        run(&gate("70", ""), &given).err(),
        Some(Failure::SlotMember {
            code: "step",
            path: "latch#/inputs/projection".into(),
            key: "handleModel".into(),
            pointer: "/values/projection".into(),
        })
    );
}

/// A binding's value is tested at the nested input, `at` the binding.
#[test]
fn a_bound_value_is_tested_at_the_use() {
    let given = format!(
        r#"{{"spareModel": {}, "spare": true}}"#,
        slot_value("handle", "")
    );
    assert_eq!(
        run(&gate("70", "= 1 m"), &given).err(),
        Some(evaluation(
            "range",
            "extra#/inputs/projection",
            Some("#/representations/0/ops/1/values/projection")
        ))
    );
}

/// Expanding a use of an unset optional slot is `unsetInput` at its `slot` (`unset-slot`).
#[test]
fn a_use_of_an_unset_slot_is_unset_input() {
    assert_eq!(
        run(&gate("70", ""), r#"{"spare": true}"#).err(),
        Some(evaluation(
            "unsetInput",
            "#/representations/0/ops/1/slot",
            None
        ))
    );
}

/// The slot is read before the bindings, which would divide by zero
/// (`slot-read-before-binding`).
#[test]
fn the_slot_is_read_before_the_bindings() {
    assert_eq!(
        run(&gate("70", "= 1 m / gz"), r#"{"spare": true, "gz": 0}"#).err(),
        Some(evaluation(
            "unsetInput",
            "#/representations/0/ops/1/slot",
            None
        ))
    );
}

/// `example.org/test/frame@1.0.0`: a candidate for `handleModel` that holds its own optional
/// slot `knob` and expands it as `k`.
fn frame() -> String {
    r#"{"form": "source", "kind": "definition", "id": "example.org/test/frame",
    "version": "1.0.0", "language": "ifcx-param/1.0", "class": "IfcDiscreteAccessory",
    "inputs": {"projection": {"type": "length", "default": {"q": "65", "u": "mm"}},
        "knob": {"type": {"slot": {"class": "IfcDiscreteAccessory",
            "requires": {"inputs": {"projection": "length"}}}}, "optional": true}},
    "representations": [{"identifier": "Body", "ops": [{"id": "k", "op": "use", "slot": "knob"}]}]}"#
        .to_string()
}

/// A slot value nested in the `values` of the one given sets the candidate's own slot, which
/// expands under both use sites; its member's value test names the slot key with the pointer
/// through both levels.
#[test]
fn a_nested_slot_value_expands_under_both_sites() {
    let given = |mm: f64| {
        let knob = slot_value("handle", &format!(r#"{{"projection": {mm}}}"#));
        format!(
            r#"{{"handleModel": {{"definition": "example.org/test/frame@1.0.0",
            "digest": "{ZEROS}", "values": {{"knob": {knob}}}}}}}"#
        )
    };
    let eval = run(&gate("70", ""), &given(0.08)).expect("evaluates");
    let found = body(&eval);
    assert_eq!(
        found,
        [("latch/k#/representations/0/ops/0".to_string(), 0.08)]
    );
    assert_eq!(
        run(&gate("70", ""), &given(0.072)).err(),
        Some(Failure::SlotMember {
            code: "step",
            path: "latch/k#/inputs/projection".into(),
            key: "handleModel".into(),
            pointer: "/values/knob/values/projection".into(),
        })
    );
}

/// The candidate's own slot left unset is `unsetInput` at its use's `slot`, under the site.
#[test]
fn a_candidates_unset_slot_is_unset_input_under_the_site() {
    let given = format!(
        r#"{{"handleModel": {{"definition": "example.org/test/frame@1.0.0", "digest": "{ZEROS}"}}}}"#
    );
    assert_eq!(
        run(&gate("70", ""), &given).err(),
        Some(evaluation(
            "unsetInput",
            "latch#/representations/0/ops/0/slot",
            None
        ))
    );
}

/// `sourceHash` `uses` lists the slot use site with the candidate's evaluation digest, as a
/// use of the same definition by `ref` lists it.
#[test]
fn a_slot_use_site_enters_source_hash_uses() {
    let by_ref = format!(
        r#"{{"form": "source", "kind": "definition", "id": "example.org/test/fixed",
        "version": "1.0.0", "language": "ifcx-param/1.0", "class": "IfcDoor",
        "representations": [{{"identifier": "Body", "ops": [{{"id": "latch", "op": "use",
            "ref": {{"definition": "example.org/test/handle@1.0.0", "digest": "{ZEROS}"}}}}]}}]}}"#
    );
    let uses = |eval: Evaluation| get(eval.source_preimage(), "uses").cloned();
    let through_slot = uses(run(&gate("70", ""), "{}").expect("evaluates"));
    let pinned = uses(run(&by_ref, "{}").expect("evaluates"));
    assert!(through_slot
        .as_ref()
        .and_then(|u| get(u, "latch"))
        .is_some());
    assert_eq!(through_slot, pinned);
}

/// A value from a slot `default` below the root is tested at the use with `at` its `default`
/// member under the site that holds it: through a `use` by `ref`, and through a candidate's own
/// slot.
#[test]
fn a_nested_slot_default_value_is_tested_with_its_member() {
    let outer = format!(
        r#"{{"form": "source", "kind": "definition", "id": "example.org/test/outer",
        "version": "1.0.0", "language": "ifcx-param/1.0", "class": "IfcDoor",
        "representations": [{{"identifier": "Body", "ops": [{{"id": "g", "op": "use",
            "ref": {{"definition": "example.org/test/gate@1.0.0", "digest": "{ZEROS}"}}}}]}}]}}"#
    );
    let mut with_gate = bundle().to_vec();
    with_gate.push(("gate", gate("120", "")));
    assert_eq!(
        evaluate(&outer, &with_gate, "{}").err(),
        Some(evaluation(
            "range",
            "g/latch#/inputs/projection",
            Some("g#/inputs/handleModel/default/values/projection")
        ))
    );
    let knob = format!(
        r#""default": {}"#,
        slot_value("handle", r#"{"projection": {"q": "120", "u": "mm"}}"#)
    );
    let framed = [
        ("handle", handle()),
        ("frame", frame().replace(r#""optional": true"#, &knob)),
    ];
    let doc = load(&gate("70", ""), &framed).expect("loads");
    let given = format!(r#"{{"handleModel": {}}}"#, slot_value("frame", ""));
    assert_eq!(
        doc.definition()
            .evaluate_with(&object(&given), &[], &resolver(&framed))
            .err(),
        Some(evaluation(
            "range",
            "latch/k#/inputs/projection",
            Some("latch#/inputs/knob/default/values/projection")
        ))
    );
}
