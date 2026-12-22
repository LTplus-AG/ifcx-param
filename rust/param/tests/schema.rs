// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The schema check of `Definition::load` (`spec/wire-schemas.md`, Use): the probes of the
//! independent review of #27, each a schema-invalid document that used to load, and the walk's
//! depth near `limitJsonDepth`.

use ifcx_param::definition::{Definition, LoadError};
use ifcx_param::jcs::{canonical_string, parse, Value};

/// The crate's copies of the schemas are the spec's.
#[test]
fn the_embedded_schemas_are_the_specs() {
    assert_eq!(
        include_str!("../src/schema/package-1.schema.json"),
        include_str!("../../../spec/schemas/package-1.schema.json")
    );
    assert_eq!(
        include_str!("../src/schema/common-1.schema.json"),
        include_str!("../../../spec/schemas/common-1.schema.json")
    );
    assert_eq!(
        include_str!("../src/schema/definition-canonical-1.schema.json"),
        include_str!("../../../spec/schemas/definition-canonical-1.schema.json")
    );
    assert_eq!(
        include_str!("../src/schema/core-1.ifcx"),
        include_str!("../../../spec/schemas/core-1.ifcx")
    );
    assert_eq!(
        include_str!("../src/schema/generated-1.json"),
        include_str!("../../../spec/schemas/generated-1.json")
    );
}

const BASE: &str = r#"{"form": "canonical", "kind": "definition", "id": "example.org/test/box",
    "version": "1.0.0", "language": "ifcx-param/1.0",
    "inputs": {"w": {"type": "length", "default": {"q": "1", "u": "m"}},
        "mat": {"type": "material", "default": {"uri": "https://example.org/steel"}}},
    "representations": [{"identifier": "Body", "ops": [{"op": "block", "id": "b",
        "material": {"op": "ref", "args": ["mat"]},
        "x": {"op": "list", "args": [{"op": "lit", "args": [0, {"m": 1}]}, {"op": "ref", "args": ["w"]}]},
        "y": {"op": "list", "args": [{"op": "lit", "args": [0, {"m": 1}]}, {"op": "ref", "args": ["w"]}]},
        "z": {"op": "list", "args": [{"op": "lit", "args": [0, {"m": 1}]}, {"op": "ref", "args": ["w"]}]}}]}]}"#;

/// Loads a document; a failure is its one load error, found by the schema, the loader or both.
fn load(doc: &Value) -> Result<Definition, LoadError> {
    Definition::load(&canonical_string(doc).expect("canonical")).map_err(|errors| {
        assert_eq!(errors.len(), 1, "{errors:?}");
        errors[0].clone()
    })
}

/// The base document with `json` set at `path`, a list of member names from the root.
fn with(path: &[&str], json: &str) -> Value {
    let mut doc = parse(BASE).expect("parses");
    let (last, up) = path.split_last().expect("a path");
    let mut at = &mut doc;
    for k in up {
        let Value::Object(m) = at else {
            panic!("an object at {k}")
        };
        at = m
            .entry(k.to_string())
            .or_insert_with(|| Value::Object(Default::default()));
    }
    let Value::Object(m) = at else {
        panic!("an object")
    };
    m.insert(last.to_string(), parse(json).expect("probe JSON"));
    doc
}

/// The path of the load error a document gives.
fn rejected_at(doc: &Value) -> String {
    match load(doc) {
        Err(LoadError::Invalid {
            code: "load", path, ..
        }) => path,
        other => panic!("not a load error: {other:?}"),
    }
}

const AST: &str = r#"{"op": "lit", "args": ["x"]}"#;

