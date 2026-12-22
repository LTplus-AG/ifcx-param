// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A row written as a type node (`docs/spec-sketch.md`, Expanding a type node): the type nodes of an
//! example file, every row of a package at once, how often the package and the candidate of a slot are read, and the watchdog.
//! What each cell gives and each error is in the `row` cases of `spec/vectors/resolution.json`.

use std::cell::Cell;
use std::collections::BTreeMap;

use ifcx_param::definition::{Catalogs, Resolve, TypeNode};
use ifcx_param::document::{Diagnostic, Document};
use ifcx_param::hash::digest;
use ifcx_param::jcs::{canonical_string, parse, Value};

const BASIN: &str = include_str!("../../../docs/examples/wall-basin.json");
const BASIN_PACKAGE: &str = include_str!("../../../docs/examples/wall-basin-catalog.json");
const CATALOG_PRODUCTS: &str = include_str!("../../../docs/examples/catalog-products.ifcx");

fn object(v: &Value) -> BTreeMap<String, Value> {
    match v {
        Value::Object(m) => m.clone(),
        other => panic!("an object, not {other:?}"),
    }
}

fn string(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(s)) => s.clone(),
        other => panic!("a string, not {other:?}"),
    }
}

/// The type nodes of the example file that name a row, but for the class, which the writer adds. The key of
/// the material is given beside the row. [`TypeNodes::row`] leaves out what the evaluation gives.
///
/// [`TypeNodes::row`]: ifcx_param::definition::TypeNodes::row
#[test]
fn the_rows_of_the_example_give_its_type_nodes() {
    let doc = Document::load(BASIN).expect("loads");
    let text = canonical_string(&parse(BASIN_PACKAGE).expect("JSON")).expect("finite");
    let catalogs = Catalogs::default();
    let file = object(&parse(CATALOG_PRODUCTS).expect("JSON"));
    let Some(Value::Array(data)) = file.get("data") else {
        panic!("data")
    };
    let mut seen = 0;
    for node in data {
        let node = object(node);
        let mut stored = node.get("attributes").map(object).unwrap_or_default();
        if !stored.contains_key("ifcxparam::row") {
            continue;
        }
        let row = string(stored.get("ifcxparam::row"));
        let pin = object(&stored["ifcxparam::catalog"]);
        let (package, digest) = (string(pin.get("package")), string(pin.get("digest")));
        let material = "ifcxparam::value::org.example::sanitary.wall-basin::material";
        let given = BTreeMap::from([("material".to_string(), stored[material].clone())]);
        let host = |_: &str, _: &str| Some(text.clone());
        let rows = doc
            .type_nodes(Some((&package, &digest)), &given, &host, &catalogs)
            .expect("the package loads");
        assert!(stored.remove("bsi::ifc::class").is_some());
        let evaluated = rows.evaluated(&row, &host).expect("a type node");
        assert_eq!(evaluated.attributes, stored);
        assert_eq!(
            rows.values(&row, &host).as_ref(),
            Ok(&evaluated.values),
            "{row}"
        );
        for added in [
            "bsi::ifc::prop::Depth",
            "bsi::ifc::prop::Width",
            "ifcxparam::ifc",
        ] {
            assert!(stored.remove(added).is_some(), "{added}");
        }
        assert_eq!(
            rows.row(&row, &host).expect("a type node").attributes,
            stored
        );
        seen += 1;
    }
    assert_eq!(seen, 2);
}

/// A definition whose rows come from `example.org/shelves`, or from its table `sizes` as well.
fn shelf(tables: &str) -> Document {
    let text = format!(
        r#"{{"form": "source", "kind": "definition", "id": "example.org/shelf", "version": "1.0.0",
        "language": "ifcx-param/1.0", "class": "IfcFurniture", "manufacturer": "Example",
        "uri": "https://example.org/shelf", "inputs": {{"width": {{"type": "length", "default": {{"q": "600", "u": "mm"}}}}}},
        "tables": {tables}, "representations": [{{"identifier": "Body", "ops": [{{"op": "block",
            "x": "= [0 m, width]", "y": "= [0 m, 1 m]", "z": "= [0 m, 1 m]"}}]}}]}}"#
    );
    Document::load(&text).expect("loads")
}

