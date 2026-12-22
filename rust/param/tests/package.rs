// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Data packages (`spec/evaluation.md`, Data packages): what a pin resolves to, the watchdog, the
//! index of a catalog's rows, how often a type node's package is read, lookup packages that many tables pin, and inline tables that mix
//! column roles. `spec/vectors/load.json` and
//! `limits.json` hold the load errors of a package.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

use ifcx_param::carrier::{Composition, Node, NodeFailure};
use ifcx_param::definition::{
    Catalog, Catalogs, Definition, Failure, LoadError, LoadErrors, Package, Resolve,
};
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
    "ash": {"finish": {"enum": "Finish", "member": "ash"}, "count": 2, "mat": {"uri": "https://example.org/oak"},
        "offset": {"q": "0", "u": "mm"}, "width": {"q": "0.6", "u": "m"}},
    "default": {"finish": {"enum": "Finish", "member": "oak"}, "mat": {"uri": "https://example.org/ash"},
        "offset": {"q": "0", "u": "mm"}, "width": {"q": "600", "u": "mm"}},
    "same": {"count": null, "finish": {"enum": "Finish", "member": "oak"}, "mat": {"uri": "https://example.org/oak"},
        "offset": {"q": "-0", "u": "mm"}, "width": {"q": "600", "u": "mm"}},
    "wide": {"article": "W-800", "finish": {"enum": "Finish", "member": "oak"}, "mat": {"uri": "https://example.org/oak"},
        "offset": {"q": "0", "u": "mm"}, "width": {"q": "800", "u": "mm"}}}"#;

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
    // `count` has no default, so a null or missing cell of it is unset. The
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

/// An input with a default needs a cell in every row (Annex C item 168): `null` and a cell left out
/// are one error, whose message names the row, the column and what to do.
#[test]
fn an_empty_cell_of_an_input_with_a_default_does_not_check() {
    let whole = r#""finish": {"enum": "Finish", "member": "oak"}, "width": {"q": "1", "u": "m"}"#;
    let rows = format!(
        r#"{{"a": {{{whole}, "mat": null}}, "b": {{{whole}, "mat": {{"uri": "https://example.org/oak"}},
        "count": null, "offset": {{"q": "0", "u": "mm"}}}}}}"#
    );
    let loaded = Package::load(&package(COLUMNS, &rows)).expect("loads by itself");
    let errors = loaded.check(&shelf()).expect_err("fails");
    assert_eq!(found(&errors), ["load /rows/a/mat", "load /rows/a/offset"]);
    let message = errors[1].to_string();
    for part in [r#""a""#, r#""offset""#, "write the value"] {
        assert!(message.contains(part), "{message}");
    }
}

