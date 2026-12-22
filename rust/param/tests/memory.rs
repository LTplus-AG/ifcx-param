// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A valid instance near `limitOutput` bakes, and its attributes are written, in little memory: a
//! host may cap it, as a wasm module does. So does the digest of a large document. The allocator
//! refuses anything past the cap, which aborts the test. It is the only test of this binary, so
//! nothing else allocates meanwhile.

mod common;

use std::alloc::System;
use std::collections::BTreeMap;
use std::fmt;

use cap::Cap;
use common::{bundle, canon};

use ifcx_param::definition::Definition;
use ifcx_param::document;
use ifcx_param::hash::digest;
use ifcx_param::jcs::parse;
use ifcx_param::kernel::{Kernel, KernelFailure, Mesh};

#[global_allocator]
static MEMORY: Cap<System> = Cap::new(System, usize::MAX);

/// What a bake may add to the live bytes. The packed meshes here take 45 and 86 MiB, up to twice
/// that while they grow. Their JSON values would take 150 MiB or more beside them on every target.
/// A boolean's operands and the kernel's result count against `limitOutput` too, so they fit as well.
const CAP: usize = 160 << 20;

/// `limitOutput` in bytes.
const LIMIT: usize = 64 << 20;

/// Counts text and holds none.
struct Length(usize);

impl fmt::Write for Length {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        self.0 += s.len();
        Ok(())
    }
}

/// A kernel whose union is its operands one after the other, in as little memory as the result takes.
struct Join;

impl Kernel for Join {
    fn difference(&mut self, _: &Mesh, _: &[Mesh]) -> Result<Mesh, KernelFailure> {
        unreachable!("the document holds no difference")
    }

    fn union(&mut self, operands: &[Mesh]) -> Result<Mesh, KernelFailure> {
        let mut all = Mesh {
            points: Vec::with_capacity(operands.iter().map(|m| m.points.len()).sum()),
            triangles: Vec::with_capacity(operands.iter().map(|m| m.triangles.len()).sum()),
        };
        for m in operands {
            let start = u32::try_from(all.points.len()).expect("within limitOutput");
            all.points.extend(&m.points);
            all.triangles
                .extend(m.triangles.iter().map(|t| t.map(|i| start + i)));
        }
        Ok(all)
    }
}

#[test]
fn large_work_fits_a_memory_cap() {
    a_digest_holds_no_canonical_text();
    a_bake_near_the_byte_limit();
}

/// 24 strings of 1 MiB each: parsed they take 24 MiB, and the canonical text would take as much
/// again if `document::digest` built it.
fn a_digest_holds_no_canonical_text() {
    const STRINGS: usize = 24;
    let string = format!("\"{}\"", "a".repeat(1 << 20));
    let text = format!("[{}]", vec![string; STRINGS].join(","));
    let live = MEMORY.allocated();
    let cap = (STRINGS << 20) + (8 << 20);
    MEMORY.set_limit(live + cap).expect("above the live bytes");
    let digested = document::digest(&text);
    MEMORY.set_limit(usize::MAX).expect("no cap");
    // The text is canonical as it stands.
    assert_eq!(digested, Ok(digest(text.as_bytes())));
}

fn a_bake_near_the_byte_limit() {
    // Full turns of a circleHollow, 2,048 points each. The 473rd would pass the limit.
    let metres = |v: f64| format!(r#"{{"op": "lit", "args": [{v:e}, {{"m": 1}}]}}"#);
    let turn = format!(
        r#""op": "revolve", "angle": {{"op": "lit", "args": [{turn:?}, {{"rad": 1}}]}},
        "profile": {{"op": "circleHollow", "radius": {r}, "wall": {w},
                    "origin": {{"op": "list", "args": [{x}, {y}]}}}}"#,
        turn = std::f64::consts::TAU,
        r = metres(1.0),
        w = metres(0.5),
        x = metres(2.0),
        y = metres(0.0),
    );
    near_the_limit(&copies(&turn, 472), None);

    // The union of half as many: its operands and its result hold 966,656 of the 1,000,000 vertices.
    let mut ops = copies(&turn, 236);
    let of: Vec<String> = (0..ops.len()).map(|i| format!(r#""o{i}""#)).collect();
    ops.push(format!(
        r#"{{"id": "all", "material": {MATERIAL}, "op": "union", "of": [{}]}}"#,
        of.join(", ")
    ));
    let written = under_the_cap(&ops, None);
    assert!((LIMIT / 10 * 4..LIMIT / 2).contains(&written), "{written}");

    // Almost all indices: 680,000 triangles on 4 points, just within limitEmbedded, placed 11
    // times. JSON values take the most memory for their text here.
    let supplied = format!(
        r#"{{"faceVertexIndices":[{}0,1,2],"points":[[0,0,0],[1,0,0],[0,1,0],[0,0,1]]}}"#,
        "0,1,2,".repeat(679_999)
    );
    let place = format!(
        r#""op": "mesh", "digest": {{"op": "lit", "args": ["{}"]}}"#,
        digest(supplied.as_bytes())
    );
    near_the_limit(&copies(&place, 11), Some(&supplied));
}

const MATERIAL: &str = r#"{"op": "ref", "args": ["mat"]}"#;

/// `n` copies of the op with these members, `o0` and on.
fn copies(op: &str, n: usize) -> Vec<String> {
    (0..n)
        .map(|i| format!(r#"{{"id": "o{i}", "material": {MATERIAL}, {op}}}"#))
        .collect()
}

/// Bakes `ops` to a mesh whose bytes come near the limit.
fn near_the_limit(ops: &[String], supplied: Option<&str>) {
    let written = under_the_cap(ops, supplied);
    // The attributes are the mesh, whose bytes the limit counts, and the marker.
    assert!(
        (LIMIT / 10 * 9..LIMIT + 256).contains(&written),
        "{written}"
    );
}

/// Bakes `ops` as one child and writes its attributes under the cap, and gives their bytes.
fn under_the_cap(ops: &[String], supplied: Option<&str>) -> usize {
    let text = format!(
        r#"{{"form": "canonical", "kind": "definition", "id": "example.org/test/large",
        "version": "1.0.0", "language": "ifcx-param/1.0",
        "inputs": {{"mat": {{"type": "material", "default": {{"uri": "https://example.org/m"}}}}}},
        "representations": [{{"identifier": "Body", "ops": [{}]}}]}}"#,
        ops.join(", ")
    );
    let text = canon(&parse(&text).expect("test JSON"));
    let meshes = supplied.map(|bytes| (digest(bytes.as_bytes()), bytes));
    let pins: Vec<&str> = meshes.iter().map(|(d, _)| d.as_str()).collect();
    let bytes: Vec<(&str, &str)> = meshes.iter().map(|(d, b)| (d.as_str(), *b)).collect();
    let def = Definition::load_with(&text, &bundle(&pins, &bytes)).expect("loads");
    let mat = parse(r#"{"ref": "m1"}"#).expect("test JSON");
    let values = BTreeMap::from([("mat".to_string(), mat)]);
    let eval = def.evaluate(&values, &[]).expect("evaluates");

    let live = MEMORY.allocated();
    MEMORY.set_limit(live + CAP).expect("above the live bytes");
    let bake = eval.bake(&mut Join).expect("bakes");
    let mut length = Length(0);
    let written = bake.children()["Body"].write_attributes(&mut length);
    MEMORY.set_limit(usize::MAX).expect("no cap");

    assert_eq!(written, Ok(()));
    length.0
}
