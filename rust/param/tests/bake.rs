// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Baking and the derived record. The example carriers' meshes that follow the mesh rules of
//! `spec/ops.md` (Solids) check the crate's outlines, placement and rounding end to end. The pins
//! run on every CI target.

mod common;

use std::collections::BTreeMap;
use std::sync::OnceLock;

use common::{canon, entries, get, items, NoKernel};

use ifcx_param::definition::{
    check_ports, stale_marker, BakeError, Definition, Evaluation, Failure, LoadError, Stamp,
};
use ifcx_param::jcs::{parse, Value};

const CARRIERS: &[&str] = &[
    include_str!("../../../docs/examples/catalog-products.ifcx"),
    include_str!("../../../docs/examples/casement-in-wall.ifcx"),
];

/// Every node of the carriers, parsed once.
fn nodes() -> &'static [Value] {
    static NODES: OnceLock<Vec<Value>> = OnceLock::new();
    NODES.get_or_init(|| {
        CARRIERS
            .iter()
            .flat_map(|c| match get(&parse(c).expect("parses"), "data") {
                Some(Value::Array(a)) => a.clone(),
                _ => panic!("data"),
            })
            .collect()
    })
}

/// The definition the carriers embed under `pin`, `<id>@<version>`.
fn document(pin: &str) -> Value {
    let text = nodes()
        .iter()
        .filter_map(
            |n| match get(n, "attributes").and_then(|a| get(a, "ifcxparam::definition")) {
                Some(Value::String(t)) => Some(t.clone()),
                _ => None,
            },
        )
        .find(|t| {
            let d = parse(t).expect("parses");
            format!("{}@{}", text(get(&d, "id")), text(get(&d, "version"))) == pin
        })
        .expect("the carriers embed it");
    parse(&text).expect("parses")
}

fn load(doc: &Value) -> Definition {
    Definition::load(&canon(doc)).expect("loads")
}

/// The attributes of the node at `path`, merged over every entry for it.
fn attributes(path: &str) -> BTreeMap<String, Value> {
    let mut out = BTreeMap::new();
    for n in nodes() {
        if text(get(n, "path")) == path {
            if let Some(Value::Object(a)) = get(n, "attributes") {
                out.extend(a.clone());
            }
        }
    }
    out
}

/// A string's text, or empty for anything else.
fn text(v: Option<&Value>) -> &str {
    match v {
        Some(Value::String(s)) => s,
        _ => "",
    }
}

/// The sourceHash case `name` of `hashes.json`: its definition pin, `given` values and the
/// representations of its preimage's bake profile.
fn case(name: &str) -> (Value, BTreeMap<String, Value>, Vec<String>) {
    let hashes = parse(include_str!("../../../spec/vectors/hashes.json")).expect("parses");
    let Some(Value::Array(cases)) = get(&hashes, "sourceHash") else {
        panic!("sourceHash")
    };
    let case = cases
        .iter()
        .find(|c| text(get(c, "name")) == name)
        .expect("the case")
        .clone();
    let given = match get(&case, "given") {
        Some(Value::Object(m)) => m.clone(),
        _ => BTreeMap::new(),
    };
    let profile = match get(&case, "preimage")
        .and_then(|p| get(p, "bakeProfile"))
        .and_then(|b| get(b, "representations"))
    {
        Some(Value::Array(a)) => a.iter().map(|r| text(Some(r)).to_string()).collect(),
        _ => Vec::new(),
    };
    (case, given, profile)
}

/// The sourceHash case `name`, evaluated, its digest checked.
fn source_case(name: &str) -> Evaluation {
    let (case, given, profile) = case(name);
    let eval = load(&document(text(get(&case, "definition"))))
        .evaluate(&given, &profile)
        .expect("evaluates");
    assert_eq!(eval.source_hash(), text(get(&case, "digest")), "{name}");
    eval
}

