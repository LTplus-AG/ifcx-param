// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A non-shared `use` by `ref` (`spec/ops.md`, Structure): the definition it pins is resolved
//! through the caller and loaded first, its bindings are typed as the nested inputs, and the
//! static recurrence (`spec/limits.md`) bounds the uses.

use std::cell::Cell;
use std::collections::BTreeMap;

use ifcx_param::definition::Failure;
use ifcx_param::document::Document;
use ifcx_param::jcs::{parse, Value};

const ZEROS: &str = "sha256-0000000000000000000000000000000000000000000000000000000000000000";

/// A source definition `example.org/test/<name>@1.0.0` with a length input `w` (1 m), an
/// integer input `n` (1), an enum input `side`, a material input `mat`, and `ops` as its `Body`.
fn definition(name: &str, ops: &str) -> String {
    format!(
        r#"{{"form": "source", "kind": "definition", "id": "example.org/test/{name}",
        "version": "1.0.0", "language": "ifcx-param/1.0", "class": "IfcBuildingElementProxy",
        "enums": {{"Side": ["left", "right"]}},
        "inputs": {{"w": {{"type": "length", "default": {{"q": "1", "u": "m"}}}},
            "n": {{"type": "integer", "default": 1}},
            "side": {{"type": {{"enum": "Side"}}, "default": {{"enum": "Side", "member": "left"}}}},
            "mat": {{"type": "material", "default": {{"uri": "https://example.org/steel"}}}}}},
        "representations": [{{"identifier": "Body", "ops": {ops}}}]}}"#
    )
}

/// A block of `w` by 1 m by 1 m in `mat`.
const BLOCK: &str = r#"[{"op": "block", "material": "= mat", "x": "= [0 m, w]", "y": "= [0 m, 1 m]", "z": "= [0 m, 1 m]"}]"#;

/// A `use` op `id` of `example.org/test/<name>@1.0.0`, with the given extra members.
fn use_op(id: &str, name: &str, extra: &str) -> String {
    format!(
        r#"{{"op": "use", "id": "{id}", "ref": {{"definition": "example.org/test/{name}@1.0.0", "digest": "{ZEROS}"}}{extra}}}"#
    )
}

/// Loads `root` with the definitions of `bundle`, by name, as the resolver finds them; counts
/// each lookup in `calls`.
fn load_counting(
    root: &str,
    bundle: &[(&str, String)],
    calls: &Cell<usize>,
) -> Result<Document, Vec<String>> {
    let bundle: BTreeMap<String, String> = bundle
        .iter()
        .map(|(n, d)| (format!("example.org/test/{n}@1.0.0"), d.clone()))
        .collect();
    let resolve = |pin: &str, _: &str| {
        calls.set(calls.get() + 1);
        bundle.get(pin).cloned()
    };
    Document::load_with(root, &resolve).map_err(|errors| {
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
    })
}

fn load(root: &str, bundle: &[(&str, String)]) -> Result<Document, Vec<String>> {
    load_counting(root, bundle, &Cell::new(0))
}

fn leaf() -> (&'static str, String) {
    ("leaf", definition("leaf", BLOCK))
}

#[test]
fn a_use_by_ref_loads_its_definition_through_the_resolver() {
    let root = definition(
        "root",
        &format!(
            "[{}]",
            use_op(
                "u",
                "leaf",
                r#", "values": {"w": "= w * 2", "mat": "= mat"}"#
            )
        ),
    );
    load(&root, &[leaf()]).expect("loads");
    // Without a resolver the pin is found nowhere.
    let Err(errors) = Document::load(&root) else {
        panic!("loads")
    };
    assert_eq!(errors[0].code, Some("unresolved"));
    assert_eq!(
        errors[0].path.as_deref(),
        Some("#/representations/0/ops/0/ref")
    );
}

