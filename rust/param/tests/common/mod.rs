// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Helpers shared by the integration tests.

#![allow(dead_code)]

use std::cell::Cell;
use std::collections::BTreeMap;

use ifcx_param::definition::{BakedChild, Evaluation, Failure, Meshes, Resolve};
use ifcx_param::document::Document;
use ifcx_param::jcs::{canonical_string, parse, Value};
use ifcx_param::kernel::{Kernel, KernelFailure, Mesh};

pub fn get<'a>(v: &'a Value, key: &str) -> Option<&'a Value> {
    match v {
        Value::Object(m) => m.get(key),
        _ => None,
    }
}

pub fn entries(v: Option<&Value>) -> Vec<(&String, &Value)> {
    match v {
        Some(Value::Object(m)) => m.iter().collect(),
        _ => Vec::new(),
    }
}

pub fn items(v: Option<&Value>) -> &[Value] {
    match v {
        Some(Value::Array(a)) => a,
        _ => &[],
    }
}

pub fn text(v: &Value) -> &str {
    match v {
        Value::String(s) => s,
        other => panic!("expected a string, got {other:?}"),
    }
}

/// A vector number: a string in shortest round-trip form, or a JSON number.
pub fn number(v: &Value) -> f64 {
    match v {
        Value::String(s) => s.parse().expect("a number"),
        Value::Number(x) => *x,
        other => panic!("not a number: {other:?}"),
    }
}

/// A list of two vector numbers.
pub fn pair(v: Option<&Value>) -> [f64; 2] {
    match items(v) {
        [a, b] => [number(a), number(b)],
        _ => panic!("a pair"),
    }
}

pub fn canon(v: &Value) -> String {
    canonical_string(v).unwrap()
}

/// An enum's member ids: each a string or `{id, ...}`.
pub fn member_ids(members: &Value) -> Vec<String> {
    items(Some(members))
        .iter()
        .map(|m| text(get(m, "id").unwrap_or(m)).to_string())
        .collect()
}

/// Loads `root` with the definitions of `bundle`, by name, as the resolver finds them; counts
/// each lookup in `calls`. Each error reads `<code> <path>`.
pub fn load_counting(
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

pub fn load(root: &str, bundle: &[(&str, String)]) -> Result<Document, Vec<String>> {
    load_counting(root, bundle, &Cell::new(0))
}

/// Runs `f` on a 1 MB stack natively. wasm32-wasip1 has no threads, so there `f` runs on the
/// engine's default stack.
pub fn on_a_small_stack(f: impl FnOnce() + Send) {
    if cfg!(target_family = "wasm") {
        return f();
    }
    std::thread::scope(|s| {
        let t = std::thread::Builder::new().stack_size(1 << 20);
        let joined = t.spawn_scoped(s, f).expect("a thread").join();
        joined.unwrap_or_else(|e| std::panic::resume_unwind(e))
    })
}

/// The candidate digest every test bundle pins.
pub const ZEROS: &str = "sha256-0000000000000000000000000000000000000000000000000000000000000000";

/// A slot value naming `example.org/test/<name>@1.0.0`, with `values` when given.
pub fn slot_value(name: &str, values: &str) -> String {
    let values = if values.is_empty() {
        String::new()
    } else {
        format!(r#", "values": {values}"#)
    };
    format!(r#"{{"definition": "example.org/test/{name}@1.0.0", "digest": "{ZEROS}"{values}}}"#)
}

/// The resolver of `bundle`, by name, as `load` finds it.
pub fn resolver(bundle: &[(&str, String)]) -> impl Fn(&str, &str) -> Option<String> {
    let bundle: BTreeMap<String, String> = bundle
        .iter()
        .map(|(n, d)| (format!("example.org/test/{n}@1.0.0"), d.clone()))
        .collect();
    move |pin: &str, _: &str| bundle.get(pin).cloned()
}

/// `root` loaded with `bundle` and evaluated with the values `json`, the same bundle resolving
/// its slot candidates.
pub fn evaluate(root: &str, bundle: &[(&str, String)], json: &str) -> Result<Evaluation, Failure> {
    let doc = load(root, bundle).expect("loads");
    doc.definition()
        .evaluate_with(&object(json), &[], &resolver(bundle))
}

/// The values `json`, an object.
pub fn object(json: &str) -> BTreeMap<String, Value> {
    match parse(json).expect("test JSON") {
        Value::Object(m) => m,
        _ => panic!("values are an object"),
    }
}

/// A kernel no record reaches: only booleans take one, and none is evaluated yet.
pub struct NoKernel;

impl Kernel for NoKernel {
    fn difference(&mut self, _: &Mesh, _: &[Mesh]) -> Result<Mesh, KernelFailure> {
        panic!("only a boolean makes a kernel call")
    }

    fn union(&mut self, _: &[Mesh]) -> Result<Mesh, KernelFailure> {
        panic!("only a boolean makes a kernel call")
    }
}

/// The mesh a baked child stores.
pub fn baked_mesh(child: &BakedChild) -> Mesh {
    let mesh = &child.attributes["usd::usdgeom::mesh"];
    let point = |p: &Value| match items(Some(p)) {
        [x, y, z] => [number(x), number(y), number(z)],
        _ => panic!("a point"),
    };
    let indices: Vec<u32> = items(get(mesh, "faceVertexIndices"))
        .iter()
        .map(|i| number(i) as u32)
        .collect();
    Mesh {
        points: items(get(mesh, "points")).iter().map(point).collect(),
        triangles: indices.chunks(3).map(|t| [t[0], t[1], t[2]]).collect(),
    }
}

/// Each directed edge once and its reverse once: the mesh is closed and consistently wound.
pub fn closed(mesh: &Mesh) -> bool {
    let mut edges = BTreeMap::new();
    for t in &mesh.triangles {
        for e in 0..3 {
            *edges.entry((t[e], t[(e + 1) % 3])).or_insert(0) += 1;
        }
    }
    edges
        .iter()
        .all(|(&(a, b), &c)| c == 1 && edges.get(&(b, a)) == Some(&1))
}

/// Six times the signed volume, by the divergence theorem.
pub fn volume(mesh: &Mesh) -> f64 {
    mesh.triangles
        .iter()
        .map(|t| {
            let [a, b, c] = t.map(|i| mesh.points[i as usize]);
            a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
                + a[2] * (b[0] * c[1] - b[1] * c[0])
        })
        .sum()
}

/// Nested definitions by pin, and the supplied meshes.
pub struct Bundle {
    pub definitions: BTreeMap<String, String>,
    pub meshes: Meshes,
}

impl Resolve for Bundle {
    fn resolve(&self, definition: &str, _: &str) -> Option<String> {
        self.definitions.get(definition).cloned()
    }

    fn meshes(&self) -> Option<&Meshes> {
        Some(&self.meshes)
    }
}

/// The bundle that pins `pins` and holds `bytes` under each digest given.
pub fn bundle(pins: &[&str], bytes: &[(&str, &str)]) -> Bundle {
    let mut meshes = Meshes::new();
    for p in pins {
        meshes.pin(*p);
    }
    for (d, b) in bytes {
        meshes.insert(*d, b).expect("within the intake limits");
    }
    Bundle {
        definitions: BTreeMap::new(),
        meshes,
    }
}
