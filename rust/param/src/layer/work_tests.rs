// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the writer does once, however many openings and hosts a file has.

use std::cell::Cell;
use std::collections::BTreeMap;

use super::{write, Layer, Value};
use crate::definition::{FileLimits, Resolve};
use crate::document::Document;
use crate::hash::digest;
use crate::jcs::{canonical_string, parse};
use crate::kernel::{Kernel, KernelFailure, Mesh};

thread_local! {
    /// The edges read to find the first host of each node.
    pub(super) static EDGES: Cell<usize> = const { Cell::new(0) };
    /// The bakes of generated children looked into for openings and for cuts.
    pub(super) static WALKED: Cell<usize> = const { Cell::new(0) };
    /// The nodes of several `inherits` edges that a field was looked for along all of them.
    pub(super) static COMPOSED: Cell<usize> = const { Cell::new(0) };
}

/// Documents by digest.
#[derive(Default)]
struct Bundle(BTreeMap<String, String>);

impl Resolve for Bundle {
    fn resolve(&self, _: &str, digest: &str) -> Option<String> {
        self.0.get(digest).cloned()
    }
}

impl Bundle {
    /// Adds the definition `name` of 1.1 with `members`, and gives the reference to it.
    fn add(&mut self, name: &str, members: &str) -> String {
        let source = format!(
            r#"{{"form": "source", "kind": "definition", "id": "example.org/test/{name}",
            "version": "1.0.0", "language": "ifcx-param/1.1", {members}}}"#
        );
        let document = Document::load_with(&source, &*self);
        let document = document.unwrap_or_else(|errors| panic!("{errors:?}"));
        let text = document.canonical().to_string();
        let digest = digest(text.as_bytes());
        let pin =
            format!(r#"{{"definition": "example.org/test/{name}@1.0.0", "digest": "{digest}"}}"#);
        self.0.insert(digest, text);
        pin
    }

    /// An opening 1 m wide and high through a wall of 300 mm, with these other members.
    fn opening(&mut self, name: &str, more: &str) -> String {
        let members = r#""class": "IfcWindow", "inputs": {}, MORE
            "interface": {"voids": {"hole": {"id": "h", "op": "block",
                "x": "= [1 m, 2 m]", "y": "= [-10 mm, 310 mm]", "z": "= [1 m, 2 m]"}}},
            "representations": [{"identifier": "Body", "ops": [{"id": "b", "op": "block",
                "x": "= [1 m, 2 m]", "y": "= [0 m, 50 mm]", "z": "= [1 m, 2 m]"}]}]"#;
        self.add(name, &members.replace("MORE", more))
    }

    /// A wall of 300 mm that gives its thickness and generates an instance of `child`.
    fn wall(&mut self, name: &str, child: Option<&str>) -> String {
        let child = child.map(|child| {
            format!(r#", {{"id": "c", "op": "use", "shared": true, "ref": {child}}}"#)
        });
        let members = r#""class": "IfcWall", "inputs": {},
            "interface": {"outputs": {"thickness": {"type": "length", "expr": "= 300 mm"}}},
            "representations": [{"identifier": "Body", "ops": [{"id": "b", "op": "block",
                "x": "= [0 m, 5 m]", "y": "= [0 m, 300 mm]", "z": "= [0 m, 3 m]"}CHILD]}]"#;
        self.add(name, &members.replace("CHILD", &child.unwrap_or_default()))
    }
}

/// A kernel that takes nothing away.
struct Whole;

impl Kernel for Whole {
    fn difference(&mut self, first: &Mesh, _: &[Mesh]) -> Result<Mesh, KernelFailure> {
        Ok(first.clone())
    }

    fn union(&mut self, _: &[Mesh]) -> Result<Mesh, KernelFailure> {
        Err(KernelFailure::Pending)
    }
}

