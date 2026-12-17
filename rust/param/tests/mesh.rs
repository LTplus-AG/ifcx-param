// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Supplied meshes end to end (spec sketch, Supplied meshes): the pin list at load
//! (`notPinned`), the digest and its resolution at step 6 (`meshDigest`, `meshUnresolved`), the
//! `mesh` record, the bake that places the mesh without a kernel call, and
//! `dependencies.meshes`. The pinned digest runs on every CI target. Each way bytes fail to
//! resolve is a unit test of the crate's `mesh` module; one runs here end to end.

mod common;

use std::collections::BTreeMap;

use common::{canon, get};

use ifcx_param::definition::{
    Bake, BakeError, Definition, Evaluation, Failure, LoadError, Meshes, Resolve, Stamp,
};
use ifcx_param::hash::digest;
use ifcx_param::jcs::{parse, Value};
use ifcx_param::kernel::{Kernel, KernelFailure, Mesh, Outline};

/// A kernel no supplied mesh may reach.
struct NoKernel;

impl Kernel for NoKernel {
    fn extrude(&mut self, _: &Outline, _: [f64; 2]) -> Result<Mesh, KernelFailure> {
        panic!("a supplied mesh makes no kernel call")
    }
}

/// Nested definitions by pin, and the supplied meshes.
struct Bundle {
    definitions: BTreeMap<String, String>,
    meshes: Meshes,
}

impl Resolve for Bundle {
    fn resolve(&self, definition: &str, _: &str) -> Option<String> {
        self.definitions.get(definition).cloned()
    }

    fn meshes(&self) -> Option<&Meshes> {
        Some(&self.meshes)
    }
}

/// One triangle with a point on each axis, as canonical bytes.
const TRIANGLE: &str = r#"{"faceVertexIndices":[0,1,2],"points":[[0.25,0,0],[0,0.5,0],[0,0,1]]}"#;

/// The bundle that pins `pins` and holds `bytes` under each digest given.
fn bundle(pins: &[&str], bytes: &[(&str, &str)]) -> Bundle {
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

fn triangle() -> String {
    digest(TRIANGLE.as_bytes())
}

/// The definition `text` makes of the digest of `bytes`, loaded with those bytes pinned, and
/// that digest.
fn load_placing(bytes: &str, text: impl FnOnce(&str) -> String) -> (Definition, String) {
    let d = digest(bytes.as_bytes());
    let def = Definition::load_with(&text(&d), &bundle(&[&d], &[(&d, bytes)])).expect("loads");
    (def, d)
}

/// The `dependencies.meshes` of the derived record of `bake`, in canonical JSON.
fn dependency_meshes(eval: &Evaluation, bake: &Bake) -> String {
    let stamp = Stamp {
        inputs_hash: "sha256-x",
        evaluator: "ifcx-param@0.0.0",
    };
    let derived = eval.derived(bake, stamp);
    canon(get(get(&derived, "dependencies").unwrap(), "meshes").expect("meshes"))
}

/// A canonical definition `id` with a material input `mat`, a string input `model` and these
/// ops in `Body`.
fn definition(id: &str, ops: &[String]) -> String {
    let text = format!(
        r#"{{"form": "canonical", "kind": "definition", "id": "example.org/test/{id}",
        "version": "1.0.0", "language": "ifcx-param/1.0",
        "inputs": {{"mat": {{"type": "material", "default": {{"uri": "https://example.org/m"}}}},
                   "model": {{"type": "string", "default": "none"}}}},
        "representations": [{{"identifier": "Body", "ops": [{}]}}]}}"#,
        ops.join(", ")
    );
    canon(&parse(&text).expect("test JSON"))
}

