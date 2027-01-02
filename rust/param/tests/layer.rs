// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The writer of IFCX layers: the example file written again from its inputs, generated children with
//! a slot and a material by its URI, an embedded mesh, what an occurrence without a result leaves, and
//! what the writer refuses. With `IFCX_LAYER_OUT` set, the files go to that directory, where CI checks
//! them with `docs/examples/tools/verify.mjs`.

mod common;
#[path = "layer/openings.rs"]
mod openings;

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};

use common::{canon, entries, get, items, text, Boxes, NoKernel, Scripted};
use ifcx_param::definition::{FileLimits, Meshes, Resolve};
use ifcx_param::document::Document;
use ifcx_param::hash::{baked_node_path, digest, identity_uuid};
use ifcx_param::jcs::{parse, Value};
use ifcx_param::kernel::{Kernel, KernelFailure, Mesh};
use ifcx_param::layer::{bake_json, write, Issue, Layer};

const EXAMPLE: &str = include_str!("../../../docs/examples/catalog-products.ifcx");
const HANDLE: &str = include_str!("../../../docs/examples/lever-handle.json");
const BASIN: &str = "ifcxparam::value::org.example::sanitary.wall-basin::";
const ELBOW: &str = "ifcxparam::value::org.example::pipe.copper-elbow::";

/// The documents and meshes by digest.
#[derive(Default)]
struct Bundle {
    documents: BTreeMap<String, String>,
    meshes: Meshes,
}

impl Bundle {
    fn of(documents: &[&str]) -> Self {
        let documents = documents.iter();
        Self {
            documents: documents
                .map(|d| (digest(d.as_bytes()), (*d).to_string()))
                .collect(),
            meshes: Meshes::new(),
        }
    }
}

impl Resolve for Bundle {
    fn resolve(&self, _: &str, digest: &str) -> Option<String> {
        self.documents.get(digest).cloned()
    }

    fn meshes(&self) -> Option<&Meshes> {
        Some(&self.meshes)
    }
}

/// A kernel whose work budget is spent.
struct Spent;

impl Kernel for Spent {
    fn difference(&mut self, _: &Mesh, _: &[Mesh]) -> Result<Mesh, KernelFailure> {
        Err(KernelFailure::Pending)
    }

    fn union(&mut self, _: &[Mesh]) -> Result<Mesh, KernelFailure> {
        Err(KernelFailure::Pending)
    }
}

/// A kernel whose first call spends the time of the whole run.
struct Slow<'c>(&'c Cell<bool>);

impl Kernel for Slow<'_> {
    fn difference(&mut self, _: &Mesh, _: &[Mesh]) -> Result<Mesh, KernelFailure> {
        self.0.set(true);
        Err(KernelFailure::Pending)
    }

    fn union(&mut self, _: &[Mesh]) -> Result<Mesh, KernelFailure> {
        self.0.set(true);
        Err(KernelFailure::Pending)
    }
}

/// The bundle with the watchdog of that run.
struct Watched<'c>(&'c Bundle, &'c Cell<bool>);

impl Resolve for Watched<'_> {
    fn resolve(&self, pin: &str, digest: &str) -> Option<String> {
        self.0.resolve(pin, digest)
    }

    fn exhausted(&self) -> bool {
        self.1.get()
    }
}

fn object(members: impl IntoIterator<Item = (&'static str, Value)>) -> Value {
    let members = members.into_iter();
    Value::Object(members.map(|(k, v)| (k.to_string(), v)).collect())
}

fn json(text: &str) -> Value {
    parse(text).unwrap_or_else(|e| panic!("{e}: {text}"))
}

fn member<'v>(v: &'v Value, path: &[&str]) -> &'v Value {
    path.iter().fold(v, |v, key| {
        get(v, key).unwrap_or_else(|| panic!("{key} of {path:?} in {}", canon(v)))
    })
}

fn has(v: &Value, key: &str) -> bool {
    get(v, "attributes").is_some_and(|a| get(a, key).is_some())
}

/// `v` without the member at `path`.
fn without(v: &Value, path: &[&str]) -> Value {
    let (Value::Object(members), [key, rest @ ..]) = (v, path) else {
        return v.clone();
    };
    let mut members = members.clone();
    match rest {
        [] => {
            members.remove(*key);
        }
        rest => {
            if let Some(v) = members.get(*key).map(|v| without(v, rest)) {
                members.insert((*key).to_string(), v);
            }
        }
    }
    Value::Object(members)
}

/// The nodes of a file by path, each path once.
fn nodes(file: &Value) -> BTreeMap<&str, &Value> {
    let data = items(get(file, "data"));
    let nodes: BTreeMap<_, _> = data
        .iter()
        .map(|n| (text(member(n, &["path"])), n))
        .collect();
    assert_eq!(nodes.len(), data.len(), "each path once");
    nodes
}

/// Writes the layer and keeps it as `name`, if it has one, where CI asks for it.
fn written(name: &str, input: &Value, bundle: &Bundle) -> (Value, Vec<Issue>) {
    written_by(name, input, bundle, &mut NoKernel)
}

fn written_by(
    name: &str,
    input: &Value,
    bundle: &Bundle,
    kernel: &mut dyn Kernel,
) -> (Value, Vec<Issue>) {
    let layer = write(input, bundle, FileLimits::default(), kernel);
    let Layer { json, issues, .. } = layer.unwrap_or_else(|found| panic!("{}", codes(&found)));
    let dir = std::env::var_os("IFCX_LAYER_OUT").filter(|_| !name.is_empty());
    if let Some(dir) = dir {
        let file = std::path::Path::new(&dir).join(format!("{name}.ifcx"));
        std::fs::write(file, &json).expect("the directory exists");
    }
    let file = parse(&json).expect("the file is JSON");
    assert_eq!(canon(&file), json, "the file is in RFC 8785 form");
    (file, issues)
}

/// Each issue as its node, its code or else its message, and its pointer.
fn codes(issues: &[Issue]) -> String {
    let line = |i: &Issue| {
        let d = &i.diagnostic;
        let what = d.code.unwrap_or(&d.message);
        let parts = [i.node.as_deref(), Some(what), d.pointer.as_deref()];
        parts.into_iter().flatten().collect::<Vec<_>>().join(" ")
    };
    issues.iter().map(line).collect::<Vec<_>>().join("; ")
}

fn refused(input: &Value, bundle: &Bundle) -> String {
    let result = write(input, bundle, FileLimits::default(), &mut NoKernel);
    codes(&result.expect_err("the input is refused"))
}

/// The input that gives the example file: its host nodes as they are, the row, the package and the
/// values that no row gives of each type node, and the placement of each occurrence.
fn example_input(file: &Value) -> Value {
    let (mut hosts, mut types, mut occurrences) = (Vec::new(), Vec::new(), Vec::new());
    let mut project = Value::Null;
    for node in items(get(file, "data")) {
        let path = member(node, &["path"]).clone();
        if has(node, "ifcxparam::bakeProfile") {
            project = path;
            let Value::Object(mut host) = without(node, &["attributes", "ifcxparam::bakeProfile"])
            else {
                unreachable!()
            };
            let children = entries(host.get("children")).into_iter();
            let own = children.filter(|(name, _)| !name.starts_with("definition:"));
            let own = own
                .map(|(name, path)| (name.clone(), path.clone()))
                .collect();
            host.insert("children".into(), Value::Object(own));
            hosts.push(Value::Object(host));
        } else if has(node, "ifcxparam::catalog") {
            let attributes = member(node, &["attributes"]);
            let row = get(attributes, "ifcxparam::row");
            let mut values = BTreeMap::new();
            for (key, v) in entries(Some(attributes)) {
                let id = key.strip_prefix(BASIN).or(key.strip_prefix(ELBOW));
                if let Some(id) = id.filter(|id| row.is_none() || *id == "material") {
                    values.insert(id.to_string(), v.clone());
                }
            }
            let mut ty = BTreeMap::from([
                ("path".to_string(), path),
                (
                    "ref".to_string(),
                    member(attributes, &["ifcxparam::ref"]).clone(),
                ),
                ("values".to_string(), Value::Object(values)),
            ]);
            let catalog = member(attributes, &["ifcxparam::catalog"]);
            match row {
                Some(row) => {
                    let pin = ["package", "digest"].map(|k| (k, member(catalog, &[k]).clone()));
                    ty.insert("package".into(), object(pin));
                    ty.insert("row".into(), row.clone());
                }
                None => {
                    let name = member(attributes, &["bsi::ifc::prop::TypeName"]);
                    ty.insert("name".into(), name.clone());
                }
            }
            types.push(Value::Object(ty));
        } else if has(node, "ifcxparam::derived") {
            let (_, ty) = entries(get(node, "inherits"))[0];
            let placement = member(node, &["attributes", "usd::xformop"]).clone();
            occurrences.push(object([
                ("path", path),
                ("type", ty.clone()),
                ("attributes", object([("usd::xformop", placement)])),
            ]));
        } else if !has(node, "ifcxparam::definition") && !has(node, "ifcxparam::baked") {
            hosts.push(node.clone());
        }
    }
    let schemas = entries(get(file, "schemas")).into_iter();
    let schemas = schemas
        .filter(|(key, _)| !key.starts_with("ifcxparam::"))
        .map(|(key, v)| (key.clone(), v.clone()))
        .collect();
    object([
        (
            "header",
            without(member(file, &["header"]), &["ifcxVersion"]),
        ),
        ("project", project),
        (
            "bakeProfile",
            json(r#"{"representations": ["Body", "Clearance"]}"#),
        ),
        ("nodes", Value::Array(hosts)),
        ("types", Value::Array(types)),
        ("occurrences", Value::Array(occurrences)),
        ("schemas", Value::Object(schemas)),
    ])
}

/// The example file, written again from its inputs, is the same file, meshes and digests included, but
/// for the evaluator it names.
#[test]
fn the_example_is_written_again() {
    let example = parse(EXAMPLE).expect("JSON");
    let documents: Vec<&str> = (items(get(&example, "data")).iter())
        .filter_map(|n| get(get(n, "attributes")?, "ifcxparam::definition"))
        .map(text)
        .collect();
    let bundle = Bundle::of(&documents);
    let (file, issues) = written("catalog-products", &example_input(&example), &bundle);
    assert_eq!(codes(&issues), "");
    for part in ["header", "imports", "schemas"] {
        assert_eq!(get(&file, part), get(&example, part), "{part}");
    }

    let (ours, theirs) = (nodes(&file), nodes(&example));
    let compared = |nodes: &BTreeMap<&str, &Value>| -> BTreeMap<String, String> {
        let evaluator = ["attributes", "ifcxparam::derived", "evaluator"];
        let nodes = nodes.iter();
        nodes
            .map(|(path, n)| ((*path).to_string(), canon(&without(n, &evaluator))))
            .collect()
    };
    assert_eq!(compared(&ours), compared(&theirs));
    for node in ours.values().filter(|n| has(n, "ifcxparam::derived")) {
        let record = member(node, &["attributes", "ifcxparam::derived"]);
        let evaluator = format!("ifcx-param@{}", ifcx_param::VERSION);
        assert_eq!(text(member(record, &["evaluator"])), evaluator);
    }
}

/// A window whose sashes each hold a lever handle, through a slot whose default names the handle.
fn window() -> String {
    let source = format!(
        r#"{{"form": "source", "kind": "definition", "id": "example.org/test/window",
        "version": "1.0.0", "language": "ifcx-param/1.1", "class": "IfcWindow",
        "manufacturer": "Example Windows Ltd", "uri": "https://example.org/test/window.json",
        "inputs": {{
            "width": {{"type": "length", "default": {{"q": "900", "u": "mm"}},
                "range": [{{"q": "400", "u": "mm"}}, {{"q": "1800", "u": "mm"}}]}},
            "mark": {{"type": "string", "default": "none", "scope": "instance"}},
            "frame": {{"type": "material", "default": {{"uri": "{WOOD}"}}}},
            "handle": {{"type": {{"slot": {{"class": "IfcDiscreteAccessory", "requires": {{}}}}}},
                "default": {{"definition": "example.org/hardware/lever-handle@1.0.0",
                    "digest": "{}", "values": {{"leverLength": {{"q": "110", "u": "mm"}}}}}}}}
        }},
        "derived": {{"sashes": {{"type": "integer", "expr": "= if(width > 1200 mm, 2, 1)"}}}},
        "checks": {{"wide": {{"expr": "= width >= 500 mm", "severity": "error",
            "message": {{"en": "Too narrow"}}}}}},
        "representations": [{{"identifier": "Body", "ops": [
            {{"id": "pane", "op": "block", "material": "= frame", "x": ["= 0 m", "= width"],
                "y": ["= 0 m", "= 50 mm"], "z": ["= 0 m", "= 1 m"]}},
            {{"id": "left", "op": "use", "slot": "handle", "shared": true,
                "at": {{"origin": ["= 100 mm", "= 50 mm", "= 500 mm"],
                    "axis": [0, 1, 0], "refDirection": [1, 0, 0]}}}},
            {{"id": "right", "op": "use", "slot": "handle", "shared": true,
                "when": "= sashes > 1",
                "at": {{"origin": ["= width - 100 mm", "= 50 mm", "= 500 mm"],
                    "axis": [0, 1, 0], "refDirection": [1, 0, 0]}}}}
        ]}}],
        "properties": {{"org.example::prop::Width": "= width", "org.example::prop::Mark": "= mark"}},
        "ifc": {{"type": {{"PredefinedType": "WINDOW"}}, "occurrence": {{"OverallWidth": "= width"}}}}
        }}"#,
        digest(HANDLE.as_bytes())
    );
    let handle = |_: &str, _: &str| Some(HANDLE.to_string());
    let document = Document::load_with(&source, &handle);
    let document = document.unwrap_or_else(|errors| panic!("{errors:?}"));
    document.canonical().to_string()
}