/// A package of `n` rows, `r0` 1 mm wide and each after it 1 mm wider.
fn shelves(n: usize) -> String {
    let rows: Vec<String> = (0..n)
        .map(|i| {
            format!(
                r#""r{i}": {{"width": {{"q": "{}", "u": "mm"}}, "article": "A-{i}"}}"#,
                i + 1
            )
        })
        .collect();
    let text = format!(
        r#"{{"form": "canonical", "kind": "package", "id": "example.org/shelves", "version": "1.0.0",
        "language": "ifcx-param/1.0", "for": "example.org/shelf", "licence": "CC0-1.0",
        "outputGrant": "ifcx-param-output-1.0", "columns": {{"width": {{"role": "input"}},
        "article": {{"role": "article"}}}}, "rows": {{{}}}}}"#,
        rows.join(", ")
    );
    canonical_string(&parse(&text).expect("JSON")).expect("finite")
}

/// A host with one package, which counts how often it is resolved and stops the work once it is asked
/// `left` more times.
struct Counting {
    text: String,
    resolved: Cell<usize>,
    left: Cell<usize>,
}

impl Counting {
    fn new(text: String) -> Self {
        Self {
            text,
            resolved: Cell::new(0),
            left: Cell::new(usize::MAX),
        }
    }
}

impl Resolve for Counting {
    fn resolve(&self, _: &str, _: &str) -> Option<String> {
        self.resolved.set(self.resolved.get() + 1);
        Some(self.text.clone())
    }

    fn exhausted(&self) -> bool {
        let left = self.left.get();
        self.left.set(left.saturating_sub(1));
        left == 0
    }
}

const PACKAGE: &str = "example.org/shelves@1.0.0";