/// The values and bake profile of the first handle of casement-in-wall.ifcx, for a node of its
/// own, which must state a material.
fn handle_values() -> (BTreeMap<String, Value>, Vec<String>) {
    let (_, mut given, profile) =
        case("generated child handle:sash1, handedness in context (casement-in-wall.ifcx)");
    let steel = parse(r#"{"ref": "0e9b6c4d-2f71-4a58-8d3e-6b1f0c7a9e25"}"#).expect("parses");
    given.insert("material".into(), steel);
    (given, profile)
}

/// The lever handles of casement-in-wall.ifcx, evaluated through their use site: the casement's own
/// `use` and slot, and the slot value of the window. The casement needs language 1.1, so a 1.0
/// definition holds the `use`, without the `emit` and the frame that only the casement can give.
/// The child's derived record is the stored one, its `sourceHash` included, which holds the
/// default material as its URI (`spec/value-resolution.md`, V5), and so are its `Body`, three
/// blocks baked by the mesh rules, and the node path. At a default URI the `Body` has no edge to a
/// material node.
#[test]
fn the_lever_handle_bakes_as_the_example() {
    let casement = document("example.org/windows/casement@2.0.0");
    let mut handle = find_use(&casement, "handle")
        .expect("the casement's use")
        .clone();
    let Value::Object(members) = &mut handle else {
        panic!("an op")
    };
    members.remove("emit").expect("a member of language 1.1");
    members.remove("at").expect("the casement's frame");
    let inputs = get(&casement, "inputs").expect("inputs");
    let holder = format!(
        r#"{{"form": "canonical", "kind": "definition", "id": "example.org/test/handle-holder",
        "version": "1.0.0", "language": "ifcx-param/1.0", "class": "IfcBuildingElementProxy",
        "inputs": {{"handleModel": {}}},
        "representations": [{{"identifier": "Body", "ops": [{}]}}]}}"#,
        canon(get(inputs, "handleModel").expect("the slot")),
        canon(&handle),
    );
    let lever = canon(&document("example.org/hardware/lever-handle@1.0.0"));
    let resolve = |pin: &str, _: &str| {
        (pin == "example.org/hardware/lever-handle@1.0.0").then(|| lever.clone())
    };
    let holder = canon(&parse(&holder).expect("parses"));
    let holder = Definition::load_with(&holder, &resolve).expect("loads");
    let key = "ifcxparam::slot::org.example::windows.casement::handleModel";
    let window = attributes("1ba1352c-f6a0-4b51-aebb-467acc43a45b");
    let slot = window.get(key).expect("the window's slot value").clone();
    let body = "9d4dccd7-ac59-5857-98db-af5e0308a39a";
    // Set on the window, and left at the slot's default.
    for given in [
        BTreeMap::from([("handleModel".into(), slot)]),
        BTreeMap::new(),
    ] {
        let root = holder
            .evaluate_with(&given, &["Body".into()], &resolve)
            .expect("evaluates");
        let bake = root.bake(&mut NoKernel).expect("bakes");
        let (_, child) = &root.shared_children()["handle"];
        let bake = &bake.shared_children()["handle"];
        let baked = &bake.children()["Body"];
        assert_eq!(
            canon(&Value::Object(baked.to_attributes())),
            canon(&Value::Object(attributes(body)))
        );
        assert_eq!(baked.path, body);
        for handle in [
            "c79d1f0d-8531-5a03-ac5b-b70f4e291478",
            "2a29978f-6164-515a-b6b3-3e7645ac839f",
        ] {
            let node = attributes(handle);
            let want = node.get("ifcxparam::derived").expect("a derived record");
            let stamp = Stamp {
                inputs_hash: text(get(want, "inputsHash")),
                evaluator: text(get(want, "evaluator")),
            };
            assert_eq!(canon(&child.derived(bake, stamp)), canon(want), "{handle}");
        }
    }
    let edges = nodes()
        .iter()
        .filter(|n| text(get(n, "path")) == body && get(n, "inherits").is_some());
    assert_eq!(edges.count(), 0);
}

/// The first `use` op with `id` below `v`.
fn find_use<'a>(v: &'a Value, id: &str) -> Option<&'a Value> {
    match v {
        Value::Object(_) if text(get(v, "op")) == "use" && text(get(v, "id")) == id => Some(v),
        Value::Object(m) => m.values().find_map(|v| find_use(v, id)),
        Value::Array(a) => a.iter().find_map(|v| find_use(v, id)),
        _ => None,
    }
}