const WOOD: &str = "https://example.org/material/wood";
const STEEL: &str = "https://identifier.buildingsmart.org/uri/fish/midas-materials/26/class/STEEL";

/// An input with a project, two materials, `types` and `occurrences`.
fn input(types: &str, occurrences: &str) -> Value {
    json(&format!(
        r#"{{"header": {{"id": "test", "dataVersion": "1.0.0", "author": "test",
            "timestamp": "2026-12-22T00:00:00Z"}},
        "project": "project",
        "nodes": [
            {{"path": "project", "attributes": {{"bsi::ifc::class": {{"code": "IfcProject",
                "uri": "https://identifier.buildingsmart.org/uri/buildingsmart/ifc/4.3/class/IfcProject"}}}},
                "children": {{"Window": "window"}}}},
            {{"path": "wood", "attributes": {{"bsi::ifc::material": {{"code": "WOOD", "uri": "{WOOD}"}}}}}},
            {{"path": "steel", "attributes": {{"bsi::ifc::material": {{"code": "STEEL", "uri": "{STEEL}"}}}}}}
        ],
        "types": [{types}],
        "occurrences": [{occurrences}],
        "schemas": {{
            "bsi::ifc::material": {{"value": {{"dataType": "Object", "objectRestrictions": {{"values":
                {{"code": {{"dataType": "String"}}, "uri": {{"dataType": "String"}}}}}}}}}},
            "org.example::prop::Width": {{"value": {{"dataType": "Real", "quantityKind": "Length"}}}},
            "org.example::prop::Mark": {{"value": {{"dataType": "String"}}}}
        }}}}"#
    ))
}

fn pin(name: &str, document: &str) -> String {
    let digest = digest(document.as_bytes());
    format!(r#"{{"definition": "example.org/test/{name}@1.0.0", "digest": "{digest}"}}"#)
}

/// A type node of the window, `more` its other values.
fn window_type(path: &str, window: &str, more: &str) -> String {
    format!(
        r#"{{"path": "{path}", "name": "{path}", "ref": {},
            "values": {{"frame": {{"uri": "{WOOD}"}}{more}}}}}"#,
        pin("window", window)
    )
}

/// What is reported of the `Body` of a handle at its default material, whose identity has `name`.
fn default_body(name: &str) -> String {
    let path = identity_uuid(name);
    format!("{path} Body has the default material {STEEL}: its baked node names no material")
}

#[test]
fn generated_children_hold_their_values() {
    let window = window();
    let bundle = Bundle::of(&[&window, HANDLE]);
    let ty = window_type("type", &window, r#", "width": {"q": "1500", "u": "mm"}"#);
    let occurrence = r#"{"path": "window", "type": "type", "values": {"mark": "W-01"}}"#;
    let (file, issues) = written("window", &input(&ty, occurrence), &bundle);
    // The slot value sets no material, so each handle is reported.
    let reported = ["left", "right"].map(|side| default_body(&format!("window/{side}")));
    assert_eq!(codes(&issues), reported.join("; "));
    let nodes = nodes(&file);
    let value = "ifcxparam::value::org.example::test.window::";

    // The type node holds what reads only its values, the occurrence the rest.
    let ty = member(nodes["type"], &["attributes"]);
    assert_eq!(canon(member(ty, &["org.example::prop::Width"])), "1.5");
    assert_eq!(canon(member(ty, &[&format!("{value}width")])), "1.5");
    let frame = member(ty, &[&format!("{value}frame")]);
    assert_eq!(canon(frame), r#"{"ref":"wood"}"#);
    // The slot default in stored form, on the type node only.
    let key = "ifcxparam::slot::org.example::test.window::handle";
    let slot = member(ty, &[key]);
    assert_eq!(canon(member(slot, &["values"])), r#"{"leverLength":0.11}"#);
    let digest_of_handle = digest(HANDLE.as_bytes());
    assert_eq!(text(member(slot, &["digest"])), digest_of_handle);
    assert!(!has(nodes["window"], key));
    let ifc = r#"{"type":{"PredefinedType":"WINDOW"}}"#;
    assert_eq!(canon(member(ty, &["ifcxparam::ifc"])), ifc);
    assert_eq!(text(member(ty, &["bsi::ifc::prop::TypeName"])), "type");
    let own = member(nodes["window"], &["attributes"]);
    assert_eq!(text(member(own, &["org.example::prop::Mark"])), "W-01");
    assert_eq!(text(member(own, &[&format!("{value}mark")])), "W-01");
    let ifc = r#"{"occurrence":{"OverallWidth":1.5}}"#;
    assert_eq!(canon(member(own, &["ifcxparam::ifc"])), ifc);
    for elsewhere in ["org.example::prop::Width", "ifcxparam::ref"] {
        assert!(!has(nodes["window"], elsewhere), "{elsewhere}");
    }
    assert!(!has(nodes["type"], "org.example::prop::Mark"));
    let edge = member(nodes["window"], &["inherits", "windowType"]);
    assert_eq!(text(edge), "type");

    // Two handles by their generated names, with the slot value's length and one mesh for both. The key
    // of the material is the steel node, and the mesh, at the default URI, has no edge to it.
    let mut bodies = Vec::new();
    for side in ["left", "right"] {
        let path = text(member(nodes["window"], &["children", side]));
        assert_eq!(path, identity_uuid(&format!("window/{side}")));
        let handle = nodes[path];
        let attributes = member(handle, &["attributes"]);
        let value = "ifcxparam::value::org.example::hardware.lever-handle::";
        let held: Vec<String> = (entries(Some(attributes)).into_iter())
            .filter_map(|(k, v)| Some(format!("{} {}", k.strip_prefix(value)?, canon(v))))
            .collect();
        let expected = [
            "leverLength 0.11",
            r#"material {"ref":"steel"}"#,
            "projection 0.065",
            "roseDiameter 0.052",
        ];
        assert_eq!(held, expected);
        let pinned = text(member(attributes, &["ifcxparam::ref", "digest"]));
        assert_eq!(pinned, digest(HANDLE.as_bytes()));
        let body = text(member(handle, &["children", "Body"]));
        assert!(get(nodes[body], "inherits").is_none());
        assert_eq!(
            body,
            baked_node_path(text(member(
                attributes,
                &["ifcxparam::derived", "outputDigest", "Body"],
            )))
        );
        bodies.push(body);
    }
    assert_eq!(bodies[0], bodies[1]);

    // The two definitions are embedded, and listed under the project.
    for document in [window.as_str(), HANDLE] {
        let digest = digest(document.as_bytes());
        let name = format!("definition:{}", digest.trim_start_matches("sha256-"));
        let path = text(member(nodes["project"], &["children", &name]));
        assert_eq!(path, identity_uuid(&format!("definition/{digest}")));
        let stored = member(nodes[path], &["attributes", "ifcxparam::definition"]);
        assert_eq!(text(stored), document);
    }
    assert!(get(member(nodes["project"], &["children"]), "Window").is_some());
}

/// A definition that a node pins without a type node: a supplied mesh, or with `cut` a boolean.
fn plate(op: &str) -> String {
    let source = format!(
        r#"{{"form": "source", "kind": "definition", "id": "example.org/test/plate",
        "version": "1.0.0", "language": "ifcx-param/1.0", "class": "IfcPlate",
        "inputs": {{"steel": {{"type": "material", "default": {{"uri": "{STEEL}"}}}}}},
        "representations": [{{"identifier": "Body", "ops": [{op}]}}]}}"#
    );
    let mut meshes = Bundle::default();
    meshes.meshes.pin(digest(TRIANGLE.as_bytes()));
    let document = Document::load_with(&source, &meshes);
    let document = document.unwrap_or_else(|errors| panic!("{errors:?}"));
    document.canonical().to_string()
}

const TRIANGLE: &str = r#"{"faceVertexIndices":[0,1,2],"points":[[0,0,0],[1.5,0,0],[0,1,0]]}"#;

fn plate_at(path: &str, plate: &str) -> String {
    let pin = pin("plate", plate);
    format!(r#"{{"path": "{path}", "ref": {pin}, "values": {{"steel": {{"ref": "steel"}}}}}}"#)
}

#[test]
fn a_supplied_mesh_is_embedded() {
    let mesh = digest(TRIANGLE.as_bytes());
    let plate = plate(&format!(
        r#"{{"id": "m", "op": "mesh", "material": "= steel", "digest": "= \"{mesh}\""}}"#
    ));
    let mut bundle = Bundle::of(&[&plate]);
    bundle.meshes.pin(mesh.clone());
    bundle
        .meshes
        .insert(mesh.clone(), TRIANGLE)
        .expect("a mesh");
    let (file, issues) = written("plate", &input("", &plate_at("window", &plate)), &bundle);
    assert_eq!(codes(&issues), "");
    let nodes = nodes(&file);
    let name = format!("mesh:{}", mesh.trim_start_matches("sha256-"));
    let path = text(member(nodes["project"], &["children", &name]));
    assert_eq!(path, identity_uuid(&format!("mesh/{mesh}")));
    let stored = member(nodes[path], &["attributes", "ifcxparam::mesh"]);
    assert_eq!(text(stored), TRIANGLE);
    // Without a type node the occurrence holds its pin.
    assert!(has(nodes["window"], "ifcxparam::ref"));
    assert!(get(nodes["window"], "inherits").is_none());
}

/// A failed occurrence has the marker and a pending one nothing; the others are written with their
/// results.
#[test]
fn an_occurrence_without_a_result_is_reported() {
    let window = window();
    let block = |id: &str, side: &str| {
        format!(
            r#"{{"id": "{id}", "op": "block", "material": "= steel", "x": ["= 0 m", "= {side}"],
                "y": ["= 0 m", "= {side}"], "z": ["= 0 m", "= {side}"]}}"#
        )
    };
    let plate = plate(&format!(
        r#"{}, {}, {{"id": "d", "op": "difference", "of": ["a", "b"], "material": "= steel"}}"#,
        block("a", "2 m"),
        block("b", "1 m")
    ));
    let bundle = Bundle::of(&[&window, HANDLE, &plate]);
    let types = [
        window_type("narrow", &window, r#", "width": {"q": "450", "u": "mm"}"#),
        window_type("type", &window, ""),
    ];
    let occurrences = [
        plate_at("cut", &plate),
        r#"{"path": "failed", "type": "narrow"}"#.to_string(),
        r#"{"path": "window", "type": "type"}"#.to_string(),
    ];
    let input = input(&types.join(", "), &occurrences.join(", "));
    let layer = write(&input, &bundle, FileLimits::default(), &mut Spent).expect("written");
    let file = parse(&layer.json).expect("JSON");
    let nodes = nodes(&file);
    let [cut, failed, handle] = layer.issues.as_slice() else {
        panic!("{}", codes(&layer.issues))
    };
    let handle = codes(std::slice::from_ref(handle));
    assert_eq!(handle, default_body("window/left"));
    assert_eq!(cut.node.as_deref(), Some("cut"));
    assert!(cut.diagnostic.pending);
    assert_eq!(get(&cut.to_json(), "pending"), Some(&Value::Bool(true)));
    assert_eq!(failed.node.as_deref(), Some("failed"));
    assert_eq!(failed.diagnostic.check.as_deref(), Some("#/checks/wide"));
    let marker = member(nodes["failed"], &["attributes", "ifcxparam::stale"]);
    assert_eq!(
        canon(marker),
        r#"{"reason":"checkFailed","status":"failed"}"#
    );
    assert!(!has(nodes["cut"], "ifcxparam::stale"));
    for path in ["cut", "failed"] {
        assert!(!has(nodes[path], "ifcxparam::derived"), "{path}");
        assert!(get(nodes[path], "children").is_none(), "{path}");
    }
    assert!(has(nodes["window"], "ifcxparam::derived"));
}

/// The occurrences are evaluated in the order of their paths until a limit or a watchdog stops the run. Those
/// after it are pending, and written without a result.
#[test]
fn a_stopped_run_leaves_the_rest_pending() {
    let window = window();
    let block = |id: &str, side: &str| {
        format!(
            r#"{{"id": "{id}", "op": "block", "x": ["= 0 m", "= {side}"], "y": ["= 0 m", "= {side}"],
                "z": ["= 0 m", "= {side}"]}}"#
        )
    };
    let plate = plate(&format!(
        r#"{}, {}, {{"id": "d", "op": "difference", "of": ["a", "b"], "material": "= steel"}}"#,
        block("a", "2 m"),
        block("b", "1 m")
    ));
    let bundle = Bundle::of(&[&window, HANDLE, &plate]);
    let ty = window_type("type", &window, "");
    let at = |path: &str| format!(r#"{{"path": "{path}", "type": "type"}}"#);
    let results = |layer: &Layer| -> Vec<String> {
        let file = parse(&layer.json).expect("JSON");
        let nodes = nodes(&file);
        let of_input = ["a", "b", "cut", "window"].into_iter();
        of_input
            .filter(|path| {
                nodes
                    .get(path)
                    .is_some_and(|n| has(n, "ifcxparam::derived"))
            })
            .map(str::to_string)
            .collect()
    };
    let pending = |layer: &Layer| -> Vec<String> {
        let issues = layer.issues.iter().filter(|i| i.diagnostic.pending);
        issues.filter_map(|i| i.node.clone()).collect()
    };

    // A window and its handle are two instances.
    let two = input(&ty, &format!("{}, {}", at("b"), at("a")));
    let mut limits = FileLimits::default();
    limits.instances = 2;
    let layer = write(&two, &bundle, limits, &mut NoKernel).expect("written");
    assert_eq!(results(&layer), ["a"]);
    assert_eq!(pending(&layer), ["b"]);

    let spent = Cell::new(false);
    let cut = input(
        &ty,
        &format!("{}, {}", at("window"), plate_at("cut", &plate)),
    );
    let watched = Watched(&bundle, &spent);
    let layer = write(&cut, &watched, FileLimits::default(), &mut Slow(&spent)).expect("written");
    assert!(results(&layer).is_empty());
    assert_eq!(pending(&layer), ["cut", "window"]);
    // Stopped before the first one, nothing is written.
    let stopped = write(&cut, &watched, FileLimits::default(), &mut NoKernel);
    assert!(stopped
        .expect_err("stopped")
        .iter()
        .all(|i| i.diagnostic.pending));
}

