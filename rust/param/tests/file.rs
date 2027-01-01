// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The per-file limits (`spec/limits.md`, Watchdogs and per-file limits) beyond what
//! `spec/vectors/file-limits.json` holds: supplied meshes, flex cases, composed nodes, what a
//! failed instance leaves charged, equal paths, kept results, and how a host cancels. And the check
//! of the schema descriptors a file carries (`spec/wire-schemas.md`, Schema versions).

use std::cell::Cell;
use std::collections::BTreeMap;

use ifcx_param::carrier::{Composition, Node, NodeFailure};
use ifcx_param::definition::{
    check_schemas, BakeError, Context, Definition, Failure, FileLimit, FileLimits, FileRun, Given,
    Instance, InstanceFailure, Resolve, SchemaIssue,
};
use ifcx_param::document::Document;
use ifcx_param::hash::digest;
use ifcx_param::jcs::{parse, Value};

mod common;
use common::{bundle, entries, get, items, load, object, resolver, NoKernel, ZEROS};

const BLOCK: &str =
    r#"{"op": "block", "id": "b", "x": "= [0 m, 1 m]", "y": "= [0 m, 1 m]", "z": "= [0 m, 1 m]"}"#;

/// `example.org/test/<name>@1.0.0` with `ops` in `Body`, `members` before them, and a table `t`
/// of two rows, so that [`LOOKUP`] charges 2 units.
fn definition(name: &str, members: &str, ops: &str) -> String {
    format!(
        r#"{{"form": "source", "kind": "definition", "id": "example.org/test/{name}",
        "version": "1.0.0", "language": "ifcx-param/1.0", "class": "IfcBuildingElementProxy",
        "tables": {{"t": {{"keys": ["k"], "columns": {{"k": {{"role": "lookup", "type": "integer"}},
            "v": {{"role": "lookup", "type": "integer"}}}}, "rows": {{"r": {{"k": 1, "v": 1}}, "s": {{"k": 2, "v": 2}}}}}}}},
        {members} "representations": [{{"identifier": "Body", "ops": [{ops}]}}]}}"#
    )
}

const LOOKUP: &str = r#"lookup(t, [1], \"v\", \"exact\")"#;

/// A check of severity `error`.
fn check(expr: &str) -> String {
    format!(
        r#""checks": {{"c": {{"expr": "= {expr}", "severity": "error", "message": {{"en": "c"}}}}}},"#
    )
}

/// A definition with two shared uses of `leaf`, which read the same.
fn two_leaves() -> String {
    let site = |id: &str| {
        format!(
            r#"{{"op": "use", "id": "{id}", "shared": true, "ref": {{"definition": "example.org/test/leaf@1.0.0", "digest": "{ZEROS}"}}}}"#
        )
    };
    definition("pair", "", &format!("{}, {}", site("a"), site("b")))
}

/// [`two_leaves`], each a block.
fn pair() -> Document {
    load(&two_leaves(), &[("leaf", definition("leaf", "", BLOCK))]).expect("loads")
}

fn one(members: &str) -> Document {
    Document::load(&definition("one", members, BLOCK)).expect("loads")
}

/// Evaluates an instance of each document, given its values, at the paths `0`, `1`, ...: the
/// vertices of each or why it has none.
fn evaluate(
    run: &mut FileRun,
    instances: &[(&Document, &str)],
) -> Vec<Result<(), InstanceFailure>> {
    let context = Context::default();
    let given: Vec<(String, BTreeMap<String, Value>)> = instances
        .iter()
        .enumerate()
        .map(|(i, (_, values))| (i.to_string(), object(values)))
        .collect();
    let instances = instances.iter().zip(&given);
    let instances = instances.map(|((document, _), (path, values))| Instance {
        path,
        definition: document.definition(),
        given: Given::Values(values, &context),
    });
    run.evaluate(instances.collect(), &[], &resolver(&[]), &mut NoKernel)
        .map(|(_, result)| result.map(|_| ()))
        .collect()
}

fn limits(edit: impl FnOnce(&mut FileLimits)) -> FileRun {
    let mut limits = FileLimits::default();
    edit(&mut limits);
    FileRun::new(limits)
}

