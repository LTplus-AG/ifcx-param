// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A long slot value that a `use` passes to many slot inputs of a shared child fails with
//! `limitValueBytes` before it is copied for each. The allocator refuses anything past the cap, which
//! aborts the test. It is the only test of this binary, so nothing else allocates meanwhile.

use std::alloc::System;
use std::collections::BTreeMap;

use cap::Cap;

use ifcx_param::definition::Failure;
use ifcx_param::document::Document;
use ifcx_param::jcs::{parse, Value};

#[global_allocator]
static MEMORY: Cap<System> = Cap::new(System, usize::MAX);

const INPUTS: usize = 1000;
const LENGTH: usize = 4 << 20;
/// What the evaluation may add to the live bytes, less than copies for all inputs would take.
const CAP: usize = 256 << 20;

const PIN: &str =
    r#""digest": "sha256-0000000000000000000000000000000000000000000000000000000000000000""#;
const SLOT: &str = r#"{"type": {"slot": {"class": "IfcWall", "requires": {}}}, "optional": true}"#;

fn definition(name: &str, inputs: &str, ops: &str) -> String {
    format!(
        r#"{{"form": "source", "kind": "definition", "id": "example.org/test/{name}",
        "version": "1.0.0", "language": "ifcx-param/1.0", "class": "IfcWall", "inputs": {{{inputs}}},
        "representations": [{{"identifier": "Body", "ops": [{ops}]}}]}}"#
    )
}

#[test]
fn a_long_value_is_counted_before_it_is_copied() {
    let each = |one: &dyn Fn(usize) -> String| (0..INPUTS).map(one).collect::<Vec<_>>().join(", ");
    let child = definition("child", &each(&|i| format!(r#""s{i}": {SLOT}"#)), "");
    let text = r#""t": {"type": "string", "scope": "instance", "default": ""}"#;
    let held = definition("held", text, "");
    let resolve = |pin: &str, _: &str| match pin {
        "example.org/test/child@1.0.0" => Some(child.clone()),
        "example.org/test/held@1.0.0" => Some(held.clone()),
        _ => None,
    };
    let values = each(&|i| format!(r#""s{i}": "= s""#));
    let using = format!(
        r#"{{"op": "use", "id": "u", "shared": true, "values": {{{values}}},
        "ref": {{"definition": "example.org/test/child@1.0.0", {PIN}}}}}"#
    );
    let root = definition("root", &format!(r#""s": {SLOT}"#), &using);
    let root = Document::load_with(&root, &resolve).expect("loads");
    let given = format!(
        r#"{{"definition": "example.org/test/held@1.0.0", {PIN}, "values": {{"t": "{}"}}}}"#,
        "x".repeat(LENGTH)
    );
    let given: BTreeMap<String, Value> =
        BTreeMap::from([("s".to_string(), parse(&given).expect("JSON"))]);
    MEMORY
        .set_limit(MEMORY.allocated() + CAP)
        .expect("above the live bytes");
    let evaluated = root.definition().evaluate_with(&given, &[], &resolve);
    MEMORY.set_limit(usize::MAX).expect("no cap");
    let code = "limitValueBytes";
    assert_eq!(evaluated.err(), Some(Failure::Limit { code }));
}