/// A definition whose table has the sizes 1 and 2.
fn sized() -> String {
    let source = r#"{"form": "source", "kind": "definition", "id": "example.org/test/sized",
        "version": "1.0.0", "language": "ifcx-param/1.0", "class": "IfcPlate",
        "manufacturer": "Example Plates Ltd", "uri": "https://example.org/test/sized.json",
        "inputs": {"size": {"type": "integer", "default": 1}},
        "tables": {"sizes": {"columns": {"size": {"role": "input"}},
            "rows": {"S": {"size": 1}, "M": {"size": 2}}}},
        "representations": [{"identifier": "Body", "ops": [{"id": "a", "op": "block",
            "x": ["= 0 m", "= size * 1 m"], "y": ["= 0 m", "= 1 m"], "z": ["= 0 m", "= 1 m"]}]}]}"#;
    let document = Document::load(source);
    let document = document.unwrap_or_else(|errors| panic!("{errors:?}"));
    document.canonical().to_string()
}

/// A type node without a row and without an occurrence still has the values of some row.
#[test]
fn the_values_of_a_type_node_are_those_of_a_row() {
    let sized = sized();
    let bundle = Bundle::of(&[&sized]);
    let library = |size: &str| {
        let pin = pin("sized", &sized);
        let ty = format!(
            r#"{{"path": "type", "name": "type", "ref": {pin}, "values": {{"size": {size}}}}}"#
        );
        input(&ty, "")
    };
    for size in ["1", "2"] {
        let layer = write(
            &library(size),
            &bundle,
            FileLimits::default(),
            &mut NoKernel,
        );
        assert!(layer.is_ok(), "{size}");
    }
    assert_eq!(refused(&library("3"), &bundle), "type rowNoMatch");
}