/// Every product in catalog-products.ifcx, evaluated from the values its nodes store: a new bake
/// gives the stored children, their paths, meshes and digests, and the stored `sourceHash`. A change
/// of the mesh rules or of the file that leaves the other behind fails here.
#[test]
fn the_catalog_products_bake_as_stored() {
    let carrier = parse(CARRIERS[0]).expect("parses");
    let nodes = items(get(&carrier, "data"));
    let node = |path: &str| {
        let found = nodes.iter().find(|n| text(get(n, "path")) == path);
        found.unwrap_or_else(|| panic!("no node {path}"))
    };
    let attribute = |n: &Value, key: &str| get(n, "attributes").and_then(|a| get(a, key)).cloned();
    let profile = nodes
        .iter()
        .find_map(|n| attribute(n, "ifcxparam::bakeProfile"))
        .expect("the project's bake profile");
    let profile: Vec<String> = items(get(&profile, "representations"))
        .iter()
        .map(|r| text(Some(r)).to_string())
        .collect();
    let resolve = |pin: &str, _: &str| Some(canon(&document(pin)));
    let mut names = Vec::new();
    for product in nodes {
        let Some(derived) = attribute(product, "ifcxparam::derived") else {
            continue;
        };
        let path = text(get(product, "path"));
        let types = entries(get(product, "inherits"));
        let [(_, ty)] = types.as_slice() else {
            panic!("{path}: one type")
        };
        let ty = node(text(Some(ty)));
        let mut given = BTreeMap::new();
        for n in [ty, product] {
            for (key, value) in entries(get(n, "attributes")) {
                if let Some(value_key) = key.strip_prefix("ifcxparam::value::") {
                    let id = value_key.rsplit("::").next().expect("an input id");
                    given.insert(id.to_string(), value.clone());
                }
            }
        }
        let pin = attribute(ty, "ifcxparam::ref").expect("a definition");
        let doc = document(text(get(&pin, "definition")));
        let eval = Definition::load_with(&canon(&doc), &resolve)
            .expect("loads")
            .evaluate(&given, &profile)
            .expect("evaluates");
        assert_eq!(
            eval.source_hash(),
            text(get(&derived, "sourceHash")),
            "{path}"
        );
        let bake = eval.bake(&mut NoKernel).expect("bakes");
        let stored = entries(get(product, "children"));
        assert_eq!(stored.len(), bake.children().len(), "{path}");
        for (name, stored_path) in stored {
            let child = &bake.children()[name];
            assert_eq!(child.path, text(Some(stored_path)), "{path} {name}");
            let digest = get(&derived, "outputDigest").and_then(|d| get(d, name));
            assert_eq!(child.output_digest, text(digest), "{path} {name}");
            let stored = node(&child.path);
            assert_eq!(
                canon(&Value::Object(child.to_attributes())),
                get(stored, "attributes").map(canon).unwrap_or_default(),
                "{path} {name}"
            );
            let inherits: BTreeMap<String, String> = entries(get(stored, "inherits"))
                .into_iter()
                .map(|(edge, to)| (edge.clone(), text(Some(to)).to_string()))
                .collect();
            assert_eq!(child.inherits, inherits, "{path} {name}");
            names.push(name.clone());
        }
    }
    names.sort();
    let of = |name: &str| names.iter().filter(|n| *n == name).count();
    // Three basins with two envelopes each, and the elbow.
    let counts = ["Body", "Clearance.functional", "Clearance.installation"].map(of);
    assert_eq!((names.len(), counts), (10, [4, 3, 3]));
}

/// The basin B600 in catalog-products.ifcx: its derived record, and the digest of its `Body`, which
/// is the same on every target (ADR 0004).
#[test]
fn the_basin_bakes_as_the_example() {
    let eval = source_case("basin B600 (catalog-products.ifcx)");
    let bake = eval.bake(&mut NoKernel).expect("bakes");
    let names: Vec<&String> = bake.children().keys().collect();
    assert_eq!(
        names,
        ["Body", "Clearance.functional", "Clearance.installation"]
    );
    let want = nodes()
        .iter()
        .filter_map(|n| get(n, "attributes").and_then(|a| get(a, "ifcxparam::derived")))
        .find(|d| text(get(d, "sourceHash")) == eval.source_hash())
        .cloned()
        .expect("an occurrence with this sourceHash");
    let stamp = Stamp {
        inputs_hash: text(get(&want, "inputsHash")),
        evaluator: text(get(&want, "evaluator")),
    };
    let got = eval.derived(&bake, stamp);
    for m in [
        "bakeProfileDigest",
        "inputsHash",
        "sourceHash",
        "dependencies",
        "ports",
        "portsDigest",
        "outputDigest",
        "evaluator",
        "language",
    ] {
        assert_eq!(get(&got, m).map(canon), get(&want, m).map(canon), "{m}");
    }
    assert!(get(&got, "context").is_none());
    let Some(Value::Object(clearance)) = bake.children()["Clearance.functional"]
        .to_attributes()
        .remove("usd::usdgeom::visibility")
    else {
        panic!("an envelope is invisible")
    };
    assert_eq!(clearance["visibility"], Value::String("invisible".into()));
    assert!(bake.children()["Clearance.functional"].inherits.is_empty());
    // The circle tail reads the pinned `cos` and `sin`.
    assert_eq!(
        bake.children()["Body"].output_digest,
        "sha256-88f0683f919260e0d30b67525fa15b034395d167619d6719a21b21b493c418f2"
    );
}

fn handle() -> Evaluation {
    let (given, profile) = handle_values();
    load(&document("example.org/hardware/lever-handle@1.0.0"))
        .evaluate(&given, &profile)
        .expect("evaluates")
}

/// The handle's first block, with no frames, is at `#/representations/0/ops/0`. Its cap is tested
/// at evaluation, its placed points at bake.
#[test]
fn bad_points() {
    let first = "#/representations/0/ops/0".to_string();
    // A rose bound that is finite, but not after the scaling for rounding.
    assert_eq!(
        rose(FAR, [0.0, 1.0], [0.0, 1.0]).bake(&mut NoKernel),
        Err(BakeError::Evaluation {
            code: "nonFinite",
            path: first.clone(),
        })
    );
    // A block whose width, height or both overflow fails at evaluation (#34).
    let (wide, unit) = ([-1e308, 1e308], [0.0, 1.0]);
    for (x, y) in [(wide, unit), (unit, wide), (wide, wide)] {
        let endless = rose_at(None, x, y, unit);
        assert!(
            matches!(endless, Err(Failure::Evaluation { code: "nonFinite", path, .. }) if path == first)
        );
    }
    // A block whose orientations underflow fails at evaluation (#57).
    let flat = rose_at(None, [0.0, 1e-200], [0.0, 1e-200], [0.0, 1.0]);
    assert!(
        matches!(flat, Err(Failure::Evaluation { code: "capTriangulation", path, .. }) if path == first)
    );
}

