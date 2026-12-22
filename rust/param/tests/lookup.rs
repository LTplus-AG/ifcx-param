// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Inline lookup tables (`docs/spec-sketch.md`, Tables and data packages; `spec/builtins.md`,
//! `lookup`): what loads, what `lookup` reads in a definition, and `limitLookup` charged over
//! an instance and the uses it expands.

use std::collections::BTreeMap;

use ifcx_param::document::{Diagnostic, Document};
use ifcx_param::jcs::Value;

mod common;
use common::load;

const ZEROS: &str = "sha256-0000000000000000000000000000000000000000000000000000000000000000";

/// A source definition `example.org/test/<name>@1.0.0` with `tables`, `derived` and `ops`.
fn definition(name: &str, tables: &str, derived: &str, ops: &str) -> String {
    format!(
        r#"{{"form": "source", "kind": "definition", "id": "example.org/test/{name}",
        "version": "1.0.0", "language": "ifcx-param/1.0", "class": "IfcBuildingElementProxy",
        "enums": {{"Grip": ["round", "flat"]}},
        "inputs": {{"mat": {{"type": "material", "default": {{"uri": "https://example.org/steel"}}}}}},
        "tables": {tables}, "derived": {derived},
        "representations": [{{"identifier": "Body", "ops": {ops}}}]}}"#
    )
}

const BLOCK: &str = r#"[{"op": "block", "material": "= mat", "x": "= [0 m, 1 m]", "y": "= [0 m, 1 m]", "z": "= [0 m, 1 m]"}]"#;

/// A block whose width reads the integer derived values `names`, so their errors take effect
/// (`spec/evaluation.md`, rule 3).
fn reading(names: &[&str]) -> String {
    let sum = names.join(" + ");
    format!(
        r#"[{{"op": "block", "material": "= mat", "x": "= [0 m, ({sum} + 1) * 1 mm]", "y": "= [0 m, 1 m]", "z": "= [0 m, 1 m]"}}]"#
    )
}

/// Lengths 1, 2 and 3 m keying 10, 20 and 30, and a grip; row `d` has no key.
const SIZES: &str = r#"{"sizes": {"keys": ["k"],
    "columns": {"k": {"role": "lookup", "type": "length"}, "v": {"role": "lookup", "type": "integer"},
        "g": {"role": "lookup", "type": {"enum": "Grip"}}},
    "rows": {"a": {"k": {"q": "1", "u": "m"}, "v": 10, "g": {"enum": "Grip", "member": "round"}},
        "b": {"k": {"q": "2000", "u": "mm"}, "v": 20, "g": null},
        "c": {"k": {"q": "3", "u": "m"}, "v": 30, "g": {"enum": "Grip", "member": "flat"}},
        "d": {"k": null, "v": 99}}}}"#;

fn derived_values(text: &str) -> Result<BTreeMap<String, Value>, Vec<Diagnostic>> {
    let doc = Document::load(text).map_err(|e| e.to_vec())?;
    let flex = doc.flex(&BTreeMap::new(), &[]);
    match flex.evaluation() {
        Some(_) => Ok(flex.derived().clone()),
        None => Err(flex.diagnostics()),
    }
}

/// The registry code and path of the first load error of `text`.
fn load_error(text: &str) -> (Option<&'static str>, Option<String>) {
    let Err(errors) = Document::load(text) else {
        panic!("loads")
    };
    (errors[0].code, errors[0].path.clone())
}

#[test]
fn a_definition_reads_its_inline_lookup_table() {
    let derived = r#"{
        "exact": {"type": "integer", "expr": "= lookup(sizes, [2 m], \"v\", \"exact\")"},
        "nearest": {"type": "integer", "expr": "= lookup(sizes, [2.4 m], \"v\", \"nearest\")"},
        "range": {"type": "integer", "expr": "= lookup(sizes, [2.9 m], \"v\", \"range\")"},
        "grip": {"type": {"enum": "Grip"}, "expr": "= lookup(sizes, [3 m], \"g\", \"exact\")"}}"#;
    let got = derived_values(&definition("t", SIZES, derived, BLOCK)).expect("evaluates");
    let n = |x: f64| Some(Value::Number(x));
    assert_eq!(got.get("exact").cloned(), n(20.0));
    assert_eq!(got.get("nearest").cloned(), n(20.0));
    assert_eq!(got.get("range").cloned(), n(20.0));
    assert_eq!(got.get("grip"), Some(&Value::String("flat".into())));
}

