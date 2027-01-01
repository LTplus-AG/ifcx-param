// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `interface.voids` (`spec/cuts.md`, Voids): the children a definition bakes for its voids, when they are
//! evaluated, and the one kernel call of a void of several solids.

mod common;

use common::{closed, evaluate, volume, Boxes, NoKernel, Scripted};
use ifcx_param::definition::{BakeError, Evaluation};
use ifcx_param::kernel::KernelFailure;

/// A block between these corners, in metres, with `more` members.
fn block(id: &str, [x, y, z]: [[&str; 2]; 3], more: &str) -> String {
    let [x, y, z] = [x, y, z].map(|[a, b]| format!(r#"["= {a}", "= {b}"]"#));
    format!(r#"{{"id": "{id}", "op": "block", "x": {x}, "y": {y}, "z": {z}{more}}}"#)
}

/// A 1.1 definition with a leaf as its `Body`, an integer `n` and these voids.
fn door(voids: &str) -> String {
    let leaf = block(
        "leaf",
        [["0 m", "1 m"], ["0 m", "0.1 m"], ["0 m", "2 m"]],
        "",
    );
    format!(
        r#"{{"form": "source", "kind": "definition", "id": "example.org/test/door", "version": "1.0.0",
        "language": "ifcx-param/1.1", "class": "IfcDoor", "inputs": {{"n": {{"type": "integer", "default": 1}}}},
        "representations": [{{"identifier": "Body", "ops": [{leaf}]}}], "interface": {{"voids": {{{voids}}}}}}}"#
    )
}

fn names(e: &Evaluation, kernel: &mut Boxes) -> Vec<String> {
    let bake = e.bake(kernel).expect("bakes");
    bake.children().keys().cloned().collect()
}

const HOLE: [[&str; 2]; 3] = [["0 m", "1 m"], ["-0.01 m", "0.31 m"], ["0 m", "2 m"]];
const SILL: [[&str; 2]; 3] = [
    ["-0.5 m", "1.5 m"],
    ["-0.01 m", "0.31 m"],
    ["-0.5 m", "0.5 m"],
];

/// One void is `Void` whatever its id and its form, invisible, without a material and without a kernel call.
#[test]
fn one_void_is_one_invisible_child() {
    let one = format!(r#""hole": {}"#, block("h", HOLE, ""));
    let list = format!(r#""hole": [{}]"#, block("h", HOLE, ""));
    let bakes = [one, list].map(|voids| {
        let e = evaluate(&door(&voids), &[], "{}").expect("evaluates");
        e.bake(&mut NoKernel).expect("bakes")
    });
    let void = &bakes[0].children()["Void"];
    assert!(void.envelope && void.inherits.is_empty());
    assert!((volume(&void.mesh) / 6.0 - 0.64).abs() < 1e-12);
    let visibility = &void.to_attributes()["usd::usdgeom::visibility"];
    assert_eq!(common::canon(visibility), r#"{"visibility":"invisible"}"#);
    assert_eq!(bakes[0].children()["Void"], bakes[1].children()["Void"]);
    assert!(!bakes[0].children()["Body"].envelope);
}

/// The names go by what is declared: with two voids each has its id, also when one of them draws nothing.
#[test]
fn several_voids_are_named_by_their_ids() {
    let off = block("s", SILL, r#", "when": "= n > 1""#);
    let voids = format!(r#""sill": {off}, "hole": {}"#, block("h", HOLE, ""));
    let evaluated = |values: &str| evaluate(&door(&voids), &[], values).expect("evaluates");
    let mut kernel = Boxes::default();
    assert_eq!(names(&evaluated("{}"), &mut kernel), ["Body", "Void.hole"]);
    let both = ["Body", "Void.hole", "Void.sill"];
    assert_eq!(names(&evaluated(r#"{"n": 2}"#), &mut kernel), both);
    assert!(kernel.calls.is_empty());
}

/// Two solids of one void that overlap are one closed solid, by one `union` in record order; a third that is switched off
/// is not in the call.
#[test]
fn the_solids_of_a_void_are_united() {
    let off = block("o", SILL, r#", "when": "= false""#);
    let (hole, sill) = (block("h", HOLE, ""), block("s", SILL, ""));
    let e = evaluate(
        &door(&format!(r#""a": [{hole}, {off}, {sill}]"#)),
        &[],
        "{}",
    );
    let e = e.expect("evaluates");
    let mut kernel = Boxes::default();
    let bake = e.bake(&mut kernel).expect("bakes");
    let [(name, operands)] = &kernel.calls[..] else {
        panic!("{} calls", kernel.calls.len());
    };
    let volumes: Vec<f64> = operands
        .iter()
        .map(|m| (volume(m) / 6.0 * 1e6).round())
        .collect();
    assert_eq!((*name, volumes), ("union", vec![640_000.0, 640_000.0]));
    // 1 × 0.32 × 2 and 2 × 0.32 × 1, which share 1 × 0.32 × 0.5.
    let void = &bake.children()["Void"].mesh;
    assert!(closed(void));
    assert!((volume(void) / 6.0 - 1.12).abs() < 1e-12);

    for (failure, want) in [
        (
            KernelFailure::Rejected("no".into()),
            BakeError::Rejected {
                path: "#/interface/voids/a".into(),
                reason: "no".into(),
            },
        ),
        (
            KernelFailure::Pending,
            BakeError::Pending {
                path: "#/interface/voids/a".into(),
            },
        ),
    ] {
        assert_eq!(e.bake(&mut Scripted::new([Err(failure)])), Err(want));
    }
}

/// A void fails the instance at its own path, after the representations.
#[test]
fn a_void_that_fails_fails_the_instance() {
    let thin = [["0 m", "n * 0 m"], HOLE[1], HOLE[2]];
    let voids = format!(r#""a": [{}]"#, block("h", thin, ""));
    let failed = evaluate(&door(&voids), &[], "{}").expect_err("an empty interval");
    let shown = failed.to_string();
    assert!(
        shown.contains("interval") && shown.contains("#/interface/voids/a/0/x"),
        "{shown}"
    );
}
