// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Contexts and outputs (`spec/context.md`): what binds one, what a surrounding gives, and what an
//! editor and the record see of them. The load rules, the failures, the hashes and the limits are in
//! `spec/vectors`, and what a file binds is in `tests/layer.rs`.

mod common;

use std::collections::BTreeMap;

use common::{canon, get, resolver, text};
use ifcx_param::definition::{Context, HostNode, Surroundings};
use ifcx_param::document::{Document, Flex};
use ifcx_param::jcs::{parse, Value};

/// A definition with a host, a view cut and two outputs. `more` is further members.
fn source(more: &str) -> String {
    format!(
        r#"{{"form": "source", "kind": "definition", "id": "example.org/test/reveal",
        "version": "1.0.0", "language": "ifcx-param/1.1", "class": "IfcDoor",
        "enums": {{"Face": ["front", "back"]}}, "inputs": {{}},
        "context": {{
            "host": {{"from": "parent", "class": ["IfcWall", "IfcSlab"], "provides": {{
                "thickness": {{"type": "length", "from": {{"output": "t", "attribute": "a::Width"}}}},
                "rating": {{"type": "integer"}}, "face": {{"type": {{"enum": "Face"}}}},
                "tag": {{"type": "string", "from": {{"attribute": "a::Tag"}}}}}}}},
            "cut": {{"kind": "viewCut", "provides": {{"height": {{"type": "length"}}}}}}}},
        "derived": {{"depth": {{"type": "length", "expr": "= if(isBound(host), host.thickness, 0.1 m)"}}}},
        "interface": {{"outputs": {{"depth": {{"type": "length", "expr": "= depth"}},
            "face": {{"type": {{"enum": "Face"}}, "expr": "= if(isBound(host), host.face, Face.back)"}}}}}},
        "representations": [{{"identifier": "Body", "ops": [{{"op": "block", "x": "= [0 m, 1 m]", "y": "= [0 m, depth]", "z": "= [0 m, 1 m]"}}]}}]{more}}}"#
    )
}

fn load() -> Document {
    Document::load(&source("")).expect("loads")
}

fn json(text: &str) -> Value {
    parse(text).expect("test JSON")
}

fn flex(document: &Document, context: &str) -> Flex {
    let context = document.context(&json(context)).expect("binds");
    let none = |_: &str, _: &str| None;
    document.flex_in(&BTreeMap::new(), &["Body".to_string()], &context, &none)
}