/// As many rows as `limitTable` allows, all empty.
#[test]
fn a_catalog_of_empty_rows_is_indexed() {
    let empty: Vec<String> = (0..10_000).map(|i| format!(r#""r{i}": {{}}"#)).collect();
    let columns = r#"{"count": {"role": "input"}}"#;
    let text = package(columns, &format!("{{{}}}", empty.join(", ")));
    let catalog = Package::load(&text).expect("loads").check(&shelf());
    let catalog = catalog.expect("a catalog package");
    assert_eq!(rows(&catalog, "{}").len(), 10_000);
    assert!(rows(&catalog, r#"{"count": 1}"#).is_empty());
}

/// A definition of `reference/` loads as in the example tools: its flex cases pass and its package fits.
fn takes_its_package(definition: &str, package: &str) {
    fn nowhere(_: &str, _: &str) -> Option<String> {
        None
    }
    let doc = Document::load(definition).expect("loads");
    assert!(doc.case_count() > 0);
    for i in 0..doc.case_count() {
        let result = doc.run_case(i, &nowhere, usize::MAX).expect("a case");
        let Value::Object(members) = &result else {
            panic!("{result:?}")
        };
        let pass = members.get("pass");
        assert_eq!(pass, Some(&Value::Bool(true)), "case {i}: {result:?}");
    }
    let package = Package::load(package).expect("loads");
    package.check(doc.definition()).expect("fits");
}

#[test]
fn the_reference_charging_device_takes_its_package() {
    takes_its_package(
        include_str!("../../../reference/charging-device.json"),
        include_str!("../../../reference/charging-device-catalog.json"),
    );
}

#[test]
fn the_reference_expansion_vessel_takes_its_package() {
    takes_its_package(
        include_str!("../../../reference/expansion-vessel.json"),
        include_str!("../../../reference/expansion-vessel-catalog.json"),
    );
}

#[test]
fn the_reference_duct_valve_takes_its_package() {
    takes_its_package(
        include_str!("../../../reference/duct-valve.json"),
        include_str!("../../../reference/duct-valve-catalog.json"),
    );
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

/// A host that runs out after some asks: for good, or `once`, with room again at the next ask.
struct Limited {
    text: String,
    left: Cell<usize>,
    once: bool,
}

impl Resolve for Limited {
    fn resolve(&self, _: &str, _: &str) -> Option<String> {
        Some(self.text.clone())
    }

    fn exhausted(&self) -> bool {
        let left = self.left.get();
        let next = match (left, self.once) {
            (0, true) => usize::MAX,
            _ => left.saturating_sub(1),
        };
        self.left.set(next);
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
    for once in [false, true] {
        let mut asks = 0;
        loop {
            let host = Limited {
                text: text.clone(),
                left: Cell::new(asks),
                once,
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
}

/// An occurrence `occ` of a type node that names the row `default` of the package it pins.
fn placed(digest: &str) -> BTreeMap<String, Node> {
    let zeros = "0".repeat(64);
    let node = |attributes: &str, inherits: &[(&str, &str)]| Node {
        attributes: values(attributes),
        inherits: (inherits.iter())
            .map(|(edge, to)| (edge.to_string(), to.to_string()))
            .collect(),
    };
    let attributes = format!(
        r#"{{"ifcxparam::ref": {{"definition": "example.org/shelf@1.0.0", "digest": "sha256-{zeros}"}},
        "ifcxparam::catalog": {{"package": "example.org/shelves/a@1.0.0", "digest": "{digest}"}},
        "ifcxparam::row": "default", "bsi::ifc::prop::TypeName": "default",
        "ifcxparam::value::org.example::shelf::mat": {{"ref": "oak"}}}}"#
    );
    BTreeMap::from([
        ("type".to_string(), node(&attributes, &[])),
        ("occ".to_string(), node("{}", &[("furnitureType", "type")])),
    ])
}

/// The occurrences of a run share one reading of a package, whether it loads or not. A pending one
/// is read again.
#[test]
fn a_run_reads_a_pinned_package_once() {
    let shelf = shelf();
    let text = package(COLUMNS, ROWS);
    let asked = Cell::new(0);
    let host = |_: &str, _: &str| {
        asked.set(asked.get() + 1);
        Some(text.clone())
    };
    let own = digest(text.as_bytes());
    let nodes = placed(&own);
    let occ = Composition::new(&nodes, "occ").expect("composes");
    let catalogs = Catalogs::default();
    let spent = Limited {
        text: text.clone(),
        left: Cell::new(0),
        once: false,
    };
    let pending = shelf.evaluate_node_in(&occ, &[], &spent, &catalogs);
    assert!(matches!(
        pending,
        Err(NodeFailure::Evaluation(Failure::Pending { .. }))
    ));
    for _ in 0..3 {
        let evaluation = shelf.evaluate_node_in(&occ, &[], &host, &catalogs);
        evaluation.expect("evaluates");
    }
    assert_eq!(asked.get(), 1);
    let nodes = placed(&digest(b"other"));
    let other = Composition::new(&nodes, "occ").expect("composes");
    for _ in 0..3 {
        match shelf.evaluate_node_in(&other, &[], &host, &catalogs) {
            Err(NodeFailure::Catalog(e)) => {
                assert_eq!(
                    (e.node.as_str(), found(&e.errors)),
                    ("type", vec!["pinMismatch ".to_string()])
                );
            }
            result => panic!("{:?}", result.map(|_| ())),
        }
    }
    assert_eq!(asked.get(), 2);
    // Without a cache each call reads it.
    for _ in 0..2 {
        shelf
            .evaluate_node_with(&occ, &[], &host)
            .expect("evaluates");
    }
    assert_eq!(asked.get(), 4);
}

/// A value that is no row and that the type node inherits: the diagnostic is on the type node, and
/// names the node that supplies the value.
#[test]
fn a_row_miss_names_the_node_that_supplies_the_value() {
    let shelf = shelf();
    let text = package(COLUMNS, ROWS);
    let mut nodes = placed(&digest(text.as_bytes()));
    let width = "ifcxparam::value::org.example::shelf::width";
    let base = Node {
        attributes: values(&format!(r#"{{"{width}": 0.7}}"#)),
        inherits: BTreeMap::new(),
    };
    nodes.insert("base".into(), base);
    let node = nodes.get_mut("type").expect("placed");
    node.inherits.insert("base".into(), "base".into());
    let occ = Composition::new(&nodes, "occ").expect("composes");
    let host = |_: &str, _: &str| Some(text.clone());
    let Err(NodeFailure::NotEvaluable(errors)) = shelf.evaluate_node_with(&occ, &[], &host) else {
        panic!("not evaluable");
    };
    let expected = format!("rowNoMatch on type ifcxparam::ref, with {width} from base");
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].to_string(), expected);
    assert_eq!(errors[0].path.as_deref(), Some("#/tables/products"));
}

/// Values of another row than the one named (`spec/value-resolution.md`, Tables that check themselves): the
/// error names the first row that has them, as an expanded row's does.
#[test]
fn a_row_mismatch_names_the_row_that_fits() {
    let sizes = r#"{"sizes": {"columns": {"width": {"role": "input"}}, "rows": {
        "a": {"width": {"q": "600", "u": "mm"}}, "c": {"width": {"q": "800", "u": "mm"}},
        "b": {"width": {"q": "80", "u": "cm"}}}}}"#;
    let doc = Document::load(&source(sizes, "{}")).expect("loads");
    let shelf = Definition::load(doc.canonical()).expect("loads");
    let mut nodes = placed(&digest(b"no package"));
    let width = "ifcxparam::value::org.example::shelf::width";
    let node = nodes.get_mut("type").expect("placed");
    node.attributes.remove("ifcxparam::catalog");
    let named = values(&format!(r#"{{"ifcxparam::row": "a", "{width}": 0.8}}"#));
    node.attributes.extend(named);
    let occ = Composition::new(&nodes, "occ").expect("composes");
    let host = |_: &str, _: &str| None;
    let Err(NodeFailure::NotEvaluable(errors)) = shelf.evaluate_node_with(&occ, &[], &host) else {
        panic!("not evaluable");
    };
    let expected = format!("rowMismatch on type {width}: the values are those of row b");
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!(errors[0].to_string(), expected);
    assert_eq!(errors[0].row.as_deref(), Some("b"));

    let given = values(r#"{"width": 0.8}"#);
    let rows = doc.type_nodes(None, &given, &host, &Catalogs::default());
    let errors = rows.expect("no package to load").values("a", &host);
    let errors = errors.expect_err("another row");
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!(errors[0].code, Some("rowMismatch"));
    assert_eq!(errors[0].attribute.as_deref(), Some("width"));
    let message = "the values are those of the row b, and the row a has another value of width";
    assert_eq!(errors[0].message, message);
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

/// Documents by `<id>@<version>` or by digest, and what a load asked of them.
#[derive(Default)]
struct Asked {
    docs: BTreeMap<String, String>,
    resolved: RefCell<Vec<String>>,
    asks: Cell<usize>,
}

impl Resolve for Asked {
    fn resolve(&self, pin: &str, digest: &str) -> Option<String> {
        self.resolved.borrow_mut().push(pin.to_string());
        self.docs.get(pin).or(self.docs.get(digest)).cloned()
    }

    fn exhausted(&self) -> bool {
        self.asks.set(self.asks.get() + 1);
        false
    }
}

const SIZES: &str = "example.org/sizes@1.0.0";

/// The lookup package [`SIZES`] for `example.org/rack`: `k` is its key and `f` a `Finish`.
fn sizes(rows: &str) -> String {
    let text = format!(
        r#"{{"form": "canonical", "kind": "package", "id": "example.org/sizes", "version": "1.0.0",
        "language": "ifcx-param/1.0", "for": "example.org/rack", "licence": "CC0-1.0",
        "outputGrant": "ifcx-param-output-1.0", "keys": ["k"],
        "columns": {{"f": {{"role": "lookup", "type": {{"enum": "Finish"}}}},
            "k": {{"role": "lookup", "type": "integer"}}}}, "rows": {rows}}}"#
    );
    canonical_string(&parse(&text).expect("JSON")).expect("finite")
}

/// `example.org/rack` at `version`, with a table for each `(package, digest)` of `pins` and a use
/// of each version in `uses`.
fn rack(version: &str, enums: &str, pins: &[(String, String)], uses: &[&str]) -> String {
    let table = |(i, (pin, digest)): (usize, &(String, String))| {
        format!(r#""t{i}": {{"package": "{pin}", "digest": "{digest}"}}"#)
    };
    let tables: Vec<String> = pins.iter().enumerate().map(table).collect();
    let block = r#"{"op": "block", "id": "b", "x": "= [0 m, 1 m]", "y": "= [0 m, 1 m]", "z": "= [0 m, 1 m]"}"#;
    let uses = uses.iter().enumerate().map(|(i, version)| {
        let digest = digest(version.as_bytes());
        format!(
            r#"{{"op": "use", "id": "u{i}", "ref": {{"definition": "example.org/rack@{version}", "digest": "{digest}"}}}}"#
        )
    });
    let ops: Vec<String> = std::iter::once(block.to_string()).chain(uses).collect();
    format!(
        r#"{{"form": "source", "kind": "definition", "id": "example.org/rack", "version": "{version}",
        "language": "ifcx-param/1.0", "class": "IfcFurniture", "enums": {enums}, "inputs": {{}},
        "tables": {{{}}}, "representations": [{{"identifier": "Body", "ops": [{}]}}]}}"#,
        tables.join(", "),
        ops.join(", ")
    )
}

const FINISH: &str = r#"{"Finish": ["oak", "ash"]}"#;

/// `n` tables that pin `package` as [`SIZES`].
fn pins(package: &str, n: usize) -> Vec<(String, String)> {
    vec![(SIZES.to_string(), digest(package.as_bytes())); n]
}

/// `code path` of each load error of `text`, and their total.
fn refused(text: &str, host: &dyn Resolve) -> (Vec<String>, usize) {
    let errors = Document::load_with(text, host).expect_err("does not load");
    let entry = |e: &ifcx_param::document::Diagnostic| {
        let (code, path) = (e.code.unwrap_or("-"), e.path.as_deref().unwrap_or("-"));
        format!("{code} {path}")
    };
    (errors.iter().map(entry).collect(), errors.total())
}

/// One load resolves a package once and goes over its rows once: the watchdog is asked at each row.
#[test]
fn a_package_that_many_tables_pin_is_read_once() {
    const ROWS: usize = 2_000;
    let rows: Vec<String> = (0..ROWS)
        .map(|i| format!(r#""r{i}": {{"k": {i}, "f": {{"enum": "Finish", "member": "ash"}}}}"#))
        .collect();
    let package = sizes(&format!("{{{}}}", rows.join(", ")));
    // One name of the package, or one more for each table, whose digest is that of the package.
    let renamed = |n: usize| {
        let mut pins = pins(&package, n);
        for (i, (pin, _)) in pins.iter_mut().enumerate().skip(1) {
            *pin = format!("example.org/other{i}@1.0.0");
        }
        pins
    };
    let load = |pinned: &[(String, String)], uses: &[&str]| {
        let mut host = Asked::default();
        host.docs
            .insert(digest(package.as_bytes()), package.clone());
        for version in uses {
            let text = rack(version, FINISH, &pins(&package, 5), &[]);
            host.docs
                .insert(format!("example.org/rack@{version}"), text);
        }
        let loaded = Document::load_with(&rack("1.0.0", FINISH, pinned, uses), &host);
        let resolved = host.resolved.take();
        let times = resolved.iter().filter(|pin| *pin == SIZES).count();
        (loaded.is_ok(), times, resolved.len(), host.asks.get())
    };
    let (loaded, times, resolved, one) = load(&pins(&package, 1), &[]);
    assert!(loaded && one > ROWS, "{one}");
    assert_eq!((times, resolved), (1, 1));

    let (loaded, times, resolved, asks) = load(&pins(&package, 50), &[]);
    assert!(loaded && asks < one + ROWS, "{asks} after {one}");
    assert_eq!((times, resolved), (1, 1));

    let (loaded, times, resolved, asks) = load(&pins(&package, 5), &["2.0.0", "3.0.0", "4.0.0"]);
    assert!(loaded && asks < one + ROWS, "{asks} after {one}");
    assert_eq!((times, resolved), (1, 4));

    let (loaded, times, resolved, asks) = load(&renamed(50), &[]);
    assert!(!loaded && asks < one + ROWS, "{asks} after {one}");
    assert_eq!((times, resolved), (1, 50));
}

/// Each table that pins a package reports its errors, those that depend on the enums of the
/// definition included.
#[test]
fn the_errors_of_a_package_stand_at_every_table_that_pins_it() {
    let at = |n: usize, errors: &[&str]| -> Vec<String> {
        (0..n)
            .flat_map(|i| {
                errors
                    .iter()
                    .map(move |e| e.replace("#", &format!("#/tables/t{i}")))
            })
            .collect()
    };
    let host = |package: &str| {
        let mut host = Asked::default();
        host.docs.insert(SIZES.to_string(), package.to_string());
        host
    };
    let oak = r#"{"enum": "Finish", "member": "oak"}"#;
    let ash = r#"{"enum": "Finish", "member": "ash"}"#;
    let only_oak = r#"{"Finish": ["oak"]}"#;

    let package = sizes(&format!(
        r#"{{"a": {{"k": 1, "f": {oak}}}, "b": {{"k": 2, "f": {ash}}}, "c": {{"k": 3, "f": "oak"}},
        "d": {{"k": "4"}}}}"#
    ));
    for (enums, errors) in [
        (FINISH, &["load #/rows/c/f", "load #/rows/d/k"][..]),
        (
            only_oak,
            &["load #/rows/b/f", "load #/rows/c/f", "load #/rows/d/k"],
        ),
        ("{}", &["load #/columns/f/type", "load #/rows/d/k"]),
    ] {
        let host = host(&package);
        let found = refused(&rack("1.0.0", enums, &pins(&package, 3), &[]), &host);
        let errors = at(3, errors);
        assert_eq!(found, (errors.clone(), errors.len()), "{enums}");
        assert_eq!(host.resolved.take(), [SIZES], "{enums}");
    }

    // A repeated key is an error of rows that are right otherwise.
    let twice = sizes(&format!(
        r#"{{"a": {{"k": 1, "f": {oak}}}, "b": {{"k": 1, "f": {ash}}}}}"#
    ));
    let loads = |enums: &str| refused(&rack("1.0.0", enums, &pins(&twice, 2), &[]), &host(&twice));
    assert_eq!(loads(FINISH).0, at(2, &["load #/rows/b"]));
    assert_eq!(loads(only_oak).0, at(2, &["load #/rows/b/f"]));

    // The package as a whole.
    let missing = Asked::default();
    let found = refused(&rack("1.0.0", FINISH, &pins(&twice, 3), &[]), &missing);
    assert_eq!(found.0, at(3, &["unresolved #"]));
    assert_eq!(missing.resolved.take(), [SIZES]);

    // Two versions with other enums, one of which the package does not fit.
    let right = sizes(&format!(r#"{{"a": {{"k": 1, "f": {ash}}}}}"#));
    // As `check_package` finds them, before a table pins it.
    for (enums, errors) in [
        (FINISH, &[] as &[&str]),
        (only_oak, &["load #/rows/a/f"]),
        ("{}", &["load #/columns/f/type"]),
    ] {
        let doc = Document::load(&rack("1.0.0", enums, &[], &[])).expect("loads");
        let found: Vec<String> = match doc.check_package(&right, &Asked::default()) {
            Ok(catalog) => {
                assert!(catalog.is_none());
                Vec::new()
            }
            Err(errors) => (errors.iter())
                .map(|d| {
                    let path = d.path.as_deref().unwrap_or_default();
                    format!("{} {path}", d.code.unwrap_or_default())
                })
                .collect(),
        };
        assert_eq!(found, errors, "{enums}");
    }
    let mut both = host(&right);
    let nested = rack("2.0.0", only_oak, &pins(&right, 2), &[]);
    both.docs.insert("example.org/rack@2.0.0".into(), nested);
    let root = rack("1.0.0", FINISH, &pins(&right, 2), &["2.0.0"]);
    let (found, total) = refused(&root, &both);
    assert_eq!(total, 1, "{found:?}");
    assert!(
        found[0].starts_with("load #/representations/0/ops/1"),
        "{found:?}"
    );
    let resolved = both.resolved.take();
    assert_eq!(resolved.iter().filter(|pin| *pin == SIZES).count(), 1);
}

/// The report of many tables holds the first 1,000 errors in path order and counts them all.
#[test]
fn the_errors_of_many_tables_are_all_counted() {
    let rows: Vec<String> = (0..700)
        .map(|i| format!(r#""r{i:03}": {{"k": "x"}}"#))
        .collect();
    let package = sizes(&format!("{{{}}}", rows.join(", ")));
    let mut host = Asked::default();
    host.docs.insert(SIZES.to_string(), package.clone());
    let (found, total) = refused(&rack("1.0.0", FINISH, &pins(&package, 3), &[]), &host);
    assert_eq!((found.len(), total), (1_000, 2_100));
    assert_eq!(found[699], "load #/tables/t0/rows/r699/k");
    assert_eq!(found[700], "load #/tables/t1/rows/r000/k");
    assert_eq!(found[999], "load #/tables/t1/rows/r299/k");
}

/// Wherever the watchdog stops the load of tables that pin one package, the document is pending.
#[test]
fn a_watchdog_leaves_pinned_tables_pending() {
    let package = sizes(r#"{"a": {"k": 1}, "b": {"k": 2}}"#);
    let root = rack("1.0.0", FINISH, &pins(&package, 3), &[]);
    for once in [false, true] {
        let mut asks = 0;
        loop {
            let host = Limited {
                text: package.clone(),
                left: Cell::new(asks),
                once,
            };
            match Document::load_with(&root, &host) {
                Ok(_) => break,
                Err(errors) => assert!(
                    errors.len() == 1 && errors[0].pending,
                    "after {asks}: {errors:?}"
                ),
            }
            asks += 1;
        }
        assert!(asks > 5, "{asks}");
    }
}