/// All rows come in id order, each as it is alone, and the package is read once for them and for each
/// call after them.
#[test]
fn every_row_of_a_package_is_read_from_it_once() {
    let doc = shelf(r#"{"products": {"catalog": "example.org/shelves"}}"#);
    let host = Counting::new(shelves(1000));
    let own = digest(host.text.as_bytes());
    let catalogs = Catalogs::default();
    let pin = Some((PACKAGE, own.as_str()));
    let none = BTreeMap::new();
    let rows = doc.type_nodes(pin, &none, &host, &catalogs);
    let rows = rows.expect("the package loads");
    let all: Vec<(&str, TypeNode)> = rows
        .all(&host)
        .map(|(id, node)| (id, node.expect("a type node")))
        .collect();
    assert_eq!(all.len(), 1000);
    assert!(all.windows(2).all(|w| w[0].0 < w[1].0));
    for (id, node) in &all {
        let again = doc.type_nodes(pin, &none, &host, &catalogs);
        let again = again.expect("the package loads");
        assert_eq!(again.row(id, &host).as_ref(), Ok(node), "{id}");
        let fields = object(&node.attributes["ifcxparam::catalog"]);
        assert_eq!(
            fields["articleNumber"],
            Value::String(id.replace('r', "A-"))
        );
    }
    assert_eq!(host.resolved.get(), 1);
}

/// The host is asked before each row: where it stops the work, that row is pending and none follows.
#[test]
fn a_watchdog_stops_between_rows() {
    let doc = shelf(r#"{"products": {"catalog": "example.org/shelves"}}"#);
    let host = Counting::new(shelves(5));
    let own = digest(host.text.as_bytes());
    let catalogs = Catalogs::default();
    let none = BTreeMap::new();
    let rows = doc.type_nodes(Some((PACKAGE, &own)), &none, &host, &catalogs);
    let rows = rows.expect("the package loads");
    for left in 0..5 {
        host.left.set(left);
        let all: Vec<_> = rows.all(&host).collect();
        assert_eq!(all.len(), left + 1);
        assert!(all[..left].iter().all(|(_, node)| node.is_ok()));
        let (_, last) = &all[left];
        let errors = last.as_ref().expect_err("pending");
        assert!(errors.len() == 1 && errors[0].pending);
    }
    host.left.set(5);
    assert!(rows.all(&host).all(|(_, node)| node.is_ok()));

    // Before the package is read, no row is known. It is not kept as failed.
    host.left.set(0);
    let catalogs = Catalogs::default();
    let read = doc.type_nodes(Some((PACKAGE, &own)), &none, &host, &catalogs);
    let errors = read.expect_err("pending");
    assert!(errors.len() == 1 && errors[0].pending);
    host.left.set(usize::MAX);
    let read = doc.type_nodes(Some((PACKAGE, &own)), &none, &host, &catalogs);
    assert!(read.is_ok());
}

/// Without a catalog table the rows are those of the inline tables, one of two tables being
/// ambiguous wherever it is read.
#[test]
fn the_rows_of_inline_tables_need_no_package() {
    let table = |rows: &str| {
        format!(r#"{{"columns": {{"width": {{"role": "input"}}}}, "rows": {{{rows}}}}}"#)
    };
    let row = |id: &str, mm: u32| format!(r#""{id}": {{"width": {{"q": "{mm}", "u": "mm"}}}}"#);
    let one = table(&[row("a", 600), row("b", 800)].join(", "));
    let two = table(&[row("b", 800), row("c", 600), row("d", 900)].join(", "));
    let doc = shelf(&format!(r#"{{"one": {one}, "two": {two}}}"#));
    let host = |_: &str, _: &str| None;
    let catalogs = Catalogs::default();
    let none = BTreeMap::new();
    let rows = doc.type_nodes(None, &none, &host, &catalogs);
    let rows = rows.expect("no package to load");
    let codes: Vec<_> = rows
        .all(&host)
        .map(|(id, node)| {
            assert_eq!(rows.row(id, &host), node);
            let code = node.err().and_then(|errors| errors[0].code);
            (id.to_string(), code)
        })
        .collect();
    let want = [
        ("a", None),
        ("b", Some("rowAmbiguous")),
        ("c", None),
        // No row of the other table has this width.
        ("d", Some("rowNoMatch")),
    ];
    assert_eq!(codes, want.map(|(id, code)| (id.to_string(), code)));
}

/// What the evaluation of a type node adds to the attributes of its row `id`, and the kind, code and
/// path of each error.
type Added =
    Result<BTreeMap<String, Value>, Vec<(Option<&'static str>, Option<&'static str>, String)>>;

/// `values` as JSON are given beside the row.
fn added(doc: &Document, id: &str, values: &str) -> Added {
    let (host, catalogs) = (|_: &str, _: &str| None, Catalogs::default());
    let values = object(&parse(values).expect("JSON"));
    let rows = doc.type_nodes(None, &values, &host, &catalogs);
    let rows = rows.expect("the values are taken");
    let row = rows.row(id, &host).expect("a type node").attributes;
    let evaluated = rows.evaluated(id, &host).map_err(|errors| {
        let errors = errors.into_iter();
        let place = |e: &Diagnostic| e.path.clone().or(e.attribute.clone()).unwrap_or_default();
        errors
            .map(|e| (e.kind, e.code, place(&e)))
            .collect::<Vec<_>>()
    })?;
    let mut attributes = evaluated.attributes;
    for (key, v) in row {
        assert_eq!(attributes.remove(&key), Some(v), "{key}");
    }
    Ok(attributes)
}

/// The rows of a tap: `kind` is what `PredefinedType` comes to, `rim` whether it has a rim. It has a
/// material and a slot that no row gives, and `reach`, which has no default.
fn tap() -> Document {
    Document::load(
        r#"{"form": "source", "kind": "definition", "id": "example.org/tap", "version": "1.0.0",
        "language": "ifcx-param/1.0", "class": "IfcSanitaryTerminal", "manufacturer": "Example",
        "uri": "https://example.org/tap",
        "inputs": {
            "width": {"type": "length", "default": {"q": "500", "u": "mm"}},
            "depth": {"type": "length", "default": {"q": "450", "u": "mm"},
                "range": [{"q": "400", "u": "mm"}, {"q": "900", "u": "mm"}]},
            "kind": {"type": "string", "default": "SINK"},
            "rim": {"type": "boolean", "default": false},
            "reach": {"type": "length", "optional": true},
            "steel": {"type": "material", "optional": true},
            "spout": {"type": {"slot": {"class": "IfcDiscreteAccessory", "requires": {}}}, "optional": true},
            "height": {"type": "length", "scope": "instance", "default": {"q": "1", "u": "m"}}},
        "derived": {"side": {"type": "string", "expr": "=if(handedness == \"mirrored\", \"L\", \"R\")"},
            "area": {"type": "area", "expr": "=width * width"}},
        "tables": {"taps": {"columns": {"width": {"role": "input"}, "kind": {"role": "input"},
                "rim": {"role": "input"}, "reach": {"role": "input"}},
            "rows": {
                "sink": {"width": {"q": "600", "u": "mm"}, "kind": "SINK", "rim": false, "reach": {"q": "1", "u": "m"}},
                "bath": {"width": {"q": "800", "u": "mm"}, "kind": "BATH", "rim": true, "reach": {"q": "2", "u": "m"}},
                "short": {"width": {"q": "800", "u": "mm"}, "kind": "BATH", "rim": true, "reach": null},
                "wrong": {"width": {"q": "600", "u": "mm"}, "kind": "TAP", "rim": false, "reach": null}}}},
        "properties": {
            "bsi::ifc::prop::Area": "=area",
            "bsi::ifc::prop::Rim": {"expr": "=reach", "when": "=rim"},
            "bsi::ifc::prop::Finished": "=isSet(steel) && !isSet(spout)",
            "bsi::ifc::prop::Side": "=side",
            "bsi::ifc::prop::Height": "=height",
            "bsi::ifc::prop::Tall": {"expr": "=width", "when": "=height > 2 m"}},
        "ifc": {"type": {"PredefinedType": "=kind"}, "occurrence": {"Tag": "=kind"}},
        "representations": []}"#,
    )
    .expect("loads")
}

/// The properties that read type-scoped inputs only, one whose `when` is false left out, and `ifc.type`,
/// each with the values of the row.
#[test]
fn an_evaluated_type_node_has_its_properties_and_attributes() {
    let doc = tap();
    let want = |text: &str| Ok(object(&parse(text).expect("JSON")));
    assert_eq!(
        added(&doc, "sink", "{}"),
        want(
            r#"{"bsi::ifc::prop::Area": 0.36, "bsi::ifc::prop::Finished": true,
                "ifcxparam::ifc": {"type": {"PredefinedType": "SINK"}}}"#
        )
    );
    // The value of an instance-scoped input goes on an occurrence, and changes nothing here.
    for values in ["{}", r#"{"height": {"q": "3", "u": "m"}}"#] {
        assert_eq!(
            added(&doc, "bath", values),
            want(
                r#"{"bsi::ifc::prop::Area": 0.6400000000000001, "bsi::ifc::prop::Finished": true,
                    "bsi::ifc::prop::Rim": 2, "ifcxparam::ifc": {"type": {"PredefinedType": "BATH"}}}"#
            )
        );
    }
}

/// A slot value given beside the row counts as set, also when the host does not have its candidate.
#[test]
fn a_type_node_does_not_need_the_candidate_of_a_slot() {
    let digest = format!("sha256-{}", "0".repeat(64));
    let spout = format!(
        r#"{{"spout": {{"definition": "example.org/spout@1.0.0", "digest": "{digest}", "values": {{}}}}}}"#
    );
    let finished = |values: &str| {
        let added = added(&tap(), "sink", values).expect("a type node");
        added["bsi::ifc::prop::Finished"].clone()
    };
    assert_eq!(finished("{}"), Value::Bool(true));
    assert_eq!(finished(&spout), Value::Bool(false));
}

/// An expression that fails makes the type node invalid, as an input it reads without a value does.
#[test]
fn a_type_node_that_does_not_evaluate_is_invalid() {
    let doc = tap();
    let error = |code, place: &str| Err(vec![(Some("validation"), Some(code), place.to_string())]);
    assert_eq!(
        added(&doc, "wrong", "{}"),
        error("ifcEnumeration", "#/ifc/type/PredefinedType")
    );
    let rim = "#/properties/bsi::ifc::prop::Rim";
    let found = added(&doc, "short", "{}").expect_err("reach has no value");
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].0, Some("validation"));
    assert_eq!(found[0].1, Some("unsetInput"));
    assert!(found[0].2.starts_with(rim), "{}", found[0].2);
}

/// The range of a value given beside the row is tested. The table does not compare it.
#[test]
fn a_value_outside_its_range_gives_no_type_node() {
    let doc = tap();
    let depth = |mm: u32| {
        added(
            &doc,
            "sink",
            &format!(r#"{{"depth": {{"q": "{mm}", "u": "mm"}}}}"#),
        )
    };
    assert_eq!(depth(500), added(&doc, "sink", "{}"));
    let place = "#/inputs/depth".to_string();
    assert_eq!(
        depth(950),
        Err(vec![(Some("validation"), Some("range"), place)])
    );
}

/// A definition with a slot, whose rows each pin the same candidate with values, read once for all of
/// them, and once for each row alone.
#[test]
fn the_candidate_of_slot_cells_is_read_once() {
    let source = |id: &str, more: &str| {
        format!(
            r#"{{"form": "source", "kind": "definition", "id": "example.org/{id}", "version": "1.0.0",
            "language": "ifcx-param/1.0", {more}, "representations": [{{"identifier": "Body",
                "ops": [{{"op": "block", "x": "= [0 m, 1 m]", "y": "= [0 m, 1 m]", "z": "= [0 m, 1 m]"}}]}}]}}"#
        )
    };
    let hook = Document::load(&source(
        "hook",
        r#""class": "IfcDiscreteAccessory", "inputs": {"depth": {"type": "length", "default": {"q": "40", "u": "mm"}}}"#,
    ));
    let host = Counting::new(hook.expect("loads").canonical().to_string());
    let pin = digest(host.text.as_bytes());
    let row = |id: usize, unit: &str| {
        format!(
            r#""r{id}": {{"hook": {{"definition": "example.org/hook@1.0.0", "digest": "{pin}",
                "values": {{"depth": {{"q": "{}", "u": "{unit}"}}}}}}}}"#,
            id + 1
        )
    };
    let mut cells: Vec<_> = (0..9).map(|id| row(id, "mm")).collect();
    cells.push(row(9, "kg"));
    let tables = format!(
        r#"{{"rows": {{"columns": {{"hook": {{"role": "input"}}}}, "rows": {{{}}}}}}}"#,
        cells.join(", ")
    );
    let members = |complete: &str| {
        format!(
            r#""class": "IfcFurniture", {complete} "inputs": {{"hook": {{"optional": true,
                "type": {{"slot": {{"class": "IfcDiscreteAccessory", "requires": {{}}}}}}}}}}, "tables": {tables}"#
        )
    };
    let complete = r#""manufacturer": "Example", "uri": "https://example.org/rail","#;
    let doc = Document::load(&source("rail", &members(complete))).expect("loads");
    let (none, catalogs) = (BTreeMap::new(), Catalogs::default());
    let rows = doc.type_nodes(None, &none, &host, &catalogs);
    let rows = rows.expect("no package to load");
    host.resolved.set(0);
    for (id, node) in rows.all(&host) {
        let node = node.map_err(|errors| (errors[0].code, errors[0].pointer.clone()));
        if id == "r9" {
            let mass = (Some("valueType"), Some("/values/depth".to_string()));
            assert_eq!(node, Err(mass));
            continue;
        }
        let hook = object(&node.expect("a type node").values["hook"]);
        let depth = &object(&hook["values"])["depth"];
        assert!(matches!(depth, Value::Number(_)), "{id} in SI");
    }
    assert_eq!(host.resolved.get(), 1);

    // Stopped before the candidate of the first row is read, or before any later row, one row is
    // pending, and it is the last.
    for left in 0..11 {
        host.left.set(left);
        let all: Vec<_> = rows.all(&host).map(|(_, node)| node).collect();
        assert_eq!(all.len(), left.max(1));
        let pending = |node: &Result<TypeNode, Vec<Diagnostic>>| matches!(node, Err(errors) if errors.iter().any(|e| e.pending));
        let stopped = all.iter().position(pending);
        assert_eq!(stopped, Some(all.len() - 1), "{left} asked");
    }
    host.left.set(usize::MAX);

    // A definition without a manufacturer and a URI has the values of its rows, but no type node.
    let doc = Document::load(&source("rail", &members(""))).expect("loads");
    let rows = doc.type_nodes(None, &none, &host, &catalogs);
    let rows = rows.expect("no package to load");
    let errors = rows.row("r0", &host).expect_err("no type node");
    let found = errors.iter().map(|e| (e.code, e.pointer.as_deref()));
    let want = ["/manufacturer", "/uri"].map(|at| (Some("catalogField"), Some(at)));
    assert_eq!(found.collect::<Vec<_>>(), want);
    let values = rows.values("r0", &host).expect("its values");
    assert_eq!(values.keys().collect::<Vec<_>>(), ["hook"]);
}

