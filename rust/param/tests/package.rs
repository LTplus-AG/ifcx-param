// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Data packages (`spec/evaluation.md`, Data packages): what a pin resolves to, the watchdog, the
//! index of a catalog's rows, and inline tables that mix column roles. `spec/vectors/load.json` and
//! `limits.json` hold the load errors of a package.

use std::cell::Cell;
use std::collections::BTreeMap;

use ifcx_param::definition::{Catalog, Definition, LoadError, LoadErrors, Package, Resolve};
use ifcx_param::document::Document;
use ifcx_param::hash::digest;
use ifcx_param::jcs::{canonical_string, parse, Value};

const INPUTS: &str = r#"
    "count": {"type": "integer", "optional": true},
    "finish": {"type": {"enum": "Finish"}, "default": {"enum": "Finish", "member": "oak"}},
    "mat": {"type": "material", "default": {"uri": "https://example.org/oak"}},
    "offset": {"type": "length", "default": {"q": "0", "u": "mm"}},
    "width": {"type": "length", "default": {"q": "600", "u": "mm"}}"#;

fn source(tables: &str, derived: &str) -> String {
    format!(
        r#"{{"form": "source", "kind": "definition", "id": "example.org/shelf", "version": "1.0.0",
        "language": "ifcx-param/1.0", "class": "IfcFurniture", "enums": {{"Finish": ["oak", "ash"]}},
        "inputs": {{{INPUTS}}}, "tables": {tables}, "derived": {derived},
        "representations": [{{"identifier": "Body", "ops": [{{"op": "block", "material": "= mat",
            "x": "= [0 m, 1 m]", "y": "= [0 m, 1 m]", "z": "= [0 m, 1 m]"}}]}}]}}"#
    )
}

/// The definition the packages here are for, whose catalog table names `example.org/shelves`.
fn shelf() -> Definition {
    let text = source(r#"{"products": {"catalog": "example.org/shelves"}}"#, "{}");
    let doc = Document::load(&text).expect("loads");
    Definition::load(doc.canonical()).expect("loads")
}

/// A package `example.org/shelves/a@1.0.0` in canonical bytes.
fn package(columns: &str, rows: &str) -> String {
    let text = format!(
        r#"{{"form": "canonical", "kind": "package", "id": "example.org/shelves/a", "version": "1.0.0",
        "language": "ifcx-param/1.0", "for": "example.org/shelf", "licence": "CC0-1.0",
        "outputGrant": "ifcx-param-output-1.0", "columns": {columns}, "rows": {rows}}}"#
    );
    canonical_string(&parse(&text).expect("JSON")).expect("finite")
}

const COLUMNS: &str = r#"{"article": {"role": "article"}, "count": {"role": "input"},
    "finish": {"role": "input"}, "mat": {"role": "input"}, "offset": {"role": "input"},
    "width": {"role": "input"}}"#;

const ROWS: &str = r#"{
    "ash": {"finish": {"enum": "Finish", "member": "ash"}, "count": 2, "width": {"q": "0.6", "u": "m"}},
    "default": {"mat": {"uri": "https://example.org/ash"}},
    "same": {"finish": null, "offset": {"q": "-0", "u": "mm"}, "width": {"q": "600", "u": "mm"}},
    "wide": {"article": "W-800", "width": {"q": "800", "u": "mm"}}}"#;

/// `code path` of each error.
fn found(errors: &LoadErrors) -> Vec<String> {
    let entry = |e: &LoadError| format!("{} {}", e.registry_code(), e.path());
    errors.iter().map(entry).collect()
}

fn values(text: &str) -> BTreeMap<String, Value> {
    match parse(text) {
        Ok(Value::Object(m)) => m,
        other => panic!("an object, not {other:?}"),
    }
}

fn rows(catalog: &Catalog, given: &str) -> Vec<String> {
    let rows = catalog.rows(&values(given));
    rows.map(str::to_string).collect()
}