#[test]
fn a_lookup_that_selects_no_row_fails() {
    let miss = r#"{"x": {"type": "integer", "expr": "= lookup(sizes, [5 m], \"v\", \"exact\")"}}"#;
    let Err(d) = derived_values(&definition("t", SIZES, miss, &reading(&["x"]))) else {
        panic!("evaluates")
    };
    assert_eq!(d[0].code, Some("lookupMiss"));
    assert_eq!(d[0].path.as_deref(), Some("#/derived/x/expr"));
}

/// Using a `null` cell is `unsetCell` (Annex C item 60): at the member that holds the lookup, and
/// a check that reaches it fails. A derived value nothing reads raises nothing.
#[test]
fn a_lookup_that_reads_a_null_cell_fails() {
    let opened = SIZES.replace(r#""v": 20"#, r#""v": null"#);
    let width = r#"[{"op": "block", "material": "= mat", "x": "= [0 m, lookup(sizes, [2 m], \"v\", \"exact\") * 1 m]", "y": "= [0 m, 1 m]", "z": "= [0 m, 1 m]"}]"#;
    let Err(d) = derived_values(&definition("t", &opened, "{}", width)) else {
        panic!("evaluates")
    };
    assert_eq!(d[0].kind, Some("evaluation"));
    assert_eq!(d[0].code, Some("unsetCell"));
    assert_eq!(d[0].path.as_deref(), Some("#/representations/0/ops/0/x"));
    let derived =
        r#"{"v": {"type": "integer", "expr": "= lookup(sizes, [2 m], \"v\", \"exact\")"}}"#;
    let unread = derived_values(&definition("t", &opened, derived, BLOCK)).unwrap();
    assert!(!unread.contains_key("v"), "{unread:?}");
    let Err(d) = derived_values(&definition("t", &opened, derived, &reading(&["v"]))) else {
        panic!("evaluates")
    };
    assert_eq!(d[0].code, Some("unsetCell"));
}

#[test]
fn a_lookup_table_that_breaks_a_rule_does_not_load() {
    let bad_type =
        r#"{"t": {"columns": {"k": {"role": "lookup", "type": "material"}}, "rows": {}}}"#;
    assert_eq!(
        load_error(&definition("t", bad_type, "{}", BLOCK)),
        (Some("load"), Some("#/tables/t/columns/k/type".into()))
    );
    let bad_cell = r#"{"t": {"columns": {"k": {"role": "lookup", "type": "length"}},
        "rows": {"r": {"k": 5}}}}"#;
    assert_eq!(
        load_error(&definition("t", bad_cell, "{}", BLOCK))
            .1
            .as_deref(),
        Some("#/tables/t/rows/r/k")
    );
    // 2000 mm and 2 m are one key.
    let twice = r#"{"t": {"keys": ["k"], "columns": {"k": {"role": "lookup", "type": "length"}},
        "rows": {"a": {"k": {"q": "2", "u": "m"}}, "b": {"k": {"q": "2000", "u": "mm"}}}}}"#;
    assert_eq!(
        load_error(&definition("t", twice, "{}", BLOCK)),
        (Some("load"), Some("#/tables/t/rows/b".into()))
    );
    let no_column = r#"{"t": {"keys": ["kk"], "columns": {"k": {"role": "lookup", "type": "length"}},
        "rows": {}}}"#;
    assert_eq!(
        load_error(&definition("t", no_column, "{}", BLOCK)),
        (Some("load"), Some("#/tables/t/keys/0".into()))
    );
    let no_enum =
        r#"{"t": {"columns": {"g": {"role": "lookup", "type": {"enum": "Nope"}}}, "rows": {}}}"#;
    assert_eq!(
        load_error(&definition("t", no_enum, "{}", BLOCK)),
        (Some("load"), Some("#/tables/t/columns/g/type".into()))
    );
    // A cell of no column is an error in every table, one without columns included.
    let empty = r#"{"t": {"columns": {}, "rows": {"r": {"a": 1}}}}"#;
    assert_eq!(
        load_error(&definition("t", empty, "{}", BLOCK)),
        (Some("load"), Some("#/tables/t/rows/r/a".into()))
    );
    // With `keys` empty, every row has the empty key tuple; without `keys`, none is unique.
    let empty_keys = r#"{"t": {"keys": [], "columns": {"v": {"role": "lookup", "type": "integer"}},
        "rows": {"a": {"v": 1}, "b": {"v": 2}}}}"#;
    assert_eq!(
        load_error(&definition("t", empty_keys, "{}", BLOCK)),
        (Some("load"), Some("#/tables/t/rows/b".into()))
    );
    let no_keys = empty_keys.replace(r#""keys": [], "#, "");
    Document::load(&definition("t", &no_keys, "{}", BLOCK)).expect("loads");
    // A column of a broken enum does not hide the table's other errors.
    let broken = r#"{"t": {"columns": {"a": {"role": "lookup", "type": {"enum": "Bad"}},
        "b": {"role": "lookup", "type": "material"}}, "rows": {}}}"#;
    let text = definition("t", broken, "{}", BLOCK)
        .replace(r#""enums": {"#, r#""enums": {"Bad": ["1x"], "#);
    let Err(errors) = load(&text, &[]) else {
        panic!("loads")
    };
    assert!(
        errors.contains(&"load #/tables/t/columns/b/type".to_string()),
        "{errors:?}"
    );
    // Rows whose key cell is null take no part.
    let unset = r#"{"t": {"keys": ["k"], "columns": {"k": {"role": "lookup", "type": "length"}},
        "rows": {"a": {"k": null}, "b": {"k": null}}}}"#;
    Document::load(&definition("t", unset, "{}", BLOCK)).expect("loads");
}