/// The 14 probes of the review, each with the path of its load error.
#[test]
fn the_review_probes_are_load_errors() {
    assert!(load(&parse(BASE).expect("parses")).is_ok());
    let w = |m: &str| ["inputs", "w", m].map(String::from);
    let widget = format!(r#"{{"widget": {AST}}}"#);
    let probes: Vec<(Vec<String>, &str, &str)> = vec![
        (
            w("range").into(),
            r#"{"op": "ref", "args": ["w"]}"#,
            "/inputs/w/range",
        ),
        (w("range").into(), "[1, 2, 3]", "/inputs/w/range"),
        (w("label").into(), "5", "/inputs/w/label"),
        (w("label").into(), AST, "/inputs/w/label/args"),
        (w("uri").into(), r#""http://x.org/a""#, "/inputs/w/uri"),
        (
            w("displayUnit").into(),
            r#""furlong""#,
            "/inputs/w/displayUnit",
        ),
        (w("portCode").into(), r#""=x""#, "/inputs/w/portCode"),
        (w("part").into(), r#""w""#, "/inputs/w/part"),
        (
            w("ifcProperty").into(),
            r#"{"set": "Qto_A", "name": "X"}"#,
            "/inputs/w/ifcProperty/set",
        ),
        (
            w("ifcProperty").into(),
            r#"{"set": "Pset_A"}"#,
            "/inputs/w/ifcProperty/name",
        ),
        (
            vec!["properties".into()],
            r#"{"x::P": {"expr": {"op": "lit", "args": [1, {"m": 1}]},
                "ifcProperty": {"set": "Pset_A", "name": "X", "type": "x"}}}"#,
            "/properties/x::P/ifcProperty/type",
        ),
        (w("ui").into(), &widget, "/inputs/w/ui/widget"),
        (
            ["inputs", "mat", "default"].map(String::from).into(),
            r#"{"uri": "steel"}"#,
            "/inputs/mat/default/uri",
        ),
        (
            vec!["checks".into()],
            r#"{"c": {"expr": {"op": "lit", "args": [true]}, "severity": "error", "message": 5}}"#,
            "/checks/c/message",
        ),
        (
            vec!["enums".into()],
            r#"{"e": [{"id": "a", "code": 5}]}"#,
            "/enums/e/0/code",
        ),
        (
            vec!["tables".into()],
            r#"{"t": {"catalog": 5}}"#,
            "/tables/t/catalog",
        ),
        (
            vec!["properties".into()],
            r#"{"x::P": {"expr": {"op": "lit", "args": [1, {"m": 1}]}, "displayUnit": "furlong"}}"#,
            "/properties/x::P/displayUnit",
        ),
        // A height states no width, on a CABLE port too, which may omit `size`.
        (
            vec!["interface".into()],
            r#"{"ports": {"p": {"frame": {}, "domain": "CABLE", "flow": "SINK",
                "height": {"op": "lit", "args": [1, {"m": 1}]}}}}"#,
            "/interface/ports/p/size",
        ),
        (vec!["label".into()], AST, "/label/args"),
    ];
    for (path, json, want) in probes {
        let path: Vec<&str> = path.iter().map(String::as_str).collect();
        assert_eq!(rejected_at(&with(&path, json)), want, "{path:?} = {json}");
    }
    // `allowed` and `range` together.
    let mut both = with(
        &["inputs", "w", "range"],
        r#"[{"q": "0", "u": "m"}, {"q": "2", "u": "m"}]"#,
    );
    let Value::Object(top) = &mut both else {
        panic!()
    };
    let Some(Value::Object(inputs)) = top.get_mut("inputs") else {
        panic!()
    };
    let Some(Value::Object(w)) = inputs.get_mut("w") else {
        panic!()
    };
    w.insert(
        "allowed".into(),
        parse(r#"[{"q": "1", "u": "m"}]"#).expect("parses"),
    );
    assert_eq!(rejected_at(&both), "/inputs/w");
}

