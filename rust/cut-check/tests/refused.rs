// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The cuts of `refused.json`, which the kernel refuses, and one that it may refuse or cut (README.md, What the kernel refuses).

use ifcx_param::kernel::{Kernel, KernelFailure, Mesh};
use ifcx_param_cut_check::solid::Solid;
use ifcx_param_cut_check::{compare, IfcLite, Random, NOT_CLOSED};
use serde_json::Value;

fn mesh(v: &Value) -> Mesh {
    let rows = |key: &str| v[key].as_array().expect("a list").iter();
    Mesh {
        points: rows("points")
            .map(|p| [0, 1, 2].map(|i| p[i].as_f64().expect("a number")))
            .collect(),
        triangles: rows("triangles")
            .map(|t| [0, 1, 2].map(|i| t[i].as_u64().expect("an index") as u32))
            .collect(),
    }
}

fn volume(mesh: &Mesh) -> f64 {
    let six = mesh.triangles.iter().map(|t| {
        let [[a, b, c], [d, e, f], [g, h, i]] = t.map(|i| mesh.points[i as usize]);
        a * (e * i - f * h) - b * (d * i - f * g) + c * (d * h - e * g)
    });
    six.sum::<f64>() / 6.0
}

/// The convex solid that `mesh` bounds.
fn solid(mesh: &Mesh) -> Solid {
    let corners = |t: &[u32; 3]| t.iter().map(|i| mesh.points[*i as usize]).collect();
    Solid {
        faces: mesh.triangles.iter().map(corners).collect(),
    }
}

#[test]
fn wall_1606_is_cut_exactly_or_refused() {
    let file: Value = serde_json::from_str(include_str!("../wall-1606.json")).expect("JSON");
    let case = &file["cases"][0];
    let first = mesh(&case["first"]);
    let others = case["others"].as_array().expect("others").iter().map(mesh);
    let others: Vec<Mesh> = others.collect();
    let (host, voids) = (
        [solid(&first)],
        others.iter().map(solid).collect::<Vec<_>>(),
    );
    // The two answers agree on what is right.
    let want = case["volume"].as_f64().expect("a volume");
    let pieces = host[0].without(&voids.iter().collect::<Vec<_>>());
    assert!((pieces.iter().map(Solid::volume).sum::<f64>() - want).abs() < 1e-5);
    match IfcLite::default().difference(&first, &others) {
        Err(KernelFailure::Rejected(why)) => assert_eq!(why, NOT_CLOSED),
        Err(why) => panic!("{why:?}"),
        Ok(left) => {
            let seen = compare(&left, &host, &voids, &mut Random::new(1606, 0));
            seen.unwrap_or_else(|why| panic!("it is cut wrong: {why}"));
            assert!((volume(&left) - want).abs() < 1e-4);
        }
    }
}

#[test]
fn the_listed_cuts_are_refused() {
    let file: Value = serde_json::from_str(include_str!("../refused.json")).expect("JSON");
    for case in file["cases"].as_array().expect("cases") {
        let (name, want) = (&case["name"], &case["volume"]);
        let first = mesh(&case["first"]);
        let others: Vec<Mesh> = case["others"]
            .as_array()
            .expect("others")
            .iter()
            .map(mesh)
            .collect();
        match IfcLite::default().difference(&first, &others) {
            Err(KernelFailure::Rejected(why)) => assert_eq!(why, NOT_CLOSED, "{name}"),
            Err(why) => panic!("{name}: {why:?}"),
            Ok(left) => panic!(
                "{name} is no longer refused, its volume is {} of {want}: take it off",
                volume(&left)
            ),
        }
    }
}
