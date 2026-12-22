// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A table of many rows whose `keys` name one column many times loads in little memory. Nothing
//! bounds the length of `keys`, so its product with the rows must not be held. The allocator refuses
//! anything past the cap, which aborts the test. It is the only test of this binary, so nothing
//! else allocates meanwhile.

use std::alloc::System;

use cap::Cap;

use ifcx_param::definition::{Definition, Package};
use ifcx_param::hash::digest;
use ifcx_param::jcs::{canonical_string, parse};

#[global_allocator]
static MEMORY: Cap<System> = Cap::new(System, usize::MAX);

const KEYS: usize = 100_000;
/// `limitTable`.
const ROWS: usize = 10_000;
/// What a load may add to the live bytes: about a quarter byte for each key of each row.
const CAP: usize = 256 << 20;

const DEFINITION: &str = r#""form": "canonical", "kind": "definition", "id": "example.org/test/keys",
    "version": "1.0.0", "language": "ifcx-param/1.0", "inputs": {},
    "representations": [{"identifier": "Body", "ops": []}]"#;

fn canonical(text: &str) -> String {
    canonical_string(&parse(text).expect("JSON")).expect("finite")
}

/// Runs `load` under the cap.
fn capped<T>(load: impl FnOnce() -> T) -> T {
    MEMORY
        .set_limit(MEMORY.allocated() + CAP)
        .expect("above the live bytes");
    let loaded = load();
    MEMORY.set_limit(usize::MAX).expect("no cap");
    loaded
}

#[test]
fn repeated_keys_take_no_memory_for_each_row() {
    let rows: Vec<String> = (0..ROWS)
        .map(|i| format!(r#""r{i}": {{"k": "{i}"}}"#))
        .collect();
    let table = format!(
        r#""keys": [{}"k"], "columns": {{"k": {{"role": "lookup", "type": "string"}}}},
        "rows": {{{}}}"#,
        r#""k","#.repeat(KEYS - 1),
        rows.join(",")
    );

    let package = canonical(&format!(
        r#"{{"form": "canonical", "kind": "package", "id": "example.org/test/rows",
        "version": "1.0.0", "language": "ifcx-param/1.0", "for": "example.org/test/keys",
        "licence": "CC0-1.0", "outputGrant": "ifcx-param-output-1.0", {table}}}"#
    ));
    capped(|| Package::load(&package)).expect("a package loads");

    let inline = canonical(&format!(
        r#"{{{DEFINITION}, "tables": {{"t": {{{table}}}}}}}"#
    ));
    capped(|| Definition::load(&inline)).expect("an inline table loads");

    let pinned = canonical(&format!(
        r#"{{{DEFINITION}, "tables": {{"t": {{"package": "example.org/test/rows@1.0.0",
        "digest": "{}"}}}}}}"#,
        digest(package.as_bytes())
    ));
    let resolve = |_: &str, _: &str| Some(package.clone());
    capped(|| Definition::load_with(&pinned, &resolve)).expect("a pinned table loads");
}