fn lit(s: &str) -> String {
    format!(r#"{{"op": "lit", "args": ["{s}"]}}"#)
}

fn metres(v: [f64; 3]) -> String {
    let v = v.map(|x| format!(r#"{{"op": "lit", "args": [{x:?}, {{"m": 1}}]}}"#));
    format!(r#"{{"op": "list", "args": [{}]}}"#, v.join(", "))
}

fn direction(v: [i64; 3]) -> String {
    let v = v.map(|x| format!(r#"{{"op": "lit", "args": [{x}]}}"#));
    format!(r#"{{"op": "list", "args": [{}]}}"#, v.join(", "))
}

/// A `mesh` op with `digest`, its material `mat`, and `extra` members.
fn mesh(digest: &str, extra: &str) -> String {
    format!(
        r#"{{"op": "mesh", "id": "m", "digest": {digest}, "material": {{"op": "ref", "args": ["mat"]}}{extra}}}"#
    )
}

fn evaluate(def: &Definition, model: Option<&str>) -> Result<Evaluation, Failure> {
    let mut values = BTreeMap::from([("mat".to_string(), parse(r#"{"ref": "m1"}"#).unwrap())]);
    if let Some(m) = model {
        values.insert("model".into(), Value::String(m.into()));
    }
    def.evaluate(&values, &["Body".to_string()])
}

fn unresolved(path: &str) -> Failure {
    Failure::Load {
        code: "meshUnresolved",
        path: path.into(),
    }
}

/// The record, the bake and the derived record of a mesh placed by a rotated, shifted frame.
#[test]
fn a_placed_mesh_bakes_without_a_kernel() {
    let at = format!(
        r#", "at": {{"origin": {}, "axis": {}, "refDirection": {}}}"#,
        metres([1.0, 2.0, 3.0]),
        direction([0, 0, 1]),
        direction([0, 1, 0])
    );
    let (def, d) = load_placing(TRIANGLE, |d| definition("placed", &[mesh(&lit(d), &at)]));
    let eval = evaluate(&def, None).expect("evaluates");
    let record = get(eval.records(), "representations").unwrap();
    let want = format!(
        r##"{{"Body": [{{"digest": "{d}", "frames": [{{"axis": [0, 0, 1], "origin": [1, 2, 3],
        "refDirection": [0, 1, 0]}}], "material": {{"ref": "m1"}}, "part": "mat",
        "path": "#/representations/0/ops/0", "record": "mesh"}}]}}"##
    );
    assert_eq!(canon(record), canon(&parse(&want).unwrap()));
    let bake = eval.bake(&mut NoKernel).expect("bakes");
    let body = &bake.children()["Body"];
    // x̂ = (0, 1, 0), ŷ = ẑ × x̂ = (-1, 0, 0): (u, v, w) goes to (1 - v, 2 + u, 3 + w).
    let geometry = canon(&body.attributes["usd::usdgeom::mesh"]);
    assert_eq!(
        geometry,
        r#"{"faceVertexIndices":[0,1,2],"points":[[1,2.25,3],[0.5,2,3],[1,2,4]]}"#
    );
    // SHA-256 of `{"attributes":{"usd::usdgeom::mesh":<the geometry above>},
    // "inherits":{"material":"m1"}}`, computed apart with Node's crypto.
    assert_eq!(
        body.output_digest,
        "sha256-42e3e1dbbe303900b92b2485b95317962f1361214e9502d445ed3435f8b2382a"
    );
    assert_eq!(dependency_meshes(&eval, &bake), format!(r#"["{d}"]"#));
}

/// A literal digest off the pin list fails to load wherever it stands, under a false `when`
/// too. On the list it loads without bytes, which only an instance that places it needs.
#[test]
fn a_literal_digest_must_be_pinned() {
    let d = triangle();
    let off = digest(b"off the list");
    let ops = [
        mesh(&lit(&off), r#", "when": {"op": "lit", "args": [false]}"#),
        format!(
            r#"{{"op": "group", "id": "g", "when": {{"op": "lit", "args": [false]}}, "ops": [{}]}}"#,
            mesh(&lit(&d), "").replace(r#""id": "m""#, r#""id": "n""#)
        ),
    ];
    let text = definition("unpinned", &ops);
    let errors = Definition::load_with(&text, &bundle(&[], &[])).expect_err("does not load");
    let got: Vec<String> = errors
        .iter()
        .map(|e| format!("{} {}", e.registry_code(), e.path()))
        .collect();
    assert_eq!(
        got,
        [
            "notPinned /representations/0/ops/0/digest",
            "notPinned /representations/0/ops/1/ops/0/digest"
        ]
    );
    assert!(matches!(&errors[0], LoadError::Invalid { .. }));
    // Pinned, both load, the bytes still missing.
    Definition::load_with(&text, &bundle(&[&d, &off], &[])).expect("loads");
}

/// A digest chosen by value is tested at step 6: its form (`meshDigest`), then the pin list and
/// the bytes (`meshUnresolved`); only then does the instance evaluate.
#[test]
fn a_digest_chosen_by_value() {
    let d = triangle();
    let off = digest(b"off the list");
    let missing = digest(b"pinned, no bytes");
    let model = r#"{"op": "ref", "args": ["model"]}"#;
    let text = definition("chosen", &[mesh(model, "")]);
    let b = bundle(&[&d, &missing], &[(&d, TRIANGLE)]);
    let def = Definition::load_with(&text, &b).expect("loads");
    let path = "#/representations/0/ops/0/digest";
    match evaluate(&def, Some("sha256-ABC")) {
        Err(Failure::Evaluation { code, path: p, .. }) => {
            assert_eq!((code, p.as_str()), ("meshDigest", path))
        }
        other => panic!("{other:?}"),
    }
    for chosen in [&off, &missing] {
        assert_eq!(evaluate(&def, Some(chosen)), Err(unresolved(path)));
    }
    assert!(unresolved(path).marker().is_none());
    evaluate(&def, Some(&d)).expect("evaluates");
}

/// Bytes that do not resolve, here not canonical, leave the instance that places them not
/// evaluable.
#[test]
fn bytes_that_do_not_resolve() {
    let spaced = r#"{"faceVertexIndices": [0,1,2],"points":[[0,0,0],[1,0,0],[0,1,0]]}"#;
    let (def, _) = load_placing(spaced, |d| definition("bytes", &[mesh(&lit(d), "")]));
    let got = evaluate(&def, None);
    assert_eq!(got, Err(unresolved("#/representations/0/ops/0/digest")));
}

/// A placed point that is not finite is `nonFinite` at the op, in step 7.
#[test]
fn a_placed_point_that_is_not_finite() {
    let bytes = r#"{"faceVertexIndices":[0,1,2],"points":[[1e+308,0,0],[0,1,0],[0,0,1]]}"#;
    let at = format!(r#", "at": {{"origin": {}}}"#, metres([1e308, 0.0, 0.0]));
    let (def, _) = load_placing(bytes, |d| definition("far", &[mesh(&lit(d), &at)]));
    let eval = evaluate(&def, None).expect("evaluates: the coordinate is tested in step 7");
    assert_eq!(
        eval.bake(&mut NoKernel),
        Err(BakeError::Evaluation {
            code: "nonFinite",
            path: "#/representations/0/ops/0".into()
        })
    );
}

/// A mesh a nested definition places is resolved against the root load's meshes, reported under
/// the use site, and listed once however often it is placed.
#[test]
fn a_mesh_through_a_use() {
    let d = triangle();
    let leaf = definition("leaf", &[mesh(&lit(&d), "")]);
    let leaf_digest = digest(leaf.as_bytes());
    let use_op = |id: &str| {
        format!(
            r#"{{"op": "use", "id": "{id}", "ref": {{"definition": "example.org/test/leaf@1.0.0",
            "digest": "{leaf_digest}"}}, "values": {{"mat": {{"op": "ref", "args": ["mat"]}}}}}}"#
        )
    };
    let root = definition("root", &[use_op("a"), use_op("b")]);
    let load = |bytes: &[(&str, &str)]| {
        let mut b = bundle(&[&d], bytes);
        b.definitions
            .insert("example.org/test/leaf@1.0.0".into(), leaf.clone());
        Definition::load_with(&root, &b).expect("loads")
    };
    let eval = evaluate(&load(&[(&d, TRIANGLE)]), None).expect("evaluates");
    let bake = eval.bake(&mut NoKernel).expect("bakes");
    assert_eq!(dependency_meshes(&eval, &bake), format!(r#"["{d}"]"#));
    // Without the bytes the first use site fails.
    let def = load(&[]);
    assert_eq!(
        evaluate(&def, None),
        Err(unresolved("a#/representations/0/ops/0/digest"))
    );
}

/// A slot candidate loaded at evaluation (step 4) checks its literal digests against the root's
/// pin list, whatever the resolver that finds it: one instance, one pin list. The slot is not
/// used, since the crate does not expand a use through a slot yet.
#[test]
fn a_mesh_in_a_slot_candidate() {
    let zeros = format!("sha256-{}", "0".repeat(64));
    let (_, d) = load_placing(TRIANGLE, |d| definition("leaf", &[mesh(&lit(d), "")]));
    let leaf = definition("leaf", &[mesh(&lit(&d), "")]).replacen('{', r#"{"class":"IfcDoor","#, 1);
    let root = format!(
        r#"{{"form": "canonical", "kind": "definition", "id": "example.org/test/holder",
        "version": "1.0.0", "language": "ifcx-param/1.0",
        "inputs": {{"s": {{"type": {{"slot": {{"class": "IfcDoor", "requires": {{}}}}}},
            "default": {{"definition": "example.org/test/leaf@1.0.0", "digest": "{zeros}"}}}}}},
        "representations": [{{"identifier": "Body", "ops": []}}]}}"#
    );
    let root = canon(&parse(&root).expect("test JSON"));
    // #61: records carry documents but no mesh pins. A candidate that fails on its
    // literal digest must wait just like a root with the same mesh.
    {
        use ifcx_param::conformance::{run_with, Kind, NotYet, Outcome};

        let candidate = canon(&parse(&leaf).unwrap());
        let holder = root.replace(&zeros, &digest(candidate.as_bytes()));
        let file = format!(
            r#"{{"spec":"","trig":[],"examples":[{{"name":"slot","digest":"{}"}}]}}"#,
            digest(holder.as_bytes())
        );
        let report = run_with(Kind::Records, &file, &[&holder, &candidate]).unwrap();
        assert_eq!(report.cases[0].outcome, Outcome::NotYet(NotYet::Definition));
    }
    // A closure resolver gives no meshes.
    let resolver =
        |pin: &str, _: &str| (pin == "example.org/test/leaf@1.0.0").then(|| leaf.clone());
    let evaluate = |pins: &[&str]| {
        let def = Definition::load_with(&root, &bundle(pins, &[])).expect("loads");
        def.evaluate_with(&BTreeMap::new(), &["Body".to_string()], &resolver)
    };
    evaluate(&[&d]).expect("the candidate loads under the root's pin list");
    let err = evaluate(&[]).expect_err("the candidate's digest is off the root's pin list");
    assert!(
        matches!(
            err,
            Failure::Slot {
                code: "notPinned",
                ..
            }
        ),
        "{err:?}"
    );
}

/// Booleans stay unsupported, a supplied mesh among their operands too.
#[test]
fn a_mesh_in_a_union_is_unsupported() {
    let d = triangle();
    let union = format!(
        r#"{{"op": "union", "id": "u", "of": ["m"]}}, {}"#,
        mesh(&lit(&d), "")
    );
    let text = definition("union", &[union]);
    let errors = Definition::load_with(&text, &bundle(&[&d], &[])).expect_err("unsupported");
    assert!(errors
        .iter()
        .any(|e| matches!(e, LoadError::Unsupported { .. })));
}
