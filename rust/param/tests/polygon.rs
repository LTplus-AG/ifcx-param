// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `polygon` profiles end to end: load, evaluation and bake against the reference tool's
//! vectors in `spec/vectors/meshes.json`, the load rules, and the kernel-steps watchdog.

mod common;

use common::{canon, get, items, text};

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

fn number(v: &Value) -> f64 {
    match v {
        Value::String(s) => s.parse().expect("a number"),
        Value::Number(x) => *x,
        other => panic!("not a number: {other:?}"),
    }
}

fn pairs(v: Option<&Value>) -> Vec<[f64; 2]> {
    items(v)
        .iter()
        .map(|p| match items(Some(p)) {
            [a, b] => [number(a), number(b)],
            _ => panic!("a 2D point"),
        })
        .collect()
}

/// A vector frame as an `at`.
fn at(frame: &Value) -> String {
    let vector =
        |k: &str, metres: bool| list(items(get(frame, k)).iter().map(|v| lit(number(v), metres)));
    format!(
        r#"{{"origin": {}, "axis": {}, "refDirection": {}}}"#,
        vector("origin", true),
        vector("axis", false),
        vector("refDirection", false)
    )
}

fn polygon_cases(list: &str) -> Vec<Value> {
    let vectors = parse(include_str!("../../../spec/vectors/meshes.json")).expect("parses");
    items(get(&vectors, list))
        .iter()
        .filter(|c| {
            let op = get(c, "op").expect("op");
            text(get(op, "op").expect("op")) == "extrude"
                && get(op, "profile").and_then(|p| get(p, "op")).map(text) == Some("polygon")
        })
        .cloned()
        .collect()
}

fn evaluate(text: &str) -> Result<ifcx_param::definition::Evaluation, Failure> {
    let def = Definition::load(text).expect("loads");
    let values = [("mat".to_string(), parse(r#"{"ref": "m"}"#).unwrap())].into();
    def.evaluate(&values, &[])
}

/// Every polygon mesh case of the reference tool, loaded, evaluated and baked: the same points,
/// placed and rounded, and the same triangles.
#[test]
fn polygon_vectors_bake_as_the_reference_tool() {
    let cases = polygon_cases("cases");
    assert!(cases.len() >= 5);
    for case in &cases {
        let name = text(get(case, "name").expect("name"));
        let op = get(case, "op").expect("op");
        let frames = items(get(case, "frames"));
        assert!(frames.len() <= 1, "{name}: one frame at most");
        let polygon = points(&pairs(get(op, "profile").and_then(|p| get(p, "points"))));
        let at = frames.first().map(at);
        let depth = number(get(op, "depth").expect("depth"));
        let doc = definition(&[extrude("e", depth, &polygon, at.as_deref())]);
        let bake = evaluate(&doc)
            .expect("evaluates")
            .bake(&mut Rules)
            .expect("bakes");
        let mesh = &bake.children()["Body"].attributes["usd::usdgeom::mesh"];
        let got: Vec<f64> = items(get(mesh, "points"))
            .iter()
            .flat_map(|p| items(Some(p)).iter().map(number))
            .collect();
        let want: Vec<f64> = items(get(case, "points"))
            .iter()
            .flat_map(|p| items(Some(p)).iter().map(number))
            .collect();
        assert_eq!(got, want, "{name}");
        let got: Vec<f64> = items(get(mesh, "faceVertexIndices"))
            .iter()
            .map(number)
            .collect();
        let want: Vec<f64> = items(get(case, "faceVertexIndices"))
            .iter()
            .map(number)
            .collect();
        assert_eq!(got, want, "{name}");
    }
}

/// Every polygon error case of the reference tool raises its registry code at `points`.
#[test]
fn polygon_error_vectors_raise_their_codes() {
    let cases = polygon_cases("errors");
    assert!(cases.len() >= 8);
    for case in &cases {
        let name = text(get(case, "name").expect("name"));
        let op = get(case, "op").expect("op");
        let polygon = points(&pairs(get(op, "profile").and_then(|p| get(p, "points"))));
        let doc = definition(&[extrude("e", 1.0, &polygon, None)]);
        let want = match text(get(case, "error").expect("error")) {
            "point not finite" => "nonFinite",
            _ => "polygon",
        };
        match evaluate(&doc) {
            Err(Failure::Evaluation { code, path, .. }) => {
                assert_eq!(code, want, "{name}");
                assert_eq!(path, "#/representations/0/ops/0/profile/points", "{name}");
            }
            other => panic!("{name}: {other:?}"),
        }
    }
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
    let comb = |n: usize| -> Vec<[f64; 2]> {
        (0..n)
            .map(|k| [k as f64, if k % 2 == 0 { 0.0 } else { 1.0 }])
            .collect()
    };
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
    match evaluate(&definition(&ops(3))) {
        Err(f @ Failure::Pending { .. }) => {
            assert_eq!(
                f,
                Failure::Pending {
                    path: "#/representations/0/ops/2/profile/points".into()
                }
            );
            assert_eq!(f.marker(), None);
        }
        other => panic!("{other:?}"),
    }
}
