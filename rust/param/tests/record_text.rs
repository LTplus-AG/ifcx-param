// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `limitRecordText` counts what the record form holds as `path`, `material` and `part`
//! (`spec/limits.md`, Counting record text): of the operands and copies in booleans, the union that
//! stands for a group, an envelope, a use that is not shared and shared children, a hidden one too.
//! `file-limits.json` has the same limit at long use sites.

mod common;

use common::{canon, entries, get, items, load, object, ZEROS};
use ifcx_param::definition::{Evaluation, Failure};
use ifcx_param::jcs::Value;

const LIMIT: usize = 33_554_432;
const BLOCKS: usize = 5_000;

fn definition(name: &str, inputs: &str, members: &str, ops: &[String]) -> String {
    format!(
        r#"{{"form": "source", "kind": "definition", "id": "example.org/test/{name}",
        "version": "1.0.0", "language": "ifcx-param/1.0", "class": "IfcBuildingElementProxy",
        "inputs": {{{inputs}}}, {members}
        "representations": [{{"identifier": "Body", "ops": [{}]}}]}}"#,
        ops.join(", ")
    )
}

fn block(id: &str, more: &str) -> String {
    format!(
        r#"{{"op": "block", "id": "{id}", {more}
        "x": "= [0 m, 1 m]", "y": "= [0 m, 1 m]", "z": "= [0 m, 1 m]"}}"#
    )
}

/// A group of two blocks without a material, and `unions` of the material input `material` that each
/// take it.
fn joined(group: &str, unions: &[&str], material: &str) -> Vec<String> {
    let [a, b] = ["a", "b"].map(|id| block(&format!("{group}{id}"), ""));
    let mut ops = vec![format!(
        r#"{{"op": "group", "id": "{group}", "ops": [{a}, {b}]}}"#
    )];
    ops.extend(unions.iter().map(|id| {
        format!(r#"{{"op": "union", "id": "{id}", "of": ["{group}"], "material": "= {material}"}}"#)
    }));
    ops
}

fn using(id: &str, name: &str, more: &str) -> String {
    format!(
        r#"{{"op": "use", "id": "{id}", {more}
        "ref": {{"definition": "example.org/test/{name}@1.0.0", "digest": "{ZEROS}"}}}}"#
    )
}

/// The bytes counted on `record` and on those in its operands.
fn text_of(record: &Value) -> usize {
    let members = ["path", "material", "part"];
    let own = members.iter().filter_map(|name| get(record, name));
    let own: usize = own.map(|value| canon(value).len()).sum();
    own + items(get(record, "operands"))
        .iter()
        .map(text_of)
        .sum::<usize>()
}

/// The bytes counted on the records of `evaluated` and of its shared children.
fn record_text(evaluated: &Evaluation) -> usize {
    let records = evaluated.records();
    let lists = entries(get(&records, "representations")).into_iter();
    let drawn: usize = lists
        .flat_map(|(_, list)| items(Some(list)))
        .map(text_of)
        .sum();
    let envelopes = entries(get(&records, "envelopes")).into_iter();
    let envelopes: usize = envelopes.map(|(_, record)| text_of(record)).sum();
    let children = evaluated.shared_children().values();
    drawn + envelopes + children.map(|(_, child)| record_text(child)).sum::<usize>()
}

#[test]
fn the_limit_counts_the_text_of_every_record() {
    let material = |name: &str| {
        format!(
            r#""{name}": {{"type": "material", "scope": "instance", "default": {{"uri": "https://example.org/{name}"}}}}"#
        )
    };
    let own = material("own");
    let mut ops = joined("g", &["u"], "own");
    ops.push(block("c", r#""material": "= own","#));
    let leaf = definition("leaf", &own, "", &ops);
    let placed = using("w", "leaf", "");
    let repeat = format!(
        r#"{{"op": "repeat", "id": "q", "index": "i", "count": 2, "max": 2,
        "key": "= format(i, \"0\")", "keyKind": "ordinal", "body": {placed}}}"#
    );
    let mid = definition("mid", &own, "", &[repeat]);
    let bundle = [("leaf", leaf), ("mid", mid)];

    let inputs = ["both", "long", "fine"].map(material).join(", ");
    let front = block("front", r#""kind": "installation","#);
    let front = front.replacen(r#""id": "front","#, "", 1);
    let interface = format!(r#""interface": {{"envelopes": {{"front": {front}}}}},"#);
    let root = |emit: bool| {
        let mut ops = joined("g", &["u", "v"], "both");
        let long = block("c", r#""material": "= long","#);
        ops.push(format!(
            r#"{{"op": "repeat", "id": "r", "index": "i", "count": {BLOCKS}, "max": {BLOCKS}, "body": {long}}}"#
        ));
        ops.push(block("d", r#""material": "= fine","#));
        ops.push(using("n", "mid", ""));
        ops.push(using("s", "mid", r#""shared": true,"#));
        let hidden = format!(r#""shared": true, "emit": {emit},"#);
        ops.push(using("t", "leaf", &hidden));
        load(&definition("root", &inputs, &interface, &ops), &bundle).expect("loads")
    };
    let [drawn, hidden] = [true, false].map(root);
    // `n` characters more, which JSON escapes, in the material of each block of the repeat, and in that of
    // the block after it `m` characters of four bytes and `x` of one.
    let evaluate = |emit: bool, [n, m, x]: [usize; 3]| {
        let (long, wide, short) = (r#"\""#.repeat(n), "\u{1f600}".repeat(m), "x".repeat(x));
        let given = format!(
            r#"{{"both": {{"ref": "b"}}, "long": {{"ref": "m{long}"}}, "fine": {{"ref": "o{wide}{short}"}}}}"#
        );
        let root = if emit { &drawn } else { &hidden };
        let profile = ["Body", "Clearance"].map(String::from);
        root.definition().evaluate(&object(&given), &profile)
    };
    let bytes = |more| record_text(&evaluate(true, more).expect("evaluates"));
    let least = bytes([0, 0, 0]);
    assert_eq!(bytes([1, 1, 1]), least + 2 * BLOCKS + 4 + 1);
    let (n, rest) = (
        (LIMIT - least) / (2 * BLOCKS),
        (LIMIT - least) % (2 * BLOCKS),
    );
    let (m, x) = (rest / 4, rest % 4);
    assert_eq!(bytes([n, m, x]), LIMIT);
    // The records of the hidden child, which no record form lists, count the same.
    for emit in [true, false] {
        assert!(evaluate(emit, [n, m, x]).is_ok(), "emit: {emit}");
        let code = "limitRecordText";
        assert_eq!(
            evaluate(emit, [n, m, x + 1]).err(),
            Some(Failure::Limit { code }),
            "emit: {emit}, one byte more"
        );
    }
}
