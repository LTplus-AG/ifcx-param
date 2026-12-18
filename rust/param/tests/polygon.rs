// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `polygon` profiles end to end: the record, the load rules, and the kernel-steps watchdog.
//! The conformance runner bakes the reference tool's vectors.

mod common;

use common::{canon, get, items};

use ifcx_param::definition::{Definition, Failure, LoadError};
use ifcx_param::jcs::{parse, Value};
use ifcx_param::kernel::{spec_mesh, Kernel, KernelFailure, Mesh, Outline};

struct Rules;

impl Kernel for Rules {
    fn extrude(&mut self, outline: &Outline, levels: [f64; 2]) -> Result<Mesh, KernelFailure> {
        spec_mesh(outline, levels)
    }
}

/// A canonical definition with a material input `mat` and these ops in `Body`.
fn definition(ops: &[String]) -> String {
    let text = format!(
        r#"{{"form": "canonical", "kind": "definition", "id": "example.org/test/polygon",
        "version": "1.0.0", "language": "ifcx-param/1.0",
        "inputs": {{"mat": {{"type": "material", "default": {{"uri": "https://example.org/m"}}}}}},
        "representations": [{{"identifier": "Body", "ops": [{}]}}]}}"#,
        ops.join(", ")
    );
    canon(&parse(&text).expect("test JSON"))
}

fn lit(x: f64, metres: bool) -> String {
    let unit = if metres { r#", {"m": 1}"# } else { "" };
    format!(r#"{{"op": "lit", "args": [{x:?}{unit}]}}"#)
}

fn list(items: impl IntoIterator<Item = String>) -> String {
    let items: Vec<String> = items.into_iter().collect();
    format!(r#"{{"op": "list", "args": [{}]}}"#, items.join(", "))
}

fn points(points: &[[f64; 2]]) -> String {
    list(points.iter().map(|p| list(p.map(|v| lit(v, true)))))
}

/// An `extrude` of a polygon, with an `at` when given.
fn extrude(id: &str, depth: f64, polygon: &str, at: Option<&str>) -> String {
    let at = at.map_or(String::new(), |a| format!(r#", "at": {a}"#));
    format!(
        r#"{{"op": "extrude", "id": "{id}", "material": {{"op": "ref", "args": ["mat"]}},
        "depth": {}, "profile": {{"op": "polygon", "points": {polygon}}}{at}}}"#,
        lit(depth, true)
    )
}

fn evaluate(text: &str) -> Result<ifcx_param::definition::Evaluation, Failure> {
    let def = Definition::load(text).expect("loads");
    let values = [("mat".to_string(), parse(r#"{"ref": "m"}"#).unwrap())].into();
    def.evaluate(&values, &[])
}

/// The record holds the outline: the closing point dropped, a clockwise polygon reversed.
#[test]
fn the_record_holds_the_outline() {
    let cw = points(&[[0.0, 0.0], [0.0, 2.0], [1.0, 2.0], [1.0, 0.0], [0.0, 0.0]]);
    let eval = evaluate(&definition(&[extrude("e", 1.0, &cw, None)])).expect("evaluates");
    let profile = get(eval.records(), "representations")
        .and_then(|r| get(r, "Body"))
        .and_then(|b| items(Some(b)).first())
        .and_then(|r| get(r, "profile"))
        .expect("a profile record");
    assert_eq!(
        canon(profile),
        r#"{"points":[[0,0],[1,0],[1,2],[0,2]],"profile":"polygon"}"#
    );
}

fn load_errors(text: &str) -> Vec<(&'static str, String)> {
    match Definition::load(text) {
        Err(errors) => errors
            .iter()
            .map(|e| match e {
                LoadError::Invalid { code, path, .. } => (*code, path.clone()),
                other => panic!("{other:?}"),
            })
            .collect(),
        Ok(_) => panic!("loads"),
    }
}

#[test]
fn polygon_load_rules() {
    let path = "/representations/0/ops/0/profile/points".to_string();
    // limitPoints: the length of the list, a closing point included.
    let doc = |p: &[[f64; 2]]| definition(&[extrude("e", 1.0, &points(p), None)]);
    assert!(Definition::load(&doc(&comb(10_000))).is_ok());
    assert_eq!(
        load_errors(&doc(&comb(10_001))),
        [("limitPoints", path.clone())]
    );
    // Points of three coordinates, or of numbers that are not lengths.
    let three = list([list([lit(0.0, true), lit(0.0, true), lit(0.0, true)])]);
    let plain = list([list([lit(0.0, false), lit(0.0, false)])]);
    for bad in [three, plain, lit(1.0, true)] {
        let errors = load_errors(&definition(&[extrude("e", 1.0, &bad, None)]));
        assert_eq!(errors, [("load", path.clone())], "{bad}");
    }
    // A polygon has no `origin`.
    let square = points(&[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0]]);
    let with_origin = extrude("e", 1.0, &square, None).replace(
        r#""op": "polygon","#,
        &format!(r#""op": "polygon", "origin": {},"#, points(&[[0.0, 0.0]])),
    );
    let errors = load_errors(&definition(&[with_origin]));
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].1, "/representations/0/ops/0/profile/origin");
}

/// A comb: points along y = 0 and teeth of height 1 and 2.
fn comb(n: usize) -> Vec<[f64; 2]> {
    let w = (n - 2) as f64;
    let mut o = vec![[0.0, 0.0], [w, 0.0]];
    o.extend((0..n - 2).map(|k| [w - k as f64, if k % 2 == 0 { 2.0 } else { 1.0 }]));
    o
}

/// The watchdog is per instance: two combs of 3,000 points fit, a third trips it, and the
/// instance is pending at the polygon that tripped it, with no marker.
#[test]
fn the_watchdog_leaves_the_instance_pending() {
    let tooth = points(&comb(3_000));
    let ops = |n: usize| -> Vec<String> {
        (0..n)
            .map(|i| extrude(&format!("e{i}"), 1.0, &tooth, None))
            .collect()
    };
    let two = evaluate(&definition(&ops(2))).expect("two combs fit");
    two.bake(&mut Rules).expect("and bake");
    let f = evaluate(&definition(&ops(3))).expect_err("a third trips the watchdog");
    let path = "#/representations/0/ops/2/profile/points".to_string();
    assert_eq!(f, Failure::Pending { path });
    assert_eq!(f.marker(), None);
}