#[test]
fn bindings_are_typed_as_the_nested_inputs() {
    let with = |values: &str| {
        let root = definition("root", &format!("[{}]", use_op("u", "leaf", values)));
        load(&root, &[leaf()]).err().unwrap_or_default()
    };
    let at = "#/representations/0/ops/0/values";
    assert_eq!(
        with(r#", "values": {"w": "= n"}"#),
        [format!("load {at}/w")]
    );
    assert_eq!(
        with(r#", "values": {"depth": "= w"}"#),
        [format!("load {at}/depth")]
    );
    // The parent cannot name the nested enum, so a binding of one waits.
    assert_eq!(
        with(r#", "values": {"side": "= 1"}"#),
        [format!("unsupported {at}/side")]
    );
}

#[test]
fn a_pin_that_does_not_load_is_reported_at_ref() {
    let root = definition("root", &format!("[{}]", use_op("u", "leaf", "")));
    let at = "#/representations/0/ops/0/ref";
    // Another id and version than the pin.
    let other = ("leaf", definition("other", BLOCK));
    assert_eq!(
        load(&root, &[other]).err(),
        Some(vec![format!("pinMismatch {at}")])
    );
    // A nested definition that fails to load, with the code of its error.
    let broken = ("leaf", definition("leaf", r#"[{"op": "block"}]"#));
    assert_eq!(
        load(&root, &[broken]).err(),
        Some(vec![format!("load {at}")])
    );
    // A cycle between definitions through ref.
    let a = definition("a", &format!("[{}]", use_op("u", "b", "")));
    let b = ("b", definition("b", &format!("[{}]", use_op("u", "a", ""))));
    let a_in_bundle = ("a", a.clone());
    assert_eq!(
        load(&a, &[b, a_in_bundle]).err(),
        Some(vec![format!("load {at}")])
    );
}

#[test]
fn slot_and_shared_uses_wait() {
    let at = "#/representations/0/ops/0";
    let root = definition(
        "root",
        &format!("[{}]", use_op("u", "leaf", r#", "shared": true"#)),
    );
    assert_eq!(
        load(&root, &[leaf()]).err(),
        Some(vec![format!("unsupported {at}/shared")])
    );
    let root = definition("root", r#"[{"op": "use", "id": "u", "slot": "frame"}]"#);
    assert_eq!(
        load(&root, &[]).err(),
        Some(vec![format!("unsupported {at}/slot")])
    );
}

/// A chain of `n` definitions, each using the next, the last a block: Depth(d) is `n`.
fn chain(n: usize) -> (String, Vec<(String, String)>) {
    let name = |i: usize| format!("c{i}");
    let doc = |i: usize| match i {
        _ if i == n => definition(&name(i), BLOCK),
        _ => definition(&name(i), &format!("[{}]", use_op("u", &name(i + 1), ""))),
    };
    (doc(0), (1..=n).map(|i| (name(i), doc(i))).collect())
}

#[test]
fn uses_nest_at_most_limit_use_depth_deep() {
    let depth = |n| {
        let (root, bundle) = chain(n);
        let bundle: Vec<(&str, String)> = bundle
            .iter()
            .map(|(k, v)| (k.as_str(), v.clone()))
            .collect();
        load(&root, &bundle).err()
    };
    assert_eq!(depth(8), None);
    assert_eq!(depth(9), Some(vec!["limitUseDepth #".to_string()]));
    // Far deeper, it stops loading at the limit.
    assert_eq!(depth(40), Some(vec!["limitUseDepth #".to_string()]));
}

/// A `repeat` op `id` over `index` up to `max`, keyed by the index, around `body`.
fn keyed(id: &str, index: &str, max: u32, body: &str) -> String {
    format!(
        r#"{{"op": "repeat", "id": "{id}", "index": "{index}", "count": 1, "max": {max}, "key": "= format({index}, \"0\")", "keyKind": "ordinal", "body": {body}}}"#
    )
}

#[test]
fn use_occurrences_are_bounded_by_limit_use_count() {
    let count = |max: u32| {
        let ops = format!("[{}]", keyed("r", "i", max, &use_op("u", "leaf", "")));
        load(&definition("root", &ops), &[leaf()]).err()
    };
    assert_eq!(count(4096), None);
    assert_eq!(count(4097), Some(vec!["limitUseCount #".to_string()]));
}

#[test]
fn a_use_costs_its_definition() {
    // A definition that repeats a block 10,000 times costs about 10^5 units: a hundred uses
    // stay under limitCost, a thousand pass it.
    let costly = (
        "costly",
        definition(
            "costly",
            &format!("[{}]", keyed("r", "i", 10_000, &BLOCK[1..BLOCK.len() - 1])),
        ),
    );
    let using = |max: u32| {
        let ops = format!("[{}]", keyed("r", "i", max, &use_op("u", "costly", "")));
        load(&definition("root", &ops), std::slice::from_ref(&costly)).err()
    };
    assert_eq!(using(1), None);
    assert_eq!(using(1000), Some(vec!["limitCost #".to_string()]));
}

#[test]
fn each_pin_loads_once_per_root_load() {
    let calls = Cell::new(0);
    let ops = format!("[{}, {}]", use_op("a", "mid", ""), use_op("b", "mid", ""));
    let mid = (
        "mid",
        definition(
            "mid",
            &format!("[{}, {}]", use_op("x", "leaf", ""), use_op("y", "leaf", "")),
        ),
    );
    // A source root loads twice inside (lowered, then canonical); both read one resolution.
    load_counting(&definition("root", &ops), &[mid, leaf()], &calls).expect("loads");
    assert_eq!(calls.get(), 2);
}

#[test]
fn evaluating_a_use_evaluates_its_bindings_then_waits() {
    let root = definition(
        "root",
        &format!(
            "[{}]",
            use_op("u", "leaf", r#", "values": {"w": "= w / 0"}"#)
        ),
    );
    let doc = load(&root, &[leaf()]).expect("loads");
    let given: BTreeMap<String, Value> =
        BTreeMap::from([("mat".to_string(), parse(r#"{"ref": "steel"}"#).unwrap())]);
    let failure = doc.definition().evaluate(&given, &[]).unwrap_err();
    assert!(
        matches!(&failure, Failure::Evaluation { path, .. } if path == "#/representations/0/ops/0/values/w"),
        "{failure:?}"
    );
    let root = definition("root", &format!("[{}]", use_op("u", "leaf", "")));
    let doc = load(&root, &[leaf()]).expect("loads");
    let failure = doc.definition().evaluate(&given, &[]).unwrap_err();
    assert!(
        matches!(failure, Failure::Unsupported { .. }),
        "{failure:?}"
    );
}