/// A reused placement charges `limitOutput` at its own use site: two of 500,000 points each reach
/// the 1,000,000 it allows.
#[test]
fn each_placement_charges_the_output() {
    let bake = |points: usize| {
        let mesh = format!(
            r#"{{"faceVertexIndices":[0,0,0],"points":[[0,0,0]{}]}}"#,
            ",[0,0,0]".repeat(points - 1)
        );
        let digest = digest(mesh.as_bytes());
        let op = format!(r#"{{"op": "mesh", "id": "m", "digest": "= \"{digest}\""}}"#);
        let mut bundle = bundle(&[&digest], &[(&digest, &mesh)]);
        let leaf = definition("leaf", "", &op);
        (bundle.definitions).insert("example.org/test/leaf@1.0.0".into(), leaf);
        let pair = Document::load_with(&two_leaves(), &bundle).expect("loads");
        let mut run = FileRun::new(FileLimits::default());
        evaluate(&mut run, &[(&pair, "{}")]).remove(0)
    };
    assert_eq!(bake(500_000), Ok(()));
    assert_eq!(
        bake(500_001),
        Err(InstanceFailure::Bake(BakeError::LimitOutput))
    );
}

/// A definition that places the supplied mesh `bytes` `n` times, n at most 100, its origin at
/// 1234.567891 m on each axis.
fn placing(bytes: &str) -> Document {
    let digest = digest(bytes.as_bytes());
    let bundle = bundle(&[&digest], &[(&digest, bytes)]);
    let ops = format!(
        r#"{{"op": "repeat", "id": "r", "index": "i", "count": "= n", "max": 100,
            "body": {{"op": "mesh", "id": "m", "digest": "= \"{digest}\"",
                "at": {{"origin": "= [1234.567891 m, 1234.567891 m, 1234.567891 m]"}}}}}}"#
    );
    let inputs = r#""inputs": {"n": {"type": "integer", "scope": "instance", "default": 1}},"#;
    Document::load_with(&definition("placing", inputs, &ops), &bundle).expect("loads")
}