#[test]
fn an_editor_binds_contexts_and_reads_the_outputs() {
    let document = load();
    let declared = document.describe();
    let host = get(get(&declared, "context").expect("declared"), "host");
    assert_eq!(get(host.expect("host"), "from").map(text), Some("parent"));

    let bound = r#"{"host": {"thickness": {"q": "300", "u": "mm"}, "face": {"enum": "Face", "member": "front"}}}"#;
    for (context, outputs, hashed) in [
        ("null", r#"{"depth":0.1,"face":"back"}"#, "{}"),
        (r#"{"host": null}"#, r#"{"depth":0.1,"face":"back"}"#, "{}"),
        (
            bound,
            r#"{"depth":0.3,"face":"front"}"#,
            r#"{"host":{"face":"front","thickness":0.3}}"#,
        ),
    ] {
        let flexed = flex(&document, context);
        let evaluation = flexed.evaluation().expect("evaluates");
        assert_eq!(evaluation.outputs().map(canon).as_deref(), Some(outputs));
        let source = evaluation.source_preimage();
        assert_eq!(canon(get(source, "context").expect("a context")), hashed);
        for shown in [flexed.to_json(), flexed.values_json(1000)] {
            assert_eq!(get(&shown, "outputs").map(canon).as_deref(), Some(outputs));
        }
    }
}

#[test]
fn a_context_binds_only_what_is_declared() {
    let document = load();
    for (context, at) in [
        (r#"{"wall": {}}"#, "/wall"),
        (r#"{"host": 1}"#, "/host"),
        (
            r#"{"host": {"width": {"q": "1", "u": "m"}}}"#,
            "/host/width",
        ),
        (r#"{"host": {"thickness": 1}}"#, "/host/thickness"),
        (
            r#"{"host": {"thickness": {"q": "1", "u": "deg"}}}"#,
            "/host/thickness",
        ),
        (
            r#"{"host": {"face": {"enum": "Face", "member": "side"}}}"#,
            "/host/face",
        ),
        (r#"{"handedness": "left"}"#, "/handedness"),
    ] {
        let found = document.context(&json(context));
        assert_eq!(found.expect_err(context), at);
    }
}

/// The output first and then the attribute, each only as a value of the field's type.
#[test]
fn the_surroundings_bind_the_contexts() {
    let document = load();
    let definition = document.definition();
    assert!(definition.reads_host() && definition.reads_view_cut());
    let outputs = json(r#"{"t": 0.3, "rating": 60, "face": "side"}"#);
    let (width, tag) = (Value::Number(0.2), json(r#""W1""#));
    let host = |class, outputs| HostNode {
        class,
        definition: None,
        outputs,
        attributes: BTreeMap::from([("a::Width", &width), ("a::Tag", &tag)]),
    };
    let hashed = |host: Option<HostNode<'_>>, cut_height, elevation| {
        let around = Surroundings {
            host,
            cut_height,
            elevation,
        };
        let context = definition.context_from(&around).expect("within budget");
        let found = definition.evaluate_in(
            &BTreeMap::new(),
            &["Body".to_string()],
            &context,
            &resolver(&[]),
        );
        found.map(|e| canon(get(e.source_preimage(), "context").expect("a context")))
    };
    // The face is no member of the enum, so the binding lacks it and the output that reads it fails.
    let failed = hashed(Some(host(Some("IfcWall"), Some(&outputs))), None, None);
    assert!(format!("{failed:?}").contains("contextField"), "{failed:?}");
    let faced = json(r#"{"t": 0.3, "face": "front"}"#);
    let plain = json(r#"{"face": "front"}"#);
    for (class, outputs, want) in [
        (
            Some("IfcWall"),
            &faced,
            r#"{"host":{"face":"front","thickness":0.3}}"#,
        ),
        (
            Some("IfcSlab"),
            &plain,
            r#"{"host":{"face":"front","thickness":0.2}}"#,
        ),
        (Some("IfcRoof"), &faced, "{}"),
        (None, &faced, "{}"),
    ] {
        let found = hashed(Some(host(class, Some(outputs))), None, None);
        assert_eq!(found.expect("evaluates"), want, "{class:?}");
    }
    // A view cut needs both the height and the place above the storey.
    let bound = |cut_height, elevation| {
        let around = Surroundings {
            host: None,
            cut_height,
            elevation,
        };
        let Context { bound, .. } = definition.context_from(&around).expect("within budget");
        bound.get("cut").map(|cut| cut["height"].clone())
    };
    assert_eq!(bound(Some(1.5), Some(0.5)), Some(Value::Number(1.0)));
    assert_eq!(bound(Some(1.5), None), None);
    assert_eq!(bound(None, Some(0.5)), None);
}

/// A flex case of a document binds its contexts, and one that binds nothing is a load error of it.
#[test]
fn a_flex_case_binds_contexts() {
    let case = |context: &str| {
        source(&format!(
            r#", "flex": [{{"values": {{}}, "context": {context}, "expect": {{"derived": {{"depth": {{"q": "0.3", "u": "m"}}}}}}}}]"#
        ))
    };
    let host = r#"{"host": {"thickness": {"q": "0.3", "u": "m"}, "face": {"enum": "Face", "member": "back"}}}"#;
    let document = Document::load(&case(host)).expect("loads");
    let result = document.run_case(0, &resolver(&[]), 1000).expect("a case");
    assert_eq!(
        get(&result, "pass"),
        Some(&Value::Bool(true)),
        "{}",
        canon(&result)
    );
    assert!(Document::load(&case(r#"{"wall": {}}"#)).is_err());
}

#[test]
fn a_slot_cannot_turn_a_host_angle_into_a_length_or_a_view_cut() {
    let outer = format!(
        r#"{{"form":"source","kind":"definition","id":"example.org/test/outer","version":"1.0.0",
        "language":"ifcx-param/1.1","class":"IfcDoor","inputs":{{"insert":{{"type":{{"slot":{{"class":"IfcFurniture","requires":{{}}}}}},
        "default":{{"definition":"example.org/test/inner@1.0.0","digest":"{}"}}}}}},
        "context":{{"host":{{"from":"parent","provides":{{"height":{{"type":"angle"}}}}}}}},
        "representations":[{{"identifier":"Body","ops":[{{"id":"u","op":"use","slot":"insert","shared":true,"context":["host"]}}]}}]}}"#,
        common::ZEROS
    );
    for (kind, code) in [
        (r#""from":"parent""#, "contextField"),
        (r#""kind":"viewCut""#, "contextUnbound"),
    ] {
        let inner = format!(
            r#"{{"form":"source","kind":"definition","id":"example.org/test/inner","version":"1.0.0",
            "language":"ifcx-param/1.1","class":"IfcFurniture","inputs":{{}},
            "context":{{"host":{{{kind},"provides":{{"height":{{"type":"length"}}}}}}}},
            "representations":[{{"identifier":"Body","ops":[{{"id":"b","op":"block","x":"= [0 m, host.height]","y":"= [0 m, 1 m]","z":"= [0 m, 1 m]"}}]}}]}}"#
        );
        let bundle = [("inner", inner)];
        let doc = common::load(&outer, &bundle).expect("loads");
        let mut context = Context::default();
        context.bound.insert(
            "host".into(),
            BTreeMap::from([("height".into(), Value::Number(0.3))]),
        );
        let result =
            doc.definition()
                .evaluate_in(&BTreeMap::new(), &[], &context, &resolver(&bundle));
        assert!(format!("{result:?}").contains(code), "{result:?}");
    }
}
