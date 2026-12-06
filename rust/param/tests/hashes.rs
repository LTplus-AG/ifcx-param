// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The hash and record vectors (`spec/hashes-records.md`) against this crate: every stated
//! preimage canonicalises to its stated bytes under `ifcx_param::jcs`, a second RFC 8785
//! canonicaliser beside the Node one that built them, and every `sin`, `cos`, `tan` and `atan2`
//! value the worked records read (today only the elbow's `tan`) is the reference math library's,
//! bit for bit. Node checks the SHA-256 digests.

use ifcx_param::jcs::{canonical_string, parse, Value};
use ifcx_param::math;

const HASHES: &str = include_str!("../../../spec/vectors/hashes.json");
const RECORDS: &str = include_str!("../../../spec/vectors/records.json");

fn member<'a>(v: &'a Value, key: &str) -> Option<&'a Value> {
    match v {
        Value::Object(m) => m.get(key),
        _ => None,
    }
}

/// A member that is a string; vector members such as a catalog's `text` may be objects.
fn string(v: Option<&Value>) -> Option<&str> {
    match v {
        Some(Value::String(s)) => Some(s),
        _ => None,
    }
}

fn canon(v: &Value) -> String {
    canonical_string(v).expect("a preimage serialises")
}

/// Walks the file and checks every object that states bytes; returns how many it checked.
fn check(v: &Value, at: &str) -> usize {
    let mut n = 0;
    match v {
        Value::Object(m) => {
            if let Some(bytes) = string(member(v, "bytes")) {
                if let Some(pre) = member(v, "preimage") {
                    assert_eq!(canon(pre), bytes, "{at}: preimage bytes");
                    n += 1;
                }
                if let Some(src) = string(member(v, "json")) {
                    assert_eq!(canon(&parse(src).unwrap()), bytes, "{at}: json bytes");
                    n += 1;
                }
            }
            if let (Some(src), Some(Value::Bool(canonical))) =
                (string(member(v, "text")), member(v, "canonical"))
            {
                let is = canon(&parse(src).unwrap()) == src;
                assert_eq!(is, *canonical, "{at}: canonical flag");
                n += 1;
            }
            for (k, x) in m {
                n += check(x, &format!("{at}/{k}"));
            }
        }
        Value::Array(a) => {
            for (i, x) in a.iter().enumerate() {
                n += check(x, &format!("{at}/{i}"));
            }
        }
        _ => {}
    }
    n
}

#[test]
fn preimages_canonicalise_to_their_bytes() {
    let n = check(&parse(HASHES).unwrap(), "hashes.json");
    assert!(n > 50, "hashes.json looks truncated: {n} cases");
}

#[test]
fn record_trig_is_the_reference_library() {
    let doc = parse(RECORDS).unwrap();
    let Some(Value::Array(trig)) = member(&doc, "trig") else {
        panic!("no trig list")
    };
    assert!(!trig.is_empty());
    for t in trig {
        let num = |k| -> f64 { string(member(t, k)).unwrap().parse().unwrap() };
        let (x, want) = (num("x"), num("result"));
        let got = match string(member(t, "fn")) {
            Some("sin") => math::sin(x),
            Some("cos") => math::cos(x),
            Some("tan") => math::tan(x),
            Some("atan2") => math::atan2(num("y"), x),
            f => panic!("no function {f:?}"),
        };
        assert_eq!(
            got.to_bits(),
            want.to_bits(),
            "{x}: got {got}, the vector says {want}"
        );
    }
}
