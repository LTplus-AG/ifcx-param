// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Baking through a `Kernel` and the derived record. `Rules` is a kernel that follows the mesh
//! rules of `spec/ops.md` (Solids), so the example carriers' meshes that follow them check the
//! crate's outlines, placement and rounding end to end. The pins run on every CI target.

mod common;

use std::collections::BTreeMap;
use std::sync::OnceLock;

use common::{canon, get};

use ifcx_param::definition::{
    stale_marker, BakeError, Definition, Evaluation, Failure, LoadError, Stamp,
};
use ifcx_param::jcs::{parse, Value};
use ifcx_param::kernel::{spec_mesh, Kernel, KernelFailure, Mesh, Outline};

/// The trivial conforming kernel: it returns `spec_mesh`, which
/// `rules_give_the_vector_triangles` pins to the reference tool.
struct Rules;

impl Kernel for Rules {
    fn extrude(&mut self, outline: &Outline, levels: [f64; 2]) -> Result<Mesh, KernelFailure> {
        spec_mesh(outline, levels)
    }
}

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
    // A generated child's stamp states the handedness its `use` gives, which the slice does
    // not evaluate.
    if get(&case, "useSite").is_none() {
        assert_eq!(eval.source_hash(), text(get(&case, "digest")), "{name}");
    }
    eval
}

/// The lever handle `Body` in casement-in-wall.ifcx is three blocks baked by the mesh rules:
/// the crate's bake and the `Rules` kernel give its mesh, digest and node path, and its derived
/// record but for the handedness only a `use` states.
#[test]
fn the_lever_handle_bakes_as_the_example() {
    let eval =
        source_case("generated child handle:sash1, handedness in context (casement-in-wall.ifcx)");
    let bake = eval.bake(&mut Rules).expect("bakes");
    let body = &bake.children()["Body"];
    let stored = attributes("3f91d6d4-a366-5d11-819e-3cc3293fee87");
    assert_eq!(
        canon(&Value::Object(body.attributes.clone())),
        canon(&Value::Object(stored))
    );
    assert_eq!(
        body.output_digest,
        "sha256-df219a9cf01de59581e65bfe7c85fac12bac6268ccffec1cec331fbc27b25c2f"
    );
    assert_eq!(body.path, "3f91d6d4-a366-5d11-819e-3cc3293fee87");
    let material = "0e9b6c4d-2f71-4a58-8d3e-6b1f0c7a9e25".to_string();
    assert_eq!(
        body.inherits,
        BTreeMap::from([("material".into(), material)])
    );

    let occurrence = attributes("c79d1f0d-8531-5a03-ac5b-b70f4e291478");
    let Some(Value::Object(mut want)) = occurrence.get("ifcxparam::derived").cloned() else {
        panic!("a derived record")
    };
    let stamp = Stamp {
        inputs_hash: text(want.get("inputsHash")),
        evaluator: "ifcx-param-example-build@1.0.0",
    };
    let Value::Object(mut got) = eval.derived(&bake, stamp) else {
        panic!("an object")
    };
    for m in ["sourceHash", "context"] {
        want.remove(m);
        got.remove(m);
    }
    assert_eq!(canon(&Value::Object(got)), canon(&Value::Object(want)));
}

/// The basin B600 in catalog-products.ifcx: its derived record's ports, dependencies and
/// sourceHash, and its envelopes, blocks baked by the mesh rules. Its `Body` tail predates the
/// mesh rules (`spec/ops.md`, Status of the meshes), so that digest is pinned instead.
#[test]
fn the_basin_bakes_as_the_example() {
    let eval = source_case("basin B600 (catalog-products.ifcx)");
    let bake = eval.bake(&mut Rules).expect("bakes");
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
        "inputsHash",
        "sourceHash",
        "dependencies",
        "ports",
        "evaluator",
        "language",
    ] {
        assert_eq!(get(&got, m).map(canon), get(&want, m).map(canon), "{m}");
    }
    assert!(get(&got, "context").is_none());
    let digests = |r: &Value| get(r, "outputDigest").map(canon).unwrap_or_default();
    let mut stored = parse(&digests(&want)).expect("parses");
    let mut ours = parse(&digests(&got)).expect("parses");
    for d in [&mut stored, &mut ours] {
        if let Value::Object(m) = d {
            m.remove("Body");
        }
    }
    assert_eq!(canon(&ours), canon(&stored), "the envelopes");
    let Some(Value::Object(clearance)) = bake.children()["Clearance.functional"]
        .attributes
        .get("usd::usdgeom::visibility")
        .cloned()
    else {
        panic!("an envelope is invisible")
    };
    assert_eq!(clearance["visibility"], Value::String("invisible".into()));
    assert!(bake.children()["Clearance.functional"].inherits.is_empty());
    // The circle tail reads the pinned `cos` and `sin`.
    assert_eq!(
        bake.children()["Body"].output_digest,
        "sha256-0597f039ab1085541a8a2601fd3862e3482bc38966443604e0cc6ba1eac7bcbb"
    );
}

