// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Small documents that repeat one long name in every path of an error or a record take memory
//! in proportion to their size, or leave the instance pending at the peak-memory watchdog
//! (`spec/limits.md`, Watchdogs). Each case held 400 MB or more when every path was a string of
//! its own.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use ifcx_param::definition::{Definition, Failure};
use ifcx_param::document::Document;
use ifcx_param::hash::digest;
use ifcx_param::jcs::{canonical_string, parse, Value};

const LONG: usize = 100_000;
const MANY: usize = 4_000;

/// The most memory this process has held, in MiB; 0 where the system does not say.
fn peak() -> usize {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let line = status.lines().find_map(|l| l.strip_prefix("VmHWM:"));
    let kib = line.and_then(|l| l.split_whitespace().next()?.parse::<usize>().ok());
    kib.unwrap_or(0) / 1024
}

fn definition(id: &str, members: &str, ops: &str) -> String {
    let text = format!(
        r#"{{"form": "canonical", "kind": "definition", "id": "example.org/{id}", "version": "1.0.0", "language": "ifcx-param/1.0", {members} "representations": [{{"identifier": "Body", "ops": [{ops}]}}]}}"#
    );
    canonical_string(&parse(&text).unwrap()).unwrap()
}

fn blocks(n: usize) -> String {
    let lit = |v: u8| format!(r#"{{"op": "lit", "args": [{v}, {{"m": 1}}]}}"#);
    let side = format!(r#"{{"op": "list", "args": [{}, {}]}}"#, lit(0), lit(1));
    let mut out = String::new();
    for i in 0..n {
        let comma = if i > 0 { "," } else { "" };
        let _ = write!(
            out,
            r#"{comma}{{"op": "block", "id": "b{i}", "x": {side}, "y": {side}, "z": {side}}}"#
        );
    }
    out
}

fn evaluate(def: &Definition) -> Result<(), Failure> {
    let none: BTreeMap<String, Value> = BTreeMap::new();
    def.evaluate(&none, &["Body".into()]).map(|_| ())
}

/// One test, since the peak is the whole process's.
#[test]
fn a_long_name_is_not_held_once_per_path() {
    // Load errors: unknown members of one property.
    let mut unknown = String::new();
    for i in 0..MANY {
        let _ = write!(unknown, r#", "u{i}": 1"#);
    }
    let name = "P".repeat(LONG);
    let source = format!(
        r#"{{"form": "source", "kind": "definition", "id": "example.org/a", "version": "1.0.0", "language": "ifcx-param/1.0", "properties": {{"org.example::prop::{name}": {{"expr": "= 1"{unknown}}}}}, "representations": []}}"#
    );
    let errors = Document::load(&source).unwrap_err();
    assert_eq!(errors.len(), MANY);
    let first = errors[0].path.as_ref().unwrap();
    assert_eq!(
        *first,
        format!("#/properties/org.example::prop::{name}/u0").as_str()
    );
    assert!(errors.iter().all(|e| e.message.len() < 1_000));
    let after = peak();
    assert!(after < 150, "load errors: {after} MiB");
    drop(errors);

    // Op paths: a `switch` case over many ops. Its records pass the watchdog's text.
    let member = "k".repeat(LONG);
    let switched = definition(
        "s",
        &format!(
            r#""enums": {{"E": [{{"id": "{member}"}}]}}, "inputs": {{"e": {{"type": {{"enum": "E"}}, "default": {{"enum": "E", "member": "{member}"}}}}}},"#
        ),
        &format!(
            r#"{{"op": "switch", "id": "s", "on": {{"op": "ref", "args": ["e"]}}, "cases": {{"{member}": [{}]}}}}"#,
            blocks(MANY)
        ),
    );
    let def = Definition::load(&switched).unwrap();
    let after = peak();
    assert!(after < 300, "op paths: {after} MiB");
    let pending = format!("#/representations/0/ops/0/cases/{member}/");
    match evaluate(&def) {
        Err(Failure::Pending { path }) => assert!(path.starts_with(&pending)),
        other => panic!("not pending: {:.200}", format!("{other:?}")),
    }

    // Records under a use site, and the same use with an id of an ordinary length.
    let child = definition("c", "", &blocks(MANY));
    let pin = digest(child.as_bytes());
    let used = |id: &str| {
        let host = definition(
            "p",
            "",
            &format!(
                r#"{{"op": "use", "id": "{id}", "ref": {{"definition": "example.org/c@1.0.0", "digest": "{pin}"}}}}"#
            ),
        );
        let resolver = |_: &str, d: &str| (d == pin).then(|| child.clone());
        evaluate(&Definition::load_with(&host, &resolver).unwrap())
    };
    assert_eq!(used("u"), Ok(()));
    let pending = Failure::Pending {
        path: "#/representations/0/ops/0".into(),
    };
    assert!(
        used(&"u".repeat(LONG)) == Err(pending),
        "not pending at the use"
    );
    let after = peak();
    assert!(after < 500, "records: {after} MiB");
}