/// One input may select any number of accessories: the message names the first three.
#[test]
fn the_accessories_not_offered_are_counted() {
    let text = |n: usize| {
        let each = |f: &dyn Fn(usize) -> String| (0..n).map(f).collect::<Vec<_>>().join(", ");
        let columns = each(&|i| format!(r#""n{i}": {{"role": "article", "accessory": "a{i}"}}"#));
        let cells = each(&|i| format!(r#""n{i}": null"#));
        let accessories = each(&|i| format!(r#""a{i}": {{"input": "extras"}}"#));
        let text = format!(
            r#"{{"form": "canonical", "kind": "package", "id": "example.org/shelves",
            "version": "1.0.0", "language": "ifcx-param/1.0", "for": "example.org/shelf",
            "licence": "CC0-1.0", "outputGrant": "ifcx-param-output-1.0", "columns": {{{columns}}},
            "rows": {{"r": {{{cells}}}}}, "accessories": {{{accessories}}}}}"#
        );
        canonical_string(&parse(&text).expect("JSON")).expect("finite")
    };
    let doc = Document::load(
        r#"{"form": "source", "kind": "definition", "id": "example.org/shelf", "version": "1.0.0",
        "language": "ifcx-param/1.0", "class": "IfcFurniture", "manufacturer": "Example",
        "uri": "https://example.org/shelf", "inputs": {"extras": {"type": "boolean", "default": false}},
        "tables": {"products": {"catalog": "example.org/shelves"}},
        "representations": [{"identifier": "Body", "ops": [{"op": "block",
            "x": "= [0 m, 1 m]", "y": "= [0 m, 1 m]", "z": "= [0 m, 1 m]"}]}]}"#,
    )
    .expect("loads");
    let given = BTreeMap::from([("extras".to_string(), Value::Bool(true))]);
    for (n, end) in [
        (3, "does not offer a0, a1, a2"),
        (5, "does not offer a0, a1, a2 and 2 more"),
    ] {
        let host = Counting::new(text(n));
        let own = digest(host.text.as_bytes());
        let catalogs = Catalogs::default();
        let rows = doc.type_nodes(Some((PACKAGE, &own)), &given, &host, &catalogs);
        let errors = (rows.expect("the package loads").row("r", &host)).expect_err("none offered");
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].code, Some("accessoryNotOffered"));
        assert!(errors[0].message.ends_with(end), "{}", errors[0].message);
    }
}