/// A kernel that returns `mesh` for every solid, or fails.
struct Fixed(Result<Mesh, KernelFailure>);

impl Kernel for Fixed {
    fn extrude(&mut self, _: &Outline, _: [f64; 2]) -> Result<Mesh, KernelFailure> {
        self.0.clone()
    }
}

fn handle() -> Evaluation {
    source_case("generated child handle:sash1, handedness in context (casement-in-wall.ifcx)")
}

fn one_triangle(points: Vec<[f64; 3]>) -> Mesh {
    Mesh {
        points,
        triangles: vec![[0, 1, 2]],
    }
}

/// The handle's first block, with no frames, is at `#/representations/0/ops/0`.
#[test]
fn kernel_failures_and_bad_points() {
    let first = "#/representations/0/ops/0".to_string();
    let bake = |k: Result<Mesh, KernelFailure>| handle().bake(&mut Fixed(k));
    assert_eq!(
        bake(Err(KernelFailure::Pending)),
        Err(BakeError::Pending {
            path: first.clone()
        })
    );
    assert_eq!(
        bake(Err(KernelFailure::Rejected("no".into()))),
        Err(BakeError::Rejected {
            path: first.clone(),
            reason: "no".into()
        })
    );
    let outside = Mesh {
        points: vec![[0.0; 3]; 3],
        triangles: vec![[0, 1, 3]],
    };
    assert!(matches!(bake(Ok(outside)), Err(BakeError::Rejected { path, .. }) if path == first));
    // A point that is not the rules' one is rejected before it is placed.
    let nan = bake(Ok(one_triangle(vec![
        [0.0; 3],
        [f64::NAN, 0.0, 0.0],
        [0.0; 3],
    ])));
    assert!(matches!(nan, Err(BakeError::Rejected { path, .. }) if path == first));
    // A rose bound that is finite, but not after the scaling for rounding.
    assert_eq!(
        rose([1e303, 2e303], [0.0, 1.0], [0.0, 1.0]).bake(&mut Rules),
        Err(BakeError::Evaluation {
            code: "nonFinite",
            path: first.clone(),
        })
    );
    // A cap whose orientations underflow to 0 has no ear: an error of the record, found
    // before the kernel, here one that would pend. `spec_mesh` rejects it with the same reason.
    let flat = rose([0.0, 1e-200], [0.0, 1e-200], [0.0, 1.0])
        .bake(&mut Fixed(Err(KernelFailure::Pending)));
    let line = Outline::Polygon(vec![[0.0, 0.0], [1.0, 0.0], [2.0, 0.0]]);
    let Err(KernelFailure::Rejected(reason)) = spec_mesh(&line, [0.0, 1.0]) else {
        panic!("no ear")
    };
    assert_eq!(
        flat,
        Err(BakeError::Rejected {
            path: first.clone(),
            reason
        })
    );
    // A block has no empty result: an empty mesh is a kernel failure.
    let empty = bake(Ok(Mesh::default()));
    assert!(matches!(empty, Err(BakeError::Rejected { path, .. }) if path == first));
}

