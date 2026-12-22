// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The bound on a frame's orthogonality (`spec/transforms-identity.md`, Validity), through the
//! expression language: axes a definition builds with `sin` and `cos` evaluate, and skewed ones
//! do not. The vectors in `transforms.json` hold the bound itself.

mod common;

use common::{get, items, number};
use ifcx_param::definition::Failure;
use ifcx_param::jcs::{parse, Value};

const DEG: f64 = 0.017453292519943295;

/// A definition of three angles whose one block has the `at` given.
fn placed(at: &str) -> String {
    let angle = r#"{"type": "angle", "default": {"q": "0", "u": "rad"}}"#;
    format!(
        r#"{{"form": "source", "kind": "definition", "id": "example.org/test/turned",
        "version": "1.0.0", "language": "ifcx-param/1.0", "class": "IfcBuildingElementProxy",
        "inputs": {{"a": {angle}, "b": {angle}, "c": {angle}}},
        "representations": [{{"identifier": "Body", "ops": [{{"op": "block", "at": {at},
            "x": "= [0 m, 1 m]", "y": "= [0 m, 1 m]", "z": "= [0 m, 1 m]"}}]}}]}}"#
    )
}

/// `axis` · `refDirection` of the block's frame at each triple of angles, all of which evaluate.
fn dots(at: &str, angles: impl Iterator<Item = [f64; 3]>) -> Vec<f64> {
    let doc = common::load(&placed(at), &[]).expect("loads");
    let vector =
        |frame: &Value, m: &str| -> Vec<f64> { items(get(frame, m)).iter().map(number).collect() };
    angles
        .map(|[a, b, c]| {
            let values = [("a", a), ("b", b), ("c", c)]
                .map(|(k, v)| (k.to_string(), Value::Number(v)))
                .into();
            let eval = doc
                .definition()
                .evaluate(&values, &[])
                .unwrap_or_else(|f| panic!("{a}, {b}, {c}: {f:?}"));
            let records = eval.records();
            let body = get(&records, "representations").and_then(|r| get(r, "Body"));
            let frame = &items(get(&items(body)[0], "frames"))[0];
            let (z, x) = (vector(frame, "axis"), vector(frame, "refDirection"));
            (z[0] * x[0] + z[1] * x[1]) + z[2] * x[2]
        })
        .collect()
}

/// Angles in up to `turns` turns either way, the same on every target.
fn angles(turns: f64) -> impl Iterator<Item = [f64; 3]> {
    let mut state = 1_u64;
    let mut angle = move || {
        state = state * 48_271 % 2_147_483_647;
        (state as f64 / 2_147_483_647.0 - 0.5) * (720.0 * turns) * DEG
    };
    (0..2_000).map(move |_| [angle(), angle(), angle()])
}

/// Three turns multiplied out leave an a · r that is not 0 for many angles: the exact test
/// refused those frames.
#[test]
fn axes_multiplied_out_from_turns_evaluate() {
    let at = r#"{"axis": "= [cos(a) * sin(b) * cos(c) + sin(a) * sin(c), sin(a) * sin(b) * cos(c) - cos(a) * sin(c), cos(b) * cos(c)]",
        "refDirection": "= [cos(a) * cos(b), sin(a) * cos(b), -sin(b)]"}"#;
    let dots = dots(at, angles(20.0));
    assert!(dots.iter().filter(|d| **d != 0.0).count() > 500);
}

/// Axes at an angle and at that angle `+ 90 deg`: the sum rounds by more for a larger angle, and
/// the bound allows it for 20 turns either way.
#[test]
fn axes_a_quarter_turn_apart_evaluate_within_twenty_turns() {
    let at = r#"{"axis": "= [cos(a), sin(a), 0]", "refDirection": "= [cos(a + 90 deg), sin(a + 90 deg), 0]"}"#;
    let dots = dots(at, angles(20.0));
    let ulps = |d: &f64| d.abs() / f64::EPSILON;
    assert!(dots.iter().map(ulps).fold(0.0, f64::max) > 16.0);
}

/// An angle off by 0.001 deg is `frameAxis` at `refDirection`.
#[test]
fn a_skew_of_a_thousandth_of_a_degree_is_an_error() {
    let at = r#"{"axis": "= [cos(a), sin(a), 0]", "refDirection": "= [cos(a + 90.001 deg), sin(a + 90.001 deg), 0]"}"#;
    let values = parse(r#"{"a": 0.5, "b": 0, "c": 0}"#).unwrap();
    let Value::Object(values) = values else {
        panic!("an object")
    };
    let doc = common::load(&placed(at), &[]).expect("loads");
    match doc.definition().evaluate(&values, &[]) {
        Err(Failure::Evaluation { code, path, .. }) => assert_eq!(
            (code, path.as_str()),
            ("frameAxis", "#/representations/0/ops/0/at/refDirection")
        ),
        other => panic!("{:?}", other.map(|_| "evaluates")),
    }
}