/// What a binding returns of a bake: the meshes the layer holds, or why there are none.
#[test]
fn a_bake_is_json_text() {
    let window = window();
    let bundle = Bundle::of(&[&window, HANDLE]);
    let document = Document::load_with(&window, &bundle).expect("loads");
    let body = ["Body".to_string()];
    let baked = |values: &str| {
        let flex = document.flex_with(&common::object(values), &body, &bundle);
        json(&bake_json(&flex, &mut NoKernel))
    };
    let result = baked("{}");
    let hash = member(&result, &["sourceHash"]);
    assert!(text(hash).starts_with("sha256-"));
    assert_eq!(canon(member(&result, &["checks"])), r#"{"wide":"pass"}"#);
    let shared = member(&result, &["sharedChildren", "left"]);
    assert_eq!(entries(get(&result, "sharedChildren")).len(), 1);
    assert_eq!(entries(get(shared, "placement")).len(), 1);
    let child = member(shared, &["children", "Body"]);
    let digest = text(member(child, &["outputDigest"]));
    assert_eq!(text(member(child, &["path"])), baked_node_path(digest));
    let mesh = member(child, &["attributes", "usd::usdgeom::mesh"]);
    assert!(!items(get(mesh, "points")).is_empty());

    let narrow = baked(r#"{"width": {"q": "450", "u": "mm"}}"#);
    assert_eq!(items(get(&narrow, "diagnostics")).len(), 1);
    assert!(get(&narrow, "children").is_none());

    let cut = plate(
        r#"{"id": "a", "op": "block", "x": ["= 0 m", "= 2 m"], "y": ["= 0 m", "= 2 m"], "z": ["= 0 m", "= 2 m"]},
        {"id": "b", "op": "block", "x": ["= 0 m", "= 1 m"], "y": ["= 0 m", "= 1 m"], "z": ["= 0 m", "= 1 m"]},
        {"id": "d", "op": "difference", "of": ["a", "b"], "material": "= steel"}"#,
    );
    let document = Document::load(&cut).expect("loads");
    let flex = document.flex(&common::object("{}"), &body);
    let result = json(&bake_json(&flex, &mut Spent));
    assert_eq!(items(get(&result, "pending")).len(), 1);
    assert!(items(get(&result, "diagnostics")).is_empty());
    assert!(get(&result, "children").is_none());
}

#[test]
fn an_invalid_input_writes_nothing() {
    let window = window();
    let bundle = Bundle::of(&[&window, HANDLE]);
    let ty = window_type("type", &window, "");
    let one = r#"{"path": "window", "type": "type"}"#;
    let ok = input(&ty, one);
    assert!(write(&ok, &bundle, FileLimits::default(), &mut NoKernel).is_ok());

    // The definition, or the one that the slot default names, is not in the bundle.
    let missing = refused(&ok, &Bundle::of(&[HANDLE]));
    assert_eq!(missing, "type unresolved");
    assert!(refused(&ok, &Bundle::of(&[&window])).contains("unresolved"));
    // A type node's value given again, a value out of range, and one for the occurrences.
    let own = r#"{"path": "window", "type": "type", "values": {"width": 1.0}}"#;
    assert_eq!(refused(&input(&ty, own), &bundle), "window typeOverride");
    let wide = window_type("type", &window, r#", "width": {"q": "3", "u": "m"}"#);
    assert_eq!(refused(&input(&wide, one), &bundle), "type range");
    let marked = window_type("type", &window, r#", "mark": "x""#);
    assert!(refused(&input(&marked, one), &bundle).contains("mark is instance-scoped"));
    // No node with the material, no descriptor for a property, two nodes at one path.
    let bare = canon(&ok).replace(WOOD, "https://example.org/other");
    let bare = json(&bare.replacen("https://example.org/other", WOOD, 1));
    assert_eq!(refused(&bare, &bundle), "type missingMaterial");
    // The property is one that only an occurrence has, and none is evaluated here.
    let bare = without(&ok, &["schemas", "org.example::prop::Mark"]);
    assert!(refused(&bare, &bundle).ends_with("whose descriptor is missing /schemas"));
    let mut none = FileLimits::default();
    none.instances = 0;
    assert!(write(&ok, &bundle, none, &mut NoKernel).is_ok());
    assert!(write(&bare, &bundle, none, &mut NoKernel).is_err());
    // A material that is no node, or a node without a material, and an edge to no node.
    for path in ["stele", "project"] {
        let other = canon(&ok).replace(
            &format!(r#""frame":{{"uri":"{WOOD}"}}"#),
            &format!(r#""frame":{{"ref":"{path}"}}"#),
        );
        let found = refused(&json(&other), &bundle);
        assert_eq!(found, "type missingMaterial", "{path}");
    }
    let edge = r#"{"path": "window", "type": "type", "inherits": {"host": "none"}}"#;
    let expected = "window not evaluable: inheritsMissing on window: the edge host names no node;";
    assert_eq!(refused(&input(&ty, edge), &bundle), expected);
    let twice = input(&ty, &format!("{one}, {one}"));
    assert_eq!(
        refused(&twice, &bundle),
        "window two nodes have the path window"
    );
    // Members that are missing, unknown or the writer's.
    let nameless = without(&ok, &["header", "id"]);
    assert_eq!(refused(&nameless, &bundle), "it is missing /header/id");
    let other = r#"{"path": "window", "type": "none"}"#;
    let expected = "no type node of /types has this path /occurrences/0/type";
    assert_eq!(refused(&input(&ty, other), &bundle), expected);
    let own = r#"{"path": "window", "type": "type", "attributes": {"ifcxparam::ref": {}}}"#;
    let expected = "the writer writes ifcxparam::ref /occurrences/0/attributes";
    assert_eq!(refused(&input(&ty, own), &bundle), expected);
}

/// A definition of 1.1 in canonical form.
fn hosting(name: &str, members: &str) -> String {
    let source = format!(
        r#"{{"form": "source", "kind": "definition", "id": "example.org/test/{name}",
        "version": "1.0.0", "language": "ifcx-param/1.1", {members}}}"#
    );
    let document = Document::load(&source).unwrap_or_else(|errors| panic!("{errors:?}"));
    document.canonical().to_string()
}

/// A wall that gives its thickness, as thick as its value.
fn wall() -> String {
    wall_from("0 m")
}

/// That wall, 5 m long and 3 m high, from `from` on along x and z.
fn wall_from(from: &str) -> String {
    hosting(
        "wall",
        &r#""class": "IfcWall",
        "inputs": {"w": {"type": "length", "scope": "instance", "default": {"q": "300", "u": "mm"}}},
        "interface": {"outputs": {"thickness": {"type": "length", "expr": "= w"}}},
        "representations": [{"identifier": "Body", "ops": [{"id": "b", "op": "block",
            "x": "= [FROM, FROM + 5 m]", "y": "= [0 m, w]", "z": "= [FROM, FROM + 3 m]"}]}]"#
            .replace("FROM", from),
    )
}

/// A door lining as deep as its wall, which marks a plan cut.
fn lining() -> String {
    hosting(
        "lining",
        r#""class": "IfcDoor", "inputs": {},
        "context": {
            "host": {"from": "parent", "class": ["IfcWall"], "required": true, "provides": {"thickness": {"type": "length",
                "from": {"output": "thickness", "attribute": "org.example::prop::Width"}}}},
            "cut": {"kind": "viewCut", "provides": {"height": {"type": "length"}}}},
        "representations": [{"identifier": "Body", "ops": [{"id": "b", "op": "block",
            "x": "= [0 m, 1 m]", "y": "= [0 m, host.thickness]", "z": "= [0 m, if(isBound(cut), cut.height, 2 m)]"}]}]"#,
    )
}

/// A placement at `z`, under the matrix row `up` for z.
fn at(z: f64, up: &str) -> String {
    format!(r#"{{"transform": [[1, 0, 0, 0], [0, 1, 0, 0], {up}, [0, 0, {z}, 1]]}}"#,)
}

const UP: &str = "[0, 0, 1, 0]";

/// A storey at 3 m with a plain wall and, in `occurrences`, what is in the two.
fn storey(plain: &str, occurrences: &str) -> Value {
    let class = |code: &str| {
        let uri = "https://identifier.buildingsmart.org/uri/buildingsmart/ifc/4.3/class/";
        format!(r#""bsi::ifc::class": {{"code": "{code}", "uri": "{uri}{code}"}}"#)
    };
    let example = json(EXAMPLE);
    let placed = canon(member(&example, &["schemas", "usd::xformop"]));
    json(&format!(
        r#"{{"header": {{"id": "test", "dataVersion": "1.0.0", "author": "test", "timestamp": "2027-01-01T00:00:00Z"}},
        "project": "project", "bakeProfile": {{"representations": ["Body"], "cutHeight": 1.5}},
        "nodes": [
            {{"path": "project", "attributes": {{{project}}}, "children": {{"Storey": "storey"}}}},
            {{"path": "storey", "attributes": {{{storey}, "usd::xformop": {high}}},
                "children": {{"Wall": "wall", "Plain": "plain"}}}},
            {{"path": "plain", "attributes": {{{plain}, "org.example::prop::Width": 0.24}},
                "children": {{"Door": "a-plain-door"}}}}
        ],
        "types": [], "occurrences": [{occurrences}],
        "schemas": {{"usd::xformop": {placed},
            "org.example::prop::Width": {{"value": {{"dataType": "Real", "quantityKind": "Length"}}}}}}}}"#,
        project = class("IfcProject"),
        storey = class("IfcBuildingStorey"),
        high = at(3.0, UP),
        plain = class(plain),
    ))
}

/// The wall with `values` and the two doors, the one in the wall placed by `up`.
fn hosted(wall: &str, lining: &str, values: &str, up: &str) -> String {
    format!(
        r#"{{"path": "a-door", "ref": {door}, "attributes": {{"usd::xformop": {low}}}}},
        {{"path": "a-plain-door", "ref": {door}}},
        {{"path": "wall", "ref": {}, "values": {{{values}}}, "attributes": {{"usd::xformop": {raised}}}, "children": {{"Door": "a-door"}}}}"#,
        pin("wall", wall),
        door = pin("lining", lining),
        low = at(0.25, up),
        raised = at(0.5, UP),
    )
}

/// The `context` of the record of the occurrence at `path`.
fn context(file: &Value, path: &str) -> String {
    let record = member(nodes(file)[path], &["attributes", "ifcxparam::derived"]);
    canon(member(record, &["context"]))
}

/// An occurrence reads the outputs of its host, which is evaluated before it although its path is after, or the
/// attribute of a plain one, and the plan cut in its own frame (`spec/context.md`, Host and View cut).
#[test]
fn a_hosted_occurrence_reads_its_host_and_the_plan_cut() {
    let (wall, lining) = (wall(), lining());
    let bundle = Bundle::of(&[&wall, &lining]);
    let input = storey("IfcWall", &hosted(&wall, &lining, "", UP));
    let (file, issues) = written("hosted", &input, &bundle);
    assert_eq!(codes(&issues), "");
    // The storey's own height does not count.
    let want = r#"{"cut":{"height":0.75},"host":{"thickness":0.3}}"#;
    assert_eq!(context(&file, "a-door"), want);
    let want = r#"{"cut":{"height":1.5},"host":{"thickness":0.24}}"#;
    assert_eq!(context(&file, "a-plain-door"), want);
    let nodes = nodes(&file);
    let record = |path: &str| member(nodes[path], &["attributes", "ifcxparam::derived"]);
    let outputs = member(record("wall"), &["outputs"]);
    assert_eq!(canon(outputs), r#"{"thickness":0.3}"#);
    assert!(get(record("a-door"), "outputs").is_none());
    // Only the definition with a view cut has the cut height in its bake profile.
    let profile = |path: &str| text(member(record(path), &["bakeProfileDigest"]));
    assert_eq!(profile("a-door"), profile("a-plain-door"));
    assert_ne!(profile("a-door"), profile("wall"));
}

/// A tilted placement leaves the view cut unbound, and a host of a class that is not listed the host.
#[test]
fn a_context_that_the_file_does_not_give_is_unbound() {
    let (wall, lining) = (wall(), lining());
    let bundle = Bundle::of(&[&wall, &lining]);
    let tilted = hosted(&wall, &lining, "", "[0, 0.5, 1, 0]");
    let (file, issues) = written("hosted-tilted", &storey("IfcWall", &tilted), &bundle);
    assert_eq!(codes(&issues), "");
    assert_eq!(context(&file, "a-door"), r#"{"host":{"thickness":0.3}}"#);
    let upright = hosted(&wall, &lining, "", UP);
    let (file, issues) = written("hosted-slab", &storey("IfcSlab", &upright), &bundle);
    assert_eq!(codes(&issues), "a-plain-door contextUnbound");
    assert_eq!(issues[0].diagnostic.path.as_deref(), Some("#/context/host"));
    let marker = member(
        nodes(&file)["a-plain-door"],
        &["attributes", "ifcxparam::stale"],
    );
    assert_eq!(
        canon(marker),
        r#"{"reason":"contextUnbound","status":"failed"}"#
    );
}

/// An occurrence whose host has no result is pending, and not evaluated with the attributes of the host.
#[test]
fn an_occurrence_waits_for_its_host() {
    let (wall, lining) = (wall(), lining());
    let bundle = Bundle::of(&[&wall, &lining]);
    let flat = hosted(&wall, &lining, r#""w": {"q": "0", "u": "m"}"#, UP);
    let (file, issues) = written("hosted-waiting", &storey("IfcWall", &flat), &bundle);
    let found: Vec<_> = issues
        .iter()
        .map(|i| (i.node.as_deref().unwrap_or_default(), i.diagnostic.pending))
        .collect();
    assert_eq!(found, [("wall", false), ("a-door", true)]);
    let nodes = nodes(&file);
    assert!(!has(nodes["a-door"], "ifcxparam::stale"));
    assert!(has(nodes["a-plain-door"], "ifcxparam::derived"));
}

#[test]
fn an_occurrence_that_reads_its_host_has_one() {
    let (wall, lining) = (wall(), lining());
    let bundle = Bundle::of(&[&wall, &lining]);
    let twice = canon(&storey("IfcWall", &hosted(&wall, &lining, "", UP))).replace(
        r#""Door":"a-plain-door""#,
        r#""Door":"a-plain-door","Two":"a-door""#,
    );
    assert_eq!(
        refused(&json(&twice), &bundle),
        "a-door it reads its host, and is a child of two nodes"
    );
    let pin = pin("lining", &lining);
    let ring = format!(
        r#"{{"path": "a", "ref": {pin}, "children": {{"B": "b"}}}}, {{"path": "b", "ref": {pin}, "children": {{"A": "a"}}}}"#
    );
    let found = refused(&storey("IfcWall", &ring), &bundle);
    assert!(found.ends_with("it is its own host"), "{found}");
}

#[test]
fn generated_children_cannot_replace_the_baked_body() {
    let original = window();
    let shared = original.replace(r#""id":"left""#, r#""id":"Body""#);
    let element = original.replacen(
        r#""ops":["#,
        r#""ops":[{"class":"IfcMember","id":"Body","op":"element"},"#,
        1,
    );
    for doc in [shared.replace("ifcx-param/1.1", "ifcx-param/1.0"), element] {
        let bundle = Bundle::of(&[&doc, HANDLE]);
        let ty = window_type("type", &doc, "");
        let occurrence = r#"{"path":"window","type":"type","values":{"mark":"W"}}"#;
        let why = refused(&input(&ty, occurrence), &bundle);
        assert!(why.contains("window duplicate child name Body"), "{why}");
    }
}

#[test]
fn a_door_reads_the_computed_width_but_never_an_angle_as_a_length() {
    let lining = lining();
    let property = hosting(
        "wall",
        r#""class":"IfcWall","inputs":{"w":{"type":"length","scope":"instance","default":{"q":"360","u":"mm"}}},
        "properties":{"org.example::prop::Width":"= w"},
        "representations":[{"identifier":"Body","ops":[{"id":"b","op":"block","x":"= [0 m, 5 m]","y":"= [0 m, w]","z":"= [0 m, 3 m]"}]}]"#,
    );
    let angle = hosting(
        "wall",
        r#""class":"IfcWall","inputs":{},
        "interface":{"outputs":{"thickness":{"type":"angle","expr":"= 0.3 rad"}}},
        "representations":[{"identifier":"Body","ops":[{"id":"b","op":"block","x":"= [0 m, 5 m]","y":"= [0 m, 1 m]","z":"= [0 m, 3 m]"}]}]"#,
    );
    let build = |wall: &str| {
        let input = storey("IfcWall", &hosted(wall, &lining, "", UP));
        let layer = write(
            &input,
            &Bundle::of(&[wall, &lining]),
            FileLimits::default(),
            &mut NoKernel,
        )
        .expect("layer");
        (json(&layer.json), layer.issues)
    };
    let (file, issues) = build(&property);
    assert_eq!(codes(&issues), "");
    assert_eq!(
        context(&file, "a-door"),
        r#"{"cut":{"height":0.75},"host":{"thickness":0.36}}"#
    );
    assert_eq!(codes(&build(&angle).1), "a-door contextField");
}

#[test]
fn a_view_cut_requires_a_proper_turn_about_z() {
    let (wall, lining) = (wall(), lining());
    let bundle = Bundle::of(&[&wall, &lining]);
    for (xy, bound) in [
        ("[1, 0.2, 0, 0], [0, 1, 0, 0]", false),
        ("[-1, 0, 0, 0], [0, 1, 0, 0]", false),
        ("[2, 0, 0, 0], [0, 2, 0, 0]", false),
        ("[0.6, 0.8, 0, 0], [-0.8, 0.600000000000001, 0, 0]", true),
    ] {
        let occurrences =
            hosted(&wall, &lining, "", UP).replacen("[1, 0, 0, 0], [0, 1, 0, 0]", xy, 1);
        let input = storey("IfcWall", &occurrences);
        let layer = write(&input, &bundle, FileLimits::default(), &mut NoKernel).expect("layer");
        assert_eq!(
            context(&json(&layer.json), "a-door").contains("height"),
            bound,
            "{xy}"
        );
    }
}

/// A window as deep as its wall and 10 mm more at the back, its void from `from` on.
fn casement(from: &str) -> String {
    hosting(
        "casement",
        &r#""class": "IfcWindow", "inputs": {},
        "context": {"host": {"from": "parent", "required": true, "provides": {"thickness": {"type": "length",
            "from": {"output": "thickness"}}}}},
        "interface": {"voids": {"hole": {"id": "h", "op": "block",
            "x": "= [0 m, 1 m]", "y": "= [FROM, host.thickness + 10 mm]", "z": "= [0 m, 1 m]"}}},
        "representations": [{"identifier": "Body", "ops": [{"id": "b", "op": "block",
            "x": "= [0 m, 1 m]", "y": "= [0 m, 50 mm]", "z": "= [0 m, 1 m]"}]}]"#
            .replace("FROM", from),
    )
}

/// The wall with a window 1 m along it, 1 m up, and one without a placement of its own, whose paths are before and
/// after that of the wall. The second stands at the origin of the wall, which goes 1 m to its left and 1 m down.
fn with_windows(wall: &str, window: &str) -> Value {
    let occurrences = format!(
        r#"{{"path": "a-window", "ref": {window}, "attributes": {{"usd::xformop": {{"transform":
            [[1, 0, 0, 0], [0, 1, 0, 0], [0, 0, 1, 0], [1.5, 0, 0.5, 1]]}}}}}},
        {{"path": "z-window", "ref": {window}}},
        {{"path": "wall", "ref": {}, "attributes": {{"usd::xformop": {raised}}}, "children": {{"A": "a-window", "Z": "z-window"}}}}"#,
        pin("wall", wall),
        window = pin("casement", window),
        raised = at(1.0, UP),
    );
    let input = canon(&storey("IfcWall", &occurrences));
    // The plain wall has no child here.
    json(&input.replace(r#""children":{"Door":"a-plain-door"}"#, r#""children":{}"#))
}

/// An occurrence with windows in it is written cut: its base, its body and the stamp of both windows, the one without a
/// placement at the identity.
#[test]
fn a_wall_is_written_cut_by_the_windows_in_it() {
    let (wall, window) = (wall_from("-1 m"), casement("-10 mm"));
    let bundle = Bundle::of(&[&wall, &window]);
    let mut kernel = Boxes::default();
    let input = with_windows(&wall, &window);
    let (file, issues) = written_by("cut", &input, &bundle, &mut kernel);
    assert_eq!(codes(&issues), "");
    let nodes = nodes(&file);
    let record = member(nodes["wall"], &["attributes", "ifcxparam::derived"]);
    assert_eq!(canon(member(record, &["baseKnown"])), "true");
    let cuts = items(get(record, "cuts"));
    let stamp: Vec<String> = (cuts.iter())
        .map(|c| {
            let [child, void] = ["child", "void"].map(|m| canon(member(c, &[m])));
            format!("{child} {void} {}", canon(member(c, &["transform"])))
        })
        .collect();
    assert_eq!(
        stamp,
        [
            r#""a-window" "Void" [[1,0,0,0],[0,1,0,0],[0,0,1,0],[1.5,0,0.5,1]]"#,
            r#""z-window" "Void" [[1,0,0,0],[0,1,0,0],[0,0,1,0],[0,0,0,1]]"#,
        ]
    );
    let volume = |path: &str, child: &str| volume_of(&file, path, child);
    // 5 m by 300 mm by 3 m, and 1 m by 300 mm by 1 m of it for each window.
    assert!((volume("wall", "BodyBase") - 4.5).abs() < 1e-9);
    assert!((volume("wall", "Body") - 3.9).abs() < 1e-9);
    assert!((volume("a-window", "Void") - 0.32).abs() < 1e-9);
    assert_eq!(kernel.calls.len(), 1);
}

/// A wall that cannot be cut is written without a result and marked, a pending one without a mark, and the windows in
/// either as they are.
#[test]
fn a_wall_that_is_not_cut_has_no_result() {
    let marker = r#"{"reason":"voidOvershoot","status":"failed"}"#;
    for (from, code, marker) in [
        ("0 mm", "voidOvershoot", Some(marker)),
        ("-10 mm", "pending", None),
    ] {
        let (wall, window) = (wall_from("-1 m"), casement(from));
        let bundle = Bundle::of(&[&wall, &window]);
        let input = with_windows(&wall, &window);
        let layer = write(&input, &bundle, FileLimits::default(), &mut Spent).expect("layer");
        let [issue] = &layer.issues[..] else {
            panic!("{}", codes(&layer.issues));
        };
        assert!(codes(&layer.issues).starts_with(&format!("wall {code}")));
        assert_eq!(issue.diagnostic.pending, marker.is_none());
        let file = json(&layer.json);
        let nodes = nodes(&file);
        let attributes = member(nodes["wall"], &["attributes"]);
        assert_eq!(
            get(attributes, "ifcxparam::stale").map(canon).as_deref(),
            marker
        );
        assert!(!has(nodes["wall"], "ifcxparam::derived"));
        assert!(has(nodes["a-window"], "ifcxparam::derived"));
    }
}

/// An opening `size` wide and high whose void goes from `from` to `to` through its host, as deep as `thickness`
/// itself. It reads nothing of its host.
fn opening(name: &str, size: &str, reach: [&str; 2], thickness: &str) -> String {
    opening_when("= true", name, size, reach, thickness)
}

/// That opening, its void drawn when `when` holds.
fn opening_when(
    when: &str,
    name: &str,
    size: &str,
    [from, to]: [&str; 2],
    thickness: &str,
) -> String {
    hosting(
        name,
        &r#""class": "IfcWindow", "inputs": {},
        "interface": {"voids": {"hole": {"id": "h", "op": "block", "when": "WHEN",
            "x": "= [0 m, SIZE]", "y": "= [FROM, TO]", "z": "= [0 m, SIZE]"}}},
        "representations": [{"identifier": "Body", "ops": [{"id": "b", "op": "block",
            "x": "= [0 m, SIZE]", "y": "= [0 m, THICK]", "z": "= [0 m, SIZE]"}]}]"#
            .replace("WHEN", when)
            .replace("SIZE", size)
            .replace("FROM", from)
            .replace("TO", to)
            .replace("THICK", thickness),
    )
}

/// A definition of 1.1 whose `Body` is `ops`, in which `#name` stands for the reference to one of `uses`.
fn using(name: &str, ops: &str, uses: &[(&str, &String)]) -> String {
    using_with("", name, ops, uses)
}

/// That definition with `more` members.
fn using_with(more: &str, name: &str, ops: &str, uses: &[(&str, &String)]) -> String {
    let mut ops = ops.to_string();
    for (used, document) in uses {
        ops = ops.replace(&format!("\"#{used}\""), &pin(used, document));
    }
    let source = format!(
        r#"{{"form": "source", "kind": "definition", "id": "example.org/test/{name}",
        "version": "1.0.0", "language": "ifcx-param/1.1", "class": "IfcWall", "inputs": {{}}, {more}
        "representations": [{{"identifier": "Body", "ops": [{ops}]}}]}}"#
    );
    let find = |_: &str, wanted: &str| {
        let mut all = uses.iter().map(|(_, document)| *document);
        all.find(|d| digest(d.as_bytes()) == wanted).cloned()
    };
    let document = Document::load_with(&source, &find);
    let document = document.unwrap_or_else(|errors| panic!("{errors:?}"));
    document.canonical().to_string()
}

/// A block `b` from the origin to the three lengths, as an op.
fn solid([x, y, z]: [&str; 3]) -> String {
    format!(
        r#"{{"id": "b", "op": "block", "x": "= [0 m, {x}]", "y": "= [0 m, {y}]", "z": "= [0 m, {z}]"}}"#
    )
}

/// An occurrence of `document` at `place`, its children named by their paths.
fn placed(
    path: &str,
    (name, document): (&str, &str),
    place: [f64; 3],
    children: &[&str],
) -> String {
    turned(path, (name, document), ("[1, 0, 0, 0]", place), children)
}

/// The same with `along` as the row of its x axis.
fn turned(
    path: &str,
    (name, document): (&str, &str),
    (along, [x, y, z]): (&str, [f64; 3]),
    children: &[&str],
) -> String {
    let children: Vec<String> = children
        .iter()
        .map(|c| format!(r#""{c}": "{c}""#))
        .collect();
    format!(
        r#"{{"path": "{path}", "ref": {}, "attributes": {{"usd::xformop": {{"transform":
            [{along}, [0, 1, 0, 0], [0, 0, 1, 0], [{x}, {y}, {z}, 1]]}}}}, "children": {{{}}}}}"#,
        pin(name, document),
        children.join(", ")
    )
}

