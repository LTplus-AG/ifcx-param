// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `datums` (`spec/datums.md`): what each form gives, what an editor sees of them, and where what
//! reads one belongs. The load rules and the failures are in `spec/vectors`.

mod common;

use common::{get, number, object, text};
use ifcx_param::document::{Document, Flex};

/// A source definition of 1.1 with the length inputs `w` (1 m, type-scoped) and `s` (2 m, an
/// occurrence's), and the given further members.
fn source(members: &str) -> String {
    format!(
        r#"{{"form": "source", "kind": "definition", "id": "example.org/test/planes",
        "version": "1.0.0", "language": "ifcx-param/1.1", "class": "IfcBuildingElementProxy",
        "inputs": {{"w": {{"type": "length", "default": {{"q": "1", "u": "m"}}}},
            "s": {{"type": "length", "scope": "instance", "default": {{"q": "2", "u": "m"}}}}}}, {members}}}"#
    )
}

const PLANES: &str = r#""datums": {
    "left": {"plane": "x", "at": "= 0.25 m", "label": {"en": "Left"}},
    "right": {"offset": "left", "by": "= w"},
    "back": {"plane": "y", "at": "= s"},
    "mid": {"midpoint": ["right", "left"]},
    "flip": {"mirror": "left", "about": "right"},
    "near": {"offset": "back", "by": "= -s"}},
    "derived": {"span": {"type": "length", "expr": "= right - left"}}"#;

fn load(members: &str) -> Document {
    Document::load(&source(members)).expect("loads")
}

fn flex(doc: &Document, values: &str) -> Flex {
    doc.flex(&object(values), &["Body".to_string()])
}

#[test]
fn each_form_gives_its_offset() {
    let doc = load(PLANES);
    let flexed = flex(&doc, r#"{"w": 3}"#);
    let datums = flexed.datums().expect("the definition has datums");
    let got: Vec<(&str, f64)> = datums
        .iter()
        .map(|(id, v)| (id.as_str(), number(v)))
        .collect();
    let want = [
        ("back", 2.0),
        ("flip", 6.25),
        ("left", 0.25),
        ("mid", 1.75),
        ("near", 0.0),
        ("right", 3.25),
    ];
    assert_eq!(got, want);
    // They are no derived values, though one may read them.
    assert_eq!(flexed.derived().keys().collect::<Vec<_>>(), ["span"]);
    assert_eq!(number(&flexed.derived()["span"]), 3.0);
    assert!(get(&flexed.to_json(), "datums").is_some());
    assert!(get(&flexed.values_json(10_000), "datums").is_some());
}

/// A definition without datums shows none, so what a 1.0 definition gives is what it was.
#[test]
fn without_datums_nothing_is_added() {
    let doc = load(r#""derived": {"d": {"type": "length", "expr": "= w"}}"#);
    let flexed = flex(&doc, "{}");
    assert!(flexed.datums().is_none());
    assert!(get(&flexed.to_json(), "datums").is_none());
    assert!(get(&doc.describe(), "datums").is_none());
}

/// The axis of each, its labels, and the input of a labelled dimension: an `offset` by a bare input,
/// not by an expression that reads one.
#[test]
fn a_description_gives_axes_and_dimensions() {
    let described = load(PLANES).describe();
    let datums = get(&described, "datums").expect("datums");
    let member = |id: &str, k: &str| get(get(datums, id).expect("the datum"), k).map(text);
    for id in ["left", "right", "mid", "flip"] {
        assert_eq!(member(id, "axis"), Some("x"), "{id}");
    }
    assert_eq!(member("near", "axis"), Some("y"));
    assert_eq!(member("right", "input"), Some("w"));
    assert_eq!(member("near", "input"), None);
    assert_eq!(member("left", "input"), None);
    assert!(get(get(datums, "left").unwrap(), "label").is_some());
}

/// `ifc.type` cannot read an input of an occurrence through a datum (Annex C item 63).
#[test]
fn a_type_attribute_reads_no_occurrence_through_a_datum() {
    let ifc = |datum: &str| {
        let members = format!(
            r#"{PLANES}, "ifc": {{"type": {{"ElementType": "= if({datum} > 0 m, \"a\", \"b\")"}}}}"#
        );
        Document::load(&source(&members)).map(|_| ())
    };
    ifc("mid").expect("mid reads the type-scoped w");
    let errors = ifc("near").expect_err("near reads s");
    let paths: Vec<String> = errors.iter().map(|e| e.path.clone().unwrap()).collect();
    assert_eq!(paths, ["#/ifc/type/ElementType"]);
}