/// `limitOutput`: more than 1,000,000 points over the instance's meshes.
#[test]
fn baked_output_is_limited() {
    // The handle has three blocks. The first two mesh by the rules, 16 points; the third gives
    // `extra` points, metered before its mesh is checked.
    struct Third {
        calls: usize,
        extra: usize,
    }
    impl Kernel for Third {
        fn extrude(&mut self, outline: &Outline, levels: [f64; 2]) -> Result<Mesh, KernelFailure> {
            self.calls += 1;
            if self.calls < 3 {
                return Rules.extrude(outline, levels);
            }
            Ok(Mesh {
                points: vec![[0.0; 3]; self.extra],
                triangles: vec![[0, 1, 2]],
            })
        }
    }
    let bake = |extra: usize| handle().bake(&mut Third { calls: 0, extra });
    assert_eq!(bake(1_000_000 - 16 + 1), Err(BakeError::LimitOutput));
    // At the limit the third mesh is metered, then rejected as not the rules' mesh.
    assert!(matches!(
        bake(1_000_000 - 16),
        Err(BakeError::Rejected { path, .. }) if path == "#/representations/0/ops/2"
    ));
    // Triangles count towards the bytes before the mesh is serialised.
    let dense = Mesh {
        points: vec![[0.0; 3]; 3],
        triangles: vec![[0, 1, 2]; 12_000_000],
    };
    assert_eq!(
        handle().bake(&mut Fixed(Ok(dense))),
        Err(BakeError::LimitOutput)
    );
}