#[test]
fn a_table_past_limit_table_does_not_load() {
    let rows = |n: usize| {
        (0..n)
            .map(|i| format!(r#""r{i}": {{"k": {i}}}"#))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let table = |n: usize| {
        format!(
            r#"{{"t": {{"keys": ["k"], "columns": {{"k": {{"role": "lookup", "type": "integer"}}}}, "rows": {{{}}}}}}}"#,
            rows(n)
        )
    };
    Document::load(&definition("t", &table(10_000), "{}", BLOCK)).expect("loads");
    assert_eq!(
        load_error(&definition("t", &table(10_001), "{}", BLOCK)),
        (Some("limitTable"), Some("#/tables/t".into()))
    );
    // The table's other load errors are still reported.
    let bad = table(10_001).replace(r#""type": "integer""#, r#""type": "material""#);
    let Err(errors) = load(&definition("t", &bad, "{}", BLOCK), &[]) else {
        panic!("loads")
    };
    assert_eq!(
        errors[..2],
        ["limitTable #/tables/t", "load #/tables/t/columns/k/type"]
    );
}

/// A table of `rows` string keys, the first `width` code points long: a lookup of that key
/// charges rows × (1 + width) units, since only the key passed counts.
fn wide(rows: usize, width: usize) -> String {
    let cells: Vec<String> = (0..rows)
        .map(|i| match i {
            0 => format!(r#""r0": {{"k": "{:0width$}", "v": 0}}"#, 0),
            i => format!(r#""r{i}": {{"k": "{i}", "v": {i}}}"#),
        })
        .collect();
    format!(
        r#"{{"t": {{"keys": ["k"], "columns": {{"k": {{"role": "lookup", "type": "string"}},
        "v": {{"role": "lookup", "type": "integer"}}}}, "rows": {{{}}}}}}}"#,
        cells.join(", ")
    )
}