/// An expression nested to the document depth limit walks without exhausting the stack, on
/// every target: the schema passes it and the loader's `limitAstDepth` refuses it.
#[test]
fn a_document_at_the_depth_limit_walks() {
    let mut expr = r#"{"op": "lit", "args": [1, {"m": 1}]}"#.to_string();
    for _ in 0..296 {
        expr = format!(r#"{{"op": "neg", "args": [{expr}]}}"#);
    }
    let doc = with(
        &["derived"],
        &format!(r#"{{"d": {{"type": "length", "expr": {expr}}}}}"#),
    );
    match load(&doc) {
        Err(LoadError::Invalid { code, .. }) => assert_eq!(code, "limitAstDepth"),
        other => panic!("not limitAstDepth: {other:?}"),
    }
}

/// The crate's copy of the allowlist is the spec's.
#[test]
fn the_embedded_allowlist_is_the_specs() {
    assert_eq!(
        include_str!("../src/definition/settable-attributes.json"),
        include_str!("../../../spec/settable-attributes.json")
    );
}

/// The base document as an `IfcDoor` with `ifc` set to `json`.
fn door(json: &str) -> Value {
    let mut doc = with(&["ifc"], json);
    let Value::Object(top) = &mut doc else {
        panic!()
    };
    top.insert("class".into(), Value::String("IfcDoor".into()));
    doc
}

fn lit(s: &str) -> String {
    format!(r#"{{"op": "lit", "args": ["{s}"]}}"#)
}

/// Only keys on the class's allowlist are settable (`spec/settable-attributes.md`, rule 4);
/// `label` and `description` are member metadata.
#[test]
fn ifc_keys_follow_the_allowlist() {
    let text = r#"{"label": {"en": "Door"}, "description": {"en": "d"}}"#;
    let ok = door(&format!(
        r#"{{"type": {{"ElementType": {}}}, "occurrence": {}}}"#,
        lit("x"),
        text
    ));
    assert!(load(&ok).is_ok());
    let owned = door(&format!(r#"{{"type": {{"Name": {}}}}}"#, lit("x")));
    assert_eq!(rejected_at(&owned), "/ifc/type/Name");
    let unknown = door(&format!(r#"{{"occurrence": {{"Colour": {}}}}}"#, lit("x")));
    assert_eq!(rejected_at(&unknown), "/ifc/occurrence/Colour");
    // `OverallHeight` is an occurrence attribute of IfcDoor, not one of IfcDoorType.
    let wrong_node = door(r#"{"type": {"OverallHeight": {"op": "ref", "args": ["w"]}}}"#);
    assert_eq!(rejected_at(&wrong_node), "/ifc/type/OverallHeight");
    let classless = with(
        &["ifc"],
        &format!(r#"{{"occurrence": {{"Tag": {}}}}}"#, lit("x")),
    );
    assert_eq!(rejected_at(&classless), "/ifc/occurrence/Tag");
}

/// A literal enumeration value must be a member in a schema that covers the class (rule 6,
/// provisional open item 7); a computed one is checked at evaluation.
#[test]
fn literal_enumeration_values_are_members() {
    let set = |v: &str| door(&format!(r#"{{"type": {{"OperationType": {v}}}}}"#));
    assert!(load(&set(&lit("SINGLE_SWING_LEFT"))).is_ok());
    // An IFC4.3 member loads: IfcDoor is covered in IFC4X3_ADD2 too.
    assert!(load(&set(&lit("LIFTING_HORIZONTAL"))).is_ok());
    assert_eq!(
        rejected_at(&set(&lit("SIDEWAYS"))),
        "/ifc/type/OperationType"
    );
    // A member of another enumeration is not one.
    assert_eq!(
        rejected_at(&set(&lit("WASHHANDBASIN"))),
        "/ifc/type/OperationType"
    );
    let computed = door(
        r#"{"occurrence": {"PredefinedType": {"op": "concat", "args": [{"op": "lit", "args": ["DO"]}, {"op": "lit", "args": ["OR"]}]}}}"#,
    );
    assert!(load(&computed).is_ok());
}

/// A literal `IfcPositiveLengthMeasure` of zero or below is the load error `ifcBound`, on either
/// node; a positive one loads, and a computed one is tested at evaluation.
#[test]
fn literal_positive_measures_are_above_zero() {
    let set = |class: &str, node: &str, name: &str, v: &str| {
        let mut doc = door(&format!(r#"{{"{node}": {{"{name}": {v}}}}}"#));
        let Value::Object(top) = &mut doc else {
            panic!()
        };
        top.insert("class".into(), Value::String(class.into()));
        doc
    };
    let length = |v: &str| format!(r#"{{"op": "lit", "args": [{v}, {{"m": 1}}]}}"#);
    let code = |doc: &Value| {
        let e = load(doc).unwrap_err();
        (e.registry_code(), e.path().to_string())
    };
    for v in ["0", "-0.9"] {
        assert_eq!(
            code(&set("IfcDoor", "occurrence", "OverallWidth", &length(v))),
            ("ifcBound", "/ifc/occurrence/OverallWidth".into())
        );
        assert_eq!(
            code(&set(
                "IfcMechanicalFastener",
                "type",
                "NominalLength",
                &length(v)
            )),
            ("ifcBound", "/ifc/type/NominalLength".into())
        );
    }
    assert!(load(&set(
        "IfcDoor",
        "occurrence",
        "OverallWidth",
        &length("5e-324")
    ))
    .is_ok());
    let negated = format!(r#"{{"op": "neg", "args": [{}]}}"#, length("1"));
    assert!(load(&set("IfcDoor", "occurrence", "OverallWidth", &negated)).is_ok());
}

/// Alternatives nested near the document depth limit, a `switch` in each case of the one above,
/// open a probe scope per level and still fit the stack on every target, passing or failing.
/// Loading and evaluating them walk the op graph without recursion.
#[test]
fn alternatives_nested_to_the_depth_limit_walk() {
    on_a_small_stack(|| {
        let nested = |leaf: &str| {
            let on = r#"{"op": "lit", "args": [{"enum": "E", "member": "a"}]}"#;
            let mut op = leaf.to_string();
            for i in 0..290 {
                op = format!(
                    r#"{{"op": "switch", "id": "s{i}", "on": {on}, "cases": {{"a": {op}}}}}"#
                );
            }
            let mut doc = with(
                &["representations"],
                &format!(r#"[{{"identifier": "Body", "ops": [{op}]}}]"#),
            );
            if let Value::Object(m) = &mut doc {
                m.insert("enums".into(), parse(r#"{"E": [{"id": "a"}]}"#).unwrap());
            }
            doc
        };
        let passing = load(&nested(r#"{"op": "group", "id": "g", "ops": []}"#)).expect("loads");
        let values = [("mat".to_string(), parse(r#"{"ref": "m"}"#).unwrap())].into();
        let eval = passing.evaluate(&values, &[]).expect("evaluates");
        assert_eq!(
            canonical_string(&eval.records()).unwrap(),
            r#"{"representations":{}}"#
        );
        let failing = rejected_at(&nested(r#"{"op": "group", "id": "g", "ops": 5}"#));
        assert!(failing.ends_with("/cases/a/ops"), "{failing}");
    });
}

/// Runs `f` on a 1 MB stack, a Windows main thread's size, natively. wasm32-wasip1 has no
/// threads, so there `f` runs on the engine's default stack.
fn on_a_small_stack(f: impl FnOnce() + Send) {
    if cfg!(target_family = "wasm") {
        return f();
    }
    std::thread::scope(|s| {
        let t = std::thread::Builder::new().stack_size(1 << 20);
        let joined = t.spawn_scoped(s, f).expect("a thread").join();
        joined.unwrap_or_else(|e| std::panic::resume_unwind(e))
    })
}

/// `repeat` nests the densest: its body is an `anyOf` directly under the op, so each JSON level
/// opens a probe. 594 of them put the document at depth 599, under `limitJsonDepth`, and load
/// and evaluate on a small stack.
#[test]
fn repeats_nested_to_the_depth_limit_walk() {
    on_a_small_stack(|| {
        let nested = |leaf: &str| {
            let mut op = leaf.to_string();
            for i in 0..594 {
                op = format!(
                    r#"{{"op": "repeat", "id": "r{i}", "count": {{"op": "lit", "args": [1]}}, "max": 1, "index": "i{i}", "body": {op}}}"#
                );
            }
            with(
                &["representations"],
                &format!(r#"[{{"identifier": "Body", "ops": [{op}]}}]"#),
            )
        };
        let passing = load(&nested(r#"{"op": "group", "id": "g", "ops": []}"#)).expect("loads");
        let values = [("mat".to_string(), parse(r#"{"ref": "m"}"#).unwrap())].into();
        let eval = passing.evaluate(&values, &[]).expect("evaluates");
        assert_eq!(
            canonical_string(&eval.records()).unwrap(),
            r#"{"representations":{}}"#
        );
        let failing = rejected_at(&nested(r#"{"op": "group", "id": "g", "ops": 5}"#));
        assert!(failing.ends_with("/body/body/ops"), "{failing}");
    });
}

/// A slot input's `requires.inputs` nests input types, each an `anyOf`, four JSON levels apart:
/// 148 of them put the document at depth 597.
#[test]
fn slot_inputs_nested_to_the_depth_limit_walk() {
    on_a_small_stack(|| {
        let nested = |leaf: &str| {
            let mut ty = leaf.to_string();
            for _ in 0..148 {
                ty = format!(
                    r#"{{"slot": {{"class": "IfcDoor", "requires": {{"inputs": {{"a": {ty}}}}}}}}}"#
                );
            }
            let default = r#"{"definition": "example.org/test/handle@1.0.0", "digest": "sha256-0000000000000000000000000000000000000000000000000000000000000000", "values": {}}"#;
            with(
                &["inputs", "s"],
                &format!(r#"{{"type": {ty}, "default": {default}}}"#),
            )
        };
        // It passes the schema; a slot type in `requires.inputs` is then a load error.
        let passing = nested(r#""length""#);
        match load(&passing) {
            Err(LoadError::Invalid { path, .. }) => {
                assert_eq!(path, "/inputs/s/type/slot/requires/inputs/a")
            }
            other => panic!("{other:?}"),
        }
        let failing = rejected_at(&nested("5"));
        assert!(
            failing.contains("/requires/inputs/a/slot/requires/inputs/a"),
            "{failing}"
        );
    });
}

/// A document that fails deep inside nested alternatives is rejected in one detail pass over
/// it: the rerun for detail does not probe each level's subtree again, which made the time grow
/// with depth times size.
#[test]
fn a_failure_deep_in_alternatives_is_found_once() {
    let on = r#"{"op": "lit", "args": [{"enum": "E", "member": "a"}]}"#;
    let group = r#"{"op": "group", "ops": []}"#;
    let many = vec![group; 4000].join(", ");
    let mut op = format!(
        r#"{{"op": "group", "id": "x", "ops": [{many}, {{"op": "group", "id": "bad", "ops": 5}}]}}"#
    );
    for i in 0..200 {
        op = format!(r#"{{"op": "switch", "id": "s{i}", "on": {on}, "cases": {{"a": {op}}}}}"#);
    }
    let mut doc = with(
        &["representations"],
        &format!(r#"[{{"identifier": "Body", "ops": [{op}]}}]"#),
    );
    if let Value::Object(top) = &mut doc {
        let enums = parse(r#"{"E": [{"id": "a"}]}"#).expect("parses");
        top.insert("enums".into(), enums);
    }
    let started = std::time::Instant::now();
    let path = rejected_at(&doc);
    assert!(path.ends_with("/ops/4000/ops"), "{path}");
    // About 0.2 s unoptimised once; the walk that re-probed each level took 17 s.
    let took = started.elapsed();
    assert!(took.as_secs() < 4, "{took:?}");
}