/// The layer of the occurrences, each a path, its reference and its children, with the counters from 0. The project is
/// the parent of `top`.
fn layer(bundle: &Bundle, top: &[String], occurrences: &[(String, &str, &[&str])]) -> Layer {
    let example = include_str!("../../../../docs/examples/catalog-products.ifcx");
    let example = parse(example).unwrap();
    let Value::Object(members) = &example else {
        panic!("the example is an object")
    };
    let Value::Object(schemas) = &members["schemas"] else {
        panic!("its schemas are an object")
    };
    let children = |paths: &[&str]| {
        let named = paths.iter().map(|p| format!(r#""{p}": "{p}""#));
        named.collect::<Vec<_>>().join(", ")
    };
    let occurrences = occurrences.iter().map(|(path, pin, inside)| {
        let inside = children(inside);
        format!(r#"{{"path": "{path}", "ref": {pin}, "children": {{{inside}}}}}"#)
    });
    let input = format!(
        r#"{{"header": {{"id": "test", "dataVersion": "1.0.0", "author": "test", "timestamp": "2027-01-01T00:00:00Z"}},
        "project": "project",
        "nodes": [{{"path": "project", "attributes": {{"bsi::ifc::class": {{"code": "IfcProject",
            "uri": "https://identifier.buildingsmart.org/uri/buildingsmart/ifc/4.3/class/IfcProject"}}}},
            "children": {{{}}}}}],
        "types": [], "occurrences": [{}], "schemas": {{"usd::xformop": {}}}}}"#,
        children(&top.iter().map(String::as_str).collect::<Vec<_>>()),
        occurrences.collect::<Vec<_>>().join(", "),
        canonical_string(&schemas["usd::xformop"]).unwrap(),
    );
    for counter in [&EDGES, &WALKED, &COMPOSED] {
        counter.with(|n| n.set(0));
    }
    let layer = write(
        &parse(&input).unwrap(),
        bundle,
        FileLimits::default(),
        &mut Whole,
    );
    let layer = layer.unwrap_or_else(|issues| panic!("{issues:?}"));
    assert!(layer.issues.is_empty(), "{:?}", layer.issues);
    layer
}

/// The edges of a file are read once for all instances that generate openings, and not at all without one.
#[test]
fn the_hosts_of_generated_openings_are_indexed_once() {
    const COUNT: usize = 12;
    let mut bundle = Bundle::default();
    let vent = bundle.opening("vent", "");
    let (wall, plain) = (bundle.wall("wall", Some(&vent)), bundle.wall("plain", None));
    for (pin, edges) in [(&wall, COUNT), (&plain, 0)] {
        let paths: Vec<String> = (0..COUNT).map(|i| format!("wall{i}")).collect();
        let occurrences: Vec<(String, &str, &[&str])> = (paths.iter())
            .map(|path| (path.clone(), pin.as_str(), &[][..]))
            .collect();
        let layer = layer(&bundle, &paths, &occurrences);
        assert_eq!(EDGES.with(Cell::get), edges);
        assert_eq!(layer.json.contains("BodyBase"), edges != 0);
    }
}

/// Two looks down to the first opening and one at every generated child, at any depth.
#[test]
fn generated_children_are_looked_into_once() {
    let mut bundle = Bundle::default();
    let mut pin = bundle.opening("vent", "");
    for depth in 1..=6 {
        pin = bundle.wall(&format!("wall{depth}"), Some(&pin));
        let layer = layer(
            &bundle,
            &["wall".to_string()],
            &[("wall".to_string(), pin.as_str(), &[])],
        );
        assert_eq!(WALKED.with(Cell::get), 2 * depth + (depth + 1));
        assert!(layer.json.contains("BodyBase"));
    }
}

/// The hosts of a shared opening give it their fields, and it its placement, without a look along several edges.
#[test]
fn a_shared_opening_composes_none_of_its_hosts() {
    const COUNT: usize = 8;
    let mut bundle = Bundle::default();
    let wall = bundle.wall("wall", None);
    let pane = bundle.opening(
        "pane",
        r#""context": {"host": {"from": "parent", "class": ["IfcWall"], "required": true, "provides":
            {"thickness": {"type": "length", "from": {"output": "thickness"}}}}},
            "derived": {"deep": {"type": "length", "expr": "= host.thickness"}},"#,
    );
    let paths: Vec<String> = (0..COUNT).map(|i| format!("wall{i}")).collect();
    let mut occurrences: Vec<(String, &str, &[&str])> = (paths.iter())
        .map(|path| (path.clone(), wall.as_str(), &["pane"][..]))
        .collect();
    occurrences.push(("pane".to_string(), pane.as_str(), &[]));
    let layer = layer(&bundle, &paths, &occurrences);
    assert_eq!(COMPOSED.with(Cell::get), 0);
    assert_eq!(layer.json.matches("\"baseKnown\":true").count(), COUNT);
}
