// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `element` op (`spec/ops.md`, Child elements): where its child is, what the record of the instance
//! says of it, and what it changes of the hashes around it. The load rules, the order of evaluation, the
//! records and the limits are in `spec/vectors`.

mod common;

use common::{canon, entries, get, object, text, NoKernel, ZEROS};
use ifcx_param::definition::{Bake, Evaluation};
use ifcx_param::document::Document;
use ifcx_param::identity::{GeneratedChild, Step};

/// A source definition `example.org/test/<name>@1.0.0` of 1.1 with a length input `w` (1 m), a material
/// input `mat`, and `ops` as its `Body`.
fn with(name: &str, ops: &str) -> String {
    format!(
        r#"{{"form": "source", "kind": "definition", "id": "example.org/test/{name}",
        "version": "1.0.0", "language": "ifcx-param/1.1", "class": "IfcStair",
        "inputs": {{"w": {{"type": "length", "default": {{"q": "1", "u": "m"}}}},
            "mat": {{"type": "material", "default": {{"uri": "https://example.org/steel"}}}}}},
        "representations": [{{"identifier": "Body", "ops": {ops}}}]}}"#
    )
}

fn block(id: &str) -> String {
    format!(
        r#"{{"op": "block", "id": "{id}", "material": "= mat", "x": "= [0 m, w]", "y": "= [0 m, 2 m]", "z": "= [0 m, 3 m]"}}"#
    )
}

fn element(id: &str, extra: &str, ops: &str) -> String {
    format!(
        r#"{{"op": "element", "id": "{id}", "class": "IfcStairFlight"{extra},
        "representations": [{{"identifier": "Body", "ops": [{ops}]}}]}}"#
    )
}

fn used(id: &str, extra: &str) -> String {
    format!(
        r#"{{"op": "use", "id": "{id}", "values": {{"mat": "= mat"}}, "ref": {{"definition": "example.org/test/leaf@1.0.0", "digest": "{ZEROS}"}}{extra}}}"#
    )
}

/// A `leaf` that holds a block and an element `cap`.
fn leaf() -> (&'static str, String) {
    let ops = format!("[{}, {}]", block("b"), element("cap", "", &block("c")));
    ("leaf", with("leaf", &ops))
}

