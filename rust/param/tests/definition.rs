// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The slice evaluator: bounded walks, evaluation errors, and record determinism pins. The pins
//! run on every target CI tests (x86_64 and aarch64 natively, wasm32-wasip1 under wasmtime), so
//! a platform difference in the records or their hashes fails here.

use std::collections::BTreeMap;

use ifcx_param::definition::{Definition, Failure, LoadError};
use ifcx_param::hash::value_digest;
use ifcx_param::jcs::{canonical_string, parse, Value};

/// A canonical definition with a length input `w` (default 1 m), a material input `mat`, and
/// the given extra members. Every solid takes `mat`.
fn definition(extra: &str) -> String {
    let base = r#"{"form": "canonical", "kind": "definition", "id": "example.org/test/box",
        "version": "1.0.0", "language": "ifcx-param/1.0",
        "inputs": {"w": {"type": "length", "default": {"q": "1", "u": "m"}},
            "mat": {"type": "material", "default": {"uri": "urn:test:steel"}}}"#;
    let text = format!(
        "{base}{}{extra}}}",
        if extra.is_empty() { "" } else { ", " }
    );
    canonical_string(&parse(&text).expect("test JSON")).expect("canonical")
}

fn r(name: &str) -> String {
    format!(r#"{{"op": "ref", "args": ["{name}"]}}"#)
}

fn m(x: f64) -> String {
    format!(r#"{{"op": "lit", "args": [{x}, {{"m": 1}}]}}"#)
}

fn interval(a: &str, b: &str) -> String {
    format!(r#"{{"op": "list", "args": [{a}, {b}]}}"#)
}

fn body(ops: &str) -> String {
    format!(r#""representations": [{{"identifier": "Body", "ops": [{ops}]}}]"#)
}

fn values(json: &str) -> BTreeMap<String, Value> {
    match parse(json).expect("test JSON") {
        Value::Object(m) => m.into_iter().collect(),
        _ => panic!("values are an object"),
    }
}

/// `json`'s values with `mat` given, since a material input's `uri` default names no node.
fn with_mat(json: &str) -> BTreeMap<String, Value> {
    let mut v = values(json);
    v.entry("mat".into())
        .or_insert_with(|| parse(r#"{"ref": "material-steel"}"#).unwrap());
    v
}

/// The member at `path`, object keys and array indices alike.
fn at<'a>(v: &'a Value, path: &[&str]) -> &'a Value {
    path.iter().fold(v, |v, k| match v {
        Value::Object(m) => &m[*k],
        Value::Array(a) => &a[k.parse::<usize>().unwrap()],
        _ => panic!("no {k}"),
    })
}

fn unsupported(text: &str) -> String {
    match Definition::load(text) {
        Err(LoadError::Unsupported { path, .. }) => path,
        other => panic!("not unsupported: {other:?}"),
    }
}

/// A `use` is outside the subset and rejected at load, before any walk over nested
/// definitions starts, so a definition that names itself cannot recurse.
#[test]
fn a_use_is_rejected_at_load() {
    let ops = r#"{"op": "use", "definition": "example.org/test/box@1.0.0", "id": "self"}"#;
    assert_eq!(
        unsupported(&definition(&body(ops))),
        "/representations/0/ops/0/op"
    );
}

/// The composition walks in the slice are flat: an `inherits` edge map in an output digest is
/// one level, and nothing in a definition names another node. A definition member the subset
/// does not read, here a slot input that would start a walk, is rejected at load.
#[test]
fn a_slot_is_rejected_at_load() {
    let text = definition(r#""derived": {}"#).replace(
        r#""inputs":{"#,
        r#""inputs":{"a":{"type":{"slot":{"definition":"example.org/test/box"}}},"#,
    );
    assert!(unsupported(&text).starts_with("/inputs/a"));
}

/// A cycle among derived values is a load error, found by an iterative walk.
#[test]
fn a_derived_cycle_is_a_load_error() {
    let text = definition(&format!(
        r#""derived": {{"a": {{"type": "length", "expr": {}}}, "b": {{"type": "length", "expr": {}}}}}"#,
        r("b"),
        r("a")
    ));
    match Definition::load(&text) {
        Err(LoadError::Invalid { path, .. }) => assert!(path.starts_with("/derived/")),
        other => panic!("{other:?}"),
    }
}

/// A chain of derived values each reading the one before is checked and evaluated without
/// recursion: the depth of the chain is not the depth of the stack. The block reads the last
/// link, so evaluation walks the whole chain.
#[test]
fn a_long_derived_chain_evaluates_iteratively() {
    const N: usize = 5_000;
    let mut derived = vec![format!(r#""d0": {{"type": "length", "expr": {}}}"#, r("w"))];
    for i in 1..N {
        derived.push(format!(
            r#""d{i}": {{"type": "length", "expr": {}}}"#,
            r(&format!("d{}", i - 1))
        ));
    }
    let last = r(&format!("d{}", N - 1));
    let block = format!(
        r#"{{"op": "block", "material": {{"op": "ref", "args": ["mat"]}}, "x": {}, "y": {}, "z": {}}}"#,
        interval(&m(0.0), &last),
        interval(&m(0.0), &m(1.0)),
        interval(&m(0.0), &m(1.0))
    );
    let text = definition(&format!(
        r#""derived": {{{}}}, {}"#,
        derived.join(", "),
        body(&block)
    ));
    let def = Definition::load(&text).expect("loads");
    let eval = def
        .evaluate(&with_mat(r#"{"w": 2}"#), &[])
        .expect("evaluates");
    let x = at(
        eval.records(),
        &["representations", "Body", "0", "block", "x"],
    );
    assert_eq!(canonical_string(x).unwrap(), "[0,2]");
}

fn failure(text: &str, values_json: &str) -> Failure {
    let def = Definition::load(text).expect("loads");
    def.evaluate(&with_mat(values_json), &[])
        .expect_err("fails")
}

fn code(f: &Failure) -> &str {
    match f {
        Failure::Evaluation { code, .. } | Failure::Validation { code, .. } => code,
        Failure::Check(_) => "check",
        _ => "other",
    }
}

#[test]
fn evaluation_errors() {
    let block = |x: &str| {
        definition(&body(&format!(
            r#"{{"op": "block", "material": {{"op": "ref", "args": ["mat"]}}, "x": {x}, "y": {}, "z": {}}}"#,
            interval(&m(0.0), &m(1.0)),
            interval(&m(0.0), &m(1.0))
        )))
    };
    assert_eq!(
        code(&failure(&block(&interval(&r("w"), &m(0.5))), "{}")),
        "interval"
    );
    let extrude = |profile: &str, depth: &str| {
        definition(&body(&format!(
            r#"{{"op": "extrude", "material": {{"op": "ref", "args": ["mat"]}}, "profile": {profile}, "depth": {depth}}}"#
        )))
    };
    let circle = |radius: &str| format!(r#"{{"op": "circle", "radius": {radius}}}"#);
    assert_eq!(
        code(&failure(&extrude(&circle(&m(0.0)), &m(1.0)), "{}")),
        "nonPositiveSize"
    );
    assert_eq!(
        code(&failure(&extrude(&circle(&m(0.1)), &m(-1.0)), "{}")),
        "nonPositiveSize"
    );
    let hollow = format!(
        r#"{{"op": "circleHollow", "radius": {}, "wall": {}}}"#,
        m(0.1),
        r("w")
    );
    assert_eq!(
        code(&failure(&extrude(&hollow, &m(1.0)), "{}")),
        "hollowWall"
    );
    let v = |x: i32, y: i32, z: i32| {
        format!(
            r#"{{"op": "list", "args": [{{"op": "lit", "args": [{x}]}}, {{"op": "lit", "args": [{y}]}}, {{"op": "lit", "args": [{z}]}}]}}"#
        )
    };
    let skew = definition(&body(&format!(
        r#"{{"op": "extrude", "material": {{"op": "ref", "args": ["mat"]}}, "profile": {}, "depth": {}, "at": {{"axis": {}, "refDirection": {}}}}}"#,
        circle(&m(0.1)),
        m(1.0),
        v(0, 0, 1),
        v(0, 0, 2)
    )));
    assert_eq!(code(&failure(&skew, "{}")), "frameAxis");
    assert_eq!(
        code(&failure(
            &block(&interval(&m(0.0), &r("w"))),
            r#"{"w": "x"}"#
        )),
        "valueType"
    );
    assert_eq!(
        code(&failure(&block(&interval(&m(0.0), &r("w"))), r#"{"v": 1}"#)),
        "undeclaredKey"
    );
}

/// The basin of the example catalog, with values no vector holds, under both bake profiles.
/// The record set, the partition and `sourceHash` are pinned by digest.
#[test]
fn record_determinism_pins() {
    let carrier = parse(include_str!("../../../docs/examples/catalog-products.ifcx")).unwrap();
    let Value::Array(data) = at(&carrier, &["data"]) else {
        panic!("data")
    };
    let text = data
        .iter()
        .find_map(|n| match n {
            Value::Object(m) => match m.get("attributes").map(|a| at(a, &[])) {
                Some(Value::Object(a)) => match a.get("ifcxparam::definition") {
                    Some(Value::String(t)) if t.contains("\"example.org/sanitary/wall-basin\"") => {
                        Some(t.clone())
                    }
                    _ => None,
                },
                _ => None,
            },
            _ => None,
        })
        .expect("the basin");
    let def = Definition::load(&text).expect("loads");
    let given = values(
        r#"{"width": 0.55, "depth": 0.42, "tapHoleOffset": 0.07, "bowlHeight": 0.175,
            "material": {"ref": "a243b7a1-718b-572d-82be-88907b548174"}}"#,
    );
    let mut got = Vec::new();
    for profile in [vec![], vec!["Clearance".to_string()]] {
        let eval = def.evaluate(&given, &profile).expect("evaluates");
        got.push((
            value_digest(eval.records()).unwrap(),
            value_digest(eval.partition()).unwrap(),
            eval.source_hash().to_string(),
        ));
    }
    // Computed by the reference emitter, spec/tools/emit.mjs, for the same values.
    let want = [
        (
            "sha256-58c5167251abaebe24b144afa599d289a263fe00f322f981b7986fb71320ed93",
            "sha256-f61330c56d6e05688977e917b9968fab1a854ad1df33fe2d9094a32dce162a39",
            "sha256-f08379c5441d96d03ee21f1202cc0b46b8ef805e647fda6c0e3702ddfbec809d",
        ),
        (
            "sha256-a4b2ea99e2096ab9e06b9dcfab818d09c687927a78bdf46eaefaed3ce80ceec1",
            "sha256-9468e372c4ba5adeb36b1478d2e5b52a8375c84dc188a21883df0a07f5ef5f8d",
            "sha256-8091c0c82db229228bd657fb1a891d2d0de598d7fe5ee74b8ba56f35f5e2232d",
        ),
    ];
    for ((r, p, s), (wr, wp, ws)) in got.iter().zip(want) {
        assert_eq!((r.as_str(), p.as_str(), s.as_str()), (wr, wp, ws));
    }
}