/// A length literal of `v` metres.
fn lit(v: f64) -> String {
    format!(r#"{{"op": "lit", "args": [{v:e}, {{"m": 1}}]}}"#)
}

/// The handle with its rose, the first block, which has no frame, at the bounds `x`, `y` and
/// `z` in metres.
fn rose(x: [f64; 2], y: [f64; 2], z: [f64; 2]) -> Evaluation {
    rose_at(None, x, y, z)
}

/// [`rose`], with `at` as the rose's frame when given.
fn rose_at(at: Option<&str>, x: [f64; 2], y: [f64; 2], z: [f64; 2]) -> Evaluation {
    let (_, given, profile) =
        case("generated child handle:sash1, handedness in context (casement-in-wall.ifcx)");
    let mut doc = document("example.org/hardware/lever-handle@1.0.0");
    let rose = op_mut(&mut doc, 0);
    let bounds = |[a, b]: [f64; 2]| {
        parse(&format!(
            r#"{{"op": "list", "args": [{}, {}]}}"#,
            lit(a),
            lit(b)
        ))
        .expect("parses")
    };
    rose.insert("x".into(), bounds(x));
    rose.insert("y".into(), bounds(y));
    rose.insert("z".into(), bounds(z));
    if let Some(at) = at {
        rose.insert("at".into(), parse(at).expect("parses"));
    }
    load(&doc).evaluate(&given, &profile).expect("evaluates")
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
    let eval = rose_at(Some(AT), [0.0, 1.0], [0.0, 2.0], [0.0, 3.0]);
    let bake = eval.bake(&mut Rules).expect("bakes");
    let mesh = &bake.children()["Body"].attributes["usd::usdgeom::mesh"];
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
    let bake = eval.bake(&mut Rules).expect("bakes");
    let points = bake.children()["Body"].attributes["usd::usdgeom::mesh"].clone();
    let points = get(&points, "points").map(canon).expect("points");
    assert!(
        points.starts_with(
            "[[0.000001,-0.000001,0],[0.000002,-0.000001,0],[0.000002,0,0],[0.000001,0,0],\
             [0.000001,-0.000001,1.234567],"
        ),
        "{points}"
    );
}

/// A kernel that meshes by the rules, then reverses the triangles or swaps the first two
/// points (with their indices). Both keep the surface and its winding.
struct Permuting {
    swap_points: bool,
}

impl Kernel for Permuting {
    fn extrude(&mut self, outline: &Outline, levels: [f64; 2]) -> Result<Mesh, KernelFailure> {
        let mut m = Rules.extrude(outline, levels)?;
        if self.swap_points {
            m.points.swap(0, 1);
            for i in m.triangles.iter_mut().flatten() {
                *i = match *i {
                    0 => 1,
                    1 => 0,
                    i => i,
                };
            }
        } else {
            m.triangles.reverse();
        }
        Ok(m)
    }
}

/// `spec/ops.md` fixes the order of both lists and the outputDigest hashes them, so a mesh in
/// another order is rejected, not baked as another child.
#[test]
fn a_mesh_out_of_spec_order_does_not_bake() {
    for swap_points in [false, true] {
        assert!(
            matches!(
                handle().bake(&mut Permuting { swap_points }),
                Err(BakeError::Rejected { path, .. }) if path == "#/representations/0/ops/0"
            ),
            "swap_points: {swap_points}"
        );
    }
}

/// A definition without `interface.ports` writes no `ports`; one whose port `when` is false
/// writes `ports` without that port. A frame without axes is written with the object axes, and
/// an empty label is kept.
#[test]
fn ports_follow_the_definition() {
    let eval = handle();
    let bake = eval.bake(&mut Rules).expect("bakes");
    let stamp = Stamp {
        inputs_hash: "sha256-x",
        evaluator: "test@0.0.0",
    };
    assert!(get(&eval.derived(&bake, stamp), "ports").is_none());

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
    waste.insert("system".into(), Value::String(String::new()));
    let Some(Value::Object(frame)) = waste.get_mut("frame") else {
        panic!("the waste frame")
    };
    frame.remove("axis");
    frame.remove("refDirection");
    let eval = load(&doc).evaluate(&given, &profile).expect("evaluates");
    let bake = eval.bake(&mut Rules).expect("bakes");
    let ports = get(&eval.derived(&bake, stamp), "ports").map(canon);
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
    assert_eq!(get(waste, "system").map(canon).as_deref(), Some(r#""""#));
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

/// A kernel that meshes by the rules and records each call's levels and first outline point;
/// with `pend_first` its first call stops as pending.
#[derive(Default)]
struct Recording {
    pend_first: bool,
    levels: Vec<[f64; 2]>,
    corners: Vec<[f64; 2]>,
}

impl Kernel for Recording {
    fn extrude(&mut self, outline: &Outline, levels: [f64; 2]) -> Result<Mesh, KernelFailure> {
        if std::mem::take(&mut self.pend_first) {
            return Err(KernelFailure::Pending);
        }
        self.levels.push(levels);
        if let Outline::Polygon(o) = outline {
            self.corners.push(o[0]);
        }
        Rules.extrude(outline, levels)
    }
}

/// The handle with its lever in a second material, `accent`: its document, values and profile.
fn accented_handle() -> (Value, BTreeMap<String, Value>, Vec<String>) {
    let (_, mut given, profile) =
        case("generated child handle:sash1, handedness in context (casement-in-wall.ifcx)");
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

/// The kernel runs in record order, not in child-name order: the accented handle names the
/// part `Body.accent` before `Body.material`.
#[test]
fn the_kernel_runs_in_record_order() {
    let (doc, given, profile) = accented_handle();
    let eval = load(&doc).evaluate(&given, &profile).expect("evaluates");

    let mut first_pends = Recording {
        pend_first: true,
        ..Recording::default()
    };
    assert_eq!(
        eval.bake(&mut first_pends),
        Err(BakeError::Pending {
            path: "#/representations/0/ops/0".into()
        })
    );
    let mut kernel = Recording::default();
    let bake = eval.bake(&mut kernel).expect("bakes");
    let names: Vec<&String> = bake.children().keys().collect();
    assert_eq!(names, ["Body.accent", "Body.material"]);
    assert_eq!(kernel.levels, [[0.0, 0.01], [0.01, 0.045], [0.045, 0.065]]);
}

/// Entries that share a key run in definition order: the handle split into `Body`, `Body` at
/// a target view and `Body` again calls the kernel rose, neck, lever.
#[test]
fn entries_sharing_a_key_run_in_definition_order() {
    let (_, given, profile) =
        case("generated child handle:sash1, handedness in context (casement-in-wall.ifcx)");
    let mut doc = document("example.org/hardware/lever-handle@1.0.0");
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
    let eval = load(&doc).evaluate(&given, &profile).expect("evaluates");
    let mut kernel = Recording::default();
    let bake = eval.bake(&mut kernel).expect("bakes");
    let names: Vec<&String> = bake.children().keys().collect();
    assert_eq!(names, ["Body", "Body@PLAN_VIEW"]);
    assert_eq!(kernel.levels, [[0.0, 0.01], [0.01, 0.045], [0.045, 0.065]]);
}

/// Envelopes bake in id order by code units: `Z` before `a`, so an upper-case id, which the id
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
    let eval = load(&doc).evaluate(&given, &profile).expect("evaluates");
    let mut kernel = Recording::default();
    eval.bake(&mut kernel).expect("bakes");
    // The installation zone starts at y = -depth, the functional one 0.55 m further out.
    let [.., first, second] = kernel.corners[..] else {
        panic!("two envelopes")
    };
    assert!(first[1] > second[1], "{first:?} then {second:?}");
}

/// A child name with `/`, which an outputDigest key cannot hold, does not bake (provisional).
#[test]
fn unusable_child_names_do_not_bake() {
    let (_, given, profile) =
        case("generated child handle:sash1, handedness in context (casement-in-wall.ifcx)");
    let mut doc = document("example.org/hardware/lever-handle@1.0.0");
    let Some(Value::Object(entry)) =
        get_mut(&mut doc, &["representations"]).and_then(|e| match e {
            Value::Array(a) => a.first_mut(),
            _ => None,
        })
    else {
        panic!("an entry")
    };
    entry.insert("targetView".into(), Value::String("PLAN/VIEW".into()));
    let eval = load(&doc).evaluate(&given, &profile).expect("evaluates");
    assert_eq!(
        eval.bake(&mut Rules),
        Err(BakeError::ChildName {
            name: "Body@PLAN/VIEW".into(),
            reason: "it holds '/'"
        })
    );
}

/// Two representation entries that give one child name do not bake (provisional).
#[test]
fn colliding_representations_do_not_bake() {
    // `Body@v` splits into `Body@v.accent` and `Body@v.material`; `Body@v.material` is a
    // second entry's own name.
    let (mut doc, given, profile) = accented_handle();
    let Some(Value::Array(entries)) = get_mut(&mut doc, &["representations"]) else {
        panic!("representations")
    };
    let mut second = entries[0].clone();
    if let (Value::Object(a), Value::Object(b)) = (&mut entries[0], &mut second) {
        a.insert("targetView".into(), Value::String("v".into()));
        b.insert("targetView".into(), Value::String("v.material".into()));
        let rose = match b.get("ops") {
            Some(Value::Array(ops)) => ops.first().cloned(),
            _ => None,
        };
        let mut rose = rose.expect("the rose");
        if let Value::Object(r) = &mut rose {
            r.insert("id".into(), Value::String("rose2".into()));
        }
        b.insert("ops".into(), Value::Array(vec![rose]));
    }
    entries.push(second);
    let eval = load(&doc).evaluate(&given, &profile).expect("evaluates");
    assert_eq!(
        eval.bake(&mut Rules),
        Err(BakeError::ChildName {
            name: "Body@v.material".into(),
            reason: "two partition entries share it"
        })
    );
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

fn number(v: &Value) -> f64 {
    common::text(v).parse().expect("a number")
}

fn pair(v: Option<&Value>) -> [f64; 2] {
    match common::items(v) {
        [a, b] => [number(a), number(b)],
        _ => panic!("a pair"),
    }
}

fn member(v: &Value, key: &str) -> f64 {
    number(get(v, key).expect(key))
}

/// The rectangle (x0, y0), (x1, y0), (x1, y1), (x0, y1).
fn corners(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<[f64; 2]> {
    vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
}

/// The case's frame applied to a local point and rounded (`spec/ops.md`, Numbers): the vectors
/// have at most one frame, and an axis and refDirection that are unit already.
fn placed(frames: &[Value], p: [f64; 3]) -> [f64; 3] {
    let p = frames.iter().fold(p, |p, f| {
        let triple = |k: &str| match common::items(get(f, k)) {
            [a, b, c] => [number(a), number(b), number(c)],
            _ => panic!("{k}"),
        };
        let (o, z, x) = (triple("origin"), triple("axis"), triple("refDirection"));
        let y = [
            z[1] * x[2] - z[2] * x[1],
            z[2] * x[0] - z[0] * x[2],
            z[0] * x[1] - z[1] * x[0],
        ];
        [0, 1, 2].map(|i| ((o[i] + p[0] * x[i]) + p[1] * y[i]) + p[2] * z[i])
    });
    p.map(|v| {
        let scaled = v * 1e6;
        let floor = scaled.floor();
        let whole = if scaled - floor >= 0.5 {
            floor + 1.0
        } else {
            floor
        };
        whole / 1e6 + 0.0
    })
}

/// `spec_mesh` gives the reference tool's meshes in `spec/vectors/meshes.json`, for
/// every case: the points, placed and rounded, and the triangles. Polygons are first taken as
/// `spec/ops.md` Outlines says: a last point equal to the first dropped, a clockwise one
/// reversed.
#[test]
fn rules_give_the_vector_triangles() {
    let vectors = parse(include_str!("../../../spec/vectors/meshes.json")).expect("parses");
    let cases = common::items(get(&vectors, "cases"));
    for case in cases {
        let op = get(case, "op").expect("op");
        let levels = match get(op, "depth") {
            Some(d) => [0.0, number(d)],
            None => pair(get(op, "z")),
        };
        let outline = match get(op, "profile") {
            None => {
                let ([x0, x1], [y0, y1]) = (pair(get(op, "x")), pair(get(op, "y")));
                Outline::Polygon(corners(x0, y0, x1, y1))
            }
            Some(p) => match get(p, "op") {
                Some(Value::String(k)) if k == "rectangle" => {
                    let [ou, ov] = pair(get(p, "origin"));
                    let (x, y) = (member(p, "x"), member(p, "y"));
                    Outline::Polygon(corners(ou, ov, ou + x, ov + y))
                }
                Some(Value::String(k)) if k == "rectangleHollow" => {
                    let (x, y, w) = (member(p, "x"), member(p, "y"), member(p, "wall"));
                    Outline::Hollow {
                        outer: corners(0.0, 0.0, x, y),
                        inner: corners(w, w, x - w, y - w),
                    }
                }
                Some(Value::String(k)) if k == "polygon" => {
                    let mut points: Vec<[f64; 2]> = common::items(get(p, "points"))
                        .iter()
                        .map(|q| pair(Some(q)))
                        .collect();
                    if points.len() > 1 && points.first() == points.last() {
                        points.pop();
                    }
                    let n = points.len();
                    let area: f64 = (0..n)
                        .map(|i| {
                            let (a, b) = (points[i], points[(i + 1) % n]);
                            a[0] * b[1] - b[0] * a[1]
                        })
                        .sum();
                    if area < 0.0 {
                        // p0, pn−1, …, p1
                        points[1..].reverse();
                    }
                    Outline::Polygon(points)
                }
                other => panic!("a profile the vectors do not use: {other:?}"),
            },
        };
        let mesh = spec_mesh(&outline, levels).expect("an ear");
        let frames = common::items(get(case, "frames"));
        let points: Vec<[f64; 3]> = mesh.points.iter().map(|&p| placed(frames, p)).collect();
        let want: Vec<[f64; 3]> = common::items(get(case, "points"))
            .iter()
            .map(|p| match common::items(Some(p)) {
                [a, b, c] => [number(a), number(b), number(c)],
                _ => panic!("a point"),
            })
            .collect();
        assert_eq!(points, want, "{:?}", get(case, "name"));
        let want: Vec<u32> = common::items(get(case, "faceVertexIndices"))
            .iter()
            .map(|i| match i {
                Value::Number(i) => *i as u32,
                _ => panic!("an index"),
            })
            .collect();
        let got: Vec<u32> = mesh.triangles.iter().flatten().copied().collect();
        assert_eq!(got, want, "{:?}", get(case, "name"));
    }
    assert!(!cases.is_empty());
}

/// `limitOutput` on bytes is per instance: 13,500 `circleHollow` extrudes, 9,900 in
/// `Body.accent` and 3,600 in `Body.material`. Neither part's mesh is over 64 MiB, their sum is,
/// and it is found before either part's mesh tree is built, so a memory-capped wasm instance
/// returns the error instead of trapping. Their 864,000 points are within the point bound.
#[test]
fn the_byte_limit_sums_the_parts() {
    let (mut doc, given, profile) = accented_handle();
    let (h, r, w) = (
        1.2345678901234568e30,
        4.234567890123457e27,
        1.2345678901234568e27,
    );
    let ops: Vec<String> = (0..13_500)
        .map(|i| {
            let material = if i < 9_900 { "accent" } else { "material" };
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
    assert_eq!(eval.bake(&mut Rules), Err(BakeError::LimitOutput));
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
    assert_eq!(m(BakeError::Pending { path }.marker()), None);
}