#[test]
fn a_package_loads_by_itself_from_canonical_bytes() {
    let text = package(COLUMNS, ROWS);
    let loaded = Package::load(&text).expect("loads");
    assert_eq!(loaded.pin(), "example.org/shelves/a@1.0.0");
    assert_eq!(loaded.digest(), digest(text.as_bytes()));
    let spaced = text.replacen(':', ": ", 1);
    assert_eq!(found(&Package::load(&spaced).unwrap_err()), ["load "]);
    let definition = Document::load(&source("{}", "{}")).expect("loads");
    let errors = Package::load(definition.canonical()).unwrap_err();
    assert_eq!(found(&errors), ["load /kind"]);
    for text in ["", "[]", "1", "{}", r#"{"kind":"package"}"#] {
        assert!(Package::load(text).is_err(), "{text}");
    }
}

#[test]
fn a_catalog_finds_the_rows_of_a_set_of_values() {
    let loaded = Package::load(&package(COLUMNS, ROWS)).expect("loads");
    let catalog = loaded.check(&shelf()).expect("a catalog package");
    assert_eq!(catalog.pin(), loaded.pin());
    assert_eq!(catalog.digest(), loaded.digest());
    // A null or missing cell is the input's default, and `count` without one is unset. The
    // material is not compared, and -0 is 0.
    let defaults = r#"{"finish": "oak", "mat": {"ref": "m"}, "offset": 0, "width": 0.6}"#;
    assert_eq!(rows(&catalog, defaults), ["default", "same"]);
    let zero = defaults.replace(r#""offset": 0"#, r#""offset": -0.0"#);
    assert_eq!(rows(&catalog, &zero), ["default", "same"]);
    let ash = r#"{"count": 2, "finish": "ash", "offset": 0, "width": 0.6}"#;
    assert_eq!(rows(&catalog, ash), ["ash"]);
    let wide = r#"{"finish": "oak", "offset": 0, "width": 0.8}"#;
    assert_eq!(rows(&catalog, wide), ["wide"]);
    // Each value stands in some row, and no row holds them together; then a value of no cell.
    let mixed = r#"{"count": 2, "finish": "oak", "offset": 0, "width": 0.6}"#;
    assert!(rows(&catalog, mixed).is_empty());
    assert!(rows(&catalog, r#"{"finish": "oak", "offset": 0, "width": 0.7}"#).is_empty());
    assert!(rows(&catalog, r#"{"finish": "oak", "offset": 0, "width": null}"#).is_empty());
    assert!(rows(&catalog, "{}").is_empty());
}

/// Each row id outside the id grammar is an error at its row, where the schema alone reports the
/// first.
#[test]
fn a_row_id_follows_the_id_grammar() {
    let bad = r#"{"4005176123456": {}, "B-600": {"width": 1}, "B600": {}, "true": {}}"#;
    let errors = Package::load(&package(COLUMNS, bad)).unwrap_err();
    let expected = [
        "load /rows/4005176123456",
        "load /rows/B-600",
        "load /rows/true",
    ];
    assert_eq!(found(&errors), expected);
}

/// As many rows as `limitTable` allows, all empty: each stands for the defaults.
#[test]
fn a_catalog_of_empty_rows_is_indexed() {
    let empty: Vec<String> = (0..10_000).map(|i| format!(r#""r{i}": {{}}"#)).collect();
    let text = package(COLUMNS, &format!("{{{}}}", empty.join(", ")));
    let catalog = Package::load(&text).expect("loads").check(&shelf());
    let catalog = catalog.expect("a catalog package");
    let defaults = r#"{"finish": "oak", "offset": 0, "width": 0.6}"#;
    assert_eq!(rows(&catalog, defaults).len(), 10_000);
}

#[test]
fn a_type_nodes_pin_resolves_to_its_package() {
    let shelf = shelf();
    let text = package(COLUMNS, ROWS);
    let pin = "example.org/shelves/a@1.0.0";
    let own = digest(text.as_bytes());
    let held = |_: &str, _: &str| Some(text.clone());
    assert!(shelf.catalog(pin, &own, &held).is_ok());
    let errors = |pin: &str, digest: &str, host: &dyn Resolve| {
        found(&shelf.catalog(pin, digest, host).expect_err("fails"))
    };
    assert_eq!(errors(pin, &own, &|_: &str, _: &str| None), ["unresolved "]);
    let other = digest(b"other");
    assert_eq!(errors(pin, &other, &held), ["pinMismatch "]);
    let later = "example.org/shelves/a@1.1.0";
    assert_eq!(errors(later, &own, &held), ["pinMismatch "]);
    // Its own errors, then those against the definition, at their paths in the package.
    let twice = r#"{"a": {"role": "gtin"}, "b": {"role": "gtin"}, "none": {"role": "input"}}"#;
    let twice = package(twice, "{}");
    let held = |_: &str, _: &str| Some(twice.clone());
    let own = digest(twice.as_bytes());
    assert_eq!(errors(pin, &own, &held), ["load /columns/b/role"]);
    let unknown = package(r#"{"none": {"role": "input"}}"#, "{}");
    let held = |_: &str, _: &str| Some(unknown.clone());
    let own = digest(unknown.as_bytes());
    assert_eq!(errors(pin, &own, &held), ["load /columns/none"]);
}

/// A host that runs out after some asks.
struct Limited {
    text: String,
    left: Cell<usize>,
}

impl Resolve for Limited {
    fn resolve(&self, _: &str, _: &str) -> Option<String> {
        Some(self.text.clone())
    }

    fn exhausted(&self) -> bool {
        let left = self.left.get();
        self.left.set(left.saturating_sub(1));
        left == 0
    }
}

/// Wherever the watchdog stops the load, before the package or at a row of either step, the
/// catalog is pending and nothing else is reported.
#[test]
fn a_watchdog_leaves_a_catalog_pending() {
    let shelf = shelf();
    let text = package(COLUMNS, ROWS);
    let own = digest(text.as_bytes());
    let mut asks = 0;
    loop {
        let host = Limited {
            text: text.clone(),
            left: Cell::new(asks),
        };
        match shelf.catalog("example.org/shelves/a@1.0.0", &own, &host) {
            Ok(_) => break,
            Err(errors) => {
                assert!(
                    matches!(&errors[..], [LoadError::Pending { .. }]),
                    "after {asks}: {errors:?}"
                );
            }
        }
        asks += 1;
    }
    // Once before the package, and at each of its four rows in both steps.
    assert_eq!(asks, 9);
}

/// `lookup` reads the `lookup` columns of an inline table that also holds rows a writer expands;
/// a table with none has nothing to read.
#[test]
fn mixed_inline_tables_load() {
    let table = r#"{"t": {"mustMatchRow": true, "keys": ["k"], "columns": {"k": {"role": "lookup", "type": "string"},
        "v": {"role": "lookup", "type": "integer"}, "width": {"role": "input"}, "mat": {"role": "input"},
        "article": {"role": "article"}, "text": {"role": "text"}},
        "rows": {"a": {"k": "a", "v": 7, "width": {"q": "600", "u": "mm"}, "mat": {"uri": "https://example.org/ash"},
            "article": "A", "text": {"en": "Shelf"}}}}}"#;
    let read = |column: &str| {
        format!(
            r#"{{"n": {{"type": "integer", "expr": "= lookup(t, [\"a\"], \"{column}\", \"exact\")"}}}}"#
        )
    };
    let doc = Document::load(&source(table, &read("v"))).expect("loads");
    let flex = doc.flex(&BTreeMap::new(), &[]);
    assert_eq!(flex.derived().get("n"), Some(&Value::Number(7.0)));
    let codes = |tables: &str, derived: &str| {
        let errors = Document::load(&source(tables, derived)).err();
        let errors = errors.expect("fails");
        let entry = |e: &ifcx_param::document::Diagnostic| (e.kind, e.path.clone());
        errors.iter().map(entry).collect::<Vec<_>>()
    };
    let at_expression = [(Some("load"), Some("#/derived/n/expr".to_string()))];
    assert_eq!(codes(table, &read("width")), at_expression);
    let inputs_only = r#"{"t": {"columns": {"width": {"role": "input"}}, "rows": {}}}"#;
    assert_eq!(codes(inputs_only, &read("width")), at_expression);
}
