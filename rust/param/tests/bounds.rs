// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What bounds the memory of a load and an evaluation: names (`limitName`, `spec/limits.md`,
//! Names), the load report (`spec/evaluation.md`, Load report) and the host's watchdog
//! (`Resolve::exhausted`). `spec/vectors/limits.json` and `load.json` hold the boundary cases.

use std::cell::Cell;
use std::collections::BTreeMap;

use ifcx_param::definition::{Context, Resolve};
use ifcx_param::document::Document;
use ifcx_param::hash::digest;
use ifcx_param::jcs::{canonical_string, parse, Value};

const BLOCK: &str =
    r#"{"op": "block", "id": "b", "x": "= [0 m, 1 m]", "y": "= [0 m, 1 m]", "z": "= [0 m, 1 m]"}"#;
const SLOT: &str = r#"{"slot": {"class": "IfcBuildingElementProxy", "requires": {}}}"#;

/// The source definition `example.org/<id>` with `members` and the Body ops `ops`.
fn source(id: &str, members: &str, ops: &str) -> String {
    format!(
        r#"{{"form": "source", "kind": "definition", "id": "example.org/{id}", "version": "1.0.0", "language": "ifcx-param/1.0", "class": "IfcBuildingElementProxy", {members} "representations": [{{"identifier": "Body", "ops": [{ops}]}}]}}"#
    )
}

/// The documents uses name, by digest, and how often a load or an evaluation may ask
/// [`Resolve::exhausted`] before it is true.
struct Host {
    docs: Vec<String>,
    asks: Cell<usize>,
}

impl Host {
    fn of(docs: &[String]) -> Self {
        let docs = docs.to_vec();
        let asks = Cell::new(usize::MAX);
        Self { docs, asks }
    }
}

impl Resolve for Host {
    fn resolve(&self, _: &str, pin: &str) -> Option<String> {
        self.docs
            .iter()
            .find(|d| digest(d.as_bytes()) == pin)
            .cloned()
    }

    fn exhausted(&self) -> bool {
        let left = self.asks.get();
        self.asks.set(left.saturating_sub(1));
        left == 0
    }
}

fn canonical(text: &str, docs: &[String]) -> String {
    let loaded = Document::load_with(text, &Host::of(docs)).expect("loads");
    loaded.canonical().to_string()
}

