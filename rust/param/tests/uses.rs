// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A non-shared `use` by `ref` (`spec/ops.md`, Structure): the definition it pins is resolved
//! through the caller and loaded first, its bindings are typed as the nested inputs, and the
//! static recurrence (`spec/limits.md`) bounds the uses.

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};

use ifcx_param::definition::{Evaluation, Failure};
use ifcx_param::document::Document;
use ifcx_param::identity::{global_id, GeneratedChild, IdentityError, Step};
use ifcx_param::jcs::{parse, Value};

mod common;
use common::{canon, load, load_counting, on_a_small_stack, NoKernel};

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
    assert_eq!(
        with(r#", "values": {"side": "= 1"}"#),
        [format!("load {at}/side")]
    );
}

/// The parent cannot name the nested enum. The binding of an input of one is of an enum of the
/// parent, each member id of which is a member of the nested enum (Annex C item 150).
#[test]
fn a_nested_enum_input_takes_an_enum_of_the_parent() {
    let with = |members: &str, value: &str| {
        let extra = format!(r#", "values": {{"side": "{value}"}}"#);
        let root = definition("root", &format!("[{}]", use_op("u", "leaf", &extra)))
            .replace("Side", "Way")
            .replace(r#"["left", "right"]"#, members);
        load(&root, &[leaf()]).err().unwrap_or_default()
    };
    let refused = ["load #/representations/0/ops/0/values/side"];
    // Labels, codes and order do not count, nor does a member the nested enum has more.
    for members in [
        r#"["left", "right"]"#,
        r#"[{"id": "right", "code": "R", "label": {"en": "Right"}}, "left"]"#,
        r#"["left"]"#,
    ] {
        for value in ["= side", "= Way.left", "= if(n == 1, side, Way.left)"] {
            assert_eq!(with(members, value), [""; 0], "{members} {value}");
        }
    }
    // The enum counts, not the member: `up` is no member of the nested one.
    let wide = r#"["left", "right", "up"]"#;
    for value in ["= side", "= Way.left"] {
        assert_eq!(with(wide, value), refused, "{value}");
    }
    for value in ["= \\\"left\\\"", "= n", "= w", "= true", "= mat"] {
        assert_eq!(with(r#"["left", "right"]"#, value), refused, "{value}");
    }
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
fn shared_uses_evaluate_as_separate_instances() {
    let at = "#/representations/0/ops/0";
    let root = definition(
        "root",
        &format!("[{}]", use_op("u", "leaf", r#", "shared": true"#)),
    );
    let eval = evaluate(&root, &[leaf()]).expect("shared instance");
    assert!(get(get(Some(&eval.records()), "representations"), "Body").is_none());
    let (frames, child) = &eval.shared_children()["u"];
    assert!(frames.is_empty());
    assert_eq!(
        canon(&eval.shared_transform("u").expect("a finite frame")),
        r#"{"transform":[[1,0,0,0],[0,1,0,0],[0,0,1,0],[0,0,0,1]]}"#
    );
    assert_eq!(eval.shared_transform("v"), None);
    assert_eq!(body(child).len(), 1);
    assert_eq!(
        get(get(Some(child.source_preimage()), "context"), "handedness"),
        Some(&Value::String("normal".into()))
    );
    // In a repeat's body, at any depth, a shared use is 1.1: a load error in a 1.0 document.
    let shared = use_op("u", "leaf", r#", "shared": true"#);
    let group = format!(r#"{{"op": "group", "id": "g", "ops": [{shared}]}}"#);
    let root = definition("root", &format!("[{}]", keyed("r", "i", 2, &group)));
    assert_eq!(
        load(&root, &[leaf()]).err(),
        Some(vec![format!("load {at}/body/ops/0/shared")])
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
    // Far deeper, each definition of the chain loads once and fails on its own Depth.
    assert_eq!(depth(40), Some(vec!["limitUseDepth #".to_string()]));
}

/// Each definition `(name, uses)`: a `use` of each named one, or a block when it names none.
fn graph(defs: &[(&str, &[&str])]) -> Vec<(String, String)> {
    defs.iter()
        .map(|(name, uses)| {
            let ops = match uses.is_empty() {
                true => BLOCK.to_string(),
                false => {
                    let ops: Vec<String> = uses
                        .iter()
                        .enumerate()
                        .map(|(i, u)| use_op(&format!("u{i}"), u, ""))
                        .collect();
                    format!("[{}]", ops.join(", "))
                }
            };
            (name.to_string(), definition(name, &ops))
        })
        .collect()
}

fn load_graph(root: &str, defs: &[(String, String)]) -> Vec<String> {
    let doc = defs
        .iter()
        .find(|(n, _)| n == root)
        .expect("root")
        .1
        .clone();
    let bundle: Vec<(&str, String)> = defs.iter().map(|(k, v)| (k.as_str(), v.clone())).collect();
    load(&doc, &bundle).err().unwrap_or_default()
}

/// The cycle check comes before the depth bound (`spec/limits.md`, The static recurrence): a
/// cycle through more definitions than `limitUseDepth` allows is still a cycle.
#[test]
fn a_cycle_longer_than_the_depth_limit_is_a_cycle() {
    let names: Vec<String> = (0..12).map(|i| format!("c{i}")).collect();
    let next: Vec<[&str; 1]> = (0..12).map(|i| [names[(i + 1) % 12].as_str()]).collect();
    let defs: Vec<(&str, &[&str])> = (0..12).map(|i| (names[i].as_str(), &next[i][..])).collect();
    let root = graph(&[("root", &["c0"])]);
    let all = [root, graph(&defs)].concat();
    assert_eq!(
        load_graph("root", &all),
        ["load #/representations/0/ops/0/ref"]
    );
}

/// What a pin resolves to does not depend on where it is used, so the errors do not depend on
/// the order of the ops.
#[test]
fn errors_do_not_depend_on_where_a_definition_is_reached_first() {
    // c1 to c7, then x at level 8 using y at level 9; `a` reaches x at level 2.
    let chain: Vec<(String, [String; 1])> = (1..=7)
        .map(|i| {
            (
                format!("c{i}"),
                [if i == 7 {
                    "x".to_string()
                } else {
                    format!("c{}", i + 1)
                }],
            )
        })
        .collect();
    let mut defs: Vec<(String, String)> = chain
        .iter()
        .flat_map(|(n, u)| graph(&[(n.as_str(), &[u[0].as_str()])]))
        .collect();
    defs.extend(graph(&[("x", &["y"]), ("y", &[])]));
    let bad = format!("[{}]", use_op("u", "x", r#", "values": {"w": "= n"}"#));
    defs.push(("a".into(), definition("a", &bad)));
    for (first, second, at) in [("c1", "a", 1), ("a", "c1", 0)] {
        defs.push((
            "root".into(),
            definition(
                "root",
                &format!("[{}, {}]", use_op("p", first, ""), use_op("q", second, "")),
            ),
        ));
        assert_eq!(
            load_graph("root", &defs),
            [
                "limitUseDepth #".to_string(),
                format!("load #/representations/0/ops/{at}/ref")
            ]
        );
        defs.pop();
    }
    // A broken definition reached at level 8 through one use and at level 3 through another.
    let mut defs = graph(&[("a", &["p"]), ("b", &["c"]), ("c", &["p"]), ("p", &["e3"])]);
    for i in 3..7 {
        defs.extend(graph(&[(&format!("e{i}"), &[&format!("e{}", i + 1)])]));
    }
    defs.push((
        "e7".into(),
        definition("e7", &format!("[{}]", use_op("u", "bad", ""))),
    ));
    defs.push(("bad".into(), definition("bad", r#"[{"op": "block"}]"#)));
    for (first, second) in [("a", "b"), ("b", "a")] {
        defs.push((
            "root".into(),
            definition(
                "root",
                &format!("[{}, {}]", use_op("p", first, ""), use_op("q", second, "")),
            ),
        ));
        assert_eq!(
            load_graph("root", &defs),
            [
                "limitUseDepth #",
                "load #/representations/0/ops/0/ref",
                "load #/representations/0/ops/1/ref"
            ]
        );
        defs.pop();
    }
}

/// Each pin is resolved once per root load, however many documents name it: here each of 120
/// definitions uses every later one. Uses and Cost double at each level, and a definition that
/// fails still adds its bounds, so the root passes all three limits.
#[test]
fn each_pin_resolves_once_in_a_dense_graph() {
    let n = 120;
    let names: Vec<String> = (0..n).map(|i| format!("d{i}")).collect();
    let later: Vec<Vec<&str>> = (0..n)
        .map(|i| names[i + 1..].iter().map(String::as_str).collect())
        .collect();
    let defs: Vec<(&str, &[&str])> = (0..n).map(|i| (names[i].as_str(), &later[i][..])).collect();
    let defs = graph(&defs);
    let root = definition("root", &format!("[{}]", use_op("u", "d0", "")));
    let bundle: Vec<(&str, String)> = defs.iter().map(|(k, v)| (k.as_str(), v.clone())).collect();
    let calls = Cell::new(0);
    let errors = load_counting(&root, &bundle, &calls)
        .err()
        .unwrap_or_default();
    assert_eq!(
        errors,
        ["limitUseDepth #", "limitUseCount #", "limitCost #"]
    );
    assert_eq!(calls.get(), n);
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
    // A definition that repeats a block 10,000 times costs about 6 × 10^5 units: one use stays
    // under limitCost, a thousand pass it.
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

/// A nested definition past `limitUseCount` or `limitCost` makes the root pass it too: the
/// same `#` error as the same count written in the root, not one at the use's `ref`. Under a
/// `repeat` of `max` 0 the root's Uses and Cost stay under, so the error stays at `ref`.
#[test]
fn a_nested_definition_past_a_limit_fails_the_root_at_hash() {
    let repeat = |max, body: &str| keyed("r", "i", max, body);
    let bundle = [
        leaf(),
        (
            "many",
            definition(
                "many",
                &format!("[{}]", repeat(4097, &use_op("u", "leaf", ""))),
            ),
        ),
        (
            "costly",
            definition(
                "costly",
                &format!("[{}]", repeat(10_000, &BLOCK[1..BLOCK.len() - 1])),
            ),
        ),
        (
            "big",
            definition(
                "big",
                &format!("[{}]", repeat(1000, &use_op("u", "costly", ""))),
            ),
        ),
    ];
    let root = |ops: &[String]| {
        let errors = load(
            &definition("root", &format!("[{}]", ops.join(", "))),
            &bundle,
        );
        errors.err().unwrap_or_default()
    };
    let using = |d: &str| use_op(&format!("u{d}"), d, "");
    assert_eq!(root(&[using("many")]), ["limitUseCount #"]);
    assert_eq!(root(&[using("big")]), ["limitCost #"]);
    // Once each, in the order step 4 charges them, whatever the order of the uses.
    assert_eq!(
        root(&[using("big"), using("many")]),
        ["limitUseCount #", "limitCost #"]
    );
    // Once, when the root passes the limit by itself as well.
    assert_eq!(
        root(&[repeat(4097, &using("leaf")), using("many")]),
        ["limitUseCount #"]
    );
    assert_eq!(
        root(&[repeat(0, &using("many"))]),
        ["limitUseCount #/representations/0/ops/0/body/ref"]
    );
    assert_eq!(
        root(&[repeat(0, &using("big"))]),
        ["limitCost #/representations/0/ops/0/body/ref"]
    );
    // #170. A group named only by a placement counts at the placement,
    // even when the group itself stands outside the repeat.
    for (child, code) in [("big", "limitCost"), ("many", "limitUseCount")] {
        let group = format!(r#"{{"op":"group","id":"g","ops":[{}]}}"#, using(child));
        let placed = |max| {
            let place = repeat(max, r#"{"op":"place","of":["g"]}"#);
            let doc = definition("root", &format!("[{group},{place}]"))
                .replace("ifcx-param/1.0", "ifcx-param/1.1");
            load(&doc, &bundle).unwrap_err()
        };
        assert_eq!(
            placed(0),
            [format!("{code} #/representations/0/ops/0/ops/0/ref")]
        );
        assert_eq!(placed(1), [format!("{code} #")]);
    }
    // A failed use named directly by a placement leaves an empty graph slot,
    // so it must still count at the placement and not where it stands.
    for (child, code) in [("big", "limitCost"), ("many", "limitUseCount")] {
        let direct = using(child);
        let placed = |max| {
            let place = repeat(max, &format!(r#"{{"op":"place","of":["u{child}"]}}"#));
            let doc = definition("root", &format!("[{direct},{place}]"))
                .replace("ifcx-param/1.0", "ifcx-param/1.1");
            load(&doc, &bundle).unwrap_err()
        };
        assert_eq!(placed(0), [format!("{code} #/representations/0/ops/0/ref")]);
        assert_eq!(placed(1), [format!("{code} #")]);
    }
    // That use keeps its error when the root passes the limit through another.
    let ops = [
        repeat(0, &using("many")),
        keyed("s", "j", 4097, &using("leaf")),
    ];
    let at_ref = "limitUseCount #/representations/0/ops/0/body/ref";
    assert_eq!(root(&ops), ["limitUseCount #", at_ref]);
    // Its definition's errors at `ref` keep their order, limits or not.
    let ops = [
        repeat(10_001, &BLOCK[1..BLOCK.len() - 1]),
        keyed("s", "j", 1000, &using("costly")),
    ];
    let both = ("both", definition("both", &format!("[{}]", ops.join(", "))));
    let errors = load(
        &definition("root", &format!("[{}]", repeat(0, &using("both")))),
        &[bundle[2].clone(), both],
    );
    let at_ref =
        ["limitCost", "limitRepeat"].map(|c| format!("{c} #/representations/0/ops/0/body/ref"));
    assert_eq!(errors.err(), Some(at_ref.to_vec()));
}

/// A definition that fails adds its own Uses to its parent's: past the limit only by an error
/// at a `ref` under a `repeat` of `max` 0, its Uses are 0, and a parent using it once stays
/// under the limit, the error reaching it at its `ref`.
#[test]
fn a_failed_definition_adds_its_own_bounds() {
    let bundle = [
        leaf(),
        (
            "many",
            definition(
                "many",
                &format!("[{}]", keyed("r", "i", 4097, &use_op("u", "leaf", ""))),
            ),
        ),
        (
            "middle",
            definition(
                "middle",
                &format!("[{}]", keyed("r", "i", 0, &use_op("u", "many", ""))),
            ),
        ),
    ];
    let root = definition("root", &format!("[{}]", use_op("u", "middle", "")));
    let errors = load(&root, &bundle).err();
    assert_eq!(
        errors,
        Some(vec![
            "limitUseCount #/representations/0/ops/0/ref".to_string()
        ])
    );
}

/// A use with both `ref` and `slot` is a load error at the use, and its `ref` resolves nothing,
/// so a chain behind it adds no depth; the same `ref` alone does.
#[test]
fn a_use_with_ref_and_slot_resolves_no_pin() {
    let (_, defs) = chain(9);
    let bundle: Vec<(&str, String)> = defs.iter().map(|(n, d)| (n.as_str(), d.clone())).collect();
    let calls = Cell::new(0);
    let both = format!("[{}]", use_op("u", "c1", r#", "slot": "s""#));
    let errors = load_counting(&definition("root", &both), &bundle, &calls).err();
    assert_eq!(
        errors,
        Some(vec!["load #/representations/0/ops/0".to_string()])
    );
    assert_eq!(calls.get(), 0);
    let alone = format!("[{}]", use_op("u", "c1", ""));
    let errors = load(&definition("root", &alone), &bundle).err();
    assert_eq!(errors, Some(vec!["limitUseDepth #".to_string()]));
}

/// A cycle hides no chain past `limitUseDepth` beside it: both are reported.
#[test]
fn a_cycle_beside_a_deep_chain_reports_both() {
    let (_, mut defs) = chain(9);
    defs.push((
        "x".into(),
        definition("x", &format!("[{}]", use_op("u", "y", ""))),
    ));
    defs.push((
        "y".into(),
        definition("y", &format!("[{}]", use_op("u", "x", ""))),
    ));
    let bundle: Vec<(&str, String)> = defs.iter().map(|(n, d)| (n.as_str(), d.clone())).collect();
    let ops = format!("[{}, {}]", use_op("a", "x", ""), use_op("b", "c1", ""));
    let errors = load(&definition("root", &ops), &bundle)
        .err()
        .unwrap_or_default();
    assert_eq!(
        errors,
        ["limitUseDepth #", "load #/representations/0/ops/0/ref"]
    );
}

/// Every use counts in Uses(d), one whose op fails to load too: one found nowhere, one on a
/// cycle, and one whose binding fails each still add a use.
#[test]
fn a_use_that_fails_still_counts() {
    let bundle = [
        leaf(),
        ("x", definition("x", &format!("[{}]", use_op("u", "y", "")))),
        ("y", definition("y", &format!("[{}]", use_op("u", "x", "")))),
    ];
    let root = |using: &str| {
        let ops = format!("[{}]", keyed("r", "i", 4097, using));
        load(&definition("root", &ops), &bundle)
            .err()
            .unwrap_or_default()
    };
    let at = |code: &str, member: &str| format!("{code} #/representations/0/ops/0/body/{member}");
    let count = "limitUseCount #".to_string();
    assert_eq!(
        root(&use_op("u", "nowhere", "")),
        [count.clone(), at("unresolved", "ref")]
    );
    assert_eq!(
        root(&use_op("u", "x", "")),
        [count.clone(), at("load", "ref")]
    );
    let bad = use_op("u", "leaf", r#", "values": {"nope": 1}"#);
    assert_eq!(root(&bad), [count, at("load", "values/nope")]);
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

/// Evaluates `root` loaded over `bundle`, with `mat` given, in the `Body` profile.
fn evaluate(root: &str, bundle: &[(&str, String)]) -> Result<Evaluation, Failure> {
    let doc = load(root, bundle).expect("loads");
    let given = BTreeMap::from([("mat".to_string(), parse(r#"{"ref": "steel"}"#).unwrap())]);
    doc.definition().evaluate(&given, &[])
}

/// The `Body` records of an evaluation.
fn body(eval: &Evaluation) -> Vec<Value> {
    match get(get(Some(&eval.records()), "representations"), "Body") {
        Some(Value::Array(records)) => records.clone(),
        other => panic!("no Body records: {other:?}"),
    }
}

fn get<'a>(v: Option<&'a Value>, k: &str) -> Option<&'a Value> {
    match v {
        Some(Value::Object(m)) => m.get(k),
        _ => None,
    }
}

fn text(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(s)) => s.clone(),
        other => panic!("not a string: {other:?}"),
    }
}

/// A keyed repeat of `count` iterations, keyed by index, over `body`.
fn repeat(count: u32, body: &str) -> String {
    format!(
        r#"{{"op": "repeat", "id": "r", "index": "i", "count": {count}, "max": {count}, "key": "= format(i, \"0\")", "keyKind": "ordinal", "body": {body}}}"#
    )
}

/// A use emits its definition's records where it stands, its bindings resolved, with its frame
/// appended and `path` under its use site; `sourceHash` `uses` names the site.
#[test]
fn a_use_emits_its_definitions_records_at_its_site() {
    let at =
        r#", "at": {"origin": [{"q": "5", "u": "m"}, {"q": "0", "u": "m"}, {"q": "0", "u": "m"}]}"#;
    let root = definition(
        "root",
        &format!(
            r#"[{{"op": "block", "material": "= mat", "x": "= [0 m, 1 m]", "y": "= [0 m, 1 m]", "z": "= [0 m, 1 m]"}}, {}]"#,
            use_op(
                "u",
                "leaf",
                &format!(r#"{at}, "values": {{"w": "= w * 2", "mat": "= mat"}}"#)
            )
        ),
    );
    let eval = evaluate(&root, &[leaf()]).expect("evaluates");
    let records = body(&eval);
    assert_eq!(records.len(), 2);
    let nested = Some(&records[1]);
    assert_eq!(text(get(nested, "path")), "u#/representations/0/ops/0");
    assert_eq!(
        get(get(nested, "block"), "x"),
        Some(&Value::Array(vec![Value::Number(0.0), Value::Number(2.0)]))
    );
    // The nested `mat` is bound to the root's: its node path.
    assert_eq!(text(get(get(nested, "material"), "ref")), "steel");
    let Some(Value::Array(frames)) = get(nested, "frames") else {
        panic!("frames")
    };
    assert_eq!(frames.len(), 1);
    let uses = get(Some(eval.source_preimage()), "uses");
    let Some(Value::Object(uses)) = uses else {
        panic!("uses")
    };
    assert_eq!(uses.keys().collect::<Vec<_>>(), ["u"]);
}

/// A use site names each enclosing keyed repeat's key, and a nested site is joined by `/`.
#[test]
fn use_sites_carry_repeat_keys_and_nesting() {
    let mid = (
        "mid",
        definition("mid", &format!("[{}]", use_op("v", "leaf", ""))),
    );
    let root = definition("root", &format!("[{}]", repeat(2, &use_op("u", "mid", ""))));
    let eval = evaluate(&root, &[mid, leaf()]).expect("evaluates");
    let paths: Vec<String> = body(&eval)
        .iter()
        .map(|r| text(get(Some(r), "path")))
        .collect();
    let Some(Value::Object(uses)) = get(Some(eval.source_preimage()), "uses") else {
        panic!("uses")
    };
    let sites: Vec<&String> = uses.keys().collect();
    assert_eq!(
        paths,
        [
            "u:0/v#/representations/0/ops/0",
            "u:1/v#/representations/0/ops/0"
        ]
    );
    assert_eq!(sites, ["u:0", "u:0/v", "u:1", "u:1/v"]);
}

/// A use merges only the nested entries of its own key: a nested entry of another view is
/// not evaluated, so its failure does not fail the instance (ruled 2026-12-11).
#[test]
fn a_use_merges_only_entries_of_its_key() {
    let latch = definition("latch", BLOCK).replace(
        r#"[{"identifier": "Body", "ops": "#,
        r#"[{"identifier": "Body", "targetView": "PLAN_VIEW", "ops": [{"op": "block", "material": "= mat", "x": "= [1 m, 0 m]", "y": "= [0 m, 1 m]", "z": "= [0 m, 1 m]"}]}, {"identifier": "Body", "ops": "#,
    );
    let root = definition("root", &format!("[{}]", use_op("u", "latch", "")));
    let eval = evaluate(&root, &[("latch", latch)]).expect("evaluates");
    let paths: Vec<String> = body(&eval)
        .iter()
        .map(|r| text(get(Some(r), "path")))
        .collect();
    assert_eq!(paths, ["u#/representations/1/ops/0"]);
}

/// A failure inside a used definition is reported at its field path under the use site, and a
/// failed nested check names its site.
#[test]
fn a_nested_failure_is_reported_under_its_use_site() {
    let root = definition(
        "root",
        &format!(
            "[{}]",
            use_op("u", "leaf", r#", "values": {"w": "= 0 m - w"}"#)
        ),
    );
    let failure = evaluate(&root, &[leaf()]).unwrap_err();
    assert!(
        matches!(&failure, Failure::Evaluation { code: "interval", path, .. } if path == "u#/representations/0/ops/0/x"),
        "{failure:?}"
    );
    let checked = definition("checked", BLOCK).replace(
        r#""representations""#,
        r#""checks": {"wide": {"expr": "= w > 2 m", "severity": "error", "message": {"en": "too narrow"}}}, "representations""#,
    );
    let root = definition("root", &format!("[{}]", use_op("u", "checked", "")));
    let failure = evaluate(&root, &[("checked", checked)]).unwrap_err();
    assert_eq!(
        failure,
        Failure::NestedCheck {
            site: "u".into(),
            id: "wide".into()
        }
    );
}

/// `limitRecords` counts every record the instance emits, nested ones included.
#[test]
fn limit_records_spans_the_uses() {
    let six = format!("[{}]", [&BLOCK[1..BLOCK.len() - 1]; 6].join(", "));
    let many = definition("many", &format!("[{}]", repeat(10_000, &six)));
    for shared in ["", r#", "shared": true"#] {
        let root = definition(
            "root",
            &format!(
                "[{}, {}]",
                use_op("a", "many", shared),
                use_op("b", "many", shared)
            ),
        );
        let failure = evaluate(&root, &[("many", many.clone())]).unwrap_err();
        assert_eq!(
            failure,
            Failure::Limit {
                code: "limitRecords"
            }
        );
    }
}

/// Every definition on a cycle of refs is one, wherever the walk enters it, and a root that
/// uses its own id is one too.
#[test]
fn every_definition_on_a_cycle_is_one() {
    let mut defs = graph(&[("a", &["b"])]);
    let b = format!(
        "[{}, {}]",
        use_op("u", "a", ""),
        keyed("r", "i", 99_999, &BLOCK[1..BLOCK.len() - 1])
    );
    defs.push(("b".into(), definition("b", &b)));
    for (first, second) in [("a", "b"), ("b", "a")] {
        let ops = format!("[{}, {}]", use_op("p", first, ""), use_op("q", second, ""));
        defs.push(("root".into(), definition("root", &ops)));
        assert_eq!(
            load_graph("root", &defs),
            [
                "load #/representations/0/ops/0/ref",
                "load #/representations/0/ops/1/ref"
            ]
        );
        defs.pop();
    }
    // The root's own id, at another digest the resolver finds.
    let root = definition("root", &format!("[{}]", use_op("u", "root", "")));
    assert_eq!(
        load(&root, &[("root", definition("root", BLOCK))]).err(),
        Some(vec!["load #/representations/0/ops/0/ref".to_string()])
    );
}

/// A source document's refs are read in NFC, as it loads, so a ref written decomposed is
/// resolved once by the walk and never again inside a nested load.
#[test]
fn a_decomposed_ref_resolves_once() {
    let n = 30;
    let name = |i: usize| format!("d\u{e9}{i}");
    let written = |i: usize| format!("de\u{301}{i}");
    let defs: Vec<(String, String)> = (0..n)
        .map(|i| {
            let ops = match i + 1 < n {
                true => format!("[{}]", use_op("u", &written(i + 1), "")),
                false => BLOCK.to_string(),
            };
            (name(i), definition(&name(i), &ops))
        })
        .collect();
    let bundle: Vec<(&str, String)> = defs.iter().map(|(k, v)| (k.as_str(), v.clone())).collect();
    let root = definition("root", &format!("[{}]", use_op("u", &written(0), "")));
    let calls = Cell::new(0);
    let _ = load_counting(&root, &bundle, &calls);
    assert_eq!(calls.get(), n);
}

/// A use of `example.org/test/<name>@1.0.0` pinned with a digest of `d` repeated.
fn use_at(id: &str, name: &str, d: char) -> String {
    let digest: String = std::iter::repeat_n(d, 64).collect();
    format!(
        r#"{{"op": "use", "id": "{id}", "ref": {{"definition": "example.org/test/{name}@1.0.0", "digest": "sha256-{digest}"}}}}"#
    )
}

/// The errors of loading `root` from `defs`, each `(name, digest char, document)`; a pin not in
/// `defs` is unresolved. Counts the resolver's calls.
fn load_digests(root: &str, defs: &[(String, char, String)], calls: &Cell<usize>) -> Vec<String> {
    let bundle: BTreeMap<(String, String), String> = defs
        .iter()
        .map(|(n, d, doc)| {
            let digest: String = std::iter::repeat_n(*d, 64).collect();
            (
                (
                    format!("example.org/test/{n}@1.0.0"),
                    format!("sha256-{digest}"),
                ),
                doc.clone(),
            )
        })
        .collect();
    // Every pin resolves at most once.
    let seen = std::cell::RefCell::new(std::collections::BTreeSet::new());
    let resolve = |pin: &str, digest: &str| {
        calls.set(calls.get() + 1);
        let pair = (pin.to_string(), digest.to_string());
        assert!(
            seen.borrow_mut().insert(pair.clone()),
            "{pair:?} resolved twice"
        );
        bundle.get(&pair).cloned()
    };
    match Document::load_with(root, &resolve) {
        Ok(_) => Vec::new(),
        Err(errors) => errors
            .iter()
            .map(|d| {
                format!(
                    "{} {}",
                    d.code.unwrap_or("-"),
                    d.path.as_deref().unwrap_or("")
                )
            })
            .collect(),
    }
}

/// Two digests of one `<id>@<version>` are two pins: reaching the second after the first is
/// placed is no cycle, in either op order.
#[test]
fn a_second_digest_of_a_placed_definition_is_no_cycle() {
    let leaf = |d: char| ("x".to_string(), d, definition("x", BLOCK));
    for s_ops in [
        [use_at("u0", "x", 'a'), use_at("u1", "y", 'a')],
        [use_at("u0", "y", 'a'), use_at("u1", "x", 'a')],
    ] {
        let defs = vec![
            leaf('a'),
            leaf('b'),
            (
                "s".to_string(),
                'a',
                definition("s", &format!("[{}]", s_ops.join(", "))),
            ),
            (
                "y".to_string(),
                'a',
                definition("y", &format!("[{}]", use_at("u", "x", 'b'))),
            ),
        ];
        let root = definition("root", &format!("[{}]", use_at("u", "s", 'a')));
        let calls = Cell::new(0);
        assert_eq!(load_digests(&root, &defs, &calls), Vec::<String>::new());
        assert_eq!(calls.get(), 4);
    }
}

/// Depth runs through a second digest of a definition already placed, in either op order:
/// root → p1 → p2 → d → x(b) → c1 … c6 is 10 deep.
#[test]
fn depth_runs_through_a_second_digest() {
    let mut chain: Vec<(String, char, String)> = (1..=6)
        .map(|i| {
            let ops = match i {
                6 => BLOCK.to_string(),
                _ => format!("[{}]", use_at("u", &format!("c{}", i + 1), 'a')),
            };
            (format!("c{i}"), 'a', definition(&format!("c{i}"), &ops))
        })
        .collect();
    chain.push(("x".into(), 'a', definition("x", BLOCK)));
    chain.push((
        "x".into(),
        'b',
        definition("x", &format!("[{}]", use_at("u", "c1", 'a'))),
    ));
    chain.push((
        "p1".into(),
        'a',
        definition("p1", &format!("[{}]", use_at("u", "p2", 'a'))),
    ));
    chain.push((
        "p2".into(),
        'a',
        definition("p2", &format!("[{}]", use_at("u", "d", 'a'))),
    ));
    for d_ops in [
        [use_at("u0", "x", 'a'), use_at("u1", "x", 'b')],
        [use_at("u0", "x", 'b'), use_at("u1", "x", 'a')],
    ] {
        let mut defs = chain.clone();
        defs.push((
            "d".into(),
            'a',
            definition("d", &format!("[{}]", d_ops.join(", "))),
        ));
        let root = definition("root", &format!("[{}]", use_at("u", "p1", 'a')));
        let calls = Cell::new(0);
        assert_eq!(load_digests(&root, &defs, &calls), ["limitUseDepth #"]);
    }
}

/// A chain whose every level uses the next under two digests loads without recursing, each
/// pin resolved once. Uses and Cost double at each level, as in the dense graph above.
#[test]
fn two_digests_per_level_do_not_recurse() {
    let n = 3000;
    let defs: Vec<(String, char, String)> = (0..n)
        .flat_map(|i| {
            let ops = match i + 1 < n {
                true => format!(
                    "[{}, {}]",
                    use_at("u0", &format!("x{}", i + 1), 'a'),
                    use_at("u1", &format!("x{}", i + 1), 'b')
                ),
                false => BLOCK.to_string(),
            };
            let doc = definition(&format!("x{i}"), &ops);
            [('a', doc.clone()), ('b', doc)].map(|(d, doc)| (format!("x{i}"), d, doc))
        })
        .collect();
    let root = definition("root", &format!("[{}]", use_at("u", "x0", 'a')));
    let calls = Cell::new(0);
    let all = ["limitUseDepth #", "limitUseCount #", "limitCost #"];
    assert_eq!(load_digests(&root, &defs, &calls), all);
    assert_eq!(calls.get(), 2 * n - 1);
}

/// A cycle is found over `<id>@<version>`, whatever the digests, so it is the same whichever
/// pin is reached first: every pin of an `<id>@<version>` on a cycle is one, and a definition
/// that uses one fails at its ref.
#[test]
fn a_cycle_through_two_digests_does_not_depend_on_order() {
    let def = |n: &str, d: char, uses: &[(&str, char)]| {
        let ops = match uses.is_empty() {
            true => BLOCK.to_string(),
            false => {
                let ops: Vec<String> = uses
                    .iter()
                    .enumerate()
                    .map(|(i, (u, ud))| use_at(&format!("u{i}"), u, *ud))
                    .collect();
                format!("[{}]", ops.join(", "))
            }
        };
        (n.to_string(), d, definition(n, &ops))
    };
    let scenarios = [
        // a#a → b → a#b, a#b a leaf.
        (
            vec![
                def("a", 'a', &[("b", 'a')]),
                def("b", 'a', &[("a", 'b')]),
                def("a", 'b', &[]),
            ],
            [("a", 'b'), ("a", 'a')],
        ),
        // p → a#b and q → a#a over the same graph.
        (
            vec![
                def("a", 'a', &[("b", 'a')]),
                def("b", 'a', &[("a", 'b')]),
                def("a", 'b', &[]),
                def("p", 'a', &[("a", 'b')]),
                def("q", 'a', &[("a", 'a')]),
            ],
            [("p", 'a'), ("q", 'a')],
        ),
        // a#b → b → a#a, a#a a leaf.
        (
            vec![
                def("a", 'b', &[("b", 'a')]),
                def("b", 'a', &[("a", 'a')]),
                def("a", 'a', &[]),
            ],
            [("b", 'a'), ("a", 'b')],
        ),
    ];
    for (defs, roots) in scenarios {
        for roots in [roots, [roots[1], roots[0]]] {
            let root = def("root", 'a', &roots).2;
            let calls = Cell::new(0);
            assert_eq!(
                load_digests(&root, &defs, &calls),
                [
                    "load #/representations/0/ops/0/ref",
                    "load #/representations/0/ops/1/ref"
                ]
            );
        }
    }
}

/// Over pseudo-random graphs of four definitions at two digests each, the ops that fail and
/// how do not depend on the order of the root's ops, and each pin resolves at most once.
#[test]
fn outcomes_do_not_depend_on_op_order() {
    let mut seed: u64 = 0x2545_f491_4f6c_dd1d;
    let mut next = |n: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % n
    };
    let names = ["a", "b", "c", "d"];
    for _ in 0..400 {
        let mut defs = Vec::new();
        for name in names {
            for d in ['a', 'b'] {
                let uses: Vec<String> = (0..next(3))
                    .map(|i| {
                        let to = names[next(4) as usize];
                        use_at(&format!("u{i}"), to, ['a', 'b'][next(2) as usize])
                    })
                    .collect();
                let ops = match uses.is_empty() {
                    true => BLOCK.to_string(),
                    false => format!("[{}]", uses.join(", ")),
                };
                defs.push((name.to_string(), d, definition(name, &ops)));
            }
        }
        let roots: Vec<(String, char)> = (0..3)
            .map(|_| {
                (
                    names[next(4) as usize].to_string(),
                    ['a', 'b'][next(2) as usize],
                )
            })
            .collect();
        // Each failing root op by its use id, with its code.
        let failing = |order: &[usize]| {
            let ops: Vec<String> = order
                .iter()
                .map(|&i| use_at(&format!("r{i}"), &roots[i].0, roots[i].1))
                .collect();
            let root = definition("root", &format!("[{}]", ops.join(", ")));
            let calls = Cell::new(0);
            let mut out: Vec<String> = load_digests(&root, &defs, &calls)
                .into_iter()
                .map(|e| match e.split_once(" #/representations/0/ops/") {
                    Some((code, rest)) => {
                        let at: usize = rest.split('/').next().unwrap().parse().unwrap();
                        format!("{code} r{}", order[at])
                    }
                    None => e,
                })
                .collect();
            out.sort();
            assert!(calls.get() <= defs.len(), "a pin resolved twice");
            out
        };
        assert_eq!(failing(&[0, 1, 2]), failing(&[2, 1, 0]));
    }
}

/// A pin that resolves to nothing stays `unresolved`, even when its `<id>@<version>` is on a
/// cycle through another digest.
#[test]
fn an_unresolved_pin_of_a_cyclic_id_stays_unresolved() {
    let defs = vec![
        (
            "x".to_string(),
            'a',
            definition("x", &format!("[{}]", use_at("u", "y", 'a'))),
        ),
        (
            "y".to_string(),
            'a',
            definition("y", &format!("[{}]", use_at("u", "x", 'a'))),
        ),
    ];
    let root = definition(
        "root",
        &format!("[{}, {}]", use_at("u0", "x", 'a'), use_at("u1", "x", 'b')),
    );
    let calls = Cell::new(0);
    assert_eq!(
        load_digests(&root, &defs, &calls),
        [
            "load #/representations/0/ops/0/ref",
            "unresolved #/representations/0/ops/1/ref"
        ]
    );
}

/// A pin of the root's own id that resolves to nothing, or to another definition, keeps that
/// outcome; one that reads is a cycle.
#[test]
fn a_pin_of_the_roots_id_keeps_what_it_resolved_to() {
    let root = definition(
        "root",
        &format!(
            "[{}, {}, {}]",
            use_at("u0", "root", 'a'),
            use_at("u1", "root", 'b'),
            use_at("u2", "root", 'c')
        ),
    );
    let defs = vec![
        ("root".to_string(), 'a', root.clone()),
        ("root".to_string(), 'b', definition("other", BLOCK)),
    ];
    let calls = Cell::new(0);
    assert_eq!(
        load_digests(&root, &defs, &calls),
        [
            "load #/representations/0/ops/0/ref",
            "pinMismatch #/representations/0/ops/1/ref",
            "unresolved #/representations/0/ops/2/ref"
        ]
    );
}

/// A ref to the root's id that resolves to nothing closes no cycle: the definition holding it
/// fails as `unresolved`, as it would at any other id.
#[test]
fn an_unresolved_ref_to_the_roots_id_closes_no_cycle() {
    let root = definition("root", &format!("[{}]", use_at("u", "x", 'a')));
    let defs = vec![(
        "x".to_string(),
        'a',
        definition("x", &format!("[{}]", use_at("u", "root", 'z'))),
    )];
    let calls = Cell::new(0);
    assert_eq!(
        load_digests(&root, &defs, &calls),
        ["unresolved #/representations/0/ops/0/ref"]
    );
}

/// `sourceHash` `uses` maps each site to the evaluation digest of the definition there, and
/// the derived record's `dependencies.uses` to its document digest.
#[test]
fn uses_enter_source_hash_and_dependencies() {
    let derived = |eval: &Evaluation| {
        let bake = eval.bake(&mut NoKernel).expect("bakes");
        let stamp = ifcx_param::definition::Stamp {
            inputs_hash: "sha256-0",
            evaluator: "test@1.0.0",
        };
        eval.derived(&bake, stamp)
    };
    let leaf_eval = evaluate(&leaf().1, &[]).expect("evaluates");
    let leaf_derived = derived(&leaf_eval);
    let root = definition("root", &format!("[{}]", use_op("u", "leaf", "")));
    let eval = evaluate(&root, &[leaf()]).expect("evaluates");
    let uses = get(Some(eval.source_preimage()), "uses");
    assert_eq!(
        text(get(uses, "u")),
        text(get(Some(leaf_eval.source_preimage()), "definition"))
    );
    let root_derived = derived(&eval);
    assert_eq!(
        text(get(
            get(get(Some(&root_derived), "dependencies"), "uses"),
            "u"
        )),
        text(get(get(Some(&leaf_derived), "dependencies"), "definition"))
    );
}

/// A nested definition's expressions evaluate in the instance, so one that names `handedness`
/// puts it in the root's `sourceHash` context.
#[test]
fn a_nested_handedness_read_enters_the_context() {
    let handed = definition("handed", BLOCK).replace(
        r#""representations""#,
        r#""checks": {"h": {"expr": "= handedness == \"normal\"", "severity": "warning", "message": {"en": "h"}}}, "representations""#,
    );
    let root = definition("root", &format!("[{}]", use_op("u", "handed", "")));
    let eval = evaluate(&root, &[("handed", handed)]).expect("evaluates");
    let context = get(Some(eval.source_preimage()), "context");
    assert_eq!(text(get(context, "handedness")), "normal");
}

/// A nested material left at its default URI is written `{uri}` and its part inherits no
/// material node (H7); an optional one with no default is unset where the solid reads it.
#[test]
fn a_nested_default_material_is_its_uri() {
    let root = definition("root", &format!("[{}]", use_op("u", "leaf", "")));
    let eval = evaluate(&root, &[leaf()]).expect("evaluates");
    let records = body(&eval);
    let material = get(records.first(), "material");
    assert_eq!(text(get(material, "uri")), "https://example.org/steel");
    let body = get(Some(eval.partition()), "Body");
    assert_eq!(get(body, "inherits"), Some(&Value::Object(BTreeMap::new())));
    let optional = definition("opt", BLOCK).replace(
        r#""mat": {"type": "material", "default": {"uri": "https://example.org/steel"}}"#,
        r#""mat": {"type": "material", "optional": true}"#,
    );
    let root = definition("root", &format!("[{}]", use_op("u", "opt", "")));
    let failure = evaluate(&root, &[("opt", optional)]).unwrap_err();
    assert!(
        matches!(&failure, Failure::Evaluation { code: "unsetInput", path, .. } if path == "u#/representations/0/ops/0/material"),
        "{failure:?}"
    );
}

/// `isSet` reads a nested input a `use` does not bind: true for one with a default, false for
/// an optional one without.
#[test]
fn is_set_reads_unbound_nested_inputs() {
    let probe = definition("probe", BLOCK)
        .replace(
            r#""n": {"type": "integer", "default": 1}"#,
            r#""n": {"type": "integer", "optional": true}"#,
        )
        .replace(
            r#""representations""#,
            r#""checks": {"s": {"expr": "= isSet(w) && isSet(mat) && !isSet(n)", "severity": "error", "message": {"en": "s"}}}, "representations""#,
        );
    let root = definition("root", &format!("[{}]", use_op("u", "probe", "")));
    evaluate(&root, &[("probe", probe)]).expect("evaluates");
}

/// `n` keyed repeats of one iteration each, nested around `op`.
fn nested_repeats(n: usize, op: &str) -> String {
    (0..n).fold(op.to_string(), |body, i| {
        keyed(&format!("r{i}"), &format!("i{i}"), 1, &body)
    })
}

/// A use under repeats nested to the document depth limit, of a definition nested as deep,
/// loads from source form, expands and fails on a 1 MB stack, a Windows main thread's size:
/// 590 repeats around a block and 589 around the use put each document at depth 600.
#[test]
fn a_use_nested_to_the_depth_limit_expands_on_a_small_stack() {
    let (n, m) = (590, 589);
    let block = &BLOCK[1..BLOCK.len() - 1];
    let deep = [(
        "deep",
        definition("deep", &format!("[{}]", nested_repeats(n, block))),
    )];
    let root = |values: &str| {
        let op = nested_repeats(m, &use_op("u", "deep", values));
        definition("root", &format!("[{op}]"))
    };
    let passing = root(r#", "values": {"w": "= w + 0 m"}"#);
    let failing = root(r#", "values": {"w": "= 0 m - w"}"#);
    let site = format!(
        "u{}#/representations/0/ops/0{}",
        ":0".repeat(m),
        "/body".repeat(n)
    );
    on_a_small_stack(move || {
        let eval = evaluate(&passing, &deep).expect("evaluates");
        let records = body(&eval);
        assert_eq!(records.len(), 1);
        assert_eq!(text(get(Some(&records[0]), "path")), site);
        let failure = evaluate(&failing, &deep).unwrap_err();
        assert!(
            matches!(&failure, Failure::Evaluation { code: "interval", path, .. } if *path == format!("{site}/x")),
            "{failure:?}"
        );
    });
}

/// The material of each record of `root`'s `Body`, or the failure.
fn materials(root: &str, bundle: &[(&str, String)]) -> Result<Vec<Value>, Failure> {
    let eval = evaluate(root, bundle)?;
    Ok(body(&eval)
        .iter()
        .map(|r| get(Some(r), "material").cloned().expect("a material"))
        .collect())
}

/// A material binding passes the form of the input it names: one at its default URI stays
/// `{uri}` through a `use` that binds it on, and a root's stays `{ref}`.
#[test]
fn a_bound_material_keeps_its_form() {
    let mid = (
        "mid",
        definition(
            "mid",
            &format!(
                "[{}]",
                use_op("v", "leaf", r#", "values": {"mat": "= mat"}"#)
            ),
        ),
    );
    let root = definition("root", &format!("[{}]", use_op("u", "mid", "")));
    let uri = parse(r#"{"uri": "https://example.org/steel"}"#).unwrap();
    assert_eq!(materials(&root, &[mid.clone(), leaf()]), Ok(vec![uri]));
    let bound = use_op("u", "mid", r#", "values": {"mat": "= mat"}"#);
    let root = definition("root", &format!("[{bound}]"));
    let steel = parse(r#"{"ref": "steel"}"#).unwrap();
    assert_eq!(materials(&root, &[mid.clone(), leaf()]), Ok(vec![steel]));
    // An unset optional material passed on is unset at the binding.
    let unset = mid.1.replace(
        r#""mat": {"type": "material", "default": {"uri": "https://example.org/steel"}}"#,
        r#""mat": {"type": "material", "optional": true}"#,
    );
    let root = definition("root", &format!("[{}]", use_op("u", "mid", "")));
    let failure = evaluate(&root, &[("mid", unset), leaf()]).unwrap_err();
    assert!(
        matches!(&failure, Failure::Evaluation { code: "unsetInput", path, .. } if path == "u#/representations/0/ops/0/values/mat"),
        "{failure:?}"
    );
}

/// The records of one part name one material: a record whose part already holds another,
/// `{ref}` against `{uri}` or two node paths, is `partMaterial` at its path (ruled 2026-12-11).
#[test]
fn records_of_one_part_name_one_material() {
    let bind = r#", "values": {"mat": "= mat"}"#;
    let ops =
        |a: &str, b: &str| format!("[{}, {}]", use_op("a", "leaf", a), use_op("b", "leaf", b));
    let agree = definition("root", &ops(bind, bind));
    let steel = parse(r#"{"ref": "steel"}"#).unwrap();
    assert_eq!(materials(&agree, &[leaf()]), Ok(vec![steel.clone(), steel]));
    let mixed = definition("root", &ops(bind, ""));
    let failure = evaluate(&mixed, &[leaf()]).unwrap_err();
    assert!(
        matches!(&failure, Failure::Evaluation { code: "partMaterial", path, .. } if path == "b#/representations/0/ops/0"),
        "{failure:?}"
    );
    // Two materials of the root, each a node path, in one nested part.
    let two = definition("root", &ops(bind, r#", "values": {"mat": "= alt"}"#)).replace(
        r#""inputs": {"#,
        r#""inputs": {"alt": {"type": "material", "default": {"uri": "https://example.org/oak"}}, "#,
    );
    let doc = load(&two, &[leaf()]).expect("loads");
    let given = BTreeMap::from([
        ("mat".to_string(), parse(r#"{"ref": "steel"}"#).unwrap()),
        ("alt".to_string(), parse(r#"{"ref": "oak"}"#).unwrap()),
    ]);
    let failure = doc.definition().evaluate(&given, &[]).unwrap_err();
    assert!(
        matches!(&failure, Failure::Evaluation { code: "partMaterial", path, .. } if path == "b#/representations/0/ops/0"),
        "{failure:?}"
    );
}

/// A shared child's frames are its use's own `at`, then those around it, innermost first, as a
/// record lists them, and the child's own records start without any.
#[test]
fn a_shared_child_has_the_frames_around_its_use() {
    let at = |x: u32| format!(r#", "at": {{"origin": "= [{x} m, 0 m, 0 m]"}}"#);
    let shared = use_op("u", "leaf", &format!(r#", "shared": true{}"#, at(1)));
    let placed = BLOCK[1..BLOCK.len() - 1].replacen('{', &format!("{{{}, ", &at(1)[2..]), 1);
    let ops = format!(
        r#"[{{"op": "group", "id": "outer"{}, "ops": [{{"op": "group", "id": "inner"{}, "ops": [{shared}, {placed}]}}]}}]"#,
        at(3),
        at(2)
    );
    let eval = evaluate(&definition("root", &ops), &[leaf()]).expect("evaluates");
    let (frames, child) = &eval.shared_children()["u"];
    let origin = |x: u32| format!(r#"{{"origin":[{x},0,0]}}"#);
    let listed: Vec<String> = frames.iter().map(canon).collect();
    assert_eq!(listed, [origin(1), origin(2), origin(3)]);
    assert_eq!((frames.len(), frames.is_empty()), (3, false));
    let record = |eval: &Evaluation| canon(get(Some(&body(eval)[0]), "frames").expect("frames"));
    assert_eq!(record(&eval), format!("[{}]", listed.join(",")));
    assert_eq!(record(child), "[]");
}

/// In a flex case a root material, left at its default URI or given as one, is `{uri}`, as a
/// nested one at its default is, so the two share a part when the URIs match.
#[test]
fn a_flex_default_material_is_its_uri_at_the_root_too() {
    let root = definition(
        "root",
        &format!(
            "[{}, {}]",
            &BLOCK[1..BLOCK.len() - 1],
            use_op("u", "leaf", "")
        ),
    );
    let doc = load(&root, &[leaf()]).expect("loads");
    let flex = doc.flex(&BTreeMap::new(), &[]);
    let eval = flex.evaluation().expect("evaluates");
    let uri = parse(r#"{"uri": "https://example.org/steel"}"#).unwrap();
    let got: Vec<_> = body(eval)
        .iter()
        .map(|r| get(Some(r), "material").cloned())
        .collect();
    assert_eq!(got, [Some(uri.clone()), Some(uri.clone())]);
    // A material given as a URI, bare or as `{uri}`, is one too.
    for given in [
        Value::String("https://example.org/steel".into()),
        uri.clone(),
    ] {
        let flex = doc.flex(&BTreeMap::from([("mat".to_string(), given)]), &[]);
        let again = flex.evaluation().expect("evaluates");
        assert_eq!(again.records(), eval.records());
        assert_eq!(again.source_hash(), eval.source_hash());
    }
}

/// A value a `use` binds is tested against the nested input's range once every binding has
/// evaluated (`spec/value-resolution.md`, Range, step and allowed).
#[test]
fn a_bound_value_is_tested_at_the_nested_input() {
    let ranged = definition("leaf", BLOCK).replace(
        r#""n": {"type": "integer", "default": 1}"#,
        r#""n": {"type": "integer", "default": 1, "range": [1, 3]}"#,
    );
    let root = |values: &str| {
        let values = format!(r#", "values": {{{values}, "mat": "= mat"}}"#);
        definition("root", &format!("[{}]", use_op("u", "leaf", &values)))
    };
    let run = |values: &str| match evaluate(&root(values), &[("leaf", ranged.clone())]) {
        Ok(_) => None,
        Err(Failure::Evaluation { code, path, at, .. }) => Some((code, path, at)),
        Err(other) => panic!("{other:?}"),
    };
    assert_eq!(run(r#""n": "= 3""#), None);
    // At the nested input under the use site, read at its binding.
    assert_eq!(
        run(r#""n": "= 4""#),
        Some((
            "range",
            "u#/inputs/n".to_string(),
            Some("#/representations/0/ops/0/values/n".to_string())
        ))
    );
    // Every binding evaluates before the tests: `w`, after `n`, fails as it evaluates.
    let (code, path, _) = run(r#""n": "= 4", "w": "= w / 0""#).expect("fails");
    assert_ne!(code, "range");
    assert_eq!(path, "#/representations/0/ops/0/values/w");
}

/// A `use` that merges unsplit records into a key whose own records are split is
/// `mixedPartition` at the `ops` of the entry that mixed it, after the last entry of that key
/// (`spec/hashes-records.md`, Material partition).
#[test]
fn a_use_that_mixes_a_partition_is_mixed_partition() {
    let bare = BLOCK.replace(r#""material": "= mat", "#, "");
    let unsplit = ("unsplit", definition("unsplit", &bare));
    let ops = format!(
        "[{}, {}]",
        &BLOCK[1..BLOCK.len() - 1],
        use_op("u", "unsplit", "")
    );
    match evaluate(&definition("root", &ops), std::slice::from_ref(&unsplit)) {
        Err(Failure::Evaluation { code, path, .. }) => {
            assert_eq!(
                (code, path.as_str()),
                ("mixedPartition", "#/representations/0/ops")
            );
        }
        other => panic!("{other:?}"),
    }
    // Unsplit on both sides is one part.
    let ops = format!(
        "[{}, {}]",
        &bare[1..bare.len() - 1],
        use_op("u", "unsplit", "")
    );
    let eval = evaluate(&definition("root", &ops), &[unsplit]).expect("evaluates");
    assert_eq!(body(&eval).len(), 2);
}

/// The parent bakes first, then its shared children by use site in the order their sites were
/// evaluated: with every solid from the `n`th on not finite once scaled for rounding, the `n`th
/// fails.
#[test]
fn shared_mesh_failures_follow_parent_then_use_site_order() {
    use ifcx_param::definition::BakeError;
    let eval = |far_from: usize| {
        let shared = |n: usize, id| {
            let far = if n >= far_from {
                r#", "values": {"w": "= w"}"#
            } else {
                ""
            };
            use_op(id, "leaf", &format!(r#", "shared": true{far}"#))
        };
        let own = if far_from == 0 { "w" } else { "1 m" };
        let own = BLOCK.replace("[0 m, w]", &format!("[0 m, {own}]"));
        let own = &own[1..own.len() - 1];
        let ops = format!("[{}, {}, {own}]", shared(1, "z"), shared(2, "a"));
        let doc = load(&definition("root", &ops), &[leaf()]).expect("loads");
        let mat = parse(r#"{"ref": "steel"}"#).unwrap();
        let far = Value::Number(1e303);
        let given = BTreeMap::from([("mat".to_string(), mat), ("w".to_string(), far)]);
        doc.definition().evaluate(&given, &[]).expect("evaluates")
    };
    for (n, prefix) in ["#", "z#", "a#"].iter().enumerate() {
        match eval(n).bake(&mut NoKernel) {
            Err(BakeError::Evaluation { code, path }) => {
                assert_eq!(code, "nonFinite");
                assert!(path.starts_with(prefix), "{path}");
            }
            other => panic!("expected nonFinite, got {other:?}"),
        }
    }
    let bake = eval(3).bake(&mut NoKernel).unwrap();
    assert_eq!(bake.children().len(), 1);
    assert_eq!(bake.shared_children().len(), 2);
    assert_eq!(bake.shared_children()["z"].children().len(), 1);
}

/// A shared use reached through a keyed non-shared use, and one below it: each child's identity
/// follows from its parent node, and its evaluation from what it reads alone.
#[test]
fn generated_children_take_identity_from_their_parent_node() {
    const PARENT: &str = "0b9e3c52-7f0a-4d4e-9a51-3c1f8e2d6a70";
    let shared = |id, name, w| {
        let extra = format!(r#", "shared": true, "values": {{"w": "= {w}"}}"#);
        use_op(id, name, &extra)
    };
    let handle = definition("handle", &format!("[{}]", shared("screw", "leaf", "w")));
    let sash = definition("sash", &format!("[{}]", shared("handle", "handle", "w")));
    let root = definition(
        "root",
        &format!(
            "[{}, {}, {}]",
            repeat(2, &use_op("leaf", "sash", "")),
            shared("handle", "handle", "1 m"),
            shared("other", "handle", "2 m"),
        ),
    );
    let bundle = [leaf(), ("handle", handle), ("sash", sash)];
    let eval = evaluate(&root, &bundle).expect("evaluates");
    let children = eval.generated_children(PARENT);
    let sites: Vec<&str> = children.keys().map(String::as_str).collect();
    let keyed: Vec<&str> = sites.iter().copied().filter(|s| s.contains('/')).collect();
    assert_eq!(sites.len(), 4);
    assert_eq!(keyed.len(), 2);
    for (site, child) in &children {
        // As the same address spelled out.
        let steps: Vec<Step> = site
            .split('/')
            .map(|step| {
                let mut parts = step.split(':').map(str::to_string);
                Step {
                    op: parts.next().unwrap(),
                    keys: parts.collect(),
                }
            })
            .collect();
        assert_eq!(&GeneratedChild::new(PARENT, &steps).unwrap(), child);
        assert_eq!(child.use_site, *site);
    }
    // The pinned vector "shared use outside a repeat".
    assert_eq!(
        children["handle"].path,
        "689e3cfc-25c2-54fe-9c29-fd1fe410af8d"
    );
    assert_eq!(children["handle"].global_id, "1edZpy9S9K$fmf$H$a4A_D");
    // Sites whose child reads the same values give one evaluation, another value another, and
    // every site its own identity, its children's included.
    let child = |site: &str| &eval.shared_children()[site].1;
    assert_eq!(child(keyed[0]), child(keyed[1]));
    assert_eq!(child(keyed[0]), child("handle"));
    assert_ne!(child("other"), child("handle"));
    let screws: BTreeSet<String> = children
        .iter()
        .map(|(site, c)| {
            let below = child(site).generated_children(&c.path);
            assert_eq!(below.keys().collect::<Vec<_>>(), ["screw"]);
            below["screw"].path.clone()
        })
        .collect();
    assert_eq!(screws.len(), 4);
}

#[test]
fn an_address_needs_steps_of_well_formed_ids_and_keys() {
    let child = |steps: &[(&str, &[&str])]| {
        let steps: Vec<Step> = steps
            .iter()
            .map(|(op, keys)| Step {
                op: op.to_string(),
                keys: keys.iter().map(|k| k.to_string()).collect(),
            })
            .collect();
        GeneratedChild::new("p", &steps).map(|c| c.use_site)
    };
    assert_eq!(child(&[]), Err(IdentityError::NoSteps));
    assert_eq!(
        child(&[("a", &[]), ("b/c", &[])]),
        Err(IdentityError::OpId("b/c".into()))
    );
    assert_eq!(
        child(&[("a", &["k", "x~y"]), ("b", &[])]),
        Err(IdentityError::MalformedKey("x~y".into()))
    );
    assert_eq!(child(&[("a", &["k"]), ("b", &[])]), Ok("a:k/b".into()));
    // Not a UUID in the RFC 9562 form: no digit, a sign, misplaced hyphens, another length.
    for path in [
        "",
        "p",
        "0000000000000000000000000000000000000",
        "+0000000-0000-0000-0000-000000000000",
        "00000000-0000-0000-00000-00000000000",
        "é000000-0000-0000-0000-000000000000",
    ] {
        assert_eq!(global_id(path), None, "{path}");
    }
    assert_eq!(
        global_id("FFFFFFFF-FFFF-FFFF-FFFF-FFFFFFFFFFFF").as_deref(),
        Some("3$$$$$$$$$$$$$$$$$$$$$")
    );
}

#[test]
fn generated_type_outputs_follow_occurrence_outputs() {
    let root = definition(
        "root",
        &format!("[{}]", use_op("u", "leaf", r#", "shared": true"#)),
    );
    let child = definition("leaf", BLOCK).replace("IfcBuildingElementProxy","IfcMechanicalFastener")
        .replace(r#""inputs":"#, r#""ifc":{"type":{"NominalLength":"= 1 m / 0"},"occurrence":{"NominalDiameter":"= 1 m / 0"}}, "inputs":"#);
    for (doc, expected) in [
        (child.clone(), "occurrence/NominalDiameter"),
        (
            child.replace(r#""NominalDiameter":"= 1 m / 0""#, ""),
            "type/NominalLength",
        ),
    ] {
        let Err(Failure::Evaluation { path, .. }) = evaluate(&root, &[("leaf", doc)]) else {
            panic!("expected evaluation failure")
        };
        assert_eq!(path, format!("u#/ifc/{expected}"));
    }
}

/// Only a shared child evaluates its `ifc.type`, so an expression there that typing does not cover
/// yet loads, and is `unsupported` at the attribute where a shared `use` evaluates it.
#[test]
fn an_untyped_type_attribute_is_unsupported_when_shared() {
    for expr in ["length(1)", "range(3)", "sum(map([1], x => x))"] {
        let child = definition("leaf", BLOCK)
            .replace("ifcx-param/1.0", "ifcx-param/1.2")
            .replace("IfcBuildingElementProxy", "IfcFurniture")
            .replace(
                r#""inputs":"#,
                &format!(r#""ifc": {{"type": {{"ElementType": "= {expr}"}}}}, "inputs":"#),
            );
        evaluate(&child, &[]).expect("a root does not evaluate its ifc.type");
        let root = |shared: &str| {
            let root = definition("root", &format!("[{}]", use_op("u", "leaf", shared)));
            // The release that has `length` is the child's alone.
            assert!(root.contains("ifcx-param/1.0"));
            root
        };
        let bundle = [("leaf", child)];
        evaluate(&root(""), &bundle).expect("neither does an occurrence of its own");
        let root = root(r#", "shared": true"#);
        match evaluate(&root, &bundle) {
            Err(Failure::Unsupported { path, .. }) => assert_eq!(path, "u#/ifc/type/ElementType"),
            other => panic!("{expr}: {other:?}"),
        }
        let doc = load(&root, &bundle).expect("loads");
        let flex = doc.flex(&BTreeMap::new(), &[]);
        assert!(flex.evaluation().is_none(), "{expr}");
    }
}

#[test]
fn handedness_mirrored_propagates_to_root_nested_and_shared_child_body_keys() {
    use ifcx_param::definition::{Context, Handedness};

    let mirrored_ops = r#"[{"op": "block", "material": "= mat", "x": "= [0 m, if(handedness == \"mirrored\", 2 m, 1 m)]", "y": "= [0 m, 1 m]", "z": "= [0 m, 1 m]"}]"#;
    let leaf_doc = definition("leaf", mirrored_ops);
    let shared_doc = definition("sharedchild", mirrored_ops);
    let root_ops = format!(
        r#"[{{"op": "block", "material": "= mat", "x": "= [0 m, if(handedness == \"mirrored\", 3 m, 1 m)]", "y": "= [0 m, 1 m]", "z": "= [0 m, 1 m]"}}, {}, {}]"#,
        use_op("inline", "leaf", r#", "values": {"mat": "= mat"}"#),
        use_op(
            "child",
            "sharedchild",
            r#", "shared": true, "values": {"mat": "= mat"}"#
        )
    );
    let root_doc = definition("root", &root_ops);
    let doc = load(
        &root_doc,
        &[("leaf", leaf_doc), ("sharedchild", shared_doc)],
    )
    .expect("loads");
    let given = BTreeMap::from([("mat".to_string(), parse(r#"{"ref": "steel"}"#).unwrap())]);

    let eval_with = |handedness| {
        doc.definition()
            .evaluate_in(
                &given,
                &[],
                &Context {
                    handedness,
                    ..Context::default()
                },
                &|_: &str, _: &str| None,
            )
            .expect("evaluates")
    };
    let normal = eval_with(Handedness::Normal);
    let mirrored = eval_with(Handedness::Mirrored);

    assert_eq!(
        get(
            get(Some(mirrored.source_preimage()), "context"),
            "handedness"
        ),
        Some(&Value::String("mirrored".into()))
    );
    assert_ne!(
        normal.body_key("Body").unwrap(),
        mirrored.body_key("Body").unwrap()
    );
    let normal_x: Vec<Value> = body(&normal)
        .into_iter()
        .map(|r| get(get(Some(&r), "block"), "x").unwrap().clone())
        .collect();
    let mirrored_x: Vec<Value> = body(&mirrored)
        .into_iter()
        .map(|r| get(get(Some(&r), "block"), "x").unwrap().clone())
        .collect();
    assert_eq!(
        normal_x,
        vec![parse("[0, 1]").unwrap(), parse("[0, 1]").unwrap()]
    );
    assert_eq!(
        mirrored_x,
        vec![parse("[0, 3]").unwrap(), parse("[0, 2]").unwrap()]
    );

    let (_, shared_normal) = &normal.shared_children()["child"];
    let (_, shared_mirrored) = &mirrored.shared_children()["child"];
    assert_eq!(
        get(
            get(Some(shared_mirrored.source_preimage()), "context"),
            "handedness"
        ),
        Some(&Value::String("mirrored".into()))
    );
    assert_ne!(
        shared_normal.body_key("Body").unwrap(),
        shared_mirrored.body_key("Body").unwrap()
    );
    assert_eq!(
        get(get(Some(&body(shared_mirrored)[0]), "block"), "x"),
        Some(&parse("[0, 2]").unwrap())
    );
}

#[test]
fn cuts_sort_by_utf16_child_and_void_normalize_negative_zero_and_reject_non_finite() {
    use ifcx_param::definition::{Context, Cut};

    let doc = load(&definition("root", BLOCK), &[]).expect("loads");
    let given = BTreeMap::from([("mat".to_string(), parse(r#"{"ref": "steel"}"#).unwrap())]);
    let eye = |v: f64| {
        [
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [v, 0.0, 0.0, 1.0],
        ]
    };

    // In UTF-16 code units, U+10000 (surrogate 0xD800) sorts before U+FF00 (0xFF00),
    // opposite to UTF-8 scalar order. Same child breaks ties by void.
    let ctx = Context {
        cuts: vec![
            Cut {
                child: "\u{FF00}".into(),
                void: "b".into(),
                digest: ZEROS.into(),
                transform: eye(1.0),
            },
            Cut {
                child: "\u{10000}".into(),
                void: "\u{FF00}".into(),
                digest: ZEROS.into(),
                transform: eye(2.0),
            },
            Cut {
                child: "\u{10000}".into(),
                void: "\u{10000}".into(),
                digest: ZEROS.into(),
                transform: eye(-0.0),
            },
        ],
        ..Context::default()
    };
    let eval = doc
        .definition()
        .evaluate_in(&given, &[], &ctx, &|_: &str, _: &str| None)
        .expect("finite cuts evaluate");
    let cuts = match get(Some(eval.source_preimage()), "cuts") {
        Some(Value::Array(arr)) => arr,
        other => panic!("expected cuts array: {other:?}"),
    };
    let order: Vec<(&str, &str)> = cuts
        .iter()
        .map(|c| {
            (
                match get(Some(c), "child") {
                    Some(Value::String(s)) => s.as_str(),
                    _ => panic!("child"),
                },
                match get(Some(c), "void") {
                    Some(Value::String(s)) => s.as_str(),
                    _ => panic!("void"),
                },
            )
        })
        .collect();
    assert_eq!(
        order,
        vec![
            ("\u{10000}", "\u{10000}"),
            ("\u{10000}", "\u{FF00}"),
            ("\u{FF00}", "b"),
        ]
    );
    // `-0.0` normalizes to `+0.0` so preimage bytes equal an explicit `+0.0`.
    let mut pos_ctx = ctx.clone();
    pos_ctx.cuts[2].transform = eye(0.0);
    let pos_eval = doc
        .definition()
        .evaluate_in(&given, &[], &pos_ctx, &|_: &str, _: &str| None)
        .expect("positive zero evaluates");
    assert_eq!(eval.source_hash(), pos_eval.source_hash());
    assert_eq!(eval.body_key("Body"), pos_eval.body_key("Body"));

    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let bad_ctx = Context {
            cuts: vec![Cut {
                child: "opening".into(),
                void: "Void".into(),
                digest: ZEROS.into(),
                transform: eye(bad),
            }],
            ..Context::default()
        };
        let err = doc
            .definition()
            .evaluate_in(&given, &[], &bad_ctx, &|_: &str, _: &str| None)
            .unwrap_err();
        assert_eq!(
            err,
            Failure::Evaluation {
                code: "nonFinite",
                path: "#/inputs".into(),
                at: None,
                source: None,
            }
        );
    }
}

#[test]
fn cut_host_base_changes_source_hash_not_body_key() {
    use ifcx_param::definition::Context;

    let doc = load(&definition("root", BLOCK), &[]).expect("loads");
    let given = BTreeMap::from([("mat".to_string(), parse(r#"{"ref": "steel"}"#).unwrap())]);
    let base_a = format!("sha256-{}", "a".repeat(64));
    let base_b = format!("sha256-{}", "b".repeat(64));

    let eval_base = |base: Option<&str>| {
        doc.definition()
            .evaluate_in(
                &given,
                &[],
                &Context {
                    base: base.map(|d| BTreeMap::from([("BodyBase".to_string(), d.to_string())])),
                    ..Context::default()
                },
                &|_: &str, _: &str| None,
            )
            .expect("evaluates")
    };
    let none = eval_base(None);
    let a = eval_base(Some(&base_a));
    let b = eval_base(Some(&base_b));

    assert_eq!(get(Some(none.source_preimage()), "base"), None);
    let base = get(Some(a.source_preimage()), "base").expect("a base");
    assert_eq!(get(Some(base), "BodyBase"), Some(&Value::String(base_a)));
    assert_ne!(a.source_hash(), b.source_hash());
    assert_ne!(none.source_hash(), a.source_hash());

    let pre_a = a.body_key_preimage("Body").expect("Body key");
    assert_eq!(get(Some(pre_a), "base"), None);
    assert_eq!(none.body_key("Body"), a.body_key("Body"));
    assert_eq!(a.body_key("Body"), b.body_key("Body"));
}

#[test]
fn untaken_branch_slot_candidate_changes_body_key() {
    use ifcx_param::definition::Context;
    use ifcx_param::hash::value_digest;
    use ifcx_param::jcs::canonical_string;

    let canon_doc = |raw: &str| {
        let mut doc = parse(raw).expect("parses");
        if let Value::Object(m) = &mut doc {
            m.insert("form".into(), Value::String("canonical".into()));
        }
        let canon = canonical_string(&doc).expect("canonical");
        let digest = value_digest(&doc).expect("finite");
        (canon, digest)
    };

    let make_bracket = |version: &str, size_q: &str| {
        canon_doc(&format!(
            r#"{{
                "kind": "definition",
                "id": "example.org/test/bracket",
                "version": "{version}",
                "language": "ifcx-param/1.0",
                "class": "IfcDiscreteAccessory",
                "inputs": {{"s": {{"type": "length", "default": {{"q": "{size_q}", "u": "m"}}}}}},
                "representations": [{{"identifier": "Body", "ops": [{{"id": "b", "op": "block", "x": {{"op": "list", "args": [{{"op": "lit", "args": [0, {{"m": 1}}]}}, {{"op": "ref", "args": ["s"]}}]}}, "y": {{"op": "list", "args": [{{"op": "lit", "args": [0, {{"m": 1}}]}}, {{"op": "lit", "args": [1, {{"m": 1}}]}}]}}, "z": {{"op": "list", "args": [{{"op": "lit", "args": [0, {{"m": 1}}]}}, {{"op": "lit", "args": [1, {{"m": 1}}]}}]}}}}]}}]
            }}"#
        ))
    };
    let (b1_doc, b1_dig) = make_bracket("1.0.0", "0.1");
    let (b2_doc, b2_dig) = make_bracket("2.0.0", "0.2");

    let frame_raw = format!(
        r#"{{
            "kind": "definition",
            "id": "example.org/test/frame",
            "version": "1.0.0",
            "language": "ifcx-param/1.0",
            "class": "IfcBuildingElementProxy",
            "inputs": {{"br": {{"type": {{"slot": {{"class": "IfcDiscreteAccessory", "requires": {{}}}}}}, "default": {{"definition": "example.org/test/bracket@1.0.0", "digest": "{b1_dig}"}}}}}},
            "representations": [{{"identifier": "Body", "ops": [
                {{"id": "ok", "op": "block", "x": {{"op": "list", "args": [{{"op": "lit", "args": [0, {{"m": 1}}]}}, {{"op": "lit", "args": [1, {{"m": 1}}]}}]}}, "y": {{"op": "list", "args": [{{"op": "lit", "args": [0, {{"m": 1}}]}}, {{"op": "lit", "args": [1, {{"m": 1}}]}}]}}, "z": {{"op": "list", "args": [{{"op": "lit", "args": [0, {{"m": 1}}]}}, {{"op": "lit", "args": [1, {{"m": 1}}]}}]}}}},
                {{"id": "u", "op": "use", "when": {{"op": "lit", "args": [false]}}, "slot": "br", "values": {{}}}}
            ]}}]
        }}"#
    );
    let (frame_doc, frame_dig) = canon_doc(&frame_raw);

    let root_raw = format!(
        r#"{{
            "kind": "definition",
            "id": "example.org/test/holder",
            "version": "1.0.0",
            "language": "ifcx-param/1.0",
            "class": "IfcBuildingElementProxy",
            "inputs": {{"frame": {{"type": {{"slot": {{"class": "IfcBuildingElementProxy", "requires": {{}}}}}}, "default": {{"definition": "example.org/test/frame@1.0.0", "digest": "{frame_dig}"}}}}}},
            "representations": [{{"identifier": "Body", "ops": [{{"id": "mount", "op": "use", "slot": "frame"}}]}}]
        }}"#
    );
    let (root_doc, _) = canon_doc(&root_raw);
    let resolve = |pin: &str, dig: &str| -> Option<String> {
        match (pin, dig) {
            ("example.org/test/frame@1.0.0", d) if d == frame_dig => Some(frame_doc.clone()),
            ("example.org/test/bracket@1.0.0", d) if d == b1_dig => Some(b1_doc.clone()),
            ("example.org/test/bracket@2.0.0", d) if d == b2_dig => Some(b2_doc.clone()),
            _ => None,
        }
    };
    let loaded = Document::load_with(&root_doc, &resolve).expect("root loads");

    let eval_bracket = |ver: &str, b_dig: &str| {
        let slot_val = parse(&format!(
            r#"{{"definition": "example.org/test/frame@1.0.0", "digest": "{frame_dig}", "values": {{"br": {{"definition": "example.org/test/bracket@{ver}", "digest": "{b_dig}"}}}}}}"#
        ))
        .unwrap();
        let given = BTreeMap::from([("frame".to_string(), slot_val)]);
        loaded
            .definition()
            .evaluate_in(&given, &[], &Context::default(), &resolve)
            .expect("evaluates")
    };

    let e1 = eval_bracket("1.0.0", &b1_dig);
    let e2 = eval_bracket("2.0.0", &b2_dig);
    assert_eq!(e1.source_hash(), e2.source_hash());
    assert_ne!(e1.body_key("Body"), e2.body_key("Body"));
}
