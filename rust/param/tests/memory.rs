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

/// The canonical text of a source definition, its pins resolved from `docs`.
fn canonical(id: &str, members: &str, ops: &str, docs: &[String]) -> String {
    let text = format!(
        r#"{{"form": "source", "kind": "definition", "id": "example.org/{id}", "version": "1.0.0", "language": "ifcx-param/1.0", "class": "IfcBuildingElementProxy", {members} "representations": [{{"identifier": "Body", "ops": [{ops}]}}]}}"#
    );
    let loaded = Document::load_with(&text, &resolver(docs));
    loaded.unwrap().canonical().to_string()
}

fn resolver(docs: &[String]) -> impl Fn(&str, &str) -> Option<String> + '_ {
    |_, d| docs.iter().find(|t| digest(t.as_bytes()) == d).cloned()
}

fn pinned(id: &str, text: &str) -> String {
    let digest = digest(text.as_bytes());
    format!(r#"{{"definition": "example.org/{id}@1.0.0", "digest": "{digest}"}}"#)
}

/// `n` items of a list, each the text `f` gives for its index.
fn list(n: usize, f: impl Fn(usize) -> String) -> String {
    (0..n).map(f).collect::<Vec<_>>().join(", ")
}

/// Asserts that the instance of `root` is pending.
fn assert_pending(what: &str, root: &str, docs: &[String]) {
    let def = Definition::load_with(root, &resolver(docs)).unwrap();
    let none: BTreeMap<String, Value> = BTreeMap::new();
    let result = def.evaluate_with(&none, &["Body".into()], &resolver(docs));
    assert!(
        matches!(result, Err(Failure::Pending { .. })),
        "{what}: not pending"
    );
    let after = peak();
    assert!(after < 500, "{what}: {after} MiB");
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

    let member = "k".repeat(LONG);
    // The load errors of a use that names no definition, under the long case.
    let zero = "0".repeat(64);
    let missing = list(MANY, |i| {
        format!(
            r#"{{"op": "use", "id": "u{i}", "ref": {{"definition": "example.org/x@1.0.0", "digest": "sha256-{zero}"}}}}"#
        )
    });
    let missing = definition(
        "m",
        &format!(
            r#""enums": {{"E": [{{"id": "{member}"}}]}}, "inputs": {{"e": {{"type": {{"enum": "E"}}, "default": {{"enum": "E", "member": "{member}"}}}}}},"#
        ),
        &format!(
            r#"{{"op": "switch", "id": "s", "on": {{"op": "ref", "args": ["e"]}}, "cases": {{"{member}": [{missing}]}}}}"#
        ),
    );
    assert_eq!(Definition::load(&missing).unwrap_err().len(), MANY);
    let after = peak();
    assert!(after < 150, "use errors: {after} MiB");

    // Op paths: a `switch` case over many ops. Its records pass the watchdog's text.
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

    // A long name in what each generated instance holds: a port of a shared child.
    let block = r#"{"op": "block", "id": "b", "x": "= [0 m, 1 m]", "y": "= [0 m, 1 m]", "z": "= [0 m, 1 m]"}"#;
    let port = format!(
        r#""interface": {{"ports": {{"p": {{"frame": {{"origin": "= [0 m, 0 m, 0 m]"}}, "domain": "{name}", "flow": "X", "size": "= 1 m"}}}}}},"#
    );
    let child = canonical("c", &port, block, &[]);
    let uses = |pin: &str, shared: &str| {
        list(MANY, |i| {
            format!(r#"{{"op": "use", "id": "u{i}", {shared} "ref": {pin}}}"#)
        })
    };
    let ops = uses(&pinned("c", &child), r#""shared": true,"#);
    let docs = [child];
    assert_pending("ports", &canonical("r", "", &ops, &docs), &docs);

    // A table's name, under each use of its definition.
    let package = canonical_string(&parse(r#"{"form": "canonical", "kind": "package", "id": "example.org/w", "version": "1.0.0", "language": "ifcx-param/1.0", "for": "example.org/c", "licence": "CC0-1.0", "outputGrant": "ifcx-param-output-1.0", "keys": ["w"], "columns": {"w": {"role": "lookup", "type": "integer"}}, "rows": {"a": {"w": 1}}}"#).unwrap()).unwrap();
    let tables = format!(
        r#""tables": {{"{name}": {{"package": "example.org/w@1.0.0", "digest": "{}"}}}}, "derived": {{"v": {{"type": "integer", "expr": "= lookup({name}, [1], \"w\", \"exact\")"}}}},"#,
        digest(package.as_bytes())
    );
    let looked_up = block.replacen("1 m]", "1 m * v]", 1);
    let mut docs = vec![package];
    docs.push(canonical("c", &tables, &looked_up, &docs));
    let ops = uses(&pinned("c", &docs[1]), "");
    assert_pending("tables", &canonical("r", "", &ops, &docs), &docs);

    // Slot paths: the long id of a use above many slots, each handed on to a nested one.
    let slot = r#"{"slot": {"class": "IfcBuildingElementProxy", "requires": {}}}"#;
    let mut docs = vec![canonical(
        "leaf",
        r#""inputs": {"n": {"type": "integer", "default": 1}},"#,
        block,
        &[],
    )];
    let leaf = pinned("leaf", &docs[0]);
    let inner = format!(r#""inputs": {{"inner": {{"type": {slot}, "default": {leaf}}}}},"#);
    let relay = r#"{"op": "use", "id": "k", "slot": "inner"}"#;
    docs.push(canonical("relay", &inner, relay, &docs));
    let relay = pinned("relay", &docs[1]);
    let values = leaf.trim_end_matches('}');
    let inputs = list(MANY / 2, |i| {
        format!(r#""s{i}": {{"type": {slot}, "default": {values}, "values": {{"n": {i}}}}}}}"#)
    });
    let ops = list(MANY / 2, |i| {
        format!(r#"{{"op": "use", "id": "u{i}", "ref": {relay}, "values": {{"inner": "= s{i}"}}}}"#)
    });
    let inputs = format!(r#""inputs": {{{inputs}}},"#);
    docs.push(canonical("m", &inputs, &ops, &docs));
    let long = format!(
        r#"{{"op": "use", "id": "{name}", "ref": {}}}"#,
        pinned("m", &docs[2])
    );
    assert_pending("slot paths", &canonical("r", "", &long, &docs), &docs);
}