/// `limitOutput` counts the bytes of every solid of a node: full turns of a `circleHollow`, 2,048
/// points each. With the 473rd the node passes 64 MiB. (Their points fit: 489 solids pass the
/// vertex limit.)
#[test]
fn the_byte_limit_sums_the_solids() {
    let eval = turns(473);
    assert!(!eval.exceeds_output_vertices());
    assert_eq!(eval.bake(&mut NoKernel), Err(BakeError::LimitOutput));
}

/// The handle with `n` full turns of a `circleHollow` as its `Body`.
fn turns(n: usize) -> Evaluation {
    let (mut doc, given, profile) = accented_handle();
    let ops: Vec<String> = (0..n)
        .map(|i| {
            format!(
                r#"{{"id": "r{i}", "op": "revolve",
                    "angle": {{"op": "lit", "args": [{turn:?}, {{"rad": 1}}]}},
                    "material": {{"op": "ref", "args": ["material"]}},
                    "profile": {{"op": "circleHollow", "radius": {r}, "wall": {w},
                    "origin": {{"op": "list", "args": [{x}, {y}]}}}}}}"#,
                turn = std::f64::consts::TAU,
                r = lit(1.0),
                w = lit(0.5),
                x = lit(2.0),
                y = lit(0.0),
            )
        })
        .collect();
    *get_mut(&mut doc, &["representations"])
        .and_then(|entries| match entries {
            Value::Array(entries) => get_mut(&mut entries[0], &["ops"]),
            _ => None,
        })
        .expect("the Body ops") = parse(&format!("[{}]", ops.join(","))).expect("parses");
    load(&doc).evaluate(&given, &profile).expect("evaluates")
}