/// `n` derived values, each a lookup of the first key of [`wide`].
fn lookups(n: usize, width: usize) -> String {
    let key = format!("{:0width$}", 0);
    let values: Vec<String> = (0..n)
        .map(|i| format!(r#""l{i}": {{"type": "integer", "expr": "= lookup(t, [\"{key}\"], \"v\", \"exact\")"}}"#))
        .collect();
    format!("{{{}}}", values.join(", "))
}

#[test]
fn lookups_are_charged_to_one_meter_per_instance() {
    // 5,000 rows × (1 + 999) = 5,000,000 units a lookup: two fit in 10,000,000, three do not.
    let table = wide(5_000, 999);
    let two = definition("t", &table, &lookups(2, 999), &reading(&["l0", "l1"]));
    derived_values(&two).expect("evaluates");
    let reused = definition("t", &table, &lookups(3, 999), &reading(&["l0", "l1", "l0"]));
    derived_values(&reused).expect("repeated and unread lookups cost nothing extra");
    let three = definition("t", &table, &lookups(3, 999), &reading(&["l0", "l1", "l2"]));
    let Err(d) = derived_values(&three) else {
        panic!("evaluates")
    };
    assert_eq!(d[0].code, Some("limitLookup"));
}

#[test]
fn a_use_charges_the_meter_of_the_instance_that_expands_it() {
    let table = wide(5_000, 999);
    let child = definition("child", &table, &lookups(2, 999), &reading(&["l0", "l1"]));
    let use_op = format!(
        r#"[{{"op": "use", "id": "u", "ref": {{"definition": "example.org/test/child@1.0.0", "digest": "{ZEROS}"}}, "values": {{"mat": "= mat"}}}}]"#
    );
    derived_values(&child).expect("evaluates");
    let read = reading(&["l0"]);
    let read = &read[1..read.len() - 1];
    let bundle = [("child", child)];
    for ops in [
        use_op.clone(),
        use_op.replace(r#""id": "u""#, r#""id": "u", "shared": true"#),
    ] {
        let op = &ops[1..ops.len() - 1];
        for (body, fails) in [
            (ops.clone(), false),
            (format!("[{op},{read}]"), true),
            (format!("[{read},{op}]"), true),
        ] {
            let root = definition("root", &table, &lookups(1, 999), &body);
            let doc = load(&root, &bundle).expect("loads");
            let flex = doc.flex(&BTreeMap::new(), &["Body".to_string()]);
            assert_eq!(flex.evaluation().is_none(), fails);
            if fails {
                assert_eq!(flex.diagnostics()[0].code, Some("limitLookup"));
            }
        }
    }
}

fn charged() -> String {
    let key = "0".repeat(999);
    format!(r#"lookup(t, [\"{key}\"], \"v\", \"exact\") * 1 mm"#)
}

#[test]
fn an_error_after_a_lookup_points_at_its_item() {
    // The first item of `x` and the read of `l0` spend the meter; the second item divides by
    // `l0`, 0. The item is found by evaluating the items again, which must not charge them twice.
    let ops = format!(
        r#"[{{"op": "block", "material": "= mat", "x": ["= {}", "= 1 m / l0"], "y": "= [0 m, 1 m]", "z": "= [0 m, 1 m]"}}]"#,
        charged()
    );
    let doc =
        Document::load(&definition("t", &wide(5_000, 999), &lookups(1, 999), &ops)).expect("loads");
    let d = doc
        .flex(&BTreeMap::new(), &["Body".to_string()])
        .diagnostics();
    assert_eq!(d[0].code, Some("divisionByZero"));
    let source = d[0].source.as_ref().expect("a span");
    assert_eq!(source.pointer, "/representations/0/ops/0/x/1");
    // One level deeper: `depth`, before `profile`, pays for `l0`, and the first point fails at
    // its second coordinate. Each level replays with the meter as it was before its item.
    let ops = format!(
        r#"[{{"op": "extrude", "material": "= mat", "depth": "= (l0 + 1) * 1 m", "profile": {{"op": "polygon",
        "points": [["= {}", "= 1 m / l0"], ["= 1 m", "= 0 m"], ["= 0 m", "= 1 m"]]}}}}]"#,
        charged()
    );
    let doc =
        Document::load(&definition("t", &wide(5_000, 999), &lookups(1, 999), &ops)).expect("loads");
    let d = doc
        .flex(&BTreeMap::new(), &["Body".to_string()])
        .diagnostics();
    assert_eq!(d[0].code, Some("divisionByZero"));
    let source = d[0].source.as_ref().expect("a span");
    assert!(
        source.pointer.ends_with("/points/0/1"),
        "{}",
        source.pointer
    );
}

