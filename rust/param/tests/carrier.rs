// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Carrier composition and value resolution of an occurrence (`spec/value-resolution.md`):
//! what [`Composition::new`] composes or refuses, and [`Definition::evaluate_node`] through the
//! public API. `spec/vectors/resolution.json` covers the resolution table and its diagnostics.

use std::collections::BTreeMap;

use ifcx_param::carrier::{Composition, CompositionError, Node, NodeFailure, REF};
use ifcx_param::definition::Definition;
use ifcx_param::document::Document;
use ifcx_param::jcs::{parse, Value};

const PIN: &str = "example.org/test/box@1.0.0";
const WIDTH: &str = "ifcxparam::value::org.example::test.box::w";
const MAT: &str = "ifcxparam::value::org.example::test.box::mat";

/// A box of width `w`, from 0.1 m to 1 m, an instance-scoped input.
fn definition() -> Document {
    let text = r#"{"form": "source", "kind": "definition", "id": "example.org/test/box",
        "version": "1.0.0", "language": "ifcx-param/1.0", "class": "IfcBuildingElementProxy",
        "inputs": {
            "w": {"type": "length", "scope": "instance", "default": {"q": "0.5", "u": "m"},
                "range": [{"q": "0.1", "u": "m"}, {"q": "1", "u": "m"}]},
            "mat": {"type": "material", "default": {"uri": "https://example.org/steel"}}},
        "representations": [{"identifier": "Body", "ops": [{"op": "block", "material": "= mat",
            "x": "= [0 m, w]", "y": "= [0 m, 1 m]", "z": "= [0 m, 1 m]"}]}]}"#;
    Document::load(text).expect("loads")
}

fn reference() -> Value {
    let digest = format!("sha256-{}", "0".repeat(64));
    parse(&format!(
        r#"{{"definition": "{PIN}", "digest": "{digest}"}}"#
    ))
    .unwrap()
}

fn node(attributes: &[(&str, Value)], inherits: &[(&str, &str)]) -> Node {
    Node {
        attributes: attributes
            .iter()
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect(),
        inherits: inherits
            .iter()
            .map(|(e, t)| (e.to_string(), t.to_string()))
            .collect(),
    }
}

/// A type node `type` that pins the box and holds its material, and an occurrence `occ` with
/// `own` attributes.
fn typed(own: &[(&str, Value)]) -> BTreeMap<String, Node> {
    let material = parse(r#"{"ref": "steel"}"#).unwrap();
    BTreeMap::from([
        (
            "type".into(),
            node(&[(REF, reference()), (MAT, material)], &[]),
        ),
        ("occ".into(), node(own, &[("boxType", "type")])),
    ])
}

fn evaluate(nodes: &BTreeMap<String, Node>) -> Result<(), NodeFailure> {
    let composition = Composition::new(nodes, "occ").expect("composes");
    assert_eq!(composition.pin(), Ok(PIN));
    let doc = definition();
    let def: &Definition = doc.definition();
    def.evaluate_node(&composition, &["Body".to_string()])
        .map(|_| ())
}

#[test]
fn an_occurrence_resolves_through_its_type_node() {
    assert_eq!(evaluate(&typed(&[])), Ok(()));
    assert_eq!(evaluate(&typed(&[(WIDTH, Value::Number(0.8))])), Ok(()));
}

/// A value an own key holds is tested at step 4 and the failure names that key.
#[test]
fn an_own_value_outside_its_range_fails_at_its_key() {
    let Err(NodeFailure::Value(e)) = evaluate(&typed(&[(WIDTH, Value::Number(1.5))])) else {
        panic!("a value failure")
    };
    assert_eq!(
        (
            e.kind,
            e.code,
            e.path.as_deref(),
            e.node.as_str(),
            e.attribute.as_str()
        ),
        ("evaluation", "range", Some("#/inputs/w"), "occ", WIDTH)
    );
}

/// Validation errors leave the instance not evaluable, every one reported.
#[test]
fn every_validation_error_is_reported() {
    let own = [
        (WIDTH, Value::String("wide".into())),
        ("ifcxparam::value::org.example::test.box::nope", Value::Null),
    ];
    let Err(NodeFailure::NotEvaluable(errors)) = evaluate(&typed(&own)) else {
        panic!("not evaluable")
    };
    let mut got: Vec<_> = errors.iter().map(|e| (e.code, e.node.as_str())).collect();
    got.sort();
    assert_eq!(got, [("undeclaredKey", "occ"), ("valueType", "occ")]);
}

#[test]
fn an_occurrence_without_a_ref_is_outside_value_resolution() {
    let nodes = BTreeMap::from([("occ".into(), node(&[(WIDTH, Value::Number(0.5))], &[]))]);
    assert_eq!(
        Composition::new(&nodes, "occ").err(),
        Some(CompositionError::Outside)
    );
}

#[test]
fn two_type_edges_and_a_missing_node_are_unsupported() {
    let mut nodes = typed(&[]);
    nodes.insert(
        "occ".into(),
        node(&[], &[("boxType", "type"), ("otherType", "type")]),
    );
    let unsupported = |n: &BTreeMap<String, Node>| {
        matches!(
            Composition::new(n, "occ"),
            Err(CompositionError::Unsupported(_))
        )
    };
    assert!(unsupported(&nodes));
    nodes.insert("occ".into(), node(&[], &[("boxType", "gone")]));
    assert!(unsupported(&nodes));
}

/// A chain of `n` edges from `occ`, the last node holding the `ref`.
fn chain(n: usize) -> BTreeMap<String, Node> {
    let mut nodes = BTreeMap::new();
    for i in 0..n {
        let name = if i == 0 {
            "occ".into()
        } else {
            format!("n{i}")
        };
        nodes.insert(name, node(&[], &[("next", &format!("n{}", i + 1))]));
    }
    nodes.insert(format!("n{n}"), node(&[(REF, reference())], &[]));
    nodes
}

/// Composition goes eight edges deep: a node nine edges below the occurrence is unsupported,
/// however many shorter paths reach it first.
#[test]
fn composition_goes_eight_edges_deep() {
    assert!(Composition::new(&chain(8), "occ").is_ok());
    assert!(matches!(
        Composition::new(&chain(9), "occ"),
        Err(CompositionError::Unsupported(_))
    ));
    // `occ` reaches `n7` (with `n8` below it) through `a` at depth 1, then through the chain
    // at depth 7: `n8` is eight edges deep. One edge more in the chain puts it at nine.
    for (start, ok) in [("n1", true), ("n0", false)] {
        let mut nodes = chain(8);
        nodes.insert("n0".into(), node(&[], &[("next", "n1")]));
        nodes.insert("occ".into(), node(&[], &[("a", "n7"), ("b", start)]));
        assert_eq!(Composition::new(&nodes, "occ").is_ok(), ok, "{start}");
    }
}

/// Another definition, or another version, than the one the composition pins refuses it.
#[test]
fn another_definition_refuses_the_composition() {
    let nodes = typed(&[]);
    let composition = Composition::new(&nodes, "occ").expect("composes");
    let canonical = definition().canonical().to_string();
    assert_eq!(canonical.matches("1.0.0").count(), 1, "the version only");
    for (from, to) in [
        ("example.org/test/box", "example.org/test/other"),
        ("1.0.0", "1.1.0"),
    ] {
        let other = Document::load(&canonical.replace(from, to)).expect("loads");
        assert_eq!(
            other.definition().evaluate_node(&composition, &[]),
            Err(NodeFailure::OtherDefinition(PIN.into())),
            "{to}"
        );
    }
}
