// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `limitValueBytes` counts what the `sourceHash` preimages hold as `values` of the shared children,
//! whatever the types of the inputs, and as keys of `uses` and `packages` (`spec/limits.md`, Counting
//! values and use sites). `file-limits.json` has the same limit for a string, a material, a slot value
//! and the keys.

mod common;

use common::{canon, entries, get, load, resolver, slot_value, ZEROS};
use ifcx_param::definition::{Evaluation, Failure};
use ifcx_param::hash::digest;
use ifcx_param::jcs::{parse, Value};

const LIMIT: usize = 16_777_216;

fn definition(name: &str, inputs: &str, ops: &str) -> String {
    format!(
        r#"{{"form": "source", "kind": "definition", "id": "example.org/test/{name}",
        "version": "1.0.0", "language": "ifcx-param/1.0", "class": "IfcWall",
        "enums": {{"Hand": ["left", "right"]}}, "inputs": {{{inputs}}},
        "representations": [{{"identifier": "Body", "ops": [{ops}]}}]}}"#
    )
}

fn using(id: &str, name: &str, shared: bool, values: &str) -> String {
    format!(
        r#"{{"op": "use", "id": "{id}", "shared": {shared}, "values": {{{values}}},
        "ref": {{"definition": "example.org/test/{name}@1.0.0", "digest": "{ZEROS}"}}}}"#
    )
}

/// The bytes of the keys of `uses` and `packages` of `evaluated`, and of those and `values` over its
/// shared children, at any depth.
fn value_bytes(evaluated: &Evaluation) -> usize {
    let preimage = evaluated.source_preimage();
    let maps = ["uses", "packages"].map(|name| entries(get(preimage, name)));
    let keys = maps.iter().flatten();
    let keys: usize = keys
        .map(|(key, _)| canon(&Value::String(key.to_string())).len())
        .sum();
    let children = evaluated.shared_children().values();
    let children: usize = children
        .map(|(_, child)| {
            let values = get(child.source_preimage(), "values").expect("values");
            canon(values).len() + value_bytes(child)
        })
        .sum();
    keys + children
}

/// A child with an input of each type, some bound and some at their default, a slot value nested in
/// another and characters that JSON escapes. The shared child of a shared one counts too, and so does
/// one below a non-shared use. Each reads a data package, as does a use that is not shared.
#[test]
fn the_limit_counts_the_values_of_every_type() {
    const SLOT: &str = r#"{"slot": {"class": "IfcWall", "requires": {}}}"#;
    let fits = slot_value("inner", r#"{"d": {"q": "250", "u": "mm"}, "n": 7}"#);
    let every = format!(
        r#""count": {{"type": "integer", "default": 12}},
        "depth": {{"type": "length", "default": {{"q": "125", "u": "mm"}}}},
        "flag": {{"type": "boolean", "default": true}},
        "hand": {{"type": {{"enum": "Hand"}}, "default": {{"enum": "Hand", "member": "left"}}}},
        "long": {{"type": "material", "scope": "instance", "default": {{"uri": "https://example.org/a"}}}},
        "own": {{"type": "material", "scope": "instance", "default": {{"uri": "https://example.org/b"}}}},
        "preset": {{"type": {SLOT}, "default": {fits}}},
        "slot": {{"type": {SLOT}, "optional": true}},
        "text": {{"type": "string", "scope": "instance", "default": "\u00e9"}},
        "unset": {{"type": "length", "optional": true}}"#
    );
    let inner = r#""d": {"type": "length", "default": {"q": "1", "u": "m"}},
        "n": {"type": "integer", "default": 0}"#;
    let outer = format!(
        r#""s": {{"type": {SLOT}, "optional": true}},
        "t": {{"type": "string", "scope": "instance", "default": ""}}, {inner}"#
    );
    let set = r#""count": "= 3 * count", "depth": "= depth / 3", "hand": "= hand",
        "slot": "= slot", "text": "= text""#;
    let filled = r#""long": "= long""#;
    let deeper = using("deep", "leaf", true, set);
    let package = r#"{"form": "canonical", "kind": "package", "id": "example.org/test/data",
        "version": "1.0.0", "language": "ifcx-param/1.0", "for": "example.org/test/leaf",
        "licence": "CC0-1.0", "outputGrant": "ifcx-param-output-1.0", "keys": ["k"],
        "columns": {"k": {"role": "lookup", "type": "integer"}, "v": {"role": "lookup", "type": "integer"}},
        "rows": {"r": {"k": 1, "v": 1}}}"#;
    let package = canon(&parse(package).expect("JSON"));
    let tables = format!(
        r#""tables": {{"p": {{"package": "example.org/test/data@1.0.0", "digest": "{}"}}}}, "inputs""#,
        digest(package.as_bytes())
    );
    // Reads the package twice, which counts once.
    let reading = ["g", "h"].map(|id| {
        format!(
            r#"{{"op": "group", "id": "{id}", "when": "= lookup(p, [1], \"v\", \"exact\") == 1", "ops": []}}"#
        )
    });
    let leaf = definition("leaf", &every, &reading.join(", "));
    let bundle = [
        ("inner", definition("inner", inner, "")),
        ("outer", definition("outer", &outer, "")),
        ("leaf", leaf.replacen("\"inputs\"", &tables, 1)),
        ("data", package),
        ("mid", definition("mid", &every, &deeper)),
    ];
    let ops = [
        using("a", "mid", true, set),
        using("b", "mid", false, set),
        using("c", "leaf", true, filled),
        using("d", "leaf", false, set),
    ];
    let root = load(&definition("root", &every, &ops.join(", ")), &bundle).expect("loads");
    let resolve = resolver(&bundle);
    let nested = slot_value("inner", r#"{"d": 0.1, "n": 5}"#);
    // `n` more characters in the slot value, and `m` more in the material, which one
    // child alone takes.
    let evaluate = |n: usize, m: usize| {
        let (long, path) = ("x".repeat(n), "x".repeat(m));
        let slot = format!(r#"{{"d": 1e-7, "s": {nested}, "t": "\"\u0001\n😀\\{long}"}}"#);
        let given = format!(
            r#"{{"count": 4, "depth": 0.7, "hand": "right", "long": {{"ref": "m{path}"}}, "own": {{"ref": "o"}},
            "slot": {}, "text": "\"\u0001\n😀\\"}}"#,
            slot_value("outer", &slot)
        );
        let Value::Object(given) = parse(&given).expect("JSON") else {
            panic!("an object")
        };
        root.definition().evaluate_with(&given, &[], &resolve)
    };
    let bytes = |n, m| value_bytes(&evaluate(n, m).expect("evaluates"));
    let least = bytes(0, 0);
    let evaluated = evaluate(0, 0).expect("evaluates");
    let keys = |name| {
        let keys = entries(get(evaluated.source_preimage(), name)).into_iter();
        keys.map(|(key, _)| key.as_str()).collect::<Vec<_>>()
    };
    assert_eq!(keys("uses"), ["a", "b", "b/deep", "c", "d"]);
    assert_eq!(keys("packages"), ["d/p"]);
    // The slot value stands in three children, `a` and those below `a` and `b`.
    assert_eq!([bytes(1, 0), bytes(0, 1)], [least + 3, least + 1]);
    let (n, m) = ((LIMIT - least) / 3, (LIMIT - least) % 3);
    assert_eq!(bytes(n, m), LIMIT);
    let code = "limitValueBytes";
    assert_eq!(
        evaluate(n, m + 1).err(),
        Some(Failure::Limit { code }),
        "one byte more"
    );
}