#[test]
fn a_lookup_past_the_limit_takes_the_place_of_its_check() {
    // Reading `s` charges `l0` and `l1`, which it reads, and spends the meter; the check's own
    // lookup is refused.
    let derived = format!(
        r#"{}, "s": {{"type": "integer", "expr": "= l0 + l1"}}}}"#,
        lookups(2, 999).strip_suffix('}').expect("an object")
    );
    let text = definition("t", &wide(5_000, 999), &derived, BLOCK).replace(
        r#""derived":"#,
        &format!(
            r#""checks": {{"c": {{"expr": "= s * 1 mm + {} > -1 mm", "severity": "error", "message": {{"en": "fits"}}}}}}, "derived":"#,
            charged()
        ),
    );
    let doc = Document::load(&text).expect("loads");
    let d = doc
        .flex(&BTreeMap::new(), &["Body".to_string()])
        .diagnostics();
    assert_eq!(d[0].code, Some("limitLookup"));
    assert_eq!(d[0].check, None);
}

#[test]
fn a_derived_value_nothing_reads_charges_nothing() {
    // Two derived lookups nothing reads, then a check's: 5,000,000 units are charged, not 15.
    let text = definition("t", &wide(5_000, 999), &lookups(2, 999), BLOCK).replace(
        r#""derived":"#,
        &format!(
            r#""checks": {{"c": {{"expr": "= {} > -1 mm", "severity": "error", "message": {{"en": "fits"}}}}}}, "derived":"#,
            charged()
        ),
    );
    let doc = Document::load(&text).expect("loads");
    let flex = doc.flex(&BTreeMap::new(), &["Body".to_string()]);
    assert!(flex.evaluation().is_some(), "{:?}", flex.diagnostics());
    assert_eq!(flex.derived().len(), 2);
}

