// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What evaluation holds, not only what it counts: `limitRecords` bounds the records made
//! (`spec/limits.md`, Counting records), so no copy of an operand may go uncounted. Its own file, for
//! its own process, whose peak resident size it reads.

use std::collections::BTreeMap;

use ifcx_param::definition::Definition;
use ifcx_param::jcs::{canonical_string, parse};

/// `UNIONS` chained unions over a `repeat` of `BLOCKS` blocks. With `named`, a `difference` whose
/// first operand is empty names each link too, after the chain: it takes nothing, so no link is
/// ever copied.
fn chained(named: bool) -> String {
    const UNIONS: usize = 40;
    const BLOCKS: usize = 2_000;
    let side = r#"{"op": "list", "args": [{"op": "lit", "args": [0, {"m": 1}]}, {"op": "lit", "args": [1, {"m": 1}]}]}"#;
    let block = |id: &str, more: &str| {
        format!(r#"{{"op": "block", "id": "{id}", "x": {side}, "y": {side}, "z": {side}{more}}}"#)
    };
    let mut ops: Vec<String> = (1..=UNIONS)
        .map(|i| format!(r#"{{"op": "union", "id": "x{i}", "of": ["x{}"]}}"#, i - 1))
        .collect();
    ops.push(format!(
        r#"{{"op": "repeat", "id": "x0", "index": "i", "max": {BLOCKS}, "count": {{"op": "lit", "args": [{BLOCKS}]}}, "body": {}}}"#,
        block("b", "")
    ));
    if named {
        let never = r#", "when": {"op": "lit", "args": [false]}"#;
        ops.push(block("never", never));
        ops.extend(
            (0..UNIONS).map(|i| {
                format!(r#"{{"op": "difference", "id": "d{i}", "of": ["never", "x{i}"]}}"#)
            }),
        );
    }
    let source = format!(
        r#"{{"form": "canonical", "kind": "definition", "id": "example.org/test/chained",
        "version": "1.0.0", "language": "ifcx-param/1.0", "class": "IfcBuildingElementProxy",
        "inputs": {{}}, "representations": [{{"identifier": "Body", "ops": [{}]}}]}}"#,
        ops.join(", ")
    );
    canonical_string(&parse(&source).expect("test JSON")).expect("canonical")
}

/// Evaluates it and gives the length of its record set as text, the same with `named` or not.
fn evaluate(named: bool) -> usize {
    let def = Definition::load(&chained(named)).expect("loads");
    let eval = def
        .evaluate(&BTreeMap::new(), &["Body".to_string()])
        .expect("evaluates");
    let records = canonical_string(&eval.records());
    records.expect("canonical").len()
}

/// The peak resident size of this process, in KiB.
fn peak() -> u64 {
    let status = std::fs::read_to_string("/proc/self/status").expect("Linux");
    let line = status.lines().find_map(|l| l.strip_prefix("VmHWM:"));
    let size = line.expect("a peak resident size").trim();
    let size = size.strip_suffix("kB").expect("in kB").trim();
    size.parse().expect("a number")
}

/// Naming every link once more from an empty boolean holds no more records at once. One copy for
/// each link would be 80,000 records more, of over 500 bytes each.
#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "reads /proc/self/status")]
fn an_empty_boolean_makes_no_copy_live() {
    let alone = evaluate(false);
    let before = peak();
    assert_eq!(evaluate(true), alone);
    let grown = peak().saturating_sub(before);
    println!("peak {before} KiB, then {grown} KiB more");
    assert!(grown < 16 * 1024, "{grown} KiB more than {before}");
}