/// A supplied mesh charges its points to the file, at each placement.
#[test]
fn a_supplied_mesh_charges_the_file() {
    let placing = placing(r#"{"faceVertexIndices":[0,1,2],"points":[[0,0,0],[1,0,0],[0,1,0]]}"#);
    let run = |vertices| {
        let mut run = limits(|l| l.vertices = vertices);
        let result = evaluate(&mut run, &[(&placing, r#"{"n": 2}"#)]).remove(0);
        (result, run.stopped().map(|s| s.limit))
    };
    assert_eq!(run(6), (Ok(()), None));
    assert_eq!(
        run(5),
        (Err(InstanceFailure::Stopped), Some(FileLimit::Vertices))
    );
}

/// `limitOutput` counts bytes mesh by mesh, next to the vertices: an instance past 64 MiB at one
/// mesh does not reach the per-file limit its later meshes would exceed. Where one mesh exceeds
/// both, the per-file limit applies.
#[test]
fn an_instance_past_its_bytes_charges_no_further_mesh() {
    // 60,000 points and 500,000 triangles; the sixth placement passes 64 MiB.
    let placing = placing(&format!(
        r#"{{"faceVertexIndices":[0{}],"points":[[0,0,0]{}]}}"#,
        ",0".repeat(1_500_000 - 1),
        ",[0,0,0]".repeat(60_000 - 1)
    ));
    let run = |vertices| {
        let mut run = limits(|l| l.vertices = vertices);
        let result = evaluate(&mut run, &[(&placing, r#"{"n": 10}"#)]).remove(0);
        (result.unwrap_err(), run.stopped().map(|s| s.limit))
    };
    assert_eq!(
        run(360_000),
        (InstanceFailure::Bake(BakeError::LimitOutput), None)
    );
    assert_eq!(
        run(359_999),
        (InstanceFailure::Stopped, Some(FileLimit::Vertices))
    );
}

/// A flex case charges its cost and lookup units to the file, and no instance for itself or the
/// children it generates. One a limit interrupts gives no result, nor does anything after it.
#[test]
fn a_flex_case_charges_the_file() {
    let (pair, read) = (pair(), one(&check(&format!("{LOOKUP} == 1"))));
    let body = ["Body".to_string()];
    let none = resolver(&[]);
    let flex = |run: &mut FileRun, document: &Document| {
        run.flex(document, &BTreeMap::new(), &body, &none)
            .map(|f| f.evaluation().is_some())
    };
    let mut run = limits(|l| (l.instances, l.lookup) = (1, 5));
    assert_eq!(flex(&mut run, &pair), Some(true));
    assert_eq!(flex(&mut run, &read), Some(true));
    assert_eq!(evaluate(&mut run, &[(&read, "{}")]), [Ok(())]);
    // The third lookup passes 5 units: no check fails, the case has no result.
    assert_eq!(flex(&mut run, &read), None);
    let stop = run.stopped().expect("stopped");
    assert_eq!((stop.limit, &stop.path), (FileLimit::Lookup, &None));
    assert!(stop.to_string().ends_with("lookup units, at a flex case"));
    assert_eq!(flex(&mut run, &pair), None);
    assert_eq!(
        evaluate(&mut run, &[(&pair, "{}")]),
        [Err(InstanceFailure::Stopped)]
    );
    // Each child of `pair` has the values `{}`, 2 bytes, and a key in `uses`, 3 bytes.
    let mut run = limits(|l| l.value_bytes = 19);
    assert_eq!(flex(&mut run, &pair), Some(true));
    assert_eq!(flex(&mut run, &pair), None);
    let stop = run.stopped().expect("stopped");
    assert_eq!((stop.limit, &stop.path), (FileLimit::ValueBytes, &None));
    // `pair` costs 142: 2 × (13 + 58), a `use` weighs 13.
    let mut run = limits(|l| l.cost = 283);
    assert_eq!(flex(&mut run, &pair), Some(true));
    assert_eq!(flex(&mut run, &pair), None);
}

/// Lookup units reach the file as `limitLookup` counts them: a derived value's on its first
/// read, and none for one nothing reads.
#[test]
fn a_derived_lookup_charges_the_file_on_first_read() {
    let derived = format!(
        r#""derived": {{"read": {{"type": "integer", "expr": "= {LOOKUP}"}}, "unread": {{"type": "integer", "expr": "= {LOOKUP}"}}}}, {}"#,
        check("read + read == 2")
    );
    let document = one(&derived);
    let run = |lookup| {
        let mut run = limits(|l| l.lookup = lookup);
        evaluate(&mut run, &[(&document, "{}")]).remove(0)
    };
    assert_eq!(run(2), Ok(()));
    assert_eq!(run(1), Err(InstanceFailure::Stopped));
}

/// An instance that fails keeps its charges, and one that is not evaluable counts as evaluated
/// and charges no cost (both in `spec/limits.md`).
#[test]
fn a_failed_instance_keeps_its_charges() {
    let (good, bad) = (one(""), one(&check(&format!("{LOOKUP} == 2"))));
    let failed = || {
        Err(InstanceFailure::Evaluation(NodeFailure::Evaluation(
            Failure::Check("c".into()),
        )))
    };
    let mut run = limits(|l| l.lookup = 3);
    assert_eq!(
        evaluate(&mut run, &[(&bad, "{}"), (&bad, "{}")]),
        [failed(), Err(InstanceFailure::Stopped)]
    );
    // `good` costs 58: a `block` weighs 49 and has 9 nodes.
    let mut run = limits(|l| (l.instances, l.cost) = (2, 58));
    let three = [(&good, r#"{"x": 1}"#), (&good, "{}"), (&good, "{}")];
    let results = evaluate(&mut run, &three);
    assert!(matches!(
        &results[0],
        Err(InstanceFailure::Evaluation(NodeFailure::Evaluation(
            Failure::Validation(_)
        )))
    ));
    assert_eq!(results[1..], [Ok(()), Err(InstanceFailure::Stopped)]);
    let stop = run.stopped().expect("stopped");
    assert_eq!(
        (stop.limit, stop.path.as_deref()),
        (FileLimit::Instances, Some("2"))
    );
}

/// A composed occurrence evaluates as `evaluate_node_with` and `bake` give it, by the order of
/// the paths.
#[test]
fn a_composed_node_evaluates_as_it_does_alone() {
    let document = one("");
    let pin = format!(
        r#"{{"ifcxparam::ref": {{"definition": "example.org/test/one@1.0.0", "digest": "{ZEROS}"}}}}"#
    );
    let node = Node {
        attributes: object(&pin),
        inherits: BTreeMap::new(),
    };
    let nodes = BTreeMap::from([("b".to_string(), node.clone()), ("a".to_string(), node)]);
    let compose = |path| Composition::new(&nodes, path).expect("composes");
    let (a, b) = (compose("a"), compose("b"));
    let instance = |path, node| Instance {
        path,
        definition: document.definition(),
        given: Given::Node(node),
    };
    let none = resolver(&[]);
    let alone = document
        .definition()
        .evaluate_node_with(&a, &[], &none)
        .expect("evaluates");
    let bake = alone.bake(&mut NoKernel).expect("bakes");
    let mut run = FileRun::new(FileLimits::default());
    let results: Vec<_> = run
        .evaluate(
            vec![instance("b", &b), instance("a", &a)],
            &[],
            &none,
            &mut NoKernel,
        )
        .collect();
    let want = Ok((alone, bake));
    assert_eq!(results, [("a", want.clone()), ("b", want)]);
    assert_eq!(run.stopped(), None);
}

/// A host cancels within an instance through [`Resolve::exhausted`], and the file by dropping the
/// iterator.
#[test]
fn a_host_cancels_through_its_resolver_and_the_iterator() {
    struct Clock(Cell<bool>);
    impl Resolve for Clock {
        fn resolve(&self, _: &str, _: &str) -> Option<String> {
            None
        }
        fn exhausted(&self) -> bool {
            self.0.get()
        }
    }
    let document = one("");
    let (values, context) = (BTreeMap::new(), Context::default());
    let instances = ["a", "b", "c"].map(|path| Instance {
        path,
        definition: document.definition(),
        given: Given::Values(&values, &context),
    });
    let clock = Clock(Cell::new(false));
    let mut run = FileRun::new(FileLimits::default());
    let mut done = Vec::new();
    for (path, result) in run.evaluate(instances.to_vec(), &[], &clock, &mut NoKernel) {
        match result {
            // The time runs out before the second instance.
            Ok(_) => {
                done.push(path);
                clock.0.set(true);
            }
            Err(e) => {
                assert!(matches!(
                    e,
                    InstanceFailure::Evaluation(NodeFailure::Evaluation(Failure::Pending { .. }))
                ));
                break;
            }
        }
    }
    assert_eq!(done, ["a"]);
    // No per-file limit stopped it.
    assert_eq!(run.stopped(), None);
}

/// Results a host keeps borrow the instances' paths, not the run: it can read the diagnostic,
/// evaluate a flex case and evaluate again while it holds them. Equal paths are two instances,
/// in the order given.
#[test]
fn kept_results_leave_the_run_free() {
    let (good, bad) = (one(""), one(&check("1 == 2")));
    let (values, context, none) = (BTreeMap::new(), Context::default(), resolver(&[]));
    let instance = |document| Instance {
        path: "a",
        definition: Document::definition(document),
        given: Given::Values(&values, &context),
    };
    let mut run = limits(|l| l.instances = 3);
    let mut kept: Vec<_> = run
        .evaluate(
            vec![instance(&bad), instance(&good)],
            &[],
            &none,
            &mut NoKernel,
        )
        .collect();
    assert_eq!(run.stopped(), None);
    assert!(run.flex(&good, &values, &[], &none).is_some());
    kept.extend(run.evaluate(
        vec![instance(&good), instance(&good)],
        &[],
        &none,
        &mut NoKernel,
    ));
    let ok: Vec<_> = kept.iter().map(|(p, r)| (*p, r.is_ok())).collect();
    assert_eq!(ok, [("a", false), ("a", true), ("a", true), ("a", false)]);
    assert!(run.stopped().is_some());
}

const GENERATED: &str = include_str!("../../../spec/schemas/generated-1.json");
const CORE: &str = include_str!("../../../spec/schemas/core-1.ifcx");

/// An input of every type, its id the type's name.
fn every_type() -> Document {
    let generated = parse(GENERATED).expect("parses");
    let mut inputs: Vec<String> = entries(get(&generated, "value"))
        .iter()
        .map(|(ty, _)| match ty.as_str() {
            "enum" => r#""enum": {"type": {"enum": "E"}, "optional": true}"#.to_string(),
            ty => format!(r#""{ty}": {{"type": "{ty}", "optional": true}}"#),
        })
        .collect();
    inputs.push(
        r#""slot": {"type": {"slot": {"class": "IfcBeam", "requires": {}}}, "optional": true}"#
            .into(),
    );
    one(&format!(
        r#""enums": {{"E": ["a"]}}, "inputs": {{{}}},"#,
        inputs.join(", ")
    ))
}

/// The key of input `id` of [`one`].
fn key(family: &str, id: &str) -> String {
    format!("ifcxparam::{family}::org.example::test.one::{id}")
}

/// The core schema and the descriptor of every input of [`every_type`], version 1.
fn schemas() -> BTreeMap<String, Value> {
    let (core, generated) = (parse(CORE).unwrap(), parse(GENERATED).unwrap());
    let core = entries(get(&core, "schemas")).into_iter();
    let mut out: BTreeMap<_, _> = core.map(|(k, v)| (k.clone(), v.clone())).collect();
    for (ty, descriptor) in entries(get(&generated, "value")) {
        out.insert(key("value", ty), descriptor.clone());
    }
    let slot = get(&generated, "slot").expect("slot").clone();
    out.insert(key("slot", "slot"), slot);
    out
}

#[test]
fn the_published_descriptors_have_no_issue() {
    let (all, schemas) = (every_type(), schemas());
    assert!(schemas.len() > 20);
    assert_eq!(check_schemas(&schemas, [all.definition()]), []);
}

#[test]
fn a_descriptor_is_compared_with_the_type_of_its_input() {
    let all = every_type();
    // The issue of the descriptor `json` at `key`, all others as published.
    let check = |key: &str, json: &str| {
        let mut schemas = schemas();
        schemas.insert(key.to_string(), parse(json).expect("test JSON"));
        let mut found = check_schemas(&schemas, [all.definition()]).into_iter();
        let issue = found.next().map(|(k, issue)| {
            assert_eq!(k, key);
            issue
        });
        assert_eq!(found.next(), None);
        issue
    };
    let value = |id: &str, json: &str| check(&key("value", id), json);
    let (differs, added) = (Some(SchemaIssue::Differs), Some(SchemaIssue::AddedKind));

    let kind = r#"{"value": {"dataType": "Real", "quantityKind": "Electric voltage"}}"#;
    assert_eq!(value("voltage", kind), added);
    assert_eq!(value("volumetricFlow", kind), added);
    for id in [
        "dimensionless",
        "length",
        "time",
        "current",
        "integer",
        "enum",
    ] {
        assert_eq!(value(id, kind), differs, "{id}");
    }
    assert_eq!(check(&key("slot", "slot"), kind), differs);
    assert_eq!(check("ifcxparam::row", kind), differs);
    // Not a kind that version 1 gives another type, and not an empty one.
    for (name, issue) in [
        ("Length", differs),
        ("Power", differs),
        ("", differs),
        ("A new kind", added),
    ] {
        let json = format!(r#"{{"value": {{"dataType": "Real", "quantityKind": "{name}"}}}}"#);
        assert_eq!(value("voltage", &json), issue, "{name:?}");
        assert_eq!(value("volumetricFlow", &json), issue, "{name:?}");
    }
    // A kind may be added, and nothing else.
    for json in [
        r#"{"value": {"dataType": "Real", "quantityKind": null}}"#,
        r#"{"value": {"dataType": "Real", "quantityKind": ["Electric voltage"]}}"#,
        r#"{"value": {"dataType": "String", "quantityKind": "Electric voltage"}}"#,
        r#"{"value": {"quantityKind": "Electric voltage"}}"#,
        r#"{"value": {"dataType": "Real", "optional": true}}"#,
        r#"{"value": {"dataType": "Real", "quantityKind": "Electric voltage", "optional": true}}"#,
        r#"{"value": {"dataType": "Real", "quantityKind": "Electric voltage"}, "inherits": []}"#,
        r#"{"quantityKind": "Electric voltage", "value": {"dataType": "Real"}}"#,
        r#"{"value": "Real"}"#,
        "{}",
        "null",
    ] {
        assert_eq!(value("voltage", json), differs, "{json}");
    }
    // The bake profile's own quantity kind is a core descriptor's: no kind may change there.
    let schemas = schemas();
    let profile = common::canon(&schemas["ifcxparam::bakeProfile"]);
    let other = profile.replace("\"Length\"", "\"Area\"");
    assert_ne!(other, profile);
    assert_eq!(check("ifcxparam::bakeProfile", &other), differs);
    // No published version has the key.
    for key in ["ifcxparam::new", "ifcxparam::new::a::b", "ifcxparam::"] {
        assert_eq!(check(key, r#"{"value": {"dataType": "String"}}"#), differs);
    }
    // No input, family or definition to compare with.
    for key in [
        key("value", "none"),
        key("slot", "voltage"),
        key("value", "slot"),
        key("bind", "voltage"),
        "ifcxparam::value::org.example::test.two::voltage".into(),
        "ifcxparam::value::voltage".into(),
        "ifcxparam::value::".into(),
        "org.example::prop::Width".into(),
    ] {
        assert_eq!(check(&key, "null"), None, "{key}");
    }
}

/// Two versions of one definition share its keys, and one descriptor serves both. Versions that
/// wrongly declare one id with two types cannot both have theirs, in either order.
#[test]
fn every_version_of_a_definition_is_compared() {
    let input = |ty: &str| {
        one(&format!(
            r#""inputs": {{"v": {{"type": "{ty}", "optional": true}}}},"#
        ))
    };
    let (none, flow) = (one(""), input("volumetricFlow"));
    let (volt, ratio) = (input("voltage"), input("dimensionless"));
    let of = |json: &str| BTreeMap::from([(key("value", "v"), parse(json).unwrap())]);
    let plain = of(r#"{"value": {"dataType": "Real"}}"#);
    let kind = of(r#"{"value": {"dataType": "Real", "quantityKind": "Electric voltage"}}"#);
    let issues = |schemas, documents: [&Document; 2]| -> Vec<SchemaIssue> {
        let found = check_schemas(schemas, documents.map(|d| d.definition()));
        found.into_iter().map(|(_, issue)| issue).collect()
    };
    assert_eq!(issues(&plain, [&volt, &none]), []);
    assert_eq!(issues(&plain, [&volt, &ratio]), []);
    assert_eq!(issues(&kind, [&none, &volt]), [SchemaIssue::AddedKind]);
    assert_eq!(issues(&kind, [&flow, &volt]), [SchemaIssue::AddedKind]);
    assert_eq!(issues(&kind, [&volt, &ratio]), [SchemaIssue::Differs]);
    assert_eq!(issues(&kind, [&ratio, &volt]), [SchemaIssue::Differs]);
}

/// The example files carry the published descriptors.
#[test]
fn the_example_files_have_no_schema_issue() {
    for (file, key) in [
        (
            include_str!("../../../docs/examples/catalog-products.ifcx"),
            "ifcxparam::value::org.example::sanitary.wall-basin::width",
        ),
        (
            include_str!("../../../docs/examples/casement-in-wall.ifcx"),
            "ifcxparam::value::org.example::hardware.lever-handle::projection",
        ),
    ] {
        let file = parse(file).expect("parses");
        let documents: BTreeMap<String, String> = items(get(&file, "data"))
            .iter()
            .filter_map(
                |n| match get(get(n, "attributes")?, "ifcxparam::definition") {
                    Some(Value::String(text)) => Some(text),
                    _ => None,
                },
            )
            .map(|text| {
                let doc = parse(text).expect("parses");
                let of = |k| common::text(get(&doc, k).expect(k)).to_string();
                (format!("{}@{}", of("id"), of("version")), text.clone())
            })
            .collect();
        let resolve = |pin: &str, _: &str| documents.get(pin).cloned();
        // The packages are no definitions, and the window is of a later release.
        let definitions: Vec<Definition> = documents
            .values()
            .filter_map(|text| Definition::load_with(text, &resolve).ok())
            .collect();
        let mut schemas: BTreeMap<String, Value> = entries(get(&file, "schemas"))
            .into_iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        assert_eq!(check_schemas(&schemas, &definitions), []);
        assert!(schemas.insert(key.into(), Value::Null).is_some(), "{key}");
        assert_eq!(
            check_schemas(&schemas, &definitions),
            [(key, SchemaIssue::Differs)]
        );
    }
}

/// A descriptor from a file may nest as deep as the parser allows.
#[test]
fn a_deep_descriptor_differs_on_a_small_stack() {
    let all = every_type();
    let deep = format!("{}1{}", r#"{"value": "#.repeat(1000), "}".repeat(1000));
    let mut schemas = schemas();
    for id in ["voltage", "material"] {
        schemas.insert(key("value", id), parse(&deep).expect("parses"));
    }
    common::on_a_small_stack(|| {
        let found = check_schemas(&schemas, [all.definition()]);
        assert_eq!(found.len(), 2);
        assert!(found.iter().all(|(_, i)| *i == SchemaIssue::Differs));
    });
}

/// Cost(d) of `document`, by the least per-file `cost` its evaluation passes.
fn cost(document: &Document, resolver: &dyn Resolve) -> u64 {
    let passes = |cost| {
        let mut run = limits(|l| l.cost = cost);
        let flexed = run.flex(document, &BTreeMap::new(), &[], resolver);
        flexed.is_some()
    };
    let (mut low, mut high) = (0, 1 << 24);
    while low < high {
        let mid = (low + high) / 2;
        match passes(mid) {
            true => high = mid,
            false => low = mid + 1,
        }
    }
    low
}

/// Each placed `use`, shared or not, pays for the inputs and the packages of its definition
/// (`spec/limits.md`, The static recurrence): 3 inputs and a package for the elbow, and nothing for
/// two uses that no iteration reaches.
#[test]
fn a_placement_pays_for_what_it_reads_again() {
    let elbow = include_str!("../../../docs/examples/pipe-elbow.json");
    let using = |id: &str, name: &str, shared: bool| {
        format!(
            r#"{{"op": "use", "id": "{id}", "shared": {shared}, "ref": {{"definition": "{name}@1.0.0", "digest": "{ZEROS}"}}}}"#
        )
    };
    let elbows = ["a", "b"].map(|id| using(id, "example.org/pipe/copper-elbow", false));
    let idle = format!(
        r#"{{"op": "repeat", "id": "r", "index": "i", "count": 0, "max": 0, "key": "= format(i, \"0\")", "keyKind": "ordinal", "body": [{}]}}"#,
        elbows.join(", ")
    );
    let twice = definition("twice", "", &idle);
    let resolver = |pin: &str, _: &str| match pin {
        "example.org/pipe/copper-elbow@1.0.0" => Some(elbow.to_string()),
        "example.org/pipe/copper-elbow-dims@1.0.0" => {
            Some(include_str!("../../../docs/examples/pipe-elbow-dims.json").to_string())
        }
        "example.org/test/twice@1.0.0" => Some(twice.clone()),
        _ => None,
    };
    let cost = |text: &str| {
        let document = Document::load_with(text, &resolver).expect("loads");
        cost(&document, &resolver)
    };
    // An input counts 1 and a data package 11.
    for (name, text, entries) in [
        ("example.org/pipe/copper-elbow", elbow, 3 + 11),
        ("example.org/test/twice", twice.as_str(), 0),
    ] {
        let below = cost(text);
        for shared in [false, true] {
            let root = |n: usize| {
                let uses: Vec<String> = (0..n)
                    .map(|i| using(&format!("u{i}"), name, shared))
                    .collect();
                cost(&definition("root", "", &uses.join(", ")))
            };
            // 13 is the weight of a `use`.
            assert_eq!(root(3) - root(1), 2 * (13 + entries + below), "{name}");
        }
    }
}

#[test]
fn a_passed_context_counts_at_each_use_before_copying() {
    let members =
        r#""inputs":{},"context":{"h":{"from":"parent","provides":{"s":{"type":"string"}}}},"#;
    let doc =
        |name, ops| definition(name, members, ops).replace("ifcx-param/1.0", "ifcx-param/1.1");
    let leaf = doc("leaf", BLOCK);
    let op = format!(
        r#"{{"op":"use","id":"u","ref":{{"definition":"example.org/test/leaf@1.0.0","digest":"{ZEROS}"}},"context":["h"]}}"#
    );
    let bundle = [("leaf", leaf)];
    let root = load(&doc("root", &op), &bundle).expect("loads");
    let mut context = Context::default();
    context.bound.insert("h".into(), object(r#"{"s":"abc"}"#));
    let given = BTreeMap::new();
    let check = |bytes| {
        let mut run = limits(|l| l.value_bytes = bytes);
        let instance = Instance {
            path: "p",
            definition: root.definition(),
            given: Given::Values(&given, &context),
        };
        let result = run
            .evaluate(vec![instance], &[], &resolver(&bundle), &mut NoKernel)
            .next()
            .unwrap()
            .1;
        (result.map(|_| ()), run.stopped().map(|s| s.limit))
    };
    // Twice: a name (32+1) and its field (32+1+1+3). The use key "u" adds three.
    assert_eq!(check(143), (Ok(()), None));
    assert_eq!(
        check(142),
        (Err(InstanceFailure::Stopped), Some(FileLimit::ValueBytes))
    );
}
