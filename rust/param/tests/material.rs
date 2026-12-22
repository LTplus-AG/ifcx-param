// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `limitString` on the node path or URI of a material, wherever it comes from (`spec/limits.md`, The
//! table; Annex C item 145). `file-limits.json` has the boundary cases on a `block`.

mod common;

use common::{evaluate, slot_value, ZEROS};
use ifcx_param::definition::Failure;

const LIMIT: usize = 4096;

fn definition(name: &str, inputs: &str, ops: &str) -> String {
    format!(
        r#"{{"form": "source", "kind": "definition", "id": "example.org/test/{name}",
        "version": "1.0.0", "language": "ifcx-param/1.0", "class": "IfcWall",
        "inputs": {{{inputs}}}, "representations": [{{"identifier": "Body", "ops": [{ops}]}}]}}"#
    )
}

fn material(uri: &str) -> String {
    format!(r#""m": {{"type": "material", "scope": "instance", "default": {{"uri": "{uri}"}}}}"#)
}

fn using(name: &str, shared: bool, values: &str) -> String {
    format!(
        r#"{{"op": "use", "id": "u", "shared": {shared}, "values": {{{values}}},
        "ref": {{"definition": "example.org/test/{name}@1.0.0", "digest": "{ZEROS}"}}}}"#
    )
}

/// A node path of `n` code points, the first outside the BMP.
fn path(n: usize) -> String {
    format!("\u{1f600}{}", "a".repeat(n - 1))
}

/// The code and path of the evaluation error of `root` with the values `given`, if any.
fn error(root: &str, bundle: &[(&str, String)], given: &str) -> Option<(&'static str, String)> {
    match evaluate(root, bundle, given).err()? {
        Failure::Evaluation { code, path, .. } => Some((code, path)),
        other => panic!("{other:?}"),
    }
}

fn limit(path: &str) -> Option<(&'static str, String)> {
    Some(("limitString", path.into()))
}

const URI: &str = "https://example.org/m";
const BLOCK: &str = r#"{"op": "block", "id": "b", "material": "= m",
    "x": "= [0 m, 1 m]", "y": "= [0 m, 1 m]", "z": "= [0 m, 1 m]"}"#;

/// Every op that takes a material reports it at its `material`, after the members before it in name
/// order.
#[test]
fn an_op_reads_no_material_past_the_limit() {
    let profile = r#""profile": {"op": "rectangle", "origin": ["= 1 m", "= 0 m"], "x": "= 1 m", "y": "= 1 m"}"#;
    let extrude = format!(
        r#"{{"op": "extrude", "id": "e", "material": "= m", "depth": "= 1 m", {profile}}}"#
    );
    let revolve = format!(
        r#"{{"op": "revolve", "id": "r", "material": "= m", "angle": "= 90 deg", {profile}}}"#
    );
    for op in [BLOCK, &extrude, &revolve] {
        let root = definition("root", &material(URI), op);
        let run = |n| error(&root, &[], &format!(r#"{{"m": {{"ref": "{}"}}}}"#, path(n)));
        assert_eq!(run(LIMIT), None, "{op}");
        assert_eq!(run(LIMIT + 1), limit("#/representations/0/ops/0/material"));
    }
}

/// The path of the instance, a default URI and one in a slot value, at the op that reads it or at the
/// binding that passes it on.
#[test]
fn a_material_past_the_limit_fails_where_it_is_read() {
    let uri = |n: usize| format!("{URI}{}", "m".repeat(n - URI.len()));
    let slot = r#""s": {"type": {"slot": {"class": "IfcWall", "requires": {}}}, "optional": true}"#;
    let below = "u#/representations/0/ops/0/material";
    let bound = "#/representations/0/ops/0/values/m";
    for shared in [false, true] {
        for (n, over) in [(LIMIT, false), (LIMIT + 1, true)] {
            let expect = |at: &str| limit(at).filter(|_| over);
            let bundle = [
                ("clad", definition("clad", &material(URI), BLOCK)),
                ("preset", definition("preset", &material(&uri(n)), BLOCK)),
            ];
            let given = format!(r#"{{"m": {{"ref": "{}"}}}}"#, path(n));
            // Its own default, which no binding sets.
            let root = definition("root", "", &using("preset", shared, ""));
            assert_eq!(error(&root, &bundle, "{}"), expect(below));
            // Passed on by a binding.
            let root = definition(
                "root",
                &material(URI),
                &using("clad", shared, r#""m": "= m""#),
            );
            assert_eq!(error(&root, &bundle, &given), expect(bound));
            // In a slot value.
            let op = format!(r#"{{"op": "use", "id": "u", "slot": "s", "shared": {shared}}}"#);
            let root = definition("root", slot, &op);
            let value = format!(r#"{{"s": {}}}"#, slot_value("clad", &given));
            assert_eq!(error(&root, &bundle, &value), expect(below));
        }
    }
}

/// As with any string, one that nothing reads gives no error.
#[test]
fn a_material_that_nothing_reads_may_be_longer() {
    let hidden = BLOCK.replacen(r#""id": "b""#, r#""id": "b", "when": "= isSet(n)""#, 1);
    let inputs = format!(
        r#"{}, "n": {{"type": "integer", "optional": true}}"#,
        material(URI)
    );
    let root = definition("root", &inputs, &hidden);
    let given = format!(r#"{{"m": {{"ref": "{}"}}}}"#, path(LIMIT + 1));
    assert_eq!(error(&root, &[], &given), None);
}