#[test]
fn a_derived_value_past_the_limit_trips_only_where_read() {
    // One derived value of three lookups, 15,000,000 units.
    let key = "0".repeat(999);
    let one = format!(r#"lookup(t, [\"{key}\"], \"v\", \"exact\")"#);
    let derived = format!(r#"{{"big": {{"type": "integer", "expr": "= {one} + {one} + {one}"}}}}"#);
    let unread = definition("t", &wide(5_000, 999), &derived, BLOCK);
    derived_values(&unread).expect("evaluates");
    let read = definition("t", &wide(5_000, 999), &derived, &reading(&["big"]));
    let Err(d) = derived_values(&read) else {
        panic!("evaluates")
    };
    assert_eq!(d.len(), 1, "{d:?}");
    assert_eq!(
        (d[0].code, d[0].path.as_deref()),
        (Some("limitLookup"), None)
    );
}

#[test]
fn a_pinned_table_is_checked_at_load_and_recorded_only_when_read() {
    use ifcx_param::hash::value_digest;
    use ifcx_param::jcs::parse;
    let pkg = r#"{"form":"canonical","kind":"package","id":"example.org/test/widths","version":"1.0.0","language":"ifcx-param/1.0","for":"example.org/test/item","licence":"CC0-1.0","outputGrant":"ifcx-param-output-1.0","keys":["w"],"columns":{"w":{"role":"lookup","type":"integer"}},"rows":{"a":{"w":1}}}"#;
    let digest = value_digest(&parse(pkg).unwrap()).unwrap();
    let tables = format!(
        r#"{{"widths":{{"package":"example.org/test/widths@1.0.0","digest":"{digest}"}}}}"#
    );
    let root = definition("item", &tables, "{}", BLOCK);
    let bundle = [("widths", pkg.to_string())];
    let doc = load(&root, &bundle).expect("valid package");
    let flex = doc.flex(&BTreeMap::new(), &[]);
    assert_eq!(
        common::get(flex.evaluation().unwrap().source_preimage(), "packages"),
        Some(&Value::Object(BTreeMap::new()))
    );
    assert!(load(&root, &[])
        .unwrap_err()
        .iter()
        .any(|e| e.contains("unresolved")));
    assert!(load(&root.replace(&digest, ZEROS), &bundle)
        .unwrap_err()
        .iter()
        .any(|e| e.contains("pinMismatch")));
    assert!(load(&definition("other", &tables, "{}", BLOCK), &bundle).is_err());

    // A correctly pinned package is still subject to the table's semantic checks.
    let invalid = pkg.replace(r#""keys":["w"]"#, r#""keys":["absent"]"#);
    let invalid_digest = value_digest(&parse(&invalid).unwrap()).unwrap();
    let errors = load(
        &root.replace(&digest, &invalid_digest),
        &[("widths", invalid)],
    )
    .unwrap_err();
    assert!(
        errors.iter().any(|e| e == "load #/tables/widths/keys/0"),
        "{errors:?}"
    );
}

#[test]
fn scan_watchdog_counts_unread_values_and_expanded_uses() {
    // Each scan costs 10M. The first read of l0 replays its semantic charge,
    // but does not scan again. A second evaluation gets a fresh watchdog.
    let table = wide(5_000, 1_999);
    let exact = definition("root", &table, &lookups(100, 1_999), &reading(&["l0"]));
    let doc = Document::load(&exact).unwrap();
    for _ in 0..2 {
        let flex = doc.flex(&BTreeMap::new(), &[]);
        assert!(flex.evaluation().is_some(), "{:?}", flex.diagnostics());
    }

    // No derived value is read. Each use fits on its own, but together the
    // children perform 102 scans and must stop in the second child.
    let child = definition("child", &table, &lookups(51, 1_999), BLOCK);
    let site = |id: &str, shared: bool| {
        format!(
            r#"{{"op":"use","id":"{id}","shared":{shared},"ref":{{"definition":"example.org/test/child@1.0.0","digest":"{ZEROS}"}},"values":{{"mat":"= mat"}}}}"#
        )
    };
    let bundle = [("child", child)];
    for shared in [false, true] {
        let ops = format!("[{},{}]", site("a", shared), site("b", !shared));
        let root = definition("root", "{}", "{}", &ops);
        let doc = load(&root, &bundle).unwrap();
        let flex = doc.flex(&BTreeMap::new(), &[]);
        assert!(flex.evaluation().is_none());
        let diagnostics = flex.diagnostics();
        assert_eq!(diagnostics.len(), 1);
        let d = &diagnostics[0];
        assert!(d.pending && d.code.is_none(), "{d:?}");
        assert!(
            d.path.as_deref().unwrap().starts_with("b#/derived/"),
            "{d:?}"
        );
    }
}

#[test]
fn a_direct_scan_over_the_watchdog_leaves_a_check_pending() {
    let root = definition("root", &wide(5_000, 1_999), &lookups(100, 1_999), BLOCK).replace(
        r#""representations":"#,
        r#""checks":{"extra":{
            "expr":"= lookup(t, [\"1\"], \"v\", \"exact\") == 1",
            "severity":"error","message":{"en":"Expected row 1"}}}, "representations":"#,
    );
    let diagnostics = derived_values(&root).unwrap_err();
    assert_eq!(diagnostics.len(), 1);
    let d = &diagnostics[0];
    assert!(d.pending && d.code.is_none(), "{d:?}");
    assert_eq!(d.path.as_deref(), Some("#/checks/extra"));
}

/// A watchdog that stops the derived values leaves no outcome of `ui`, which reads them. One that stops the
/// checks does.
#[test]
fn a_scan_watchdog_in_the_derived_values_leaves_no_ui() {
    let flex = |n: usize| {
        let root = definition("root", &wide(5_000, 1_999), &lookups(n, 1_999), BLOCK)
            .replace(
                r#""inputs": {"#,
                r#""inputs": {"a": {"type": "integer", "default": 1, "ui": {"visible": "=l0 < 0"}}, "#,
            )
            .replace(
                r#""representations":"#,
                r#""checks":{"extra":{
                    "expr":"= lookup(t, [\"1\"], \"v\", \"exact\") == 1",
                    "severity":"error","message":{"en":"Expected row 1"}}}, "representations":"#,
            );
        let flex = Document::load(&root)
            .expect("loads")
            .flex(&BTreeMap::new(), &[]);
        let d = &flex.diagnostics()[0];
        assert!(d.pending, "{d:?}");
        (d.path.clone().unwrap_or_default(), flex.ui().cloned())
    };
    let (path, ui) = flex(101);
    assert!(path.starts_with("#/derived/"), "{path}");
    assert_eq!(ui, None);
    let (path, ui) = flex(100);
    assert_eq!(path, "#/checks/extra");
    let a = Value::Object(BTreeMap::from([(
        "visible".to_string(),
        Value::Bool(false),
    )]));
    assert_eq!(ui, Some(BTreeMap::from([("a".to_string(), a)])));
}