fn pin(id: &str, text: &str) -> String {
    let digest = digest(text.as_bytes());
    format!(r#"{{"definition": "example.org/{id}@1.0.0", "digest": "{digest}"}}"#)
}

/// `n` items of a list, each the text `f` gives for its index.
fn list(n: usize, f: impl Fn(usize) -> String) -> String {
    (0..n).map(f).collect::<Vec<_>>().join(", ")
}

/// Each load error of `text` as its code and path.
fn errors(text: &str, docs: &[String]) -> Vec<String> {
    let errors = Document::load_with(text, &Host::of(docs)).expect_err("does not load");
    errors
        .iter()
        .map(|e| {
            format!(
                "{} {}",
                e.code.unwrap_or("none"),
                e.path.as_deref().unwrap()
            )
        })
        .collect()
}

/// The shapes that copied one long name into every path, site or message of a document: each is
/// one load error now, at the name.
#[test]
fn a_document_with_a_long_name_is_one_load_error() {
    let name = "n".repeat(100_000);
    let cut = |path: String| format!("limitName {}…({})", &path[..4_096], path.len());
    let only = |text: &str, path: String| assert_eq!(errors(text, &[]), [cut(path)]);

    let unknown = list(4_000, |i| format!(r#""u{i}": 1"#));
    let property = format!(r#""properties": {{"{name}": {{"expr": "= 1", {unknown}}}}},"#);
    only(
        &source("property", &property, BLOCK),
        format!("#/properties/{name}"),
    );

    let many = list(4_000, |_| BLOCK.replace(r#""id": "b", "#, ""));
    let on = r#"{"op": "switch", "id": "s", "on": "= e", "cases""#;
    only(
        &source("case", "", &format!(r#"{on}: {{"{name}": [{many}]}}}}"#)),
        format!("#/representations/0/ops/0/cases/{name}"),
    );

    let table =
        format!(r#""tables": {{"{name}": {{"keys": [], "columns": {{}}, "rows": {{}}}}}},"#);
    only(&source("table", &table, BLOCK), format!("#/tables/{name}"));

    // A slot's id stood in each validation error, origin and slot path.
    let slot = format!(r#""inputs": {{"{name}": {{"type": {SLOT}}}}},"#);
    only(&source("slot", &slot, BLOCK), format!("#/inputs/{name}"));

    // An enum's name and member stood in each derived value and expression type that reads it.
    let derived = list(4_000, |i| {
        format!(r#""d{i}": {{"type": {{"enum": "{name}"}}, "expr": "= {name}.a"}}"#)
    });
    let text = format!(r#""enums": {{"{name}": ["a"]}}, "derived": {{{derived}}},"#);
    only(&source("enum", &text, BLOCK), format!("#/enums/{name}"));
    let text = format!(r#""enums": {{"E": ["{name}"]}},"#);
    assert_eq!(
        errors(&source("member", &text, BLOCK), &[]),
        ["limitName #/enums/E/0/id"]
    );

    // The id of a use stood in the path of each record below it.
    let child = canonical(&source("c", "", &many), &[]);
    let used = format!(
        r#"{{"op": "use", "id": "{name}", "ref": {}}}"#,
        pin("c", &child)
    );
    assert_eq!(
        errors(&source("use", "", &used), &[child]),
        ["limitName #/representations/0/ops/0/id"]
    );
}

#[test]
fn a_long_name_in_a_package_is_reported_at_its_table() {
    let package = |row: &str| {
        let text = format!(
            r#"{{"form": "canonical", "kind": "package", "id": "example.org/w", "version": "1.0.0", "language": "ifcx-param/1.0", "for": "example.org/t", "licence": "CC0-1.0", "outputGrant": "ifcx-param-output-1.0", "keys": ["w"], "columns": {{"w": {{"role": "lookup", "type": "integer"}}}}, "rows": {{"{row}": {{"w": 1}}}}}}"#
        );
        canonical_string(&parse(&text).unwrap()).unwrap()
    };
    let root = |package: &str| {
        let digest = digest(package.as_bytes());
        let table = format!(
            r#""tables": {{"t": {{"package": "example.org/w@1.0.0", "digest": "{digest}"}}}},"#
        );
        source("t", &table, BLOCK)
    };
    let fits = package(&"r".repeat(256));
    assert!(Document::load_with(&root(&fits), &Host::of(std::slice::from_ref(&fits))).is_ok());
    let long = package(&"r".repeat(257));
    let found = errors(&root(&long), std::slice::from_ref(&long));
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].starts_with("limitName #/tables/t"), "{found:?}");
}

/// A key from outside a document is no name of it: it names no input, however long it is.
#[test]
fn a_long_value_key_is_undeclared() {
    let doc = Document::load(&source("v", "", BLOCK)).unwrap();
    let key = "k".repeat(257);
    let values = BTreeMap::from([(key.clone(), Value::Number(1.0))]);
    let found = doc.flex(&values, &["Body".into()]).diagnostics();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].code, Some("undeclaredKey"));
}

fn member<'a>(v: &'a Value, path: &[&str]) -> Option<&'a Value> {
    path.iter().try_fold(v, |v, k| match v {
        Value::Object(m) => m.get(*k),
        _ => None,
    })
}

#[test]
fn a_cut_report_gives_the_total() {
    let derived = list(2_500, |i| {
        format!(r#""d{i}": {{"type": "length", "expr": "= nope"}}"#)
    });
    let text = source("many", &format!(r#""derived": {{{derived}}},"#), BLOCK);
    let found = Document::load(&text).unwrap_err();
    assert_eq!((found.len(), found.total()), (1_000, 2_500));
    let total = Some(&Value::Number(2_500.0));
    for max in [usize::MAX, 10_000] {
        let report = found.report_within(max);
        assert_eq!(member(&report, &["truncated", "/diagnostics"]), total);
    }
}

/// Wherever the host stops a load or an evaluation, the outcome is pending and nothing else.
#[test]
fn a_watchdog_leaves_the_document_or_the_instance_pending() {
    let child = canonical(
        &source(
            "c",
            r#""inputs": {"n": {"type": "integer", "default": 1}},"#,
            BLOCK,
        ),
        &[],
    );
    let child_pin = pin("c", &child);
    let members = format!(
        r#""inputs": {{"s": {{"type": {SLOT}, "default": {child_pin}}}}}, "derived": {{"a": {{"type": "integer", "expr": "= 1"}}}}, "tables": {{"t": {{"keys": ["k"], "columns": {{"k": {{"role": "lookup", "type": "integer"}}}}, "rows": {{"r": {{"k": 1}}}}}}}},"#
    );
    let ops = format!(
        r#"{BLOCK}, {{"op": "use", "id": "u", "ref": {child_pin}}}, {{"op": "use", "id": "v", "slot": "s"}}"#
    );
    let text = source("w", &members, &ops);
    let host = Host::of(&[child]);
    let mut loads = 0;
    let doc = loop {
        host.asks.set(loads);
        match Document::load_with(&text, &host) {
            Ok(doc) => break doc,
            Err(e) => {
                assert_eq!((e.len(), e.total()), (1, 0), "after {loads}: {e:?}");
                assert!(e[0].pending && e[0].kind.is_none() && e[0].code.is_none());
                let report = e.report_within(usize::MAX);
                assert!(member(&report, &["pending"]).is_some());
                assert_eq!(
                    member(&report, &["diagnostics"]),
                    Some(&Value::Array(vec![]))
                );
            }
        }
        loads += 1;
    };
    assert!(loads > 10, "{loads}");
    let mut evaluations = 0;
    loop {
        host.asks.set(evaluations);
        let flex = doc.flex_in(
            &BTreeMap::new(),
            &["Body".into()],
            &Context::default(),
            &host,
        );
        let found = flex.diagnostics();
        if found.is_empty() {
            break;
        }
        assert!(
            found.len() == 1 && found[0].pending,
            "after {evaluations}: {found:?}"
        );
        evaluations += 1;
    }
    assert!(evaluations > 5, "{evaluations}");
}