fn evaluate(ops: &str) -> Evaluation {
    evaluate_with(ops, r#"{"mat": {"ref": "steel"}}"#)
}

fn evaluate_with(ops: &str, values: &str) -> Evaluation {
    let doc = common::load(&with("root", ops), &[leaf()]).expect("loads");
    doc.definition()
        .evaluate_with(&object(values), &[], &common::resolver(&[leaf()]))
        .expect("evaluates")
}

fn bake(e: &Evaluation) -> Bake {
    e.bake(&mut NoKernel).expect("bakes")
}

fn derived(e: &Evaluation) -> ifcx_param::jcs::Value {
    let stamp = ifcx_param::definition::Stamp {
        inputs_hash: ZEROS,
        evaluator: "ifcx-param@0.0.0",
    };
    e.derived(&bake(e), stamp)
}

fn names(v: Option<&ifcx_param::jcs::Value>) -> Vec<&str> {
    entries(v).into_iter().map(|(k, _)| k.as_str()).collect()
}

/// Each child is in the children of the node around it, at the name and the path a shared `use` there
/// would have, and the use sites of the instance lead through the elements.
#[test]
fn a_child_stands_at_its_address() {
    let inner = format!("{}, {}", block("t"), used("bracket", r#", "shared": true"#));
    let flight = element("flight", "", &element("tread", "", &inner));
    let e = evaluate(&format!("[{flight}, {}]", used("side", "")));
    let sites: Vec<_> = e.shared_children().keys().cloned().collect();
    assert_eq!(sites, ["flight", "side/cap"]);
    let (_, flight) = &e.shared_children()["flight"];
    let (_, tread) = &flight.shared_children()["tread"];
    let (_, bracket) = &tread.shared_children()["bracket"];
    assert_eq!(
        flight.element().map(|f| f.class.as_str()),
        Some("IfcStairFlight")
    );
    assert!(bracket.element().is_none());

    let root = "5d3a0e8c-6a39-5d0e-9d0c-0f6d2a1f7c11";
    let named = |parent: &str, id: &str| {
        let steps = [Step {
            op: id.into(),
            keys: Vec::new(),
        }];
        GeneratedChild::new(parent, &steps)
            .expect("an address")
            .path
    };
    let at = named(&named(&named(root, "flight"), "tread"), "bracket");
    let children = tread.generated_children(&named(&named(root, "flight"), "tread"));
    assert_eq!(children["bracket"].path, at);
    // An element uses no definition, but is a step of the site of one in it.
    let uses = get(e.source_preimage(), "uses");
    assert_eq!(names(uses), ["flight/tread/bracket", "side"]);
}

/// The record of the instance lists the baked nodes of its elements under their names, and not those of a
/// shared child in one, which has a record of its own. That record takes no part of it back.
#[test]
fn the_record_of_the_instance_covers_its_elements() {
    let inner = format!("{}, {}", block("t"), used("bracket", r#", "shared": true"#));
    let flight = element("flight", "", &element("tread", "", &inner));
    let e = evaluate(&format!("[{}, {flight}, {}]", block("b"), used("side", "")));
    let record = derived(&e);
    let output = get(&record, "outputDigest");
    assert_eq!(
        names(output),
        ["Body", "flight/tread/Body", "side~cap/Body"]
    );
    ifcx_param::definition::check_record(&record).expect("a record a reader takes");
    let (_, flight) = &e.shared_children()["flight"];
    let (_, tread) = &flight.shared_children()["tread"];
    let (_, bracket) = &tread.shared_children()["bracket"];
    let record = derived(bracket);
    assert_eq!(names(get(&record, "outputDigest")), ["Body", "cap/Body"]);
}

/// The `Body` of the instance does not read what only an element does, so its key leaves that out. The
/// record covers it, so the `sourceHash` has it.
#[test]
fn an_element_is_in_no_body_key() {
    let fixed = block("b").replace("[0 m, w]", "[0 m, 1 m]");
    let e = evaluate(&format!(
        "[{fixed}, {}]",
        element("flight", "", &block("t"))
    ));
    let read =
        |v: Option<&ifcx_param::jcs::Value>| names(v.and_then(|v| get(v, "values"))).join(" ");
    assert_eq!(read(Some(e.source_preimage())), "mat w");
    assert_eq!(read(e.body_key_preimage("Body")), "mat");
    let (_, flight) = &e.shared_children()["flight"];
    assert!(flight.body_key("Body").is_none());
}

/// A definition whose output is only elements has no `Body` of its own, and an element without one is a
/// child all the same.
#[test]
fn an_element_can_be_all_there_is() {
    let empty = r#"{"op": "element", "id": "none", "class": "IfcMember"}"#;
    let e = evaluate(&format!(
        "[{}, {empty}]",
        element("flight", "", &block("t"))
    ));
    assert_eq!(canon(&e.records()), r#"{"representations":{}}"#);
    let baked = bake(&e);
    assert!(baked.children().is_empty());
    assert_eq!(e.shared_children().len(), 2);
    assert_eq!(names(get(&derived(&e), "outputDigest")), ["flight/Body"]);
}

/// A flex result shows a child with its class in place of a `sourceHash`.
#[test]
fn a_flex_result_shows_the_child() {
    let extra = r#", "material": "= mat", "properties": {"bsi::ifc::prop::Width": "= w"}, "ifc": {"Tag": "t"}"#;
    let source = with(
        "root",
        &format!("[{}]", element("flight", extra, &block("t"))),
    );
    let doc = Document::load(&source).expect("loads");
    let flex = doc.flex(&object(r#"{"w": 2}"#), &["Body".to_string()]);
    let json = flex.to_json();
    let child = get(&json, "sharedChildren")
        .and_then(|c| get(c, "flight"))
        .expect("a child");
    assert_eq!(text(get(child, "class").unwrap()), "IfcStairFlight");
    assert_eq!(
        canon(get(child, "material").unwrap()),
        r#"{"uri":"https://example.org/steel"}"#
    );
    assert_eq!(
        canon(get(child, "properties").unwrap()),
        r#"{"bsi::ifc::prop::Width":2}"#
    );
    assert_eq!(
        canon(get(child, "ifc").unwrap()),
        r#"{"occurrence":{"Tag":"t"}}"#
    );
    assert!(get(child, "sourceHash").is_none());
}