#[test]
fn mixed_role_inline_and_packaged_lookup_tables_load_and_isolate_lookup_columns() {
    use ifcx_param::hash::value_digest;
    use ifcx_param::jcs::parse;
    let mixed_cols = r#"{
        "k": {"role": "lookup", "type": "string"},
        "w": {"role": "lookup", "type": "integer"},
        "p": {"role": "property", "type": "integer", "property": "Count", "uri": "https://example.org/p"},
        "art": {"role": "article"},
        "ean": {"role": "gtin"},
        "org": {"role": "gln"},
        "st": {"role": "status"},
        "from": {"role": "validFrom"},
        "to": {"role": "validTo"},
        "succ": {"role": "successor"},
        "txt": {"role": "text"}
    }"#;
    let mixed_rows = r#"{
        "r1": {
            "k": "A",
            "w": 42,
            "p": 7,
            "art": "ART-1",
            "ean": "4006381333931",
            "org": "4012345000009",
            "st": "discontinued",
            "from": "2024-02-29",
            "to": "2026-12-31",
            "succ": "r2",
            "txt": {"en": "Legacy row"}
        },
        "r2": {
            "k": "B",
            "w": 84,
            "p": 9,
            "art": "ART-2",
            "st": "active",
            "succ": "other#r1"
        }
    }"#;
    let tables =
        format!(r#"{{"t": {{"keys": ["k"], "columns": {mixed_cols}, "rows": {mixed_rows}}}}}"#);
    let reading_w =
        r#"{"out": {"type": "integer", "expr": "= lookup(t, [\"A\"], \"w\", \"exact\")"}}"#;
    let doc = Document::load(&definition("mixed", &tables, reading_w, &reading(&["out"])))
        .expect("loads");
    let flex = doc.flex(&BTreeMap::new(), &[]);
    assert!(flex.evaluation().is_some(), "{:?}", flex.diagnostics());

    // Non-lookup columns in a mixed table cannot be read via lookup().
    for col in ["p", "art", "st"] {
        let derived = format!(
            r#"{{"out": {{"type": "integer", "expr": "= lookup(t, [\"A\"], \"{col}\", \"exact\")"}}}}"#
        );
        assert!(
            Document::load(&definition("mixed", &tables, &derived, &reading(&["out"]))).is_err(),
            "column {col} should not be readable via lookup()"
        );
    }

    // A pinned lookup package may also carry mixed metadata columns.
    let pkg = format!(
        r#"{{"form":"canonical","kind":"package","id":"example.org/test/mixed-pkg","version":"1.0.0","language":"ifcx-param/1.0","for":"example.org/test/item","licence":"CC0-1.0","outputGrant":"ifcx-param-output-1.0","keys":["k"],"columns":{mixed_cols},"rows":{mixed_rows}}}"#
    );
    let digest = value_digest(&parse(&pkg).unwrap()).unwrap();
    let pkg_tables =
        format!(r#"{{"t":{{"package":"example.org/test/mixed-pkg@1.0.0","digest":"{digest}"}}}}"#);
    let root = definition("item", &pkg_tables, reading_w, &reading(&["out"]));
    let doc = load(&root, &[("mixed-pkg", pkg)]).expect("mixed package loads");
    let flex = doc.flex(&BTreeMap::new(), &[]);
    assert!(flex.evaluation().is_some(), "{:?}", flex.diagnostics());
}

#[test]
fn mixed_role_lookup_table_rejects_invalid_keys_roles_and_cells() {
    let base_cols = r#"{
        "k": {"role": "lookup", "type": "string"},
        "p": {"role": "property", "type": "integer", "property": "Count", "uri": "https://example.org/p"},
        "art": {"role": "article"},
        "st": {"role": "status"},
        "from": {"role": "validFrom"},
        "succ": {"role": "successor"},
        "txt": {"role": "text"}
    }"#;
    let load_err = |tables: &str| {
        Document::load(&definition("badmixed", tables, "{}", BLOCK))
            .unwrap_err()
            .into_iter()
            .map(|e| format!("{e:?}"))
            .collect::<Vec<_>>()
    };

    for bad_key in ["p", "art"] {
        let tables =
            format!(r#"{{"t": {{"keys": ["{bad_key}"], "columns": {base_cols}, "rows": {{}}}}}}"#);
        let errs = load_err(&tables);
        assert!(
            errs.iter().any(|e| e.contains("#/tables/t/keys/0")),
            "{errs:?}"
        );
    }

    // `i` is an input column that names no input; one that does loads beside a lookup column
    // (`mixed_inline_tables_load` in tests/package.rs).
    let mixed_input = r#"{"t": {"keys": ["k"], "columns": {"k": {"role": "lookup", "type": "string"}, "i": {"role": "input"}}, "rows": {}}}"#;
    let errs = load_err(mixed_input);
    assert!(
        errs.iter().any(|e| e.contains("#/tables/t/columns/i")),
        "{errs:?}"
    );

    let bad_cells = [
        (
            r#"{"r1": {"k": "A", "p": "not-an-int"}}"#,
            "#/tables/t/rows/r1/p",
        ),
        (
            r#"{"r1": {"k": "A", "st": "pending"}}"#,
            "#/tables/t/rows/r1/st",
        ),
        (
            r#"{"r1": {"k": "A", "from": "2026-02-29"}}"#,
            "#/tables/t/rows/r1/from",
        ),
        (
            r#"{"r1": {"k": "A", "from": "2026/01/01"}}"#,
            "#/tables/t/rows/r1/from",
        ),
        (
            r#"{"r1": {"k": "A", "succ": "missing"}}"#,
            "#/tables/t/rows/r1/succ",
        ),
        (r#"{"r1": {"k": "A", "art": 42}}"#, "#/tables/t/rows/r1/art"),
        (
            r#"{"r1": {"k": "A", "txt": "plain"}}"#,
            "#/tables/t/rows/r1/txt",
        ),
        (
            r#"{"r1": {"k": "A", "txt": {"q": "1", "u": "m"}}}"#,
            "#/tables/t/rows/r1/txt",
        ),
        (
            r#"{"r1": {"k": "A", "txt": {"enum": "E", "member": "a"}}}"#,
            "#/tables/t/rows/r1/txt",
        ),
        (
            r##"{"r1": {"k": "A", "succ": "#r1"}}"##,
            "#/tables/t/rows/r1/succ",
        ),
        (
            r##"{"r1": {"k": "A", "succ": "pkg#"}}"##,
            "#/tables/t/rows/r1/succ",
        ),
    ];
    for (rows, want_path) in bad_cells {
        let tables =
            format!(r#"{{"t": {{"keys": ["k"], "columns": {base_cols}, "rows": {rows}}}}}"#);
        let errs = load_err(&tables);
        assert!(
            errs.iter().any(|e| e.contains(want_path)),
            "{want_path} not in {errs:?}"
        );
    }
}