/// The storey with `occurrences`, the plain wall with `plain` in it. It is the parent of `wall`, if there is one.
fn with_openings(occurrences: &[String], plain: &str) -> Value {
    let input = canon(&storey("IfcWall", &occurrences.join(", ")));
    let plain = format!(r#""children":{{{plain}}}"#);
    let input = input.replace(r#""children":{"Door":"a-plain-door"}"#, &plain);
    let wall = occurrences.iter().any(|o| o.contains(r#""path": "wall""#));
    json(&match wall {
        true => input,
        false => input.replace(r#","Wall":"wall""#, ""),
    })
}

/// The paths of the openings that the record of the node at `path` names, `None` without `cuts`.
fn stamped(file: &Value, path: &str) -> Option<Vec<String>> {
    let nodes = nodes(file);
    let attributes = member(nodes[path], &["attributes"]);
    let cuts = get(member(attributes, &["ifcxparam::derived"]), "cuts")?;
    let child = |cut: &Value| text(member(cut, &["child"])).to_string();
    Some(items(Some(cuts)).iter().map(child).collect())
}

/// The volume in m³ of the mesh child `child` of the node at `path`.
fn volume_of(file: &Value, path: &str, child: &str) -> f64 {
    let nodes = nodes(file);
    let node = nodes[text(member(nodes[path], &["children", child]))];
    let mesh = member(node, &["attributes", "usd::usdgeom::mesh"]);
    let numbers = |v: &Value| -> Vec<f64> { items(Some(v)).iter().map(common::number).collect() };
    let points = items(get(mesh, "points")).iter().map(numbers);
    let indices = numbers(member(mesh, &["faceVertexIndices"]));
    common::volume(&Mesh {
        points: points.map(|p| [p[0], p[1], p[2]]).collect(),
        triangles: (indices.chunks(3))
            .map(|t| [t[0] as u32, t[1] as u32, t[2] as u32])
            .collect(),
    }) / 6.0
}

/// An opening in an opening is cut first. The stamp of each host names the voids that the finished file has: where the
/// inner one cannot be cut it has no result, and the host around it is whole. The order of the paths changes nothing,
/// nor does a mirrored host.
#[test]
fn a_host_is_cut_after_the_openings_in_it() {
    let wall = wall();
    let window = opening("window", "1 m", ["-10 mm", "310 mm"], "50 mm");
    for (from, good) in [("0 mm", false), ("0.5 mm", false), ("-10 mm", true)] {
        let vent = opening("vent", "100 mm", [from, "60 mm"], "20 mm");
        let bundle = Bundle::of(&[&wall, &window, &vent]);
        for (outer, inner) in [("a-window", "z-vent"), ("z-window", "a-vent")] {
            for along in ["[1, 0, 0, 0]", "[-1, 0, 0, 0]"] {
                let input = with_openings(
                    &[
                        turned("wall", ("wall", &wall), (along, [0.0; 3]), &[outer]),
                        placed(outer, ("window", &window), [1.0, 0.0, 1.0], &[inner]),
                        placed(inner, ("vent", &vent), [0.4, 0.0, 0.4], &[]),
                    ],
                    "",
                );
                let (file, issues) = written_by("", &input, &bundle, &mut Boxes::default());
                let nodes = nodes(&file);
                let what = format!("{from} {outer} {along}: {}", codes(&issues));
                let result = has(nodes[outer], "ifcxparam::derived");
                assert_eq!(result, good, "{what}");
                let stamp = stamped(&file, "wall");
                if good {
                    assert!(issues.is_empty(), "{what}");
                    assert_eq!(stamp, Some(vec![outer.to_string()]), "{what}");
                    assert_eq!(stamped(&file, outer), Some(vec![inner.to_string()]));
                    let left = volume_of(&file, outer, "Body");
                    assert!((left - (0.05 - 0.0005)).abs() < 1e-9, "{what}: {left}");
                    let left = volume_of(&file, "wall", "Body");
                    assert!((left - (4.5 - 0.3)).abs() < 1e-9, "{what}: {left}");
                } else {
                    assert_eq!(codes(&issues), format!("{outer} voidOvershoot"), "{what}");
                    assert_eq!(stamp, None, "{what}");
                    let left = volume_of(&file, "wall", "Body");
                    assert!((left - 4.5).abs() < 1e-9, "{what}: {left}");
                }
            }
        }
    }
}

/// Two openings that are in each other have no order.
#[test]
fn an_opening_is_not_in_itself() {
    let window = opening("window", "1 m", ["-10 mm", "310 mm"], "50 mm");
    let bundle = Bundle::of(&[&window]);
    let input = with_openings(
        &[
            placed("a", ("window", &window), [0.0; 3], &["b"]),
            placed("b", ("window", &window), [0.0; 3], &["a"]),
        ],
        "",
    );
    let message = refused(&input, &bundle);
    assert!(message.contains("itself"), "{message}");
}

/// One opening in many walls is read by each, and what each cut reads and makes is charged to the file before it is
/// made: it ends at the same number of points whatever the order, the walls after it without a result.
#[test]
fn a_cut_is_charged_to_the_file() {
    let wall = wall();
    let window = opening("window", "1 m", ["-10 mm", "310 mm"], "50 mm");
    let bundle = Bundle::of(&[&wall, &window]);
    let run = |walls: usize, children: &[&str], vertices: u64| {
        let mut all = vec![placed("window", ("window", &window), [1.0, 0.0, 1.0], &[])];
        for n in 0..walls {
            all.push(placed(
                &format!("w{n:03}"),
                ("wall", &wall),
                [0.0; 3],
                children,
            ));
        }
        let mut limits = FileLimits::default();
        limits.vertices = vertices;
        let input = with_openings(&all, "");
        write(&input, &bundle, limits, &mut Boxes::default())
    };
    let least = |children: &[&str]| {
        let whole =
            |vertices: &u64| run(1, children, *vertices).is_ok_and(|layer| layer.issues.is_empty());
        (1..400).find(whole).expect("400 points are enough")
    };
    let (uncut, cut) = (least(&[]), least(&["window"]));
    // The wall and the void once as they are read and once as they are handed to the kernel, and the 16 points of the
    // wall with its hole as they are returned.
    let more = cut - uncut;
    assert!(more >= 8 + 8 + 8 + 8 + 16, "{uncut} {cut}");

    let short = run(1, &["window"], cut - 1).expect("written");
    let pending: Vec<_> = short
        .issues
        .iter()
        .filter(|i| i.diagnostic.pending)
        .collect();
    assert_eq!(pending.len(), 1, "{}", codes(&short.issues));
    assert_eq!(pending[0].node.as_deref(), Some("w000"));
    let file = json(&short.json);
    assert!(!has(nodes(&file)["w000"], "ifcxparam::derived"));

    // Each wall costs the same, so the limit ends the run at the wall that the sum gives.
    let all = run(50, &["window"], 1_000_000).expect("written");
    assert_eq!(codes(&all.issues), "");
    let file = json(&all.json);
    for n in 0..50 {
        let stamp = stamped(&file, &format!("w{n:03}"));
        assert_eq!(stamp, Some(vec!["window".to_string()]));
    }
}

/// The work of the cuts is summed over the file, in the order of the hosts. The host that passes the sum and those after it are
/// pending, each with the limit in its message, and none is written uncut. A caller may raise the sum.
#[test]
fn the_work_of_the_cuts_of_a_file_is_bounded() {
    // A wall and a window of 12 triangles each: 2 x 12^2 + 200 x 24 + 1.
    const ONE: u64 = 5089;
    let wall = wall();
    let window = opening("window", "1 m", ["-10 mm", "310 mm"], "50 mm");
    let bundle = Bundle::of(&[&wall, &window]);
    let mut all = vec![placed("window", ("window", &window), [1.0, 0.0, 1.0], &[])];
    // Given the other way round, and taken by path.
    for path in ["w4", "w3", "w2", "w1"] {
        all.push(placed(path, ("wall", &wall), [0.0; 3], &["window"]));
    }
    all.push(placed("x", ("wall", &wall), [0.0; 3], &[]));
    let input = with_openings(&all, "");
    for (cut_work, cut) in [(4 * ONE, 4), (4 * ONE - 1, 3), (2 * ONE, 2), (ONE - 1, 0)] {
        let mut limits = FileLimits::default();
        limits.cut_work = cut_work;
        let mut kernel = Boxes::default();
        let layer = write(&input, &bundle, limits, &mut kernel).expect("written");
        assert_eq!(kernel.calls.len(), cut, "{cut_work}");
        let file = json(&layer.json);
        for n in 1..=4 {
            let path = format!("w{n}");
            let derived = has(nodes(&file)[path.as_str()], "ifcxparam::derived");
            assert_eq!(derived, n <= cut, "{cut_work} {path}");
            if derived {
                let window = Some(vec!["window".to_string()]);
                assert_eq!(stamped(&file, &path), window, "{cut_work} {path}");
            }
        }
        // What is not cut keeps its result.
        for path in ["window", "x"] {
            assert!(has(nodes(&file)[path], "ifcxparam::derived"), "{path}");
        }
        let pending = (cut + 1..=4).map(|n| {
            let stop = "evaluation stopped at the per-file limit on work of cuts";
            format!("w{n} pending: {stop}, at instance w{}", cut + 1)
        });
        assert_eq!(codes(&layer.issues), pending.collect::<Vec<_>>().join("; "));
        assert!(layer.issues.iter().all(|i| i.diagnostic.pending));
    }
}

/// #180: each parent must give the same declared bindings. The opening
/// sorts before either wall, so a host output also tests dependency order.
#[test]
fn a_shared_opening_has_one_context_in_either_order() {
    let wall = wall();
    let cut = r#""cut":{"kind":"viewCut","provides":{"height":{"type":"length"}}}"#;
    let host = r#""host":{"from":"parent","provides":{"thickness":{"type":"length","from":{"output":"thickness"}}}}"#;
    for (declaration, height, want) in [
        (cut, "cut.height", r#"{"cut":{"height":1}}"#),
        (host, "host.thickness", r#"{"host":{"thickness":0.3}}"#),
    ] {
        let pane = hosting(
            "pane",
            &format!(
                r#""class":"IfcWindow","inputs":{{}},
            "context":{{{declaration}}},
            "interface":{{"voids":{{"hole":{{"id":"h","op":"block",
                "x":"= [0 m, 1 m]","y":"= [-10 mm, 310 mm]","z":"= [0 m, {height}]"}}}}}},
            "representations":[{{"identifier":"Body","ops":[{}]}}]"#,
                solid(["1 m", "50 mm", "1 m"])
            ),
        );
        let bundle = Bundle::of(&[&wall, &pane]);
        for differs in [false, true] {
            let z = if differs && declaration == cut {
                0.5
            } else {
                0.0
            };
            let mut other = placed("other", ("wall", &wall), [0.0, 0.0, z], &["a-pane"]);
            if differs && declaration == host {
                other = other.replace(r#""ref":"#, r#""values":{"w":{"q":"250","u":"mm"}},"ref":"#);
            }
            let mut occurrences = [
                placed("wall", ("wall", &wall), [0.0; 3], &["a-pane"]),
                other,
                placed("a-pane", ("pane", &pane), [1.0, 0.0, 0.5], &[]),
            ];
            for _ in 0..2 {
                occurrences.swap(0, 1);
                let input = json(
                    &canon(&with_openings(&occurrences, ""))
                        .replace(r#""Wall":"wall""#, r#""Wall":"wall","Other":"other""#),
                );
                if differs {
                    let result = write(
                        &input,
                        &bundle,
                        FileLimits::default(),
                        &mut Boxes::default(),
                    );
                    assert_eq!(
                        codes(&result.expect_err("conflicting contexts")),
                        "a-pane openingContext"
                    );
                } else {
                    let name = if declaration == host {
                        "cut-shared"
                    } else {
                        "cut-view"
                    };
                    let (file, issues) = written_by(name, &input, &bundle, &mut Boxes::default());
                    assert_eq!(codes(&issues), "");
                    assert_eq!(context(&file, "a-pane"), want);
                    for path in ["wall", "other"] {
                        assert_eq!(stamped(&file, path).unwrap(), ["a-pane"]);
                    }
                }
            }
        }
    }
}

/// An opening that a host generates cuts it, beside those that are occurrences in it, and so in a wall that is
/// generated itself.
#[test]
fn a_generated_opening_cuts_its_host() {
    let vent = opening("vent", "100 mm", ["-10 mm", "310 mm"], "20 mm");
    let window = opening("window", "1 m", ["-10 mm", "310 mm"], "50 mm");
    let ops = format!(
        r##"{}, {{"id": "v", "op": "use", "shared": true, "ref": "#vent",
            "at": {{"origin": ["= 3 m", "= 0 m", "= 1 m"]}}}}"##,
        solid(["5 m", "300 mm", "3 m"])
    );
    let wall = using("wall", &ops, &[("vent", &vent)]);
    let ops = format!(
        r##"{}, {{"id": "w", "op": "use", "shared": true, "ref": "#wall",
            "at": {{"origin": ["= 0 m", "= 2 m", "= 0 m"]}}}}"##,
        solid(["5 m", "1 m", "100 mm"])
    );
    let house = using("house", &ops, &[("wall", &wall), ("vent", &vent)]);
    let bundle = Bundle::of(&[&vent, &window, &wall, &house]);
    let input = with_openings(
        &[
            placed("wall", ("wall", &wall), [0.0; 3], &["window"]),
            placed("window", ("window", &window), [1.0, 0.0, 1.0], &[]),
            placed("house", ("house", &house), [0.0; 3], &[]),
        ],
        "",
    );
    let (file, issues) = written_by("cut-generated", &input, &bundle, &mut Boxes::default());
    assert_eq!(codes(&issues), "");
    let stamp = stamped(&file, "wall").expect("cut");
    assert_eq!(stamp.len(), 2);
    assert!(stamp.contains(&"window".to_string()));
    // #180: another host must never quietly keep its whole body when it
    // names a generated opening. Check both kinds of input child edge.
    let generated = stamp.iter().find(|id| *id != "window").unwrap();
    let other = using("other", &solid(["5 m", "300 mm", "3 m"]), &[]);
    let more = Bundle::of(&[&vent, &wall, &other]);
    for plain in [false, true] {
        let mut placed_hosts = vec![placed("wall", ("wall", &wall), [0.0; 3], &[])];
        let edge = if plain {
            format!(r#""Vent":"{generated}""#)
        } else {
            placed_hosts.push(placed("other", ("other", &other), [0.0; 3], &[generated]));
            String::new()
        };
        let input = with_openings(&placed_hosts, &edge);
        let result = write(&input, &more, FileLimits::default(), &mut Boxes::default());
        let found = result.expect_err("outside edge to generated opening");
        let host = if plain { "plain" } else { "other" };
        assert_eq!(codes(&found), format!("{host} generatedOpening"));
    }
    // Of two such hosts the first by UTF-16 code units is named, whichever the input has first.
    let mut hosts =
        [WIDE, DOOR, "other"].map(|path| placed(path, ("other", &other), [0.0; 3], &[generated]));
    for _ in 0..3 {
        hosts.rotate_left(1);
        let mut all = vec![placed("wall", ("wall", &wall), [0.0; 3], &[])];
        all.extend(hosts[..2].iter().cloned());
        let result = write(
            &with_openings(&all, ""),
            &more,
            FileLimits::default(),
            &mut Boxes::default(),
        );
        let there = |path: &str| {
            all.iter()
                .any(|o| o.contains(&format!(r#""path": "{path}""#)))
        };
        let first = ["other", DOOR, WIDE].into_iter().find(|path| there(path));
        let found = codes(&result.expect_err("two outside edges"));
        assert_eq!(found, format!("{} generatedOpening", first.unwrap()));
    }
    let left = volume_of(&file, "wall", "Body");
    assert!((left - (4.5 - 0.3 - 0.003)).abs() < 1e-9, "{left}");

    // The house itself has no opening; the wall in it has one.
    assert_eq!(stamped(&file, "house"), None);
    let all = nodes(&file);
    let cut = all.keys().filter(|path| {
        let attributes = get(all[*path], "attributes");
        let record = attributes.and_then(|a| get(a, "ifcxparam::derived"));
        record.is_some_and(|r| get(r, "cuts").is_some()) && **path != "wall"
    });
    let cut: Vec<_> = cut.collect();
    assert_eq!(cut.len(), 1, "{cut:?}");
    let left = volume_of(&file, cut[0], "Body");
    assert!((left - (4.5 - 0.003)).abs() < 1e-9, "{left}");
}

/// A door, U+1F6AA, and a wide tilde, U+FF5E: in this order by UTF-16 code units, the other way round in UTF-8.
const DOOR: &str = "\u{1f6aa}";
const WIDE: &str = "\u{ff5e}";

/// An opening is a child with a stored void. A generated child whose void draws nothing is none, so another node may name it.
#[test]
fn a_generated_child_without_a_stored_void_is_no_opening() {
    let vent = opening_when("= false", "vent", "100 mm", ["-10 mm", "310 mm"], "20 mm");
    let ops = format!(
        r##"{}, {{"id": "v", "op": "use", "shared": true, "ref": "#vent",
            "at": {{"origin": ["= 3 m", "= 0 m", "= 1 m"]}}}}"##,
        solid(["5 m", "300 mm", "3 m"])
    );
    let wall = using("wall", &ops, &[("vent", &vent)]);
    let other = using("other", &solid(["5 m", "300 mm", "3 m"]), &[]);
    let bundle = Bundle::of(&[&vent, &wall, &other]);
    let wall = placed("wall", ("wall", &wall), [0.0; 3], &[]);
    let input = with_openings(std::slice::from_ref(&wall), "");
    let (file, _) = written_by("", &input, &bundle, &mut NoKernel);
    let children = entries(get(nodes(&file)["wall"], "children"));
    let generated = children.iter().find(|(name, _)| *name == "v");
    let generated = text(generated.expect("the vent").1);
    let other = placed("other", ("other", &other), [0.0; 3], &[generated]);
    let input = with_openings(&[wall, other], "");
    let (file, issues) = written_by("cut-not-drawn", &input, &bundle, &mut NoKernel);
    assert_eq!(codes(&issues), "");
    assert_eq!(stamped(&file, "wall"), None);
}

/// Hosts are cut, and named in issues, in the order of their paths by UTF-16 code units.
#[test]
fn hosts_are_taken_in_the_order_of_the_specification() {
    let wall = wall();
    let window = opening("window", "1 m", ["-10 mm", "310 mm"], "50 mm");
    let vent = opening("vent", "100 mm", ["-10 mm", "60 mm"], "20 mm");
    let bundle = Bundle::of(&[&wall, &window, &vent]);
    let input = with_openings(
        &[
            placed("wall", ("wall", &wall), [0.0; 3], &[WIDE, DOOR]),
            placed(WIDE, ("window", &window), [1.0, 0.0, 1.0], &["vent"]),
            placed(DOOR, ("window", &window), [3.0, 0.0, 1.0], &["vent"]),
            placed("vent", ("vent", &vent), [0.4, 0.0, 0.4], &[]),
        ],
        "",
    );
    let no = || Err(KernelFailure::Rejected("no".into()));
    let (_, issues) = written_by("", &input, &bundle, &mut Scripted::new([no(), no()]));
    assert_eq!(
        codes(&issues),
        format!("{DOOR} kernelBoolean; {WIDE} kernelBoolean")
    );

    // Two plain nodes with an opening in each.
    let input = with_openings(
        &[placed("vent", ("vent", &vent), [1.0, 0.0, 1.0], &[])],
        r#""Vent":"vent""#,
    );
    let both = format!(r#""Plain":"{WIDE}","Plain2":"{DOOR}""#);
    let Value::Object(mut input) = json(&canon(&input).replace(r#""Plain":"plain""#, &both)) else {
        panic!("an object");
    };
    let Some(Value::Array(all)) = input.get_mut("nodes") else {
        panic!("nodes");
    };
    let plain = all.pop().expect("the plain node");
    for path in [WIDE, DOOR] {
        let Value::Object(mut node) = plain.clone() else {
            panic!("an object");
        };
        node.insert("path".to_string(), Value::String(path.to_string()));
        all.push(Value::Object(node));
    }
    let (_, issues) = written_by("", &Value::Object(input), &bundle, &mut NoKernel);
    let named: Vec<_> = issues.iter().filter_map(|i| i.node.as_deref()).collect();
    assert_eq!(named, [DOOR, WIDE], "{}", codes(&issues));
}

/// Once the file has stopped, an opening without a result would leave its host like one without openings. So a host
/// that its openings cut is pending too, whatever stopped the file. One that is not cut keeps the result it has.
#[test]
fn a_stopped_file_leaves_no_host_uncut() {
    let wall = wall();
    let window = opening("window", "1 m", ["-10 mm", "310 mm"], "50 mm");
    let vent = opening("vent", "100 mm", ["-10 mm", "60 mm"], "20 mm");
    let body = solid(["5 m", "300 mm", "3 m"]);
    let old = using("wall", &body, &[]).replace("ifcx-param/1.1", "ifcx-param/1.0");
    let element = r#"{"id": "e", "op": "element", "class": "IfcWall",
        "representations": [{"identifier": "Body", "ops": [BODY]}]}"#;
    let element = element.replace("BODY", &body.replace(r#""id": "b""#, r#""id": "c""#));
    let beside = using("wall", &format!("{body}, {element}"), &[]);
    let hole = |path: &str, children: &[&str]| {
        placed(path, ("window", &window), [1.0, 0.0, 1.0], children)
    };
    let host = |path: &str, document: &str, child: &str| {
        placed(path, ("wall", document), [0.0; 3], &[child])
    };
    let nested = || {
        vec![
            host("wall", &wall, "window"),
            hole("window", &["vent"]),
            placed("vent", ("vent", &vent), [0.4, 0.0, 0.4], &[]),
        ]
    };
    let bundle = Bundle::of(&[&wall, &window, &vent, &old, &beside]);
    let results = |layer: &Layer, paths: &[&str], whole: &Value| -> usize {
        let file = json(&layer.json);
        let (here, there) = (nodes(&file), nodes(whole));
        let of_path = |path: &&&str| {
            let derived = has(here[**path], "ifcxparam::derived");
            let mut issues = layer.issues.iter().filter(|i| i.diagnostic.pending);
            let pending = issues.any(|i| i.node.as_deref() == Some(**path));
            assert_ne!(derived, pending, "{path}: {}", codes(&layer.issues));
            // A result is the one of the file that did not stop.
            assert!(
                !derived || canon(here[**path]) == canon(there[**path]),
                "{path}"
            );
            derived
        };
        paths.iter().filter(of_path).count()
    };
    for (all, paths) in [
        (nested(), &["wall", "window", "vent"][..]),
        // The host comes first and its opening is never reached.
        (
            vec![host("a_wall", &wall, "z_window"), hole("z_window", &[])],
            &["a_wall", "z_window"],
        ),
        // A host that is not cut and one with a node of its own, each with its opening known when a later occurrence stops the file.
        (
            vec![
                host("b_wall", &old, "a_window"),
                hole("a_window", &[]),
                hole("z_window", &[]),
            ],
            &["b_wall", "a_window", "z_window"],
        ),
        (
            vec![
                host("b_wall", &beside, "a_window"),
                hole("a_window", &[]),
                hole("z_window", &[]),
            ],
            &["b_wall", "a_window", "z_window"],
        ),
    ] {
        let input = with_openings(&all, "");
        let run = |limits| write(&input, &bundle, limits, &mut Boxes::default());
        let whole = run(FileLimits::default()).expect("written");
        let file = json(&whole.json);
        assert_eq!(results(&whole, paths, &file), paths.len());
        let mut seen = BTreeSet::new();
        let instances = (0..=4).map(|n| {
            let mut limits = FileLimits::default();
            limits.instances = n;
            limits
        });
        let vertices = (0..300).map(|n| {
            let mut limits = FileLimits::default();
            limits.vertices = 2 * n;
            limits
        });
        for limits in instances.chain(vertices) {
            let layer = run(limits).expect("written");
            seen.insert(results(&layer, paths, &file));
        }
        // None, all, and some of them.
        assert!(seen.contains(&0) && seen.contains(&paths.len()), "{seen:?}");
    }

    // The wall of 1.0 is evaluated and then the file stops: it keeps its result, and the other wall does not. An opening that it
    // never reached takes nothing away from the first either.
    for (wall_of, kept) in [(&old, true), (&wall, false)] {
        for opening in ["a_window", "z_window"] {
            let all = [
                host("b_wall", wall_of, opening),
                hole("a_window", &[]),
                hole("z_window", &[]),
            ];
            let mut limits = FileLimits::default();
            limits.instances = 2;
            let layer = write(
                &with_openings(&all, ""),
                &bundle,
                limits,
                &mut Boxes::default(),
            );
            let layer = layer.expect("written");
            let file = json(&layer.json);
            let found = codes(&layer.issues);
            assert_eq!(
                has(nodes(&file)["b_wall"], "ifcxparam::derived"),
                kept,
                "{opening}: {found}"
            );
            assert!(
                !has(nodes(&file)["z_window"], "ifcxparam::derived"),
                "{opening}: {found}"
            );
            assert_eq!(
                found.contains("b_wall its definition is of 1.0"),
                kept,
                "{opening}: {found}"
            );
        }
    }

    // Nothing is left to cut in a wall whose opening failed, so a later stop does not withhold it. The stop is named.
    let failing = unfinished("failing", ["-10 mm", "310 mm"], -8);
    let all = [
        host("b_wall", &wall, "a_window"),
        placed("a_window", ("failing", &failing), [1.0, 0.0, 1.0], &[]),
        hole("z_window", &[]),
    ];
    let mut limits = FileLimits::default();
    limits.instances = 2;
    let bundle = Bundle::of(&[&wall, &window, &vent, &failing]);
    let input = with_openings(&all, "");
    let layer = write(&input, &bundle, limits, &mut Deep::default()).expect("written");
    let file = json(&layer.json);
    assert!(has(nodes(&file)["b_wall"], "ifcxparam::derived"));
    assert_eq!(
        codes(&layer.issues),
        "a_window kernelBoolean; z_window pending: evaluation stopped at the per-file limit on instances evaluated, at instance z_window"
    );

    // An opening that is not supported has no marker, so the wall that it would cut waits, here for the limit. That of 1.0 does not.
    let (slotted, plan) = unsupported();
    for (wall_of, kept) in [(&old, true), (&wall, false)] {
        let opening = placed("a_window", ("slotted", &slotted), [1.0, 0.0, 1.0], &[]);
        let all = [
            host("b_wall", wall_of, "a_window"),
            with_plan(&opening, &plan),
            hole("z_window", &[]),
        ];
        let mut limits = FileLimits::default();
        limits.instances = 2;
        let bundle = Bundle::of(&[wall_of, &window, &slotted, &plan, HANDLE]);
        let input = with_openings(&all, "");
        let layer = write(&input, &bundle, limits, &mut NoKernel).expect("written");
        let file = json(&layer.json);
        let found = codes(&layer.issues);
        let of = |path: &str| has(nodes(&file)[path], "ifcxparam::derived");
        assert_eq!([of("a_window"), of("b_wall")], [false, kept], "{found}");
        assert!(!has(nodes(&file)["a_window"], "ifcxparam::stale"));
        let mut here = layer.issues.iter();
        let here = here.find(|i| i.node.as_deref() == Some("b_wall"));
        let message = &here.expect("an issue at the wall").diagnostic.message;
        let want = match kept {
            true => "its definition is of 1.0",
            false => "pending: evaluation stopped at the per-file limit",
        };
        assert!(message.starts_with(want), "{message}");
    }

    // The cut of the window spends the time of the caller, so the wall is not begun.
    let spent = Cell::new(false);
    let watched = Watched(&bundle, &spent);
    let input = with_openings(&nested(), "");
    let layer = write(&input, &watched, FileLimits::default(), &mut Slow(&spent)).expect("written");
    let file = json(&layer.json);
    let pending = |path: &str| !has(nodes(&file)[path], "ifcxparam::derived");
    assert!(pending("window") && pending("wall") && !pending("vent"));
    assert!(layer.issues.iter().all(|i| i.diagnostic.pending));
}

/// The sum of the cuts is one of the limits that stop a file, so a host whose openings are not reached is pending too.
#[test]
fn the_work_of_the_cuts_leaves_no_host_uncut() {
    let wall = wall();
    let window = opening("window", "1 m", ["-10 mm", "310 mm"], "50 mm");
    let vent = opening("vent", "100 mm", ["-10 mm", "60 mm"], "20 mm");
    let ops = format!(
        r##"{}, {{"id": "v", "op": "use", "shared": true, "ref": "#window",
            "at": {{"origin": ["= 3 m", "= 0 m", "= 1 m"]}}}}"##,
        solid(["5 m", "300 mm", "3 m"])
    );
    let other = using("wall", &ops, &[("window", &window)]);
    let bundle = Bundle::of(&[&wall, &window, &vent, &other]);
    // One unit less than a cut of 12 triangles with 12 takes.
    let mut limits = FileLimits::default();
    limits.cut_work = 5088;

    // The cut of the window stops the file, so the wall it is in is not written without it.
    let nested = with_openings(
        &[
            placed("wall", ("wall", &wall), [0.0; 3], &["window"]),
            placed("window", ("window", &window), [1.0, 0.0, 1.0], &["vent"]),
            placed("vent", ("vent", &vent), [0.4, 0.0, 0.4], &[]),
        ],
        "",
    );
    // `b_gen` draws its own opening, so it is cut before `c_window` is evaluated.
    let between = with_openings(
        &[
            placed("a_wall", ("wall", &wall), [0.0; 3], &["c_window"]),
            placed("b_gen", ("wall", &other), [0.0; 3], &[]),
            placed("c_window", ("window", &window), [1.0, 0.0, 1.0], &[]),
        ],
        "",
    );
    for (input, whole, left) in [
        (&nested, &["vent"][..], &["window", "wall"][..]),
        (&between, &[], &["b_gen", "a_wall", "c_window"]),
    ] {
        let mut kernel = Boxes::default();
        let layer = write(input, &bundle, limits, &mut kernel).expect("written");
        assert!(kernel.calls.is_empty());
        let file = json(&layer.json);
        for path in whole {
            assert!(has(nodes(&file)[path], "ifcxparam::derived"), "{path}");
        }
        for path in left {
            assert!(!has(nodes(&file)[path], "ifcxparam::derived"), "{path}");
            let of_path = |i: &&Issue| i.node.as_deref() == Some(*path) && i.diagnostic.pending;
            let issue = layer.issues.iter().find(of_path).expect("pending");
            let message = &issue.diagnostic.message;
            assert!(message.contains("work of cuts"), "{path}: {message}");
        }
    }
}

/// A kernel that rejects a boolean with an operand from 8 m below on and runs out of its budget at one from 7 m below on.
#[derive(Default)]
struct Deep(Boxes);

impl Kernel for Deep {
    fn difference(&mut self, first: &Mesh, others: &[Mesh]) -> Result<Mesh, KernelFailure> {
        let points = others.iter().flat_map(|mesh| &mesh.points);
        let low = points.map(|p| p[2]).fold(0.0, f64::min);
        if low <= -8.0 {
            return Err(KernelFailure::Rejected("no".into()));
        }
        if low <= -7.0 {
            return Err(KernelFailure::Pending);
        }
        self.0.difference(first, others)
    }

    fn union(&mut self, all: &[Mesh]) -> Result<Mesh, KernelFailure> {
        self.0.union(all)
    }
}

/// The opening [`opening`] draws, its body a boolean that [`Deep`] does not finish: for `low` -7 pending, for -8 failed.
fn unfinished(name: &str, [from, to]: [&str; 2], low: i32) -> String {
    hosting(
        name,
        &r#""class": "IfcWindow", "inputs": {},
        "interface": {"voids": {"hole": {"id": "h", "op": "block",
            "x": "= [0 m, 100 mm]", "y": "= [FROM, TO]", "z": "= [0 m, 100 mm]"}}},
        "representations": [{"identifier": "Body", "ops": [
            {"id": "a", "op": "block", "x": "= [0 m, 1 m]", "y": "= [0 m, 50 mm]", "z": "= [0 m, 1 m]"},
            {"id": "t", "op": "block", "x": "= [0 m, 1 m]", "y": "= [0 m, 50 mm]", "z": "= [LOW m, 500 mm]"},
            {"id": "d", "op": "difference", "of": ["a", "t"]}]}]"#
            .replace("FROM", from)
            .replace("TO", to)
            .replace("LOW", &low.to_string()),
    )
}

/// A window with a handle, and a 1.2 handle with an Axis view, which the crate does not support yet. The window holds the
/// other one by default, and an occurrence with [`with_plan`] this one.
fn unsupported() -> (String, String) {
    let source = r#"{"form": "source", "kind": "definition", "id": "example.org/test/slotted",
        "version": "1.0.0", "language": "ifcx-param/1.1", "class": "IfcWindow",
        "inputs": {"handle": {"scope": "instance", "type": {"slot": {"class": "IfcDiscreteAccessory", "requires": {}}},
            "default": {"definition": "example.org/hardware/lever-handle@1.0.0", "digest": "DIGEST"}}},
        "interface": {"voids": {"hole": {"id": "h", "op": "block",
            "x": "= [0 m, 1 m]", "y": "= [-10 mm, 310 mm]", "z": "= [0 m, 1 m]"}}},
        "representations": [{"identifier": "Body", "ops": [{"id": "use", "op": "use", "slot": "handle", "shared": true}]}]}"#
        .replace("DIGEST", &digest(HANDLE.as_bytes()));
    let handle = |_: &str, _: &str| Some(HANDLE.to_string());
    let window = Document::load_with(&source, &handle);
    let window = window.unwrap_or_else(|errors| panic!("{errors:?}"));
    let handle = hosting(
        "plan-handle",
        &format!(
            r#""class": "IfcDiscreteAccessory", "inputs": {{}},
            "representations": [{{"identifier": "Body", "ops": [{}]}}]"#,
            solid(["10 mm", "10 mm", "100 mm"])
        ),
    );
    let axis = r#""representations":[{"identifier":"Axis","ops":[]},"#;
    let handle = handle
        .replace("ifcx-param/1.1", "ifcx-param/1.2")
        .replace(r#""representations":["#, axis);
    (window.canonical().to_string(), handle)
}

/// The occurrence `window` of [`unsupported`] with the 1.2 handle that has an Axis view.
fn with_plan(window: &str, handle: &str) -> String {
    let value = pin("plan-handle", handle);
    window.replace(
        r#""ref":"#,
        &format!(r#""values": {{"handle": {value}}}, "ref":"#),
    )
}

/// The `settle` cases of `spec/vectors/cuts.json`, written: a host with an unfinished opening is pending and names it, and one
/// with an opening that failed is cut by the others.
#[test]
fn a_host_waits_for_its_pending_openings() {
    let wall = wall();
    let window = opening("window", "1 m", ["-10 mm", "310 mm"], "50 mm");
    let vent = opening("vent", "100 mm", ["-10 mm", "60 mm"], "20 mm");
    let deep = |name, low| unfinished(name, ["-10 mm", "310 mm"], low);
    let (waiting, failing) = (deep("waiting", -7), deep("failing", -8));
    let body = solid(["5 m", "300 mm", "3 m"]);
    let old = using("wall", &body, &[]).replace("ifcx-param/1.1", "ifcx-param/1.0");
    let (slotted, plan) = unsupported();
    let bundle = Bundle::of(&[
        &wall, &window, &vent, &waiting, &failing, &old, &slotted, &plan, HANDLE,
    ]);
    let vectors = json(include_str!("../../../spec/vectors/cuts.json"));
    let cases = items(get(&vectors, "settle"));
    assert!(!cases.is_empty());
    for case in cases {
        let name = text(member(case, &["name"]));
        let [own, outcome] = ["own", "outcome"].map(|key| entries(get(case, key)));
        let hosts = member(case, &["hosts"]);
        let uncut: Vec<&str> = items(get(case, "uncut")).iter().map(text).collect();
        let mut all = Vec::new();
        for (path, status) in own {
            let openings = items(get(hosts, path));
            let openings: Vec<&str> = openings.iter().map(text).collect();
            let document = match text(status) {
                "pending" => ("waiting", waiting.as_str()),
                "failed" => ("failing", failing.as_str()),
                "unsupported" => ("slotted", slotted.as_str()),
                _ if uncut.contains(&path.as_str()) => ("wall", old.as_str()),
                _ if path.starts_with("wall") => ("wall", wall.as_str()),
                _ if path == "vent" => ("vent", vent.as_str()),
                _ => ("window", window.as_str()),
            };
            let x = match path.as_str() {
                _ if path.starts_with("wall") => [0.0; 3],
                "vent" => [0.4, 0.0, 0.4],
                "b" => [3.0, 0.0, 1.0],
                _ => [1.0, 0.0, 1.0],
            };
            let occurrence = placed(path, document, x, &openings);
            all.push(match text(status) {
                "unsupported" => with_plan(&occurrence, &plan),
                _ => occurrence,
            });
        }
        let input = with_openings(&all, "");
        let (file, issues) = written_by("", &input, &bundle, &mut Deep::default());
        for (path, outcome) in outcome {
            let status = text(member(outcome, &["status"]));
            let here = |issue: &&Issue| issue.node.as_deref() == Some(path.as_str());
            let here: Vec<&Issue> = issues.iter().filter(here).collect();
            let at = format!("{name}, {path}: {}", codes(&issues));
            let derived = has(nodes(&file)[path.as_str()], "ifcxparam::derived");
            assert_eq!(derived, status == "result", "{at}");
            let whole = uncut.contains(&path.as_str());
            assert_eq!(here.len(), usize::from(!derived || whole), "{at}");
            for issue in here {
                let named = issue.diagnostic.message.contains("objects are not cut");
                assert_eq!(named, whole, "{at}");
                assert_eq!(issue.diagnostic.pending, status == "pending", "{at}");
                if let Some(opening) = get(outcome, "opening").map(text) {
                    let message = format!("pending: the opening {opening} in it is not finished");
                    assert_eq!(issue.diagnostic.message, message, "{at}");
                }
            }
            if let Some(cuts) = get(outcome, "cuts") {
                let cuts: Vec<String> =
                    items(Some(cuts)).iter().map(text).map(Into::into).collect();
                assert_eq!(stamped(&file, path).unwrap_or_default(), cuts, "{at}");
            }
        }
    }
}

/// The same where the cut of the opening is what is not finished, where the time of the caller ends, and for hosts that
/// are not cut.
#[test]
fn a_host_waits_for_the_cut_of_its_opening() {
    let wall = wall();
    let window = opening("window", "1 m", ["-10 mm", "310 mm"], "50 mm");
    let vent = opening("vent", "100 mm", ["-10 mm", "60 mm"], "20 mm");
    let waiting = unfinished("waiting", ["-10 mm", "310 mm"], -7);
    let body = solid(["5 m", "300 mm", "3 m"]);
    let old = using("wall", &body, &[]).replace("ifcx-param/1.1", "ifcx-param/1.0");
    let bundle = Bundle::of(&[&wall, &window, &vent, &waiting, &old]);
    let nested = with_openings(
        &[
            placed("wall", ("wall", &wall), [0.0; 3], &["window"]),
            placed("window", ("window", &window), [1.0, 0.0, 1.0], &["vent"]),
            placed("vent", ("vent", &vent), [0.4, 0.0, 0.4], &[]),
        ],
        "",
    );
    let named = "pending: the opening window in it is not finished";
    let of_wall = |issues: &[Issue]| -> Vec<String> {
        let issues = issues.iter().filter(|i| i.node.as_deref() == Some("wall"));
        issues.map(|i| i.diagnostic.message.clone()).collect()
    };
    // The budget of the kernel ends at the window. The wall is not tried, which would be a call past the script.
    let mut kernel = Scripted::new([Err(KernelFailure::Pending)]);
    let (_, issues) = written_by("", &nested, &bundle, &mut kernel);
    assert_eq!(of_wall(&issues), [named]);
    let spent = Cell::new(false);
    let watched = Watched(&bundle, &spent);
    let layer = write(&nested, &watched, FileLimits::default(), &mut Slow(&spent));
    assert_eq!(of_wall(&layer.expect("written").issues), [named]);
    // A kernel that rejects the cut of the window leaves the wall whole, with its result.
    let mut kernel = Scripted::new([Err(KernelFailure::Rejected("no".into()))]);
    let (file, issues) = written_by("", &nested, &bundle, &mut kernel);
    assert_eq!(codes(&issues), "window kernelBoolean");
    assert!(has(nodes(&file)["wall"], "ifcxparam::derived"));

    let input = with_openings(
        &[
            placed("wall", ("wall", &old), [0.0; 3], &["window"]),
            placed("window", ("waiting", &waiting), [1.0, 0.0, 1.0], &[]),
        ],
        r#""Window":"window""#,
    );
    let (file, issues) = written_by("", &input, &bundle, &mut Deep::default());
    // A wall of 1.0 is not cut, so it keeps its result and is named as that.
    assert!(has(nodes(&file)["wall"], "ifcxparam::derived"));
    assert!(of_wall(&issues)
        .concat()
        .starts_with("its definition is of 1.0"));
    // So is a wall that is no occurrence.
    let plain = issues.iter().find(|i| i.node.as_deref() == Some("plain"));
    let message = &plain
        .expect("an issue at the plain wall")
        .diagnostic
        .message;
    assert!(message.contains("it is no occurrence"), "{message}");
}

/// A kernel that gives its failure at the first call.
struct FirstFails(Option<KernelFailure>, Boxes);

impl Kernel for FirstFails {
    fn difference(&mut self, first: &Mesh, others: &[Mesh]) -> Result<Mesh, KernelFailure> {
        match self.0.take() {
            Some(failure) => Err(failure),
            None => self.1.difference(first, others),
        }
    }

    fn union(&mut self, all: &[Mesh]) -> Result<Mesh, KernelFailure> {
        self.1.union(all)
    }
}

/// An opening keeps its result, with what it read of its host, when the cut of that host fails or is pending. So it does in a
/// host that is not cut and has no result for a child that it generates, and where a second host is cut.
#[test]
fn an_opening_keeps_what_it_read_of_a_host_without_a_result() {
    let wall = wall();
    let pane = hosting(
        "pane",
        &format!(
            r#""class": "IfcWindow", "inputs": {{}},
            "context": {{"host": {{"from": "parent", "provides": {{"thickness": {{"type": "length", "from": {{"output": "thickness"}}}}}}}}}},
            "interface": {{"voids": {{"hole": {{"id": "h", "op": "block",
                "x": "= [0 m, 1 m]", "y": "= [-10 mm, host.thickness + 10 mm]", "z": "= [0 m, 1 m]"}}}}}},
            "representations": [{{"identifier": "Body", "ops": [{}]}}]"#,
            solid(["1 m", "50 mm", "1 m"])
        ),
    );
    // It draws only a generated wall that has an opening of its own, so it is not cut itself.
    let vent = opening("vent", "1 m", ["-10 mm", "310 mm"], "50 mm");
    let body = solid(["5 m", "300 mm", "3 m"]);
    let hole = r##"{"id": "v", "op": "use", "shared": true, "ref": "#vent", "at": {"origin": ["= 3 m", "= 0 m", "= 1 m"]}}"##;
    let core = using("core", &format!("{body}, {hole}"), &[("vent", &vent)]);
    let shell = using_with(
        r#""interface": {"outputs": {"thickness": {"type": "length", "expr": "= 300 mm"}}},"#,
        "shell",
        r##"{"id": "c", "op": "use", "shared": true, "ref": "#core"}"##,
        &[("core", &core), ("vent", &vent)],
    );
    let bundle = Bundle::of(&[&wall, &pane, &vent, &core, &shell]);
    let hosts = [("wall", &wall), ("shell", &shell)];
    for (second, (name, host)) in [false, true]
        .into_iter()
        .flat_map(|s| hosts.map(|h| (s, h)))
    {
        for failure in [KernelFailure::Rejected("no".into()), KernelFailure::Pending] {
            let marked = matches!(failure, KernelFailure::Rejected(_));
            let mut all = vec![
                placed("wall", (name, host), [0.0; 3], &["window"]),
                placed("window", ("pane", &pane), [1.0, 0.0, 1.0], &[]),
            ];
            if second {
                all.push(placed("wall2", ("wall", &wall), [0.0; 3], &["window"]));
            }
            let mut kernel = FirstFails(Some(failure), Boxes::default());
            let (file, issues) = written_by("", &with_openings(&all, ""), &bundle, &mut kernel);
            let found = codes(&issues);
            let nodes = nodes(&file);
            assert_eq!(issues.len(), 1, "{found}");
            assert_eq!(issues[0].node.as_deref(), Some("wall"), "{found}");
            assert!(!has(nodes["wall"], "ifcxparam::derived"), "{found}");
            assert_eq!(has(nodes["wall"], "ifcxparam::stale"), marked, "{found}");
            let record = member(nodes["window"], &["attributes", "ifcxparam::derived"]);
            let host = member(record, &["context", "host"]);
            assert_eq!(canon(host), r#"{"thickness":0.3}"#);
            if second {
                assert_eq!(stamped(&file, "wall2"), Some(vec!["window".to_string()]));
            }
        }
    }
}

/// Where an opening cuts nothing there is an issue at the node that stays whole, whichever of them it is. A host that is not
/// cut has the same result and the same issues when its opening is pending.
#[test]
fn a_host_that_is_not_cut_is_named() {
    let window = opening("window", "1 m", ["-10 mm", "310 mm"], "50 mm");
    let waiting = unfinished("waiting", ["-10 mm", "310 mm"], -7);
    let body = solid(["5 m", "300 mm", "3 m"]);
    let flight = |ops: &str| {
        format!(
            r#"{{"id": "e", "op": "element", "class": "IfcWall",
                "representations": [{{"identifier": "Body", "ops": [{}]}}]}}"#,
            // Op ids are those of the whole definition.
            ops.replace(r#""id": "b""#, r#""id": "c""#)
        )
    };
    let hole = r##"{"id": "v", "op": "use", "shared": true, "ref": "#window",
        "at": {"origin": ["= 1 m", "= 0 m", "= 1 m"]}}"##;
    let uses = [("window", &window)];
    let old = using("wall", &body, &[]).replace("ifcx-param/1.1", "ifcx-param/1.0");
    let beside = using("wall", &format!("{body}, {}", flight(&body)), &[]);
    let empty = using("wall", &flight(&body), &[]);
    let inside = using("wall", &flight(&format!("{body}, {hole}")), &uses);
    for (wall, children, want) in [
        (
            &old,
            &["window"][..],
            &["of 1.0, whose objects are not cut"][..],
        ),
        (
            &beside,
            &["window"],
            &["a node of its own in a host with openings"],
        ),
        (
            &empty,
            &["window"],
            &[
                "a node of its own in a host with openings",
                "draws no Body of its own",
            ],
        ),
        (&inside, &[], &["it is an element, which is not cut"]),
    ] {
        let cut = std::ptr::eq(wall, &beside);
        let bundle = Bundle::of(&[wall, &window]);
        let mut all = vec![placed("wall", ("wall", wall), [0.0; 3], children)];
        if !children.is_empty() {
            all.push(placed("window", ("window", &window), [1.0, 0.0, 1.0], &[]));
        }
        let input = with_openings(&all, "");
        let (file, issues) = written_by("", &input, &bundle, &mut Boxes::default());
        let found = codes(&issues);
        assert_eq!(issues.len(), want.len(), "{found}");
        assert!(issues.iter().all(|i| i.node.is_some()), "{found}");
        for message in want {
            assert!(found.contains(message), "{found}");
        }
        if cut || children.is_empty() {
            continue;
        }
        let bundle = Bundle::of(&[wall, &waiting]);
        all[1] = placed("window", ("waiting", &waiting), [1.0, 0.0, 1.0], &[]);
        let (late, pending) =
            written_by("", &with_openings(&all, ""), &bundle, &mut Deep::default());
        assert!(has(nodes(&late)["wall"], "ifcxparam::derived"));
        assert_eq!(canon(nodes(&late)["wall"]), canon(nodes(&file)["wall"]));
        let of_host = |issues: &[Issue]| -> Vec<(Option<String>, String)> {
            let issues = issues
                .iter()
                .filter(|i| i.node.as_deref() != Some("window"));
            issues
                .map(|i| (i.node.clone(), i.diagnostic.message.clone()))
                .collect()
        };
        assert_eq!(of_host(&pending), of_host(&issues));
    }

    // What is said of the nodes of a host goes with its result: without it they are not in the file.
    let parts = flight(&format!("{body}, {hole}"));
    let wall = using("wall", &format!("{body}, {parts}"), &uses);
    let bundle = Bundle::of(&[&wall, &window]);
    let all = [
        placed("wall", ("wall", &wall), [0.0; 3], &["window"]),
        placed("window", ("window", &window), [1.0, 0.0, 1.0], &[]),
    ];
    let input = with_openings(&all, "");
    let (_, issues) = written_by("", &input, &bundle, &mut Boxes::default());
    let found = codes(&issues);
    for message in [
        "it is an element, which is not cut",
        "a node of its own in a host with openings",
    ] {
        assert!(found.contains(message), "{found}");
    }
    assert_eq!(issues.len(), 2, "{found}");
    for failure in [KernelFailure::Rejected("no".into()), KernelFailure::Pending] {
        let waits = matches!(failure, KernelFailure::Pending);
        let mut kernel = Scripted::new([Err(failure)]);
        let (file, issues) = written_by("", &input, &bundle, &mut kernel);
        let [issue] = &issues[..] else {
            panic!("{}", codes(&issues));
        };
        assert_eq!(issue.node.as_deref(), Some("wall"));
        assert_eq!(issue.diagnostic.pending, waits);
        assert!(!has(nodes(&file)["wall"], "ifcxparam::derived"));
    }

    // Nothing is stamped for a wall of 1.0, so the limit on the stamp is not for it.
    let long = "w".repeat(4 << 20);
    for (wall, stamped) in [(&self::wall(), true), (&old, false)] {
        let bundle = Bundle::of(&[wall, &window]);
        let all = [
            placed("wall", ("wall", wall), [0.0; 3], &[&long]),
            placed(&long, ("window", &window), [1.0, 0.0, 1.0], &[]),
        ];
        let (file, issues) =
            written_by("", &with_openings(&all, ""), &bundle, &mut Boxes::default());
        let refused = issues
            .iter()
            .any(|i| i.diagnostic.code == Some("limitCutBytes"));
        assert_eq!(refused, stamped);
        assert_eq!(has(nodes(&file)["wall"], "ifcxparam::derived"), !stamped);
    }

    // A node that is no occurrence.
    let bundle = Bundle::of(&[&window]);
    let input = with_openings(
        &[placed("window", ("window", &window), [1.0, 0.0, 1.0], &[])],
        r#""Window":"window""#,
    );
    let (_, issues) = written_by("", &input, &bundle, &mut Boxes::default());
    let found = codes(&issues);
    assert!(found.starts_with("plain it is no occurrence"), "{found}");
    assert_eq!(issues.len(), 1);
}

/// The shared child's own mirror precedes its rigid placement in the parent.
#[test]
fn a_mirrored_shared_child_draws_its_arc_in_its_own_frame() {
    let mark = hosting(
        "mark",
        r#""class":"IfcDiscreteAccessory","inputs":{},
      "representations":[{"identifier":"FootPrint","targetView":"PLAN_VIEW","ops":[
        {"op":"arc","style":"swing","class":"projection","center":"= [0 m, 0 m]",
         "radius":"= 1 m","start":"= 0 deg","end":"= 90 deg"}]}]"#,
    );
    let parent = using(
        "parent",
        r##"{"op":"use","id":"mark","ref":"#mark","shared":true},
        {"op":"mirror","plane":{"x":"= 1 m"},"of":["mark"]}"##,
        &[("mark", &mark)],
    );
    let occurrence = format!(r#"{{"path":"window","ref":{}}}"#, pin("parent", &parent));
    let Value::Object(mut scene) = input("", &occurrence) else {
        unreachable!()
    };
    scene.insert(
        "bakeProfile".into(),
        json(r#"{"representations":["Body","FootPrint"]}"#),
    );
    let (file, issues) = written_by(
        "mirrored-plan",
        &Value::Object(scene),
        &Bundle::of(&[&parent, &mark]),
        &mut NoKernel,
    );
    assert_eq!(codes(&issues), "");
    let all = nodes(&file);
    let child = all[text(member(all["window"], &["children", "mark"]))];
    assert_eq!(
        get(
            member(child, &["attributes", "ifcxparam::derived", "context"]),
            "$mirrorX"
        ),
        Some(&Value::Bool(true))
    );
    let arc = all[text(member(
        child,
        &["children", "FootPrint@PLAN_VIEW.swing.projection"],
    ))];
    let points = items(Some(member(
        arc,
        &["attributes", "usd::usdgeom::basiscurves", "points"],
    )));
    assert_eq!(points.len(), 9);
    assert_eq!(canon(&points[0]), "[0,1,0]");
    assert_eq!(canon(&points[8]), "[-1,0,0]");
}