/// A length literal of `v` metres.
fn lit(v: f64) -> String {
    format!(r#"{{"op": "lit", "args": [{v:e}, {{"m": 1}}]}}"#)
}

/// Finite bounds in metres that are not finite after the scaling for rounding.
const FAR: [f64; 2] = [1e303, 2e303];

/// The interval [a, b] in metres.
fn interval([a, b]: [f64; 2]) -> Value {
    let list = format!(r#"{{"op": "list", "args": [{}, {}]}}"#, lit(a), lit(b));
    parse(&list).expect("parses")
}

/// The handle with its rose, the first block, which has no frame, at the bounds `x`, `y` and
/// `z` in metres.
fn rose(x: [f64; 2], y: [f64; 2], z: [f64; 2]) -> Evaluation {
    rose_at(None, x, y, z).expect("evaluates")
}

/// [`rose`], with `at` as the rose's frame when given.
fn rose_at(at: Option<&str>, x: [f64; 2], y: [f64; 2], z: [f64; 2]) -> Result<Evaluation, Failure> {
    let (given, profile) = handle_values();
    let mut doc = document("example.org/hardware/lever-handle@1.0.0");
    let rose = op_mut(&mut doc, 0);
    for (k, bounds) in [("x", x), ("y", y), ("z", z)] {
        rose.insert(k.into(), interval(bounds));
    }
    if let Some(at) = at {
        rose.insert("at".into(), parse(at).expect("parses"));
    }
    load(&doc).evaluate(&given, &profile)
}

/// A frame's axes are normalised before points are placed (`spec/transforms-identity.md`,
/// Frames): axis [0, 0, 2] and refDirection [3, 4, 0] give x̂ = (0.6, 0.8, 0), ŷ = (-0.8,
/// 0.6, 0) and ẑ = (0, 0, 1). The vectors' axes are unit already, so only this checks it.
#[test]
fn frame_axes_are_normalised() {
    const AT: &str = r#"{
        "axis": {"op": "list", "args": [
            {"op": "lit", "args": [0]}, {"op": "lit", "args": [0]}, {"op": "lit", "args": [2]}]},
        "refDirection": {"op": "list", "args": [
            {"op": "lit", "args": [3]}, {"op": "lit", "args": [4]}, {"op": "lit", "args": [0]}]}
    }"#;
    let eval = rose_at(Some(AT), [0.0, 1.0], [0.0, 2.0], [0.0, 3.0]).expect("evaluates");
    let bake = eval.bake(&mut NoKernel).expect("bakes");
    let mesh = &bake.children()["Body"].to_attributes()["usd::usdgeom::mesh"];
    let points = get(mesh, "points").map(canon).expect("points");
    // The rose's corners (0,0), (1,0), (1,2), (0,2) at z = 0, then at z = 3.
    assert!(
        points.starts_with(
            "[[0,0,0],[0.6,0.8,0],[-1,2,0],[-1.6,1.2,0],\
             [0,0,3],[0.6,0.8,3],[-1,2,3],[-1.6,1.2,3],"
        ),
        "{points}"
    );
}

/// Rounding: `round(v × 10^6) / 10^6`, halves towards +∞, `-0` written `0`.
#[test]
fn points_round_once_halves_up() {
    let eval = rose(
        [1.4999999e-6, 0.0000015],
        [-0.0000015, -0.0000005],
        [-0.0000004, 1.23456749],
    );
    let bake = eval.bake(&mut NoKernel).expect("bakes");
    let mesh = &bake.children()["Body"].to_attributes()["usd::usdgeom::mesh"];
    let points = get(mesh, "points").map(canon).expect("points");
    assert!(
        points.starts_with(
            "[[0.000001,-0.000001,0],[0.000002,-0.000001,0],[0.000002,0,0],[0.000001,0,0],\
             [0.000001,-0.000001,1.234567],"
        ),
        "{points}"
    );
}

/// A definition without `interface.ports` writes no `ports`; one whose port `when` is false
/// writes `ports` without that port. A frame without axes is written with the object axes, and
/// a stated system is kept.
#[test]
fn ports_follow_the_definition() {
    let eval = handle();
    let bake = eval.bake(&mut NoKernel).expect("bakes");
    let stamp = Stamp {
        inputs_hash: "sha256-x",
        evaluator: "test@0.0.0",
    };
    let record = eval.derived(&bake, stamp);
    assert!(get(&record, "ports").is_none() && get(&record, "portsDigest").is_none());

    let basin = "basin B600 (catalog-products.ifcx)";
    let (_, given, profile) = case(basin);
    let mut doc = document("example.org/sanitary/wall-basin@1.0.0");
    let Some(Value::Object(ports)) = get_mut(&mut doc, &["interface", "ports"]) else {
        panic!("the ports")
    };
    let Some(Value::Object(supply)) = ports.get_mut("supply") else {
        panic!("the supply port")
    };
    let never = parse(r#"{"op": "lit", "args": [false]}"#).expect("parses");
    supply.insert("when".into(), never);
    let Some(Value::Object(waste)) = ports.get_mut("waste") else {
        panic!("the waste port")
    };
    waste.insert("system".into(), Value::String("SEWAGE".into()));
    let height = parse(r#"{"op": "lit", "args": [0.2, {"m": 1}]}"#).expect("parses");
    waste.insert("height".into(), height);
    let Some(Value::Object(frame)) = waste.get_mut("frame") else {
        panic!("the waste frame")
    };
    frame.remove("axis");
    frame.remove("refDirection");
    let eval = load(&doc).evaluate(&given, &profile).expect("evaluates");
    let bake = eval.bake(&mut NoKernel).expect("bakes");
    let record = eval.derived(&bake, stamp);
    assert_eq!(check_ports(&record), Ok(()));
    let ports = get(&record, "ports").map(canon);
    let ports = parse(&ports.expect("ports")).expect("parses");
    let ids: Vec<&String> = match &ports {
        Value::Object(m) => m.keys().collect(),
        _ => panic!("an object"),
    };
    assert_eq!(ids, ["waste"]);
    let waste = get(&ports, "waste").expect("waste");
    let frame = get(waste, "frame").map(canon).expect("frame");
    assert!(
        frame.starts_with(r#"{"axis":[0,0,1],"origin":"#)
            && frame.ends_with(r#""refDirection":[1,0,0]}"#),
        "{frame}"
    );
    assert_eq!(
        get(waste, "system").map(canon).as_deref(),
        Some(r#""SEWAGE""#)
    );
    assert_eq!(get(waste, "height").map(canon).as_deref(), Some("0.2"));
}

/// The member of `v` at `path`.
fn get_mut<'a>(v: &'a mut Value, path: &[&str]) -> Option<&'a mut Value> {
    path.iter().try_fold(v, |v, k| match v {
        Value::Object(m) => m.get_mut(*k),
        _ => None,
    })
}

/// Op `k` of the first representation entry of `doc`.
fn op_mut(doc: &mut Value, k: usize) -> &mut BTreeMap<String, Value> {
    match get_mut(doc, &["representations"]) {
        Some(Value::Array(entries)) => match get_mut(&mut entries[0], &["ops"]) {
            Some(Value::Array(ops)) => match ops.get_mut(k) {
                Some(Value::Object(op)) => op,
                _ => panic!("op {k}"),
            },
            _ => panic!("ops"),
        },
        _ => panic!("representations"),
    }
}

/// The path at which `eval` fails to bake, a placed point not being finite.
fn not_finite(eval: &Evaluation) -> String {
    match eval.bake(&mut NoKernel) {
        Err(BakeError::Evaluation {
            code: "nonFinite",
            path,
        }) => path,
        other => panic!("not nonFinite: {other:?}"),
    }
}

/// The handle with its lever in a second material, `accent`: its document, values and profile.
fn accented_handle() -> (Value, BTreeMap<String, Value>, Vec<String>) {
    let (mut given, profile) = handle_values();
    let mut doc = document("example.org/hardware/lever-handle@1.0.0");
    let Some(Value::Object(inputs)) = get_mut(&mut doc, &["inputs"]) else {
        panic!("inputs")
    };
    let accent =
        r#"{"type": "material", "default": {"uri": "https://example.org/materials/brass"}}"#;
    inputs.insert("accent".into(), parse(accent).expect("parses"));
    let lever = op_mut(&mut doc, 2);
    let accent = parse(r#"{"op": "ref", "args": ["accent"]}"#).expect("parses");
    lever.insert("material".into(), accent);
    let node = parse(r#"{"ref": "5a1b0c7d-0000-4000-8000-000000000001"}"#).expect("parses");
    given.insert("accent".into(), node);
    (doc, given, profile)
}

/// Bake runs in record order, not in child-name order: the accented handle names the part
/// `Body.accent` before `Body.material`, and with every op from `k` on not finite the first of them
/// fails.
#[test]
fn bake_runs_in_record_order() {
    let (mut doc, given, profile) = accented_handle();
    let evaluate = |doc: &Value| load(doc).evaluate(&given, &profile).expect("evaluates");
    let bake = evaluate(&doc).bake(&mut NoKernel).expect("bakes");
    let names: Vec<&String> = bake.children().keys().collect();
    assert_eq!(names, ["Body.accent", "Body.material"]);
    for k in (0..3).rev() {
        op_mut(&mut doc, k).insert("z".into(), interval(FAR));
        let path = not_finite(&evaluate(&doc));
        assert_eq!(path, format!("#/representations/0/ops/{k}"));
    }
}

/// Entries that share a key run in definition order: the handle split into `Body`, `Body` at
/// a target view and `Body` again bakes rose, neck, lever.
#[test]
fn entries_sharing_a_key_run_in_definition_order() {
    let (given, profile) = handle_values();
    let evaluate = |far_from: usize| {
        let mut doc = document("example.org/hardware/lever-handle@1.0.0");
        for k in far_from..3 {
            op_mut(&mut doc, k).insert("z".into(), interval(FAR));
        }
        let Some(Value::Array(entries)) = get_mut(&mut doc, &["representations"]) else {
            panic!("representations")
        };
        let Some(Value::Array(ops)) = get(&entries[0], "ops").cloned() else {
            panic!("ops")
        };
        let entry = |op: &Value, view: Option<&str>| {
            let mut m = BTreeMap::from([
                ("identifier".to_string(), Value::String("Body".into())),
                ("ops".to_string(), Value::Array(vec![op.clone()])),
            ]);
            if let Some(v) = view {
                m.insert("targetView".into(), Value::String(v.into()));
            }
            Value::Object(m)
        };
        *entries = vec![
            entry(&ops[0], None),
            entry(&ops[1], Some("PLAN_VIEW")),
            entry(&ops[2], None),
        ];
        load(&doc).evaluate(&given, &profile).expect("evaluates")
    };
    let bake = evaluate(3).bake(&mut NoKernel).expect("bakes");
    let names: Vec<&String> = bake.children().keys().collect();
    assert_eq!(names, ["Body", "Body@PLAN_VIEW"]);
    for k in 0..3 {
        let path = not_finite(&evaluate(k));
        assert_eq!(path, format!("#/representations/{k}/ops/0"));
    }
}

/// Envelopes bake after the representations, in id order by code units: `Z` before `a`, so an upper-case id, which the id
/// grammar allows (Annex C item 46), comes first. Ids outside it, such as U+FF61, do not load.
#[test]
fn envelopes_run_in_utf16_id_order() {
    let (_, given, profile) = case("basin B600 (catalog-products.ifcx)");
    let mut doc = document("example.org/sanitary/wall-basin@1.0.0");
    let Some(Value::Object(envelopes)) = get_mut(&mut doc, &["interface", "envelopes"]) else {
        panic!("envelopes")
    };
    let functional = envelopes.remove("functional").expect("functional");
    let installation = envelopes.remove("installation").expect("installation");
    envelopes.insert("\u{FF61}".into(), functional.clone());
    match Definition::load(&canon(&doc)).err().as_deref() {
        Some([LoadError::Invalid { path, .. }]) => {
            assert_eq!(path, "/interface/envelopes/\u{FF61}")
        }
        other => panic!("one load error, got {other:?}"),
    }
    let Some(Value::Object(envelopes)) = get_mut(&mut doc, &["interface", "envelopes"]) else {
        panic!("envelopes")
    };
    envelopes.remove("\u{FF61}");
    envelopes.insert("a".into(), functional);
    envelopes.insert("Z".into(), installation);
    let mut profile = profile;
    if !profile.iter().any(|p| p == "Clearance") {
        profile.push("Clearance".into());
    }
    let far = |doc: &mut Value, path: &[&str]| {
        let Some(Value::Object(op)) = get_mut(doc, path) else {
            panic!("{path:?}")
        };
        op.insert("z".into(), interval(FAR));
        not_finite(&load(doc).evaluate(&given, &profile).expect("evaluates"))
    };
    let at = |id| format!("#/interface/envelopes/{id}");
    assert_eq!(far(&mut doc, &["interface", "envelopes", "a"]), at("a"));
    assert_eq!(far(&mut doc, &["interface", "envelopes", "Z"]), at("Z"));
    op_mut(&mut doc, 0).insert("z".into(), interval(FAR));
    let eval = load(&doc).evaluate(&given, &profile).expect("evaluates");
    assert_eq!(not_finite(&eval), "#/representations/0/ops/0");
}

/// A `cutOut` bakes as an extrude of a circle does, a closed mesh along its op's local z and
/// invisible, without a kernel call. Nothing is cut: the `Body` is the one baked without it.
#[test]
fn cut_out_envelopes_bake_beside_the_body() {
    let records = parse(include_str!("../../../spec/vectors/records.json")).expect("parses");
    let Some(Value::Array(documents)) = get(&records, "documents") else {
        panic!("documents")
    };
    let downlight = documents
        .iter()
        .find(|d| text(get(d, "name")) == "downlight")
        .expect("the downlight");
    let def = Definition::load(text(get(downlight, "text"))).expect("loads");
    let bake = |profile: &[String]| {
        let eval = def.evaluate(&BTreeMap::new(), profile).expect("evaluates");
        eval.bake(&mut NoKernel).expect("bakes")
    };
    let (with, without) = (bake(&["Clearance".into()]), bake(&[]));
    let names: Vec<&String> = with.children().keys().collect();
    assert_eq!(
        names,
        [
            "Body",
            "Clearance.ceiling",
            "Clearance.wall",
            "Clearance.works"
        ]
    );
    assert_eq!(without.children().len(), 1);
    assert_eq!(with.children()["Body"], without.children()["Body"]);
    // Upright along z, and turned to run along y from 1.2 m up.
    for (name, axis) in [("ceiling", 2), ("wall", 1)] {
        let child = &with.children()[&format!("Clearance.{name}")];
        assert!(child.envelope && child.inherits.is_empty(), "{name}");
        let mesh = &child.mesh;
        assert_eq!((mesh.points.len(), mesh.triangles.len()), (66, 128));
        assert!(common::closed(mesh) && common::volume(mesh) > 0.0, "{name}");
        let levels: Vec<f64> = mesh.points.iter().map(|p| p[axis]).collect();
        assert!(levels[..32].iter().all(|v| *v == 0.0), "{name}");
        assert!(levels[32..64].iter().all(|v| *v == 0.1), "{name}");
    }
    // A depth of zero or below fails at the envelope, and only where the profile bakes it.
    for depth in [0.0, -0.1] {
        let given = BTreeMap::from([("depth".into(), Value::Number(depth))]);
        assert!(def.evaluate(&given, &[]).is_ok());
        let failed = def.evaluate(&given, &["Clearance".into()]);
        assert!(
            matches!(&failed, Err(Failure::Evaluation { code: "nonPositiveSize", path, .. })
                if path == "#/interface/envelopes/ceiling/depth"),
            "{depth}"
        );
    }
}

/// `Clearance` is reserved for envelopes (Annex C item 56): a `Clearance` entry beside them is
/// a load error at its identifier, so no part can take an envelope's child name.
#[test]
fn a_clearance_entry_beside_envelopes_is_a_load_error() {
    let mut doc = document("example.org/sanitary/wall-basin@1.0.0");
    let Some(Value::Array(entries)) = get_mut(&mut doc, &["representations"]) else {
        panic!("representations")
    };
    let mut clearance = entries[0].clone();
    if let Value::Object(c) = &mut clearance {
        c.insert("identifier".into(), Value::String("Clearance".into()));
        let ops = match c.get("ops") {
            Some(Value::Array(ops)) => ops[..1].to_vec(),
            _ => panic!("ops"),
        };
        let mut op = ops[0].clone();
        if let Value::Object(o) = &mut op {
            o.insert("id".into(), Value::String("zone".into()));
        }
        c.insert("ops".into(), Value::Array(vec![op]));
    }
    entries.push(clearance);
    let at = format!("/representations/{}/identifier", entries.len() - 1);
    match Definition::load(&canon(&doc)).err().as_deref() {
        Some([LoadError::Invalid { code, path, .. }]) => {
            assert_eq!((*code, path.as_str()), ("load", at.as_str()))
        }
        other => panic!("one load error, got {other:?}"),
    }
    // Envelopes that fail to load still reserve `Clearance`: half a frame on each.
    let axis = parse(r#"{"axis": {"op": "list", "args": [{"op": "lit", "args": [0]}, {"op": "lit", "args": [0]}, {"op": "lit", "args": [1]}]}}"#)
        .expect("parses");
    let Some(Value::Object(envelopes)) = get_mut(&mut doc, &["interface", "envelopes"]) else {
        panic!("envelopes")
    };
    let mut want: Vec<String> = envelopes
        .keys()
        .map(|id| format!("/interface/envelopes/{id}/at/refDirection"))
        .collect();
    for e in envelopes.values_mut() {
        if let Value::Object(e) = e {
            e.insert("at".into(), axis.clone());
        }
    }
    want.push(at);
    let got: Vec<String> = Definition::load(&canon(&doc))
        .expect_err("load errors")
        .iter()
        .map(|e| match e {
            LoadError::Invalid {
                code: "load", path, ..
            } => path.clone(),
            other => panic!("a load error, got {other:?}"),
        })
        .collect();
    assert_eq!(got, want);
}

/// `limitOutput` on bytes is per instance: 6,750 `circleHollow` extrudes, 4,950 in
/// `Body.accent` and 1,800 in `Body.material`. Neither part's mesh is over 64 MiB, their sum is,
/// and it is found before either part is hashed. Their 864,000 points are within the point bound.
#[test]
fn the_byte_limit_sums_the_parts() {
    let (mut doc, given, profile) = accented_handle();
    let (h, r, w) = (
        1.2345678901234568e30,
        4.234567890123457e27,
        1.2345678901234568e27,
    );
    let ops: Vec<String> = (0..6_750)
        .map(|i| {
            let material = if i < 4_950 { "accent" } else { "material" };
            format!(
                r#"{{"id": "s{i}", "op": "extrude", "depth": {d},
                    "material": {{"op": "ref", "args": ["{material}"]}},
                    "profile": {{"op": "circleHollow", "radius": {r}, "wall": {w},
                    "origin": {{"op": "list", "args": [{d}, {d}]}}}}}}"#,
                d = lit(h),
                r = lit(r),
                w = lit(w),
            )
        })
        .collect();
    let ops = parse(&format!("[{}]", ops.join(","))).expect("parses");
    let Some(Value::Array(entries)) = get_mut(&mut doc, &["representations"]) else {
        panic!("representations")
    };
    let Value::Object(body) = &mut entries[0] else {
        panic!("the Body entry")
    };
    body.insert("ops".into(), ops);
    let eval = load(&doc).evaluate(&given, &profile).expect("evaluates");
    assert_eq!(eval.bake(&mut NoKernel), Err(BakeError::LimitOutput));
}

/// The `ifcxparam::stale` marker a writer sets (Annex C item 41): `failed` with the registry
/// code, `checkFailed` for a failed check, `stale` for a changed node; none for an instance that
/// is not evaluable or pending, for an unsupported construct, or for a bake failure with no
/// registry code yet.
#[test]
fn markers_carry_registry_reasons() {
    let m = |v: Option<Value>| v.map(|v| canon(&v));
    let failed = |r: &str| Some(format!(r#"{{"reason":"{r}","status":"failed"}}"#));
    assert_eq!(
        canon(&stale_marker()),
        r#"{"reason":"stale","status":"stale"}"#
    );
    assert_eq!(
        m(Failure::Check("fits".into()).marker()),
        failed("checkFailed")
    );
    let evaluation = |code| Failure::Evaluation {
        code,
        path: "#/derived/a/expr".into(),
        at: None,
        source: None,
    };
    assert_eq!(
        m(evaluation("divisionByZero").marker()),
        failed("divisionByZero")
    );
    let reached = Failure::CheckError {
        site: String::new(),
        id: "fits".into(),
        error: Box::new(evaluation("divisionByZero")),
    };
    assert_eq!(m(reached.marker()), failed("checkFailed"));
    let unsupported = Failure::Unsupported {
        path: "#/derived/a/expr".into(),
        what: "a construct".into(),
        at: None,
        source: None,
    };
    assert_eq!(m(unsupported.marker()), None);
    assert_eq!(m(Failure::Validation(Vec::new()).marker()), None);
    assert_eq!(m(BakeError::LimitOutput.marker()), failed("limitOutput"));
    let path = "#/representations/0/ops/0".to_string();
    let nonfinite = BakeError::Evaluation {
        code: "nonFinite",
        path: path.clone(),
    };
    assert_eq!(m(nonfinite.marker()), failed("nonFinite"));
    let rejected = BakeError::Rejected {
        path: format!("{path}/of"),
        reason: "an open result".into(),
    };
    assert_eq!(m(rejected.marker()), failed("kernelBoolean"));
    assert_eq!(m(BakeError::Pending { path }.marker()), None);
}
