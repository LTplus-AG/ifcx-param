// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The conformance runner over every file of `spec/vectors`.
//!
//! `VECTORS` registers each file with its kind; `every_vector_file_is_registered` fails on a file
//! it does not list. The files are read at compile time, so the run works on wasm32-wasip1
//! without file access. `cargo test --test conformance -- --nocapture` prints the summary.

use ifcx_param::conformance::{run, Kind};

macro_rules! vectors {
    ($(($file:literal, $kind:ident, $floor:literal)),* $(,)?) => {
        &[$(($file, Kind::$kind, $floor, include_str!(concat!("../../../spec/vectors/", $file)))),*]
    };
}

/// Every vector file: its name, its kind, and the fewest cases that must pass, so a case this
/// crate decided cannot fall back to not yet decidable unnoticed.
const VECTORS: &[(&str, Kind, usize, &str)] = vectors![
    ("builtins.json", Expressions, 24),
    ("identity.json", Identity, 0),
    ("lowering.json", Lowering, 220),
    ("meshes.json", Meshes, 0),
    ("numerics.json", Expressions, 75),
    ("resolution.json", Resolution, 0),
    ("transforms.json", Transforms, 0),
];

#[test]
fn conformance_vectors() {
    let mut failures = Vec::new();
    for &(file, kind, floor, source) in VECTORS {
        let report = match run(kind, source) {
            Ok(r) => r,
            Err(e) => {
                failures.push(format!("{file}: {e}"));
                continue;
            }
        };
        let tally = report.tally();
        println!("{file:<16} {tally}");
        failures.extend(report.failures().into_iter().map(|f| format!("{file} {f}")));
        if tally.pass < floor {
            failures.push(format!(
                "{file}: {} cases pass, at least {floor} must",
                tally.pass
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[cfg(not(target_os = "wasi"))]
#[test]
fn every_vector_file_is_registered() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../spec/vectors");
    let mut on_disk: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    on_disk.sort();
    let listed: Vec<&str> = VECTORS.iter().map(|&(name, ..)| name).collect();
    assert_eq!(
        listed, on_disk,
        "register every file of spec/vectors in VECTORS with its kind"
    );
}
