// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Helpers shared by the integration tests.

#![allow(dead_code)]

use std::cell::Cell;
use std::collections::{BTreeMap, VecDeque};

use ifcx_param::definition::{Evaluation, Failure, Meshes, Resolve};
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

/// A kernel for what has no boolean: a call fails the test.
pub struct NoKernel;

impl Kernel for NoKernel {
    fn difference(&mut self, _: &Mesh, _: &[Mesh]) -> Result<Mesh, KernelFailure> {
        panic!("only a boolean makes a kernel call")
    }

    fn union(&mut self, _: &[Mesh]) -> Result<Mesh, KernelFailure> {
        panic!("only a boolean makes a kernel call")
    }
}

/// A kernel that answers each call with the next of the results given, and panics past the last.
pub struct Scripted(pub VecDeque<Result<Mesh, KernelFailure>>);

impl Scripted {
    pub fn new(results: impl IntoIterator<Item = Result<Mesh, KernelFailure>>) -> Self {
        Self(results.into_iter().collect())
    }

    fn next(&mut self) -> Result<Mesh, KernelFailure> {
        self.0.pop_front().expect("a call past the script")
    }
}

impl Kernel for Scripted {
    fn difference(&mut self, _: &Mesh, _: &[Mesh]) -> Result<Mesh, KernelFailure> {
        self.next()
    }

    fn union(&mut self, _: &[Mesh]) -> Result<Mesh, KernelFailure> {
        self.next()
    }
}

/// Booleans of closed meshes whose faces all lie in axis planes, such as blocks in unturned
/// frames, and a record of the calls. The operands' coordinates cut space into cells, each inside
/// or outside a mesh as a whole, and the result is the faces between the cells kept and the rest.
/// Every coordinate of a result is one of an operand's, so nothing is rounded.
#[derive(Default)]
pub struct Boxes {
    /// Each call in order: `difference` or `union`, and its operands.
    pub calls: Vec<(&'static str, Vec<Mesh>)>,
}

impl Boxes {
    fn keep(
        &mut self,
        name: &'static str,
        operands: Vec<Mesh>,
        keep: impl Fn(&[bool]) -> bool,
    ) -> Result<Mesh, KernelFailure> {
        let levels = [0, 1, 2].map(|axis| {
            let points = operands.iter().flat_map(|mesh| &mesh.points);
            let mut levels: Vec<f64> = points.map(|p| p[axis]).collect();
            levels.sort_by(f64::total_cmp);
            levels.dedup();
            levels
        });
        let cells = levels.each_ref().map(|l| l.len().saturating_sub(1));
        let kept = |cell: [usize; 3]| {
            // Off the diagonals of the faces, whose corners are levels.
            let mut at = [0.31, 0.43, 0.59];
            for axis in 0..3 {
                let [a, b] = [0, 1].map(|end| levels[axis][cell[axis] + end]);
                at[axis] = a + (b - a) * at[axis];
            }
            let inside: Vec<bool> = operands.iter().map(|mesh| inside(mesh, at)).collect();
            keep(&inside)
        };
        let mut mesh = Mesh::default();
        let mut index = BTreeMap::new();
        for i in 0..cells[0] {
            for j in 0..cells[1] {
                for k in 0..cells[2] {
                    let cell = [i, j, k];
                    if !kept(cell) {
                        continue;
                    }
                    for axis in 0..3 {
                        for end in [0, 1] {
                            let mut next = cell;
                            next[axis] = (cell[axis] + end * 2).wrapping_sub(1);
                            if next[axis] < cells[axis] && kept(next) {
                                continue;
                            }
                            // Counter-clockwise seen from the positive end of the axis.
                            let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
                            let mut face = [[0, 0], [1, 0], [1, 1], [0, 1]].map(|[a, b]| {
                                let mut corner = cell;
                                corner[axis] += end;
                                corner[u] += a;
                                corner[v] += b;
                                *index.entry(corner).or_insert_with(|| {
                                    let point = [0, 1, 2].map(|axis| levels[axis][corner[axis]]);
                                    mesh.points.push(point);
                                    mesh.points.len() as u32 - 1
                                })
                            });
                            if end == 0 {
                                face.reverse();
                            }
                            let [a, b, c, d] = face;
                            mesh.triangles.extend([[a, b, c], [a, c, d]]);
                        }
                    }
                }
            }
        }
        self.calls.push((name, operands));
        Ok(mesh)
    }
}

impl Kernel for Boxes {
    fn difference(&mut self, first: &Mesh, others: &[Mesh]) -> Result<Mesh, KernelFailure> {
        let operands = [std::slice::from_ref(first), others].concat();
        self.keep("difference", operands, |inside| {
            inside[0] && !inside[1..].contains(&true)
        })
    }

    fn union(&mut self, operands: &[Mesh]) -> Result<Mesh, KernelFailure> {
        self.keep("union", operands.to_vec(), |inside| inside.contains(&true))
    }
}

/// Whether `mesh`, its faces in axis planes, holds `at`: the faces across x before it do not cancel.
fn inside(mesh: &Mesh, at: [f64; 3]) -> bool {
    let mut winding = 0;
    for t in &mesh.triangles {
        let [a, b, c] = t.map(|i| mesh.points[i as usize]);
        let flat = |axis: usize| a[axis] == b[axis] && b[axis] == c[axis];
        assert!((0..3).any(flat), "a face in no axis plane");
        if !flat(0) || a[0] > at[0] {
            continue;
        }
        let side = |p: [f64; 3], q: [f64; 3]| {
            (q[1] - p[1]) * (at[2] - p[2]) - (q[2] - p[2]) * (at[1] - p[1])
        };
        let sides = [side(a, b), side(b, c), side(c, a)];
        winding += i32::from(sides.iter().all(|s| *s > 0.0));
        winding -= i32::from(sides.iter().all(|s| *s < 0.0));
    }
    winding != 0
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
