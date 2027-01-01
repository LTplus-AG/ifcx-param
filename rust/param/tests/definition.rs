// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The slice evaluator: bounded walks, evaluation errors, and record determinism pins. The pins
//! run on every target CI tests (x86_64 and aarch64 natively, wasm32-wasip1 under wasmtime), so
//! a platform difference in the records or their hashes fails here.

use std::collections::BTreeMap;

use ifcx_param::definition::{Definition, Failure, LoadError};
use ifcx_param::hash::value_digest;
use ifcx_param::jcs::{canonical_string, parse, Value};

/// A canonical definition with a length input `w` (default 1 m), a material input `mat`, and
/// the given extra members. Every solid takes `mat`.
fn definition(extra: &str) -> String {
    let base = r#"{"form": "canonical", "kind": "definition", "id": "example.org/test/box",
        "version": "1.0.0", "language": "ifcx-param/1.0",
        "inputs": {"w": {"type": "length", "default": {"q": "1", "u": "m"}},
            "mat": {"type": "material", "default": {"uri": "https://example.org/steel"}}}"#;
    let text = format!(
        "{base}{}{extra}}}",
        if extra.is_empty() { "" } else { ", " }
    );
    canonical_string(&parse(&text).expect("test JSON")).expect("canonical")
}

fn r(name: &str) -> String {
    format!(r#"{{"op": "ref", "args": ["{name}"]}}"#)
}

fn m(x: f64) -> String {
    format!(r#"{{"op": "lit", "args": [{x}, {{"m": 1}}]}}"#)
}

/// A rotated frame's axis and angle.
const AXIS: &str = r#"{"op": "list", "args": [{"op": "lit", "args": [0]}, {"op": "lit", "args": [0]}, {"op": "lit", "args": [1]}]}"#;
const ANGLE: &str = r#"{"op": "lit", "args": [0, {"rad": 1}]}"#;

fn interval(a: &str, b: &str) -> String {
    format!(r#"{{"op": "list", "args": [{a}, {b}]}}"#)
}

fn body(ops: &str) -> String {
    format!(r#""representations": [{{"identifier": "Body", "ops": [{ops}]}}]"#)
}

fn values(json: &str) -> BTreeMap<String, Value> {
    match parse(json).expect("test JSON") {
        Value::Object(m) => m.into_iter().collect(),
        _ => panic!("values are an object"),
    }
}

/// `json`'s values with `mat` given, since a material input's `uri` default names no node.
fn with_mat(json: &str) -> BTreeMap<String, Value> {
    let mut v = values(json);
    v.entry("mat".into())
        .or_insert_with(|| parse(r#"{"ref": "material-steel"}"#).unwrap());
    v
}

/// The member at `path`, object keys and array indices alike.
fn at<'a>(v: &'a Value, path: &[&str]) -> &'a Value {
    path.iter().fold(v, |v, k| match v {
        Value::Object(m) => &m[*k],
        Value::Array(a) => &a[k.parse::<usize>().unwrap()],
        _ => panic!("no {k}"),
    })
}

/// The one load error of `text`: a document with one mistake reports it once (E2).
fn load_error(text: &str) -> LoadError {
    match Definition::load(text) {
        Err(errors) if errors.len() == 1 => errors[0].clone(),
        Err(errors) => panic!("not one load error: {errors:?}"),
        Ok(_) => panic!("loads"),
    }
}

/// Every load error of `text` as `invalid <path>` or `unsupported <path>`, in the order the
/// loader reports them.
fn load_errors(text: &str) -> Vec<String> {
    match Definition::load(text) {
        Err(errors) => errors
            .iter()
            .map(|e| match e {
                LoadError::Invalid { path, .. } => format!("invalid {path}"),
                LoadError::Unsupported { path, .. } => format!("unsupported {path}"),
                _ => panic!("{e:?}"),
            })
            .collect(),
        Ok(_) => panic!("loads"),
    }
}

fn unsupported(text: &str) -> String {
    match load_error(text) {
        e @ LoadError::Unsupported { .. } => {
            assert_eq!(e.registry_code(), "unsupported");
            e.path().to_string()
        }
        other => panic!("not unsupported: {other:?}"),
    }
}

/// A definition that uses itself through `ref` is a load error at the `ref`, found before the
/// walk over nested definitions recurses.
#[test]
fn a_definition_that_uses_itself_is_a_load_error() {
    let ops = format!(
        r#"{{"op": "use", "ref": {{"definition": "example.org/test/box@1.0.0", "digest": "sha256-{}"}}, "id": "self"}}"#,
        "0".repeat(64)
    );
    let text = definition(&body(&ops));
    let itself = |_: &str, _: &str| Some(text.clone());
    let errors = Definition::load_with(&text, &itself).expect_err("a cycle");
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!(errors[0].registry_code(), "load");
    assert_eq!(errors[0].path(), "/representations/0/ops/0/ref");
}

/// A cycle among derived values is a load error, found by an iterative walk.
#[test]
fn a_derived_cycle_is_a_load_error() {
    let text = definition(&format!(
        r#""derived": {{"a": {{"type": "length", "expr": {}}}, "b": {{"type": "length", "expr": {}}}}}"#,
        r("b"),
        r("a")
    ));
    match load_error(&text) {
        LoadError::Invalid { path, .. } => assert!(path.starts_with("/derived/")),
        other => panic!("{other:?}"),
    }
}

/// A chain of derived values each reading the one before is checked and evaluated without
/// recursion: the depth of the chain is not the depth of the stack. The block reads the last
/// link, so evaluation walks the whole chain.
#[test]
fn a_long_derived_chain_evaluates_iteratively() {
    const N: usize = 5_000;
    let mut derived = vec![format!(r#""d0": {{"type": "length", "expr": {}}}"#, r("w"))];
    for i in 1..N {
        derived.push(format!(
            r#""d{i}": {{"type": "length", "expr": {}}}"#,
            r(&format!("d{}", i - 1))
        ));
    }
    let last = r(&format!("d{}", N - 1));
    let block = format!(
        r#"{{"op": "block", "material": {{"op": "ref", "args": ["mat"]}}, "x": {}, "y": {}, "z": {}}}"#,
        interval(&m(0.0), &last),
        interval(&m(0.0), &m(1.0)),
        interval(&m(0.0), &m(1.0))
    );
    let text = definition(&format!(
        r#""derived": {{{}}}, {}"#,
        derived.join(", "),
        body(&block)
    ));
    let def = Definition::load(&text).expect("loads");
    let eval = def
        .evaluate(&with_mat(r#"{"w": 2}"#), &[])
        .expect("evaluates");
    let records = eval.records();
    let x = at(&records, &["representations", "Body", "0", "block", "x"]);
    assert_eq!(canonical_string(x).unwrap(), "[0,2]");
}

fn failure(text: &str, values_json: &str) -> Failure {
    let def = Definition::load(text).expect("loads");
    def.evaluate(&with_mat(values_json), &[])
        .expect_err("fails")
}

fn code(f: &Failure) -> &str {
    match f {
        Failure::Evaluation { code, .. } => code,
        Failure::Validation(errors) => errors[0].code,
        Failure::Check(_) => "check",
        _ => "other",
    }
}

#[test]
fn evaluation_errors() {
    let block = |x: &str| {
        definition(&body(&format!(
            r#"{{"op": "block", "material": {{"op": "ref", "args": ["mat"]}}, "x": {x}, "y": {}, "z": {}}}"#,
            interval(&m(0.0), &m(1.0)),
            interval(&m(0.0), &m(1.0))
        )))
    };
    assert_eq!(
        code(&failure(&block(&interval(&r("w"), &m(0.5))), "{}")),
        "interval"
    );
    let extrude = |profile: &str, depth: &str| {
        definition(&body(&format!(
            r#"{{"op": "extrude", "material": {{"op": "ref", "args": ["mat"]}}, "profile": {profile}, "depth": {depth}}}"#
        )))
    };
    let circle = |radius: &str| format!(r#"{{"op": "circle", "radius": {radius}}}"#);
    assert_eq!(
        code(&failure(&extrude(&circle(&m(0.0)), &m(1.0)), "{}")),
        "nonPositiveSize"
    );
    assert_eq!(
        code(&failure(&extrude(&circle(&m(0.1)), &m(-1.0)), "{}")),
        "nonPositiveSize"
    );
    let hollow = format!(
        r#"{{"op": "circleHollow", "radius": {}, "wall": {}}}"#,
        m(0.1),
        r("w")
    );
    assert_eq!(
        code(&failure(&extrude(&hollow, &m(1.0)), "{}")),
        "hollowWall"
    );
    // A wall of zero or below is `hollowWall` at the wall too, not an inner ring outside the
    // outer one; the limit is half the smaller side or the radius.
    let walled =
        |head: &str, wall: f64| extrude(&format!(r#"{{{head}, "wall": {}}}"#, m(wall)), &m(1.0));
    let rect_head = format!(
        r#""op": "rectangleHollow", "x": {}, "y": {}"#,
        m(2.0),
        m(2.0)
    );
    let circle_head = format!(r#""op": "circleHollow", "radius": {}"#, m(1.0));
    for head in [&rect_head, &circle_head] {
        for wall in [-0.5, 0.0, -0.0] {
            let f = failure(&walled(head, wall), "{}");
            let (code, path, _) = evaluation(&f);
            assert_eq!(code, "hollowWall", "{wall}");
            assert!(path.ends_with("/profile/wall"), "{path}");
        }
        Definition::load(&walled(head, 0.5))
            .expect("loads")
            .evaluate(&with_mat("{}"), &[])
            .expect("a wall of 0.5 m evaluates");
    }
    let v = |x: i32, y: i32, z: i32| {
        format!(
            r#"{{"op": "list", "args": [{{"op": "lit", "args": [{x}]}}, {{"op": "lit", "args": [{y}]}}, {{"op": "lit", "args": [{z}]}}]}}"#
        )
    };
    let skew = definition(&body(&format!(
        r#"{{"op": "extrude", "material": {{"op": "ref", "args": ["mat"]}}, "profile": {}, "depth": {}, "at": {{"axis": {}, "refDirection": {}}}}}"#,
        circle(&m(0.1)),
        m(1.0),
        v(0, 0, 1),
        v(0, 0, 2)
    )));
    assert_eq!(code(&failure(&skew, "{}")), "frameAxis");
    assert_eq!(
        code(&failure(
            &block(&interval(&m(0.0), &r("w"))),
            r#"{"w": "x"}"#
        )),
        "valueType"
    );
    assert_eq!(
        code(&failure(&block(&interval(&m(0.0), &r("w"))), r#"{"v": 1}"#)),
        "undeclaredKey"
    );
}

/// The basin of the example catalog, with values no vector holds, under both bake profiles.
/// The record set, the partition and `sourceHash` are pinned by digest.
#[test]
fn record_determinism_pins() {
    let carrier = parse(include_str!("../../../docs/examples/catalog-products.ifcx")).unwrap();
    let Value::Array(data) = at(&carrier, &["data"]) else {
        panic!("data")
    };
    let text = data
        .iter()
        .find_map(|n| match n {
            Value::Object(m) => match m.get("attributes").map(|a| at(a, &[])) {
                Some(Value::Object(a)) => match a.get("ifcxparam::definition") {
                    Some(Value::String(t)) if t.contains("\"example.org/sanitary/wall-basin\"") => {
                        Some(t.clone())
                    }
                    _ => None,
                },
                _ => None,
            },
            _ => None,
        })
        .expect("the basin");
    let def = Definition::load(&text).expect("loads");
    let given = values(
        r#"{"width": 0.55, "depth": 0.42, "tapHoleOffset": 0.07, "bowlHeight": 0.175,
            "material": {"ref": "a243b7a1-718b-572d-82be-88907b548174"}}"#,
    );
    let mut got = Vec::new();
    for profile in [vec![], vec!["Clearance".to_string()]] {
        let eval = def.evaluate(&given, &profile).expect("evaluates");
        got.push((
            value_digest(&eval.records()).unwrap(),
            value_digest(eval.partition()).unwrap(),
            eval.source_hash().to_string(),
        ));
    }
    // Computed by the reference emitter, spec/tools/emit.mjs, for the same values.
    let want = [
        (
            "sha256-58c5167251abaebe24b144afa599d289a263fe00f322f981b7986fb71320ed93",
            "sha256-f61330c56d6e05688977e917b9968fab1a854ad1df33fe2d9094a32dce162a39",
            "sha256-2ba436965328322138f405e83046d80e0b0c9f1d09c6810cadcab72fbc5431fa",
        ),
        (
            "sha256-a4b2ea99e2096ab9e06b9dcfab818d09c687927a78bdf46eaefaed3ce80ceec1",
            "sha256-9468e372c4ba5adeb36b1478d2e5b52a8375c84dc188a21883df0a07f5ef5f8d",
            "sha256-52fd388f3ca1a18faccb7bd9587efd42fe6752619a0df13616a6ac86a48671fa",
        ),
    ];
    for ((r, p, s), (wr, wp, ws)) in got.iter().zip(want) {
        assert_eq!((r.as_str(), p.as_str(), s.as_str()), (wr, wp, ws));
    }
}

fn lit(x: &str) -> String {
    format!(r#"{{"op": "lit", "args": [{x}]}}"#)
}

fn call(op: &str, a: &str, b: &str) -> String {
    format!(r#"{{"op": "{op}", "args": [{a}, {b}]}}"#)
}

/// `w / 0`, a derived value that fails when evaluated.
fn bad(name: &str) -> String {
    format!(
        r#""{name}": {{"type": "length", "expr": {}}}"#,
        call("/", &r("w"), &lit("0"))
    )
}

fn block_x(x: &str, when: Option<&str>) -> String {
    let when = when.map_or(String::new(), |w| format!(r#""when": {w}, "#));
    body(&format!(
        r#"{{"op": "block", {when}"material": {{"op": "ref", "args": ["mat"]}}, "x": {x}, "y": {}, "z": {}}}"#,
        interval(&m(0.0), &m(1.0)),
        interval(&m(0.0), &m(1.0))
    ))
}

fn evaluation(f: &Failure) -> (&str, &str, Option<&str>) {
    match f {
        Failure::Evaluation { code, path, at, .. } => (code, path, at.as_deref()),
        other => panic!("not an evaluation error: {other:?}"),
    }
}

/// A derived value's error takes effect only where an evaluated expression reads it: not in a
/// branch `&&` or `if` skips, and at the reading member when one does read it.
#[test]
fn a_derived_error_takes_effect_only_where_read() {
    let derived = format!(r#""derived": {{{}}}"#, bad("bad"));
    let skipped = call("&&", &lit("false"), &call(">", &r("bad"), &m(0.0)));
    let text = definition(&format!(
        "{derived}, {}",
        block_x(&interval(&m(0.0), &m(1.0)), Some(&skipped))
    ));
    let def = Definition::load(&text).unwrap();
    let eval = def
        .evaluate(&with_mat("{}"), &[])
        .expect("the error is never read");
    assert_eq!(
        canonical_string(at(&eval.records(), &["representations"])).unwrap(),
        "{}"
    );

    let branch = format!(
        r#"{{"op": "if", "args": [{}, {}, {}]}}"#,
        lit("false"),
        r("bad"),
        m(1.0)
    );
    let text = definition(&format!(
        "{derived}, {}",
        block_x(&interval(&m(0.0), &branch), None)
    ));
    assert!(Definition::load(&text)
        .unwrap()
        .evaluate(&with_mat("{}"), &[])
        .is_ok());

    let text = definition(&format!(
        "{derived}, {}",
        block_x(&interval(&m(0.0), &r("bad")), None)
    ));
    let f = failure(&text, "{}");
    let (_, path, at_) = evaluation(&f);
    assert_eq!(
        (path, at_),
        ("#/derived/bad/expr", Some("#/representations/0/ops/0/x"))
    );
}

/// Of two failing derived values, the left operand's error is reported, whatever their names.
#[test]
fn the_left_failing_operand_wins() {
    let derived = format!(r#""derived": {{{}, {}}}"#, bad("a"), bad("z"));
    let sum = call("+", &r("z"), &r("a"));
    let text = definition(&format!(
        "{derived}, {}",
        block_x(&interval(&m(0.0), &sum), None)
    ));
    assert_eq!(evaluation(&failure(&text, "{}")).1, "#/derived/z/expr");
}

/// Frame members evaluate in name order, each direction tested as it evaluates: a zero `axis`
/// fails before `origin` and `refDirection` are evaluated.
#[test]
fn a_zero_axis_fails_before_later_members() {
    let v = |x: i32, y: i32, z: i32| {
        format!(
            r#"{{"op": "list", "args": [{}, {}, {}]}}"#,
            lit(&x.to_string()),
            lit(&y.to_string()),
            lit(&z.to_string())
        )
    };
    let failing_origin = format!(
        r#"{{"op": "list", "args": [{}, {}, {}]}}"#,
        call("/", &r("w"), &lit("0")),
        m(0.0),
        m(0.0)
    );
    let failing_dir = format!(
        r#"{{"op": "list", "args": [{}, {}, {}]}}"#,
        call("/", &lit("1"), &lit("0")),
        lit("0"),
        lit("0")
    );
    let text = definition(&body(&format!(
        r#"{{"op": "block", "material": {{"op": "ref", "args": ["mat"]}}, "at": {{"axis": {}, "origin": {failing_origin}, "refDirection": {failing_dir}}}, "x": {}, "y": {}, "z": {}}}"#,
        v(0, 0, 0),
        interval(&m(0.0), &m(1.0)),
        interval(&m(0.0), &m(1.0)),
        interval(&m(0.0), &m(1.0))
    )));
    let f = failure(&text, "{}");
    assert_eq!(evaluation(&f).0, "frameAxis");
    assert_eq!(evaluation(&f).1, "#/representations/0/ops/0/at/axis");
}

/// `handedness` named only in a member the subset loads unread, an input's `ui.visible`, still
/// puts it in the context.
#[test]
fn handedness_in_an_unread_member_is_in_the_context() {
    let visible = format!(
        r#"{{"op": "==", "args": [{}, {{"op": "lit", "args": ["normal"]}}]}}"#,
        r("handedness")
    );
    let text = definition(&block_x(&interval(&m(0.0), &m(1.0)), None)).replacen(
        r#""type":"length"}"#,
        &format!(
            r#""type":"length","ui":{{"visible":{}}}}}"#,
            canonical_string(&parse(&visible).unwrap()).unwrap()
        ),
        1,
    );
    assert!(text.contains("handedness"));
    let eval = Definition::load(&text)
        .unwrap()
        .evaluate(&with_mat("{}"), &[])
        .unwrap();
    let context = at(eval.source_preimage(), &["context"]);
    assert_eq!(
        canonical_string(context).unwrap(),
        r#"{"handedness":"normal"}"#
    );
}

/// A solid's `part` loads and does not apply, since the material input names the part;
/// `clips`, a rotated frame and a frame written as an expression are outside the subset.
#[test]
fn op_members_outside_the_subset() {
    let op = |extra: &str| {
        definition(&body(&format!(
            r#"{{"op": "block", "material": {{"op": "ref", "args": ["mat"]}}, {extra}, "x": {}, "y": {}, "z": {}}}"#,
            interval(&m(0.0), &m(1.0)),
            interval(&m(0.0), &m(1.0)),
            interval(&m(0.0), &m(1.0))
        )))
    };
    let eval = Definition::load(&op(r#""part": "frame""#))
        .unwrap()
        .evaluate(&with_mat("{}"), &[])
        .unwrap();
    assert_eq!(
        canonical_string(at(
            &eval.records(),
            &["representations", "Body", "0", "part"]
        ))
        .unwrap(),
        r#""mat""#
    );
    // `clips` is 1.2: a load error in an earlier document, unsupported from 1.2.
    let clips = op(&format!(r#""clips": {}"#, lit("true")));
    assert_eq!(invalid_at(&clips), "/representations/0/ops/0/clips");
    assert_eq!(
        unsupported(&clips.replace("ifcx-param/1.0", "ifcx-param/1.2")),
        "/representations/0/ops/0/clips"
    );
    let rotate = format!(r#""at": {{"rotate": {{"axis": {AXIS}, "angle": {ANGLE}}}}}"#);
    // `rotate` is 1.3.
    assert_eq!(
        invalid_at(&op(&rotate)),
        "/representations/0/ops/0/at/rotate"
    );
    assert_eq!(
        unsupported(&op(&rotate).replace("ifcx-param/1.0", "ifcx-param/1.3")),
        "/representations/0/ops/0/at/rotate"
    );
    // A frame written as one expression is 1.2 (Annex C item 149).
    let whole = op(&format!(r#""at": {}"#, r("w")));
    assert_eq!(invalid_at(&whole), "/representations/0/ops/0/at");
    assert_eq!(
        unsupported(&whole.replace("ifcx-param/1.0", "ifcx-param/1.2")),
        "/representations/0/ops/0/at"
    );
}

fn invalid_at(text: &str) -> String {
    match load_error(text) {
        LoadError::Invalid { path, .. } => path,
        other => panic!("not invalid: {other:?}"),
    }
}

fn unit_block(extra: &str) -> String {
    format!(
        r#"{{"op": "block", "material": {{"op": "ref", "args": ["mat"]}}{extra}, "x": {0}, "y": {0}, "z": {0}}}"#,
        interval(&m(0.0), &m(1.0))
    )
}

/// Metadata the schema allows on entries, profiles and the interface loads; members the
/// subset does not evaluate are unsupported; schema violations are load errors.
#[test]
fn members_follow_the_schema() {
    let label = r#""label": {"en": "x"}"#;
    let entry = format!(
        r#""representations": [{{"identifier": "Body", {label}, "ops": [{}]}}]"#,
        unit_block("")
    );
    assert!(Definition::load(&definition(&entry)).is_ok());
    let extrude = |extra: &str| {
        definition(&body(&format!(
            r#"{{"op": "extrude", "material": {{"op": "ref", "args": ["mat"]}}, "depth": {}, "profile": {{"op": "circle", "radius": {}{extra}}}}}"#,
            m(1.0),
            m(0.1)
        )))
    };
    assert!(Definition::load(&extrude(&format!(", {label}"))).is_ok());
    assert!(Definition::load(&extrude(&format!(r#", "when": {}"#, lit("true")))).is_ok());
    // A profile takes no `emit`, whatever its value (Annex C item 148).
    for emit in ["true", "false"] {
        assert_eq!(
            load_errors(&extrude(&format!(r#", "emit": {emit}"#))),
            ["invalid /representations/0/ops/0/profile/emit"]
        );
    }
    let at = |members: &str| extrude(&format!(r#", "at": {{{members}}}"#));
    let axis = |m: &str, z: f64| {
        let [zero, z] = [0.0, z].map(|v| lit(&format!("{v:?}")));
        format!(r#""{m}": {{"op": "list", "args": [{zero}, {zero}, {z}]}}"#)
    };
    assert!(Definition::load(&at("")).is_ok());
    // Its frame's load rules are those of an op's `at`: one direction alone is an error.
    assert_eq!(
        invalid_at(&at(&axis("axis", 1.0))),
        "/representations/0/ops/0/profile/at/refDirection"
    );
    let with_body = |extra: &str| definition(&format!("{extra}, {}", body(&unit_block(""))));
    assert!(Definition::load(&with_body(&format!(r#""interface": {{{label}}}"#))).is_ok());
    let outputs = with_body(r#""interface": {"outputs": {}}"#);
    assert_eq!(invalid_at(&outputs), "/interface/outputs");
    assert_eq!(
        unsupported(&outputs.replace("ifcx-param/1.0", "ifcx-param/1.1")),
        "/interface/outputs"
    );
    let envelope = format!(
        r#""interface": {{"envelopes": {{"e": {}}}}}"#,
        unit_block("").replace(r#""material": {"op": "ref", "args": ["mat"]}, "#, "")
    );
    assert_eq!(
        invalid_at(&with_body(&envelope)),
        "/interface/envelopes/e/kind"
    );
    let check = |c: &str| with_body(&format!(r#""checks": {{"c": {c}}}"#));
    let t = lit("true");
    assert_eq!(
        invalid_at(&check(&format!(r#"{{"expr": {t}, "severity": "error"}}"#))),
        "/checks/c/message"
    );
    assert_eq!(
        invalid_at(&check(&format!(
            r#"{{"expr": {t}, "severity": "error", "message": {{"en": "m"}}, "bogus": 1}}"#
        ))),
        "/checks/c/bogus"
    );
    let two = definition(&body(&format!(
        "{}, {}",
        unit_block(r#", "id": "a""#),
        unit_block(r#", "id": "a""#)
    )));
    assert_eq!(invalid_at(&two), "/representations/0/ops/1/id");
    assert_eq!(
        invalid_at(&definition(&body(&unit_block(r#", "id": "_not""#)))),
        "/representations/0/ops/0/id"
    );
}

/// Properties and `ifc` attributes are typed at load, and the properties and `ifc.occurrence`
/// attributes are evaluated after geometry: a failure there fails the instance.
#[test]
fn outputs_are_typed_and_evaluated() {
    let with = |extra: &str| definition(&format!("{extra}, {}", body(&unit_block(""))));
    let undeclared = with(&format!(r#""properties": {{"a::P": {}}}"#, r("nope")));
    assert!(matches!(load_error(&undeclared), LoadError::Invalid { .. }));
    let divide = call("/", &r("w"), &lit("0"));
    let f = failure(
        &with(&format!(
            r#""properties": {{"a::P": {{"expr": {divide}}}}}"#
        )),
        "{}",
    );
    assert_eq!(evaluation(&f).1, "#/properties/a::P");
    let f = failure(
        &with(&format!(
            r#""class": "IfcMechanicalFastener", "ifc": {{"occurrence": {{"NominalLength": {divide}}}}}"#
        )),
        "{}",
    );
    assert_eq!(evaluation(&f).1, "#/ifc/occurrence/NominalLength");
    let type_only = with(&format!(
        r#""class": "IfcMechanicalFastener", "ifc": {{"type": {{"NominalLength": {divide}}}}}"#
    ));
    assert!(Definition::load(&type_only)
        .unwrap()
        .evaluate(&with_mat("{}"), &[])
        .is_ok());
}

/// A computed enumeration value that is not a member is the evaluation error `ifcEnumeration` at the
/// attribute, which the `failed` marker names.
#[test]
fn a_computed_enumeration_value_is_a_member() {
    let with = |tail: &str| {
        definition(&format!(
            r#""class": "IfcSlab", "ifc": {{"occurrence": {{"PredefinedType": {}}}}}, {}"#,
            call(
                "concat",
                r#"{"op": "lit", "args": ["BASE"]}"#,
                &format!(r#"{{"op": "lit", "args": ["{tail}"]}}"#)
            ),
            body(&unit_block(""))
        ))
    };
    let f = failure(&with("ANA"), "{}");
    assert_eq!(
        evaluation(&f),
        ("ifcEnumeration", "#/ifc/occurrence/PredefinedType", None)
    );
    assert_eq!(
        canonical_string(&f.marker().expect("a failed marker")).unwrap(),
        r#"{"reason":"ifcEnumeration","status":"failed"}"#
    );
    assert!(Definition::load(&with("SLAB"))
        .unwrap()
        .evaluate(&with_mat("{}"), &[])
        .is_ok());
}

/// A computed `IfcPositiveLengthMeasure` of zero or below is the evaluation error `ifcBound` at the
/// attribute, which the `failed` marker names.
#[test]
fn a_computed_positive_measure_is_above_zero() {
    let with = |expr: &str| {
        definition(&format!(
            r#""class": "IfcMechanicalFastener", "ifc": {{"occurrence": {{"NominalLength": {expr}}}}}, {}"#,
            body(&unit_block(""))
        ))
    };
    for expr in [
        call("-", &r("w"), &r("w")),
        format!(r#"{{"op": "neg", "args": [{}]}}"#, r("w")),
    ] {
        let f = failure(&with(&expr), "{}");
        assert_eq!(
            evaluation(&f),
            ("ifcBound", "#/ifc/occurrence/NominalLength", None)
        );
        assert_eq!(
            canonical_string(&f.marker().expect("a failed marker")).unwrap(),
            r#"{"reason":"ifcBound","status":"failed"}"#
        );
    }
    assert!(Definition::load(&with(&r("w")))
        .unwrap()
        .evaluate(&with_mat("{}"), &[])
        .is_ok());
}

/// An `ifc` value is of its attribute's value kind (`spec/settable-attributes.md`, decision 2): a
/// literal or a computed value of another type is a `load` error, whatever its bound would say.
#[test]
fn an_ifc_value_is_of_its_attributes_kind() {
    let with = |class: &str, node: &str, name: &str, expr: &str| {
        definition(&format!(
            r#""enums": {{"DOOR": [{{"id": "DOOR"}}]}}, "class": "{class}", "ifc": {{"{node}": {{"{name}": {expr}}}}}, {}"#,
            body(&unit_block(""))
        ))
    };
    let area = call("*", &m(1.0), &r("w"));
    let dimensionless = r#"{"op": "lit", "args": [2.5, {}]}"#.to_string();
    let member = r#"{"op": "lit", "args": [{"enum": "DOOR", "member": "DOOR"}]}"#.to_string();
    let (zero, text, truth) = (lit("0"), lit(r#""DOOR""#), lit("true"));
    // Each value kind with an attribute that has it, what fits and what does not.
    let check = |class: &str, node: &str, name: &str, fit: &[&String], other: &[&String]| {
        for expr in fit {
            Definition::load(&with(class, node, name, expr))
                .unwrap_or_else(|e| panic!("{name} {expr}: {e:?}"));
        }
        for expr in other {
            match load_error(&with(class, node, name, expr)) {
                LoadError::Invalid { code, path, .. } => assert_eq!(
                    (code, path),
                    ("load", format!("/ifc/{node}/{name}")),
                    "{expr}"
                ),
                e => panic!("{name} {expr}: {e:?}"),
            }
        }
    };
    let (door, kind) = ("IfcDoor", [&zero, &truth, &member]);
    check(door, "occurrence", "Description", &[&text], &kind);
    check(door, "type", "PredefinedType", &[&text], &kind);
    let flag = "ParameterTakesPrecedence";
    check(door, "type", flag, &[&truth], &[&zero, &text]);
    let wide = [&zero, &text, &area];
    check(door, "occurrence", "OverallWidth", &[&m(1.0)], &wide);
    let count = [&text, &truth, &dimensionless];
    check(
        "IfcStairFlight",
        "occurrence",
        "NumberOfRisers",
        &[&zero],
        &count,
    );
    let section = [&zero, &text, &dimensionless];
    check(
        "IfcReinforcingBar",
        "type",
        "CrossSectionArea",
        &[&area],
        &section,
    );
}

/// Value resolution reports every validation error, not the first.
#[test]
fn every_validation_error_is_reported() {
    let def = Definition::load(&definition(&body(&unit_block("")))).unwrap();
    let Err(Failure::Validation(errors)) = def.evaluate(&values(r#"{"zz": 1, "w": null}"#), &[])
    else {
        panic!("not a validation failure");
    };
    let got: Vec<(&str, &str)> = errors.iter().map(|e| (e.code, e.input.as_str())).collect();
    assert_eq!(
        got,
        [
            ("undeclaredKey", "zz"),
            ("missingMaterial", "mat"),
            ("nullValue", "w")
        ]
    );
    // Undeclared keys in UTF-16 order: U+1F600 (surrogate D83D) before U+FF61, the reverse of
    // their UTF-8 byte order.
    let Err(Failure::Validation(errors)) =
        def.evaluate(&values("{\"\u{FF61}\": 1, \"\u{1F600}\": 1}"), &[])
    else {
        panic!("not a validation failure");
    };
    let got: Vec<(&str, &str)> = errors.iter().map(|e| (e.code, e.input.as_str())).collect();
    assert_eq!(
        got,
        [
            ("undeclaredKey", "\u{1F600}"),
            ("undeclaredKey", "\u{FF61}"),
            ("missingMaterial", "mat")
        ]
    );
}

/// Round three of review: structural strings, envelope kinds, the `ifc.type` read rule, the
/// release, and invalid members that are not merely outside the subset.
#[test]
fn load_rules() {
    let with = |extra: &str| definition(&format!("{extra}, {}", body(&unit_block(""))));
    assert!(Definition::load(&definition(&body(&unit_block(r#", "part": """#)))).is_ok());
    assert_eq!(
        invalid_at(&definition(&body(&unit_block(r#", "part": "=x""#)))),
        "/representations/0/ops/0/part"
    );
    let view = format!(
        r#""representations": [{{"identifier": "Body", "targetView": "=x", "ops": [{}]}}]"#,
        unit_block("")
    );
    assert_eq!(
        invalid_at(&definition(&view)),
        "/representations/0/targetView"
    );
    let plain = unit_block("").replace(r#""material": {"op": "ref", "args": ["mat"]}, "#, "");
    let envelope = |kind: &str| {
        with(&format!(
            r#""interface": {{"envelopes": {{"e": {}}}}}"#,
            plain.replace(
                r#"{"op": "block","#,
                &format!(r#"{{"kind": "{kind}", "op": "block","#)
            )
        ))
    };
    assert!(Definition::load(&envelope("functional")).is_ok());
    // An op of the wrong kind, and the profile it lacks.
    assert_eq!(
        load_errors(&envelope("cutOut")),
        [
            "invalid /interface/envelopes/e/op",
            "invalid /interface/envelopes/e/profile"
        ]
    );
    // A cutOut is an extrude of a circle, and no other kind is an extrude.
    let bore = |kind: &str, profile: &str, extra: &str| {
        with(&format!(
            r#""interface": {{"envelopes": {{"e": {{"kind": "{kind}", "op": "extrude", "depth": {}, "profile": {profile}{extra}}}}}}}"#,
            m(0.1)
        ))
    };
    let circle = format!(r#"{{"op": "circle", "radius": {}}}"#, m(0.034));
    let square = format!(r#"{{"op": "rectangle", "x": {0}, "y": {0}}}"#, m(1.0));
    assert!(Definition::load(&bore("cutOut", &circle, "")).is_ok());
    for (text, path) in [
        (bore("cutOut", &square, ""), "profile/op"),
        (bore("functional", &circle, ""), "op"),
        (bore("cutOut", &circle, r#", "clips": []"#), "clips"),
        (bore("cutOut", &circle, r#", "part": "p""#), "part"),
        (bore("cutOut", &circle, r#", "emit": false"#), "emit"),
    ] {
        let (errors, path) = (
            load_errors(&text),
            format!("invalid /interface/envelopes/e/{path}"),
        );
        assert!(errors.contains(&path), "{path}: {errors:?}");
    }
    let handed = with(&format!(
        r#""class": "IfcMechanicalFastener", "ifc": {{"type": {{"ElementType": {}}}}}"#,
        r("handedness")
    ));
    assert_eq!(invalid_at(&handed), "/ifc/type/ElementType");
    let instance = definition(&format!(
        r#""derived": {{"d": {{"type": "length", "expr": {}}}}}, "class": "IfcMechanicalFastener", "ifc": {{"type": {{"NominalLength": {}}}}}, {}"#,
        r("w"),
        r("d"),
        body(&unit_block(""))
    ))
    .replace(
        r#""u":"m"},"type":"length"}"#,
        r#""u":"m"},"scope":"instance","type":"length"}"#,
    );
    assert_eq!(invalid_at(&instance), "/ifc/type/NominalLength");
    assert_eq!(
        invalid_at(&definition(&body(&unit_block(""))).replace("ifcx-param/1.0", "foo")),
        "/language"
    );
    assert_eq!(invalid_at(&with(r#""inputs2": {}"#)), "/inputs2");
    assert_eq!(
        invalid_at(&definition(&body(&unit_block(r#", "emit": 1"#)))),
        "/representations/0/ops/0/emit"
    );
    let not_material = unit_block("").replace(r#"["mat"]"#, r#"["w"]"#);
    assert_eq!(
        invalid_at(&definition(&body(&not_material))),
        "/representations/0/ops/0/material"
    );
    assert_eq!(invalid_at(&with(r#""enums": {"e": ["a"]}"#)), "/enums/e/0");
    assert_eq!(
        invalid_at(&definition(&body(r#"{"op": "nope"}"#))),
        "/representations/0/ops/0/op"
    );
}

/// Round four of review: pending typing, tables, enum types, property paths, input flags.
#[test]
fn load_rules_round_four() {
    let with = |extra: &str| definition(&format!("{extra}, {}", body(&unit_block(""))));
    let range = call("range", &lit("0"), &lit("3"));
    let pending = with(&format!(
        r#""derived": {{"n": {{"type": "integer", "expr": {range}}}}}"#
    ))
    .replace("ifcx-param/1.0", "ifcx-param/1.2");
    assert_eq!(unsupported(&pending), "/derived/n/expr");
    assert_eq!(
        invalid_at(&with(r#""tables": {"w": {"catalog": "example.org/x/y"}}"#)),
        "/inputs/w"
    );
    assert!(Definition::load(&with(r#""tables": {"t": {"catalog": "example.org/x/y"}}"#)).is_ok());
    assert_eq!(
        invalid_at(&with(
            r#""tables": {"t": {"catalog": "example.org/x/y", "columns": {}, "rows": {}}}"#
        )),
        "/tables/t/package"
    );
    let enum_input = definition(&body(&unit_block(""))).replace(
        r#""inputs":{"#,
        r#""inputs":{"e":{"optional":true,"type":{"enum":"nope"}},"#,
    );
    assert_eq!(invalid_at(&enum_input), "/inputs/e/type");
    let divide = call("/", &r("w"), &lit("0"));
    let f = failure(
        &with(&format!(
            r#""properties": {{"a::P": {{"expr": {divide}}}}}"#
        )),
        "{}",
    );
    assert_eq!(evaluation(&f).1, "#/properties/a::P");
    let flag = definition(&body(&unit_block(""))).replace(
        r#""default":{"q":"1","u":"m"},"#,
        r#""default":{"q":"1","u":"m"},"optional":"yes","#,
    );
    assert_eq!(invalid_at(&flag), "/inputs/w/optional");
    let ui = definition(&body(&unit_block(""))).replace(
        r#""type":"length"}"#,
        &format!(
            r#""type":"length","ui":{{"visible":{}}}}}"#,
            canonical_string(&parse(&m(1.0)).unwrap()).unwrap()
        ),
    );
    assert_eq!(invalid_at(&ui), "/inputs/w/ui/visible");
}

/// Round five of review: an outline point that is not finite fails the instance, and a
/// document over `limitAstNodes` does not load.
#[test]
fn outline_points_and_node_limit() {
    let extrude = |profile: &str| {
        definition(&body(&format!(
            r#"{{"op": "extrude", "material": {{"op": "ref", "args": ["mat"]}}, "depth": {}, "profile": {profile}}}"#,
            m(1.0)
        )))
    };
    let origin = interval(&m(1e308), &m(0.0));
    let rect = format!(
        r#"{{"op": "rectangle", "origin": {origin}, "x": {}, "y": {}}}"#,
        m(1e308),
        m(1.0)
    );
    let f = failure(&extrude(&rect), "{}");
    assert_eq!(
        evaluation(&f),
        ("nonFinite", "#/representations/0/ops/0/profile", None)
    );
    let circle = format!(
        r#"{{"op": "circle", "origin": {origin}, "radius": {}}}"#,
        m(1e308)
    );
    assert_eq!(evaluation(&failure(&extrude(&circle), "{}")).0, "nonFinite");
    // 101 derived values of 1,000 nodes each: a `max` over 999 literals.
    let wide = format!(
        r#"{{"op": "max", "args": [{}]}}"#,
        vec![lit("0"); 999].join(", ")
    );
    let derived: Vec<String> = (0..101)
        .map(|i| format!(r#""d{i:03}": {{"type": "integer", "expr": {wide}}}"#))
        .collect();
    let with_derived = |d: &[String]| {
        definition(&format!(
            r#""derived": {{{}}}, {}"#,
            d.join(", "),
            body(&unit_block(""))
        ))
    };
    // 99,000 nodes, plus the block's.
    assert!(Definition::load(&with_derived(&derived[..99])).is_ok());
    let text = with_derived(&derived);
    match load_error(&text) {
        LoadError::Invalid { code, .. } => assert_eq!(code, "limitAstNodes"),
        other => panic!("{other:?}"),
    }
}

/// Round six of review: interface expressions are typed, the id and version follow their
/// grammars, and strings are in NFC.
#[test]
fn load_rules_round_six() {
    let with = |extra: &str| definition(&format!("{extra}, {}", body(&unit_block(""))));
    let anchor = with(&format!(
        r#""interface": {{"anchors": {{"a": {{"point": {}}}}}}}"#,
        r("nope")
    ));
    assert_eq!(invalid_at(&anchor), "/interface/anchors/a/point");
    let anchor = |a: &str| with(&format!(r#""interface": {{"anchors": {{"a": {a}}}}}"#));
    assert_eq!(
        invalid_at(&anchor(&format!(r#"{{"point": {}}}"#, lit("true")))),
        "/interface/anchors/a/point"
    );
    assert_eq!(invalid_at(&anchor("{}")), "/interface/anchors/a/point");
    let port = |members: &str| {
        with(&format!(
            r#""interface": {{"ports": {{"p": {{"frame": {{}}, "flow": "SOURCE"{members}}}}}}}"#
        ))
    };
    let pipe = |extra: &str| {
        port(&format!(
            r#", "domain": "PIPE", "size": {}{extra}"#,
            m(0.03)
        ))
    };
    assert!(Definition::load(&pipe("")).is_ok());
    assert_eq!(
        load_errors(&port(r#", "size": 1"#)),
        [
            "invalid /interface/ports/p/domain",
            "invalid /interface/ports/p/size"
        ]
    );
    assert_eq!(
        invalid_at(&port(r#", "domain": "PIPE""#)),
        "/interface/ports/p/size"
    );
    assert_eq!(
        invalid_at(&port(&format!(
            r#", "domain": "PIPE", "size": {}"#,
            r("nope")
        ))),
        "/interface/ports/p/size"
    );
    // The height of a rectangular port (Annex C item 78) is a length, and `size` stays required.
    let height = |h: &str| format!(r#", "height": {h}"#);
    assert!(Definition::load(&pipe(&height(&m(0.2)))).is_ok());
    assert_eq!(
        invalid_at(&pipe(&height(&lit("1")))),
        "/interface/ports/p/height"
    );
    assert_eq!(
        invalid_at(&port(&format!(r#", "domain": "DUCT"{}"#, height(&m(0.2))))),
        "/interface/ports/p/size"
    );
    let uri = lit(r#""urn:x""#);
    let types = |t: &str| pipe(&format!(r#", "connectionTypes": {t}"#));
    assert!(Definition::load(&types(&format!(
        r#"{{"op": "list", "args": [{uri}, {uri}]}}"#
    )))
    .is_ok());
    assert_eq!(
        invalid_at(&types(&lit("5"))),
        "/interface/ports/p/connectionTypes"
    );
    assert!(Definition::load(&types(r#"{"op": "list", "args": []}"#)).is_ok());
    let nested = format!(r#"{{"op": "list", "args": [{{"op": "list", "args": [{uri}]}}]}}"#);
    assert_eq!(
        invalid_at(&types(&nested)),
        "/interface/ports/p/connectionTypes"
    );
    // A port frame with `rotate` (1.3): a load error before 1.3; from 1.3 its shape is checked,
    // then it is unsupported.
    let rotated = |r: &str| {
        with(&format!(
            r#""interface": {{"ports": {{"p": {{"frame": {{"rotate": {r}}}, "flow": "SOURCE", "domain": "PIPE", "size": {}}}}}}}"#,
            m(0.03)
        ))
    };
    let good = format!(r#"{{"axis": {AXIS}, "angle": {ANGLE}}}"#);
    let to_13 = |s: String| s.replace("ifcx-param/1.0", "ifcx-param/1.3");
    assert_eq!(
        invalid_at(&rotated(&good)),
        "/interface/ports/p/frame/rotate"
    );
    assert_eq!(
        unsupported(&to_13(rotated(&good))),
        "/interface/ports/p/frame/rotate"
    );
    assert_eq!(
        invalid_at(&to_13(rotated("5"))),
        "/interface/ports/p/frame/rotate"
    );
    // From 1.3 the frame's own members are typed beside `rotate`.
    let flat_origin = with(&format!(
        r#""interface": {{"ports": {{"p": {{"frame": {{"origin": {AXIS}, "rotate": {good}}}, "flow": "SOURCE", "domain": "PIPE", "size": {}}}}}}}"#,
        m(0.03)
    ));
    assert_eq!(
        load_errors(&to_13(flat_origin)),
        [
            "invalid /interface/ports/p/frame/origin",
            "unsupported /interface/ports/p/frame/rotate"
        ]
    );
    // With `origin` and `axis` both mistyped, both are reported, sorted by field path (E2).
    let both_bad = with(&format!(
        r#""interface": {{"ports": {{"p": {{"frame": {{"axis": {0}, "origin": {AXIS}, "refDirection": {AXIS}, "rotate": {good}}}, "flow": "SOURCE", "domain": "PIPE", "size": {0}}}}}}}"#,
        m(0.03)
    ));
    assert_eq!(
        load_errors(&to_13(both_bad)),
        [
            "invalid /interface/ports/p/frame/axis",
            "invalid /interface/ports/p/frame/origin",
            "unsupported /interface/ports/p/frame/rotate"
        ]
    );
    // `rotate`'s members have no types in the spec yet: a length angle is still unsupported.
    let long = format!(r#"{{"axis": {AXIS}, "angle": {}}}"#, m(0.03));
    assert_eq!(
        unsupported(&to_13(rotated(&long))),
        "/interface/ports/p/frame/rotate"
    );
    let half = format!(r#"{{"axis": {AXIS}}}"#);
    assert_eq!(
        invalid_at(&to_13(rotated(&half))),
        "/interface/ports/p/frame/rotate/angle"
    );
    let ghost = format!(r#"{{"axis": {}, "angle": {ANGLE}}}"#, r("nope"));
    assert_eq!(
        invalid_at(&to_13(rotated(&ghost))),
        "/interface/ports/p/frame/rotate/axis"
    );
    assert_eq!(
        unsupported(&to_13(rotated(&r("w")))),
        "/interface/ports/p/frame/rotate"
    );
    // An expression in `rotate`'s place has its names resolved.
    assert_eq!(
        invalid_at(&to_13(rotated(&r("nope")))),
        "/interface/ports/p/frame/rotate"
    );
    let volts = format!(r#", "voltage": {}"#, lit("230"));
    assert_eq!(invalid_at(&pipe(&volts)), "/interface/ports/p/voltage");
    let cable = |extra: &str| port(&format!(r#", "domain": "CABLE"{extra}"#));
    assert_eq!(
        invalid_at(&cable(&format!(r#", "phases": {}"#, m(1.0)))),
        "/interface/ports/p/phases"
    );
    let f = failure(&cable(&format!(r#", "phases": {}"#, lit("0"))), "{}");
    assert_eq!(
        evaluation(&f),
        ("portPhases", "#/interface/ports/p/phases", None)
    );
    // The `voltageType` of a CABLE port (Annex C item 70): a string in the closed set, a literal
    // tested at load and a computed value at evaluation.
    let supply = |v: &str| format!(r#", "voltageType": {v}"#);
    let quoted = |v: &str| lit(&format!(r#""{v}""#));
    let at = "/interface/ports/p/voltageType";
    // What the evaluated port holds as its `voltageType`.
    let stored = |text: &str| {
        let def = Definition::load(text).expect("loads");
        let evaluated = def.evaluate(&with_mat("{}"), &[]);
        match evaluated.expect("evaluates").ports() {
            Some(Value::Object(ports)) => match &ports["p"] {
                Value::Object(p) => p.get("voltageType").cloned(),
                other => panic!("not a port: {other:?}"),
            },
            other => panic!("no ports: {other:?}"),
        }
    };
    assert_eq!(stored(&cable("")), None);
    assert_eq!(invalid_at(&pipe(&supply(&quoted("AC")))), at);
    assert_eq!(invalid_at(&cable(&supply(&lit("230")))), at);
    for (v, in_set) in [
        ("AC", true),
        ("DC", true),
        ("ACDC", true),
        ("AC/DC", false),
        ("ac", false),
        ("", false),
    ] {
        let literal = cable(&supply(&quoted(v)));
        let computed = cable(&supply(&format!(
            r#"{{"op": "if", "args": [{}, {}, {}]}}"#,
            lit("true"),
            quoted(v),
            quoted("AC")
        )));
        if in_set {
            for text in [&literal, &computed] {
                assert_eq!(stored(text), Some(Value::String(v.into())), "{v}");
            }
            continue;
        }
        let errors = Definition::load(&literal).expect_err("does not load");
        let found: Vec<_> = errors
            .iter()
            .map(|e| (e.registry_code(), e.path()))
            .collect();
        assert_eq!(found, [("load", at)], "{v}");
        assert_eq!(
            evaluation(&failure(&computed, "{}")),
            ("portVoltageType", format!("#{at}").as_str(), None)
        );
    }
    // An optional member may be `{expr, when}` (Annex C item 165): left out where `when` is false,
    // its expression not evaluated, and tested at its own path where it is true.
    let guarded = |v: &str, when: &str| {
        cable(&supply(&format!(
            r#"{{"expr": {v}, "when": {}}}"#,
            lit(when)
        )))
    };
    let wrong = format!(
        r#"{{"op": "if", "args": [{}, {}, {}]}}"#,
        lit("true"),
        quoted("ac"),
        quoted("AC")
    );
    let ac = Some(Value::String("AC".into()));
    assert_eq!(stored(&guarded(&quoted("AC"), "true")), ac);
    assert_eq!(stored(&guarded(&wrong, "false")), None);
    assert_eq!(
        evaluation(&failure(&guarded(&wrong, "true"), "{}")),
        ("portVoltageType", format!("#{at}").as_str(), None)
    );
    assert_eq!(
        invalid_at(&guarded(&quoted("AC"), "1")),
        format!("{at}/when")
    );
    let half = |members: &str| cable(&supply(&format!("{{{members}}}")));
    let only_expr = half(&format!(r#""expr": {}"#, quoted("AC")));
    assert_eq!(invalid_at(&only_expr), format!("{at}/when"));
    let only_when = half(&format!(r#""when": {}"#, lit("true")));
    assert_eq!(invalid_at(&only_when), format!("{at}/expr"));
    // A malformed node is reported in the node, not as a missing `expr`.
    let node = cable(r#", "size": {"op": "lit", "args": []}"#);
    assert_eq!(invalid_at(&node), "/interface/ports/p/size/args");
    // A `size` the port needs takes no `when`.
    let size = format!(
        r#", "size": {{"expr": {}, "when": {}}}"#,
        m(0.1),
        lit("true")
    );
    assert!(Definition::load(&cable(&size)).is_ok());
    let high = format!(r#"{size}, "height": {}"#, m(0.1));
    assert_eq!(invalid_at(&cable(&high)), "/interface/ports/p/size");
    let no_expr = high.replacen(r#""expr""#, r#""other""#, 1);
    assert!(load_errors(&cable(&no_expr)).contains(&"invalid /interface/ports/p/size/expr".into()));
    let when_only = with(&format!(
        r#""properties": {{"a::P": {{"when": {}}}}}"#,
        lit("true")
    ));
    assert_eq!(invalid_at(&when_only), "/properties/a::P/expr");
    // A property that is left out, then one that is written.
    let property = |when: &str| {
        let text = with(&format!(
            r#""properties": {{"a::P": {{"expr": {}, "when": {}}}}}"#,
            m(2.0),
            lit(when)
        ));
        let def = Definition::load(&text).expect("loads");
        let evaluated = def.evaluate(&with_mat("{}"), &[]).expect("evaluates");
        evaluated.properties().get("a::P").cloned()
    };
    assert_eq!(property("false"), None);
    assert_eq!(property("true"), Some(Value::Number(2.0)));
    // A port fails before a property, and a port whose `when` is false is absent.
    let divide = call("/", &r("w"), &lit("0"));
    let port_and_property = |when: &str| {
        definition(&format!(
            r#""interface": {{"ports": {{"p": {{"frame": {{}}, "flow": "SOURCE", "domain": "PIPE", "size": {divide}{when}}}}}}}, "properties": {{"a::P": {{"expr": {divide}}}}}, {}"#,
            body(&unit_block(""))
        ))
    };
    assert_eq!(
        evaluation(&failure(&port_and_property(""), "{}")).1,
        "#/interface/ports/p/size"
    );
    let absent = format!(r#", "when": {}"#, lit("false"));
    assert_eq!(
        evaluation(&failure(&port_and_property(&absent), "{}")).1,
        "#/properties/a::P"
    );
    // An anchor may be named `op`: only an object of exactly `op` and `args` is an expression.
    let point = format!(r#"{{"op": "list", "args": [{0}, {0}, {0}]}}"#, m(0.0));
    let named_op = with(&format!(
        r#""interface": {{"anchors": {{"op": {{"point": {point}}}}}}}"#
    ));
    assert!(Definition::load(&named_op).is_ok());
    // An anchor point typing leaves pending loads, since nothing evaluates it; a port, which
    // evaluates, is unsupported.
    let len = format!(
        r#"{{"op": "length", "args": [{{"op": "list", "args": [{}]}}]}}"#,
        lit("1")
    );
    let to_12 = |s: String| s.replace("ifcx-param/1.0", "ifcx-param/1.2");
    assert_eq!(
        unsupported(&to_12(pipe(&format!(r#", "code": {len}"#)))),
        "/interface/ports/p/code"
    );
    let at_len = format!(
        r#"{{"op": "pointAt", "args": [{{"op": "list", "args": [{point}]}}, {}]}}"#,
        lit("0")
    );
    let anchor_pending = to_12(with(&format!(
        r#""interface": {{"anchors": {{"a": {{"point": {at_len}}}}}}}"#
    )));
    assert!(Definition::load(&anchor_pending).is_ok());
    // So does an `ifc.type` value, and a `ui` flag, which nothing evaluates either.
    let positive = format!(r#"{{"op": ">", "args": [{len}, {}]}}"#, lit("0"));
    let type_pending = to_12(with(&format!(
        r#""class": "IfcMechanicalFastener", "ifc": {{"type": {{"NominalLength": {len}}}}}"#
    )));
    assert!(Definition::load(&type_pending).is_ok());
    let ui_pending = to_12(definition(&body(&unit_block(""))).replace(
        r#""type":"length"}"#,
        &format!(
            r#""type":"length","ui":{{"visible":{}}}}}"#,
            canonical_string(&parse(&positive).unwrap()).unwrap()
        ),
    ));
    assert!(Definition::load(&ui_pending).is_ok());
    // Each is unsupported where it calls `flatten`, whose elements only typing counts: no definition
    // loads with a `flatten` that `limitListLength` and Cost leave out.
    let nested = r#"{"op":"list","args":[{"op":"list","args":[{"op":"lit","args":[1]}]}]}"#;
    let flat = format!(r#"{{"op":"length","args":[{{"op":"flatten","args":[{nested}]}}]}}"#);
    let flat_point = format!(
        r#"{{"op":"list","args":[{{"op":"*","args":[{flat},{0}]}},{0},{0}]}}"#,
        m(0.0)
    );
    let anchor_flat = to_12(with(&format!(
        r#""interface": {{"anchors": {{"a": {{"point": {flat_point}}}}}}}"#
    )));
    assert_eq!(unsupported(&anchor_flat), "/interface/anchors/a/point");
    let type_flat = to_12(with(&format!(
        r#""class": "IfcMechanicalFastener", "ifc": {{"type": {{"NominalLength": {flat}}}}}"#
    )));
    assert_eq!(unsupported(&type_flat), "/ifc/type/NominalLength");
    let ui_flat = to_12(definition(&body(&unit_block(""))).replace(
        r#""type":"length"}"#,
        &format!(
            r#""type":"length","ui":{{"visible":{}}}}}"#,
            canonical_string(&parse(&positive.replace(&len, &flat)).unwrap()).unwrap()
        ),
    ));
    assert_eq!(unsupported(&ui_flat), "/inputs/w/ui/visible");
    // A pending `ifc.type` value still may not read an instance input.
    let handed_len = format!(
        r#"{{"op": "length", "args": [{{"op": "list", "args": [{}]}}]}}"#,
        r("handedness")
    );
    let handed_pending = to_12(with(&format!(
        r#""class": "IfcMechanicalFastener", "ifc": {{"type": {{"NominalLength": {handed_len}}}}}"#
    )));
    assert_eq!(invalid_at(&handed_pending), "/ifc/type/NominalLength");
    // Names resolve and releases hold whether typing covers the expression or not.
    let undeclared = format!(
        r#"{{"op": "length", "args": [{{"op": "list", "args": [{}]}}]}}"#,
        r("nope")
    );
    let ghost = to_12(with(&format!(
        r#""class": "IfcMechanicalFastener", "ifc": {{"type": {{"NominalLength": {undeclared}}}}}"#
    )));
    assert_eq!(invalid_at(&ghost), "/ifc/type/NominalLength");
    assert_eq!(
        invalid_at(&pipe(&format!(r#", "code": {len}"#))),
        "/interface/ports/p/code"
    );
    let is_bound = format!(r#"{{"op": "isBound", "args": [{}]}}"#, r("w"));
    let early_check = with(&format!(
        r#""checks": {{"c": {{"expr": {is_bound}, "message": {{"en": "m"}}, "severity": "error"}}}}"#
    ));
    assert_eq!(invalid_at(&early_check), "/checks/c/expr");
    let base = definition(&body(&unit_block("")));
    assert_eq!(
        invalid_at(&base.replace("example.org/test/box", "example.org/x//y")),
        "/id"
    );
    assert_eq!(
        invalid_at(&base.replace(r#""version":"1.0.0""#, r#""version":"1""#)),
        "/version"
    );
    assert!(Definition::load(
        &base.replace(r#""version":"1.0.0""#, r#""version":"1.0.0-rc.1+b5""#)
    )
    .is_ok());
    let not_nfc = with(r#""label": {"en": "é"}"#);
    assert_eq!(
        load_error(&not_nfc).to_string(),
        "notNfc at /label/en: the text is not in Unicode NFC, so it does not equal the text it looks like"
    );
}

/// `limitString` caps a string read from an input, not a derived string: a derived literal of
/// 4,097 code points reads as it would inline (`spec/limits.md`, the table).
#[test]
fn a_long_derived_string_is_not_capped() {
    let long = "a".repeat(4_097);
    let same = call("==", &r("s"), &lit(&format!("\"{long}\"")));
    let text = definition(&format!(
        r#""derived": {{"s": {{"type": "string", "expr": {}}}}},
        "checks": {{"c": {{"expr": {same}, "message": {{"en": "m"}}, "severity": "error"}}}}, {}"#,
        lit(&format!("\"{long}\"")),
        block_x(&interval(&m(0.0), &m(1.0)), None)
    ));
    let def = Definition::load(&text).expect("loads");
    def.evaluate(&with_mat("{}"), &[])
        .expect("the check reads the derived string");
}

/// The 2026-12-07 load rulings: a part without a material (Annex C item 47), half a frame
/// (item 72), one id grammar (item 46), and every load error reported, sorted by field path
/// (item 92, E2).
#[test]
fn load_rulings() {
    let no_mat_op = |extra: &str| {
        unit_block(extra).replace(r#""material": {"op": "ref", "args": ["mat"]}, "#, "")
    };
    let no_mat = |extra: &str| definition(&body(&no_mat_op(extra)));
    assert_eq!(
        load_errors(&no_mat(r#", "part": "frame""#)),
        ["invalid /representations/0/ops/0/material"]
    );
    // Neither member: the object's material. A representation whose own solids mix split and
    // unsplit is a load error at the first solid that mixes them, through a `group` too.
    assert!(Definition::load(&no_mat("")).is_ok());
    let mixed = |ops: &str| definition(&body(ops));
    let group = format!(r#"{{"op": "group", "ops": [{}]}}"#, no_mat_op(""));
    assert_eq!(
        load_errors(&mixed(&format!("{}, {group}", unit_block("")))),
        ["invalid /representations/0/ops/1/ops/0"]
    );
    // Reported beside the document's other load errors (E2).
    let typo = r#""derived": {"d": {"type": "length", "expr": {"op": "lit", "args": [true]}}}"#;
    assert_eq!(
        load_errors(&definition(&format!(
            "{typo}, {}",
            body(&format!("{}, {group}", unit_block("")))
        ))),
        [
            "invalid /derived/d/expr",
            "invalid /representations/0/ops/1/ops/0"
        ]
    );
    // Two entries that share a key share its partition; other keys do not.
    let entries = |view: &str| {
        definition(&format!(
            r#""representations": [{{"identifier": "Body", "ops": [{}]}}, {{"identifier": "Body"{view}, "ops": [{}]}}]"#,
            unit_block(""),
            no_mat_op("")
        ))
    };
    assert_eq!(
        load_errors(&entries("")),
        ["invalid /representations/1/ops/0"]
    );
    assert!(Definition::load(&entries(r#", "targetView": "PLAN_VIEW""#)).is_ok());

    // A child name holds no `/`, and no view names a part of another (Annex C item 151).
    let views = |views: &[&str]| {
        let entry = |v: &&str| {
            let view = match *v {
                "" => String::new(),
                v => format!(r#""targetView": "{v}", "#),
            };
            format!(
                r#"{{"identifier": "Body", {view}"ops": [{}]}}"#,
                no_mat_op("")
            )
        };
        let entries: Vec<String> = views.iter().map(entry).collect();
        definition(&format!(r#""representations": [{}]"#, entries.join(", ")))
    };
    for loads in [
        &["a", "a.b.c", "", "a.1", "a.b-c", "a.", "b.a"][..],
        &["a.b", "a.c", "a.b"],
    ] {
        assert!(Definition::load(&views(loads)).is_ok(), "{loads:?}");
    }
    assert_eq!(
        load_errors(&views(&["PLAN/VIEW", "a.b", "a", "a.b.c", "a.b"])),
        [
            "invalid /representations/0/targetView",
            "invalid /representations/1/targetView",
            "invalid /representations/3/targetView",
            "invalid /representations/4/targetView"
        ]
    );

    // Half a frame is a load error at the missing member, on an op and on a port.
    let v = format!(
        r#"{{"op": "list", "args": [{0}, {0}, {1}]}}"#,
        lit("0"),
        lit("1")
    );
    let half = unit_block(&format!(r#", "at": {{"axis": {v}}}"#));
    let at = |members: &str| definition(&body(&unit_block(&format!(r#", "at": {{{members}}}"#))));
    assert_eq!(
        load_errors(&at(&format!(r#""axis": {v}"#))),
        ["invalid /representations/0/ops/0/at/refDirection"]
    );
    assert_eq!(
        load_errors(&at(&format!(r#""refDirection": {v}"#))),
        ["invalid /representations/0/ops/0/at/axis"]
    );
    let port = |frame: &str, extra: &str| {
        definition(&format!(
            r#""interface": {{"ports": {{"p": {{"frame": {{{frame}}}, "flow": "SINK", "domain": "CABLE"{extra}}}}}}}, {}"#,
            body(&unit_block(""))
        ))
    };
    assert_eq!(
        load_errors(&port(&format!(r#""axis": {v}"#), "")),
        ["invalid /interface/ports/p/frame/refDirection"]
    );
    // A later release's entry: its release error and its own `when`'s error, not its ops.
    let axis = definition(&format!(
        r#""representations": [{{"identifier": "Body", "ops": [{}]}}, {{"identifier": "Axis", "when": {}, "ops": []}}]"#,
        unit_block(""),
        lit("1")
    ));
    assert_eq!(
        load_errors(&axis),
        [
            "invalid /representations/1/identifier",
            "invalid /representations/1/when",
        ]
    );
    // A 1.0 frame with `rotate` and half a frame: both errors.
    assert_eq!(
        load_errors(&at(&format!(
            r#""axis": {v}, "rotate": {{"axis": {AXIS}, "angle": {ANGLE}}}"#
        ))),
        [
            "invalid /representations/0/ops/0/at/refDirection",
            "invalid /representations/0/ops/0/at/rotate",
        ]
    );

    // Port phases: 1 to 3 (item 42 of #34's list).
    for (phases, ok) in [("0", false), ("1", true), ("3", true), ("4", false)] {
        let text = port("", &format!(r#", "phases": {}"#, lit(phases)));
        let def = Definition::load(&text).expect("loads");
        match def.evaluate(&with_mat("{}"), &[]) {
            Ok(_) => assert!(ok, "{phases}"),
            Err(f) => {
                assert!(!ok, "{phases}");
                assert_eq!(
                    evaluation(&f),
                    ("portPhases", "#/interface/ports/p/phases", None)
                );
            }
        }
    }

    // A port `size` and `height` are above zero (Annex C item 143): a literal is tested at load, a
    // computed value at evaluation, on a CABLE port too.
    let zero = call("-", &m(0.1), &m(0.1));
    for member in ["size", "height"] {
        let sized = |v: &str| match member {
            "size" => port("", &format!(r#", "size": {v}"#)),
            _ => port("", &format!(r#", "size": {}, "height": {v}"#, m(0.1))),
        };
        let path = format!("/interface/ports/p/{member}");
        for literal in [0.0, -0.1] {
            let errors = Definition::load(&sized(&m(literal))).expect_err("does not load");
            let found: Vec<_> = errors
                .iter()
                .map(|e| (e.registry_code(), e.path()))
                .collect();
            assert_eq!(found, [("portSize", path.as_str())]);
        }
        assert!(Definition::load(&sized(&m(0.1))).is_ok());
        assert_eq!(
            evaluation(&failure(&sized(&zero), "{}")),
            ("portSize", format!("#{path}").as_str(), None)
        );
    }

    // One id grammar for every id: upper case and `_` inside, never a leading `_`.
    let ids = definition(&format!(
        r#""enums": {{"DN": [{{"id": "DN15"}}]}}, "derived": {{"Area_m": {{"type": "length", "expr": {}}}}}, "checks": {{"Fits": {{"expr": {}, "severity": "error", "message": {{"en": "m"}}}}}}, {}"#,
        r("w"),
        lit("true"),
        body(&unit_block(r#", "id": "Leaf_1""#))
    ));
    assert!(Definition::load(&ids).is_ok());
    let check = definition(&format!(
        r#""checks": {{"_c": {{"expr": {}, "severity": "error", "message": {{"en": "m"}}}}}}, {}"#,
        lit("true"),
        body(&unit_block(""))
    ));
    assert_eq!(load_errors(&check), ["invalid /checks/_c"]);

    // Every load error, sorted by field path; a reader of a failed declaration is not reported
    // again, and each derived cycle is reported once.
    let many = definition(&format!(
        r#""derived": {{"a": {{"type": "length", "expr": {}}}, "b": {{"type": "length", "expr": {}}}, "c": {{"type": "length", "expr": {}}}}}, "properties": {{"x::P": {}}}, "representations": [{{"identifier": "Body", "ops": [{}, {}]}}]"#,
        r("b"),
        r("a"),
        r("c"),
        r("e"),
        no_mat_op(r#", "part": "p""#),
        half,
    ))
    .replace(
        r#""inputs":{"#,
        r#""inputs":{"e":{"optional":true,"type":{"enum":"Missing"}},"#,
    );
    assert_eq!(
        load_errors(&many),
        [
            "invalid /derived/b/expr",
            "invalid /derived/c/expr",
            "invalid /inputs/e/type",
            "invalid /representations/0/ops/0/material",
            "invalid /representations/0/ops/1/at/refDirection",
        ]
    );
    // A reader of a name an unsupported member declares is not reported either.
    let datum = definition(&format!(
        r#""datums": {{"left": {{"plane": "x", "at": {}}}}}, "derived": {{"d": {{"type": "length", "expr": {}}}}}, {}"#,
        m(0.0),
        r("left"),
        body(&unit_block(""))
    ))
    .replace("ifcx-param/1.0", "ifcx-param/1.1");
    assert_eq!(load_errors(&datum), ["unsupported /datums"]);
    // A broken enum read through its literal, a broken material input and a broken read in
    // `connectionTypes` are each reported once, at the declaration.
    let bad_enum = definition(&format!(
        r#""enums": {{"_DN": [{{"id": "dn15"}}]}}, "derived": {{"d": {{"type": "boolean", "expr": {}}}}}, {}"#,
        call(
            "==",
            r#"{"op": "lit", "args": [{"enum": "_DN", "member": "dn15"}]}"#,
            r#"{"op": "lit", "args": [{"enum": "_DN", "member": "dn15"}]}"#
        ),
        body(&unit_block(""))
    ));
    assert_eq!(load_errors(&bad_enum), ["invalid /enums/_DN"]);
    let bad_mat = definition(&body(&unit_block("").replace(r#"["mat"]"#, r#"["_m"]"#))).replace(
        r#""inputs":{"#,
        r#""inputs":{"_m":{"default":{"uri":"https://example.org/x"},"type":"material"},"#,
    );
    assert_eq!(load_errors(&bad_mat), ["invalid /inputs/_m"]);
    let bad_codes = port("", &format!(r#", "connectionTypes": {}"#, r("_c"))).replace(
        r#""inputs":{"#,
        r#""inputs":{"_c":{"default":"x","type":"string"},"#,
    );
    assert_eq!(load_errors(&bad_codes), ["invalid /inputs/_c"]);
    // An envelope's `part` is one unknown member, not two errors at one path.
    let env = definition(&format!(
        r#""interface": {{"envelopes": {{"e": {}}}}}, {}"#,
        no_mat_op(r#", "kind": "functional", "part": 5"#),
        body(&unit_block(""))
    ));
    assert_eq!(load_errors(&env), ["invalid /interface/envelopes/e/part"]);
    // Paths sort by their code units, so `/representations/10` comes before `/representations/2`.
    let entry = |ops: &str| format!(r#"{{"identifier": "Body", "ops": [{ops}]}}"#);
    let mut entries = vec![entry(&unit_block("")); 11];
    entries[2] = entry(&half);
    entries[10] = entry(&half);
    let eleven = definition(&format!(r#""representations": [{}]"#, entries.join(", ")));
    assert_eq!(
        load_errors(&eleven),
        [
            "invalid /representations/10/ops/0/at/refDirection",
            "invalid /representations/2/ops/0/at/refDirection",
        ]
    );
}

/// A solid with neither `material` nor `part` takes the object's material: its records and its
/// partition entry have no `part`, and its baked child no `material` edge (Annex C item 47).
#[test]
fn an_unsplit_solid_takes_the_objects_material() {
    let block = unit_block("").replace(r#""material": {"op": "ref", "args": ["mat"]}, "#, "");
    let def = Definition::load(&definition(&body(&block))).expect("loads");
    let eval = def.evaluate(&with_mat("{}"), &[]).expect("evaluates");
    let records = eval.records();
    let record = at(&records, &["representations", "Body", "0"]);
    let has = |v: &Value, k: &str| matches!(v, Value::Object(m) if m.contains_key(k));
    assert!(!has(record, "part") && !has(record, "material"));
    let child = at(eval.partition(), &["Body"]);
    assert!(!has(child, "part"));
    assert_eq!(at(child, &["inherits"]), &Value::Object(BTreeMap::new()));
}

/// An inline table of `input` and `article` columns holds rows a writer expands: it loads, its
/// cells are typed as their inputs, and no expression reads it.
#[test]
fn an_inline_table_of_rows_loads() {
    let table = |columns: &str, cell: &str| {
        definition(&format!(
            r#""tables": {{"t": {{"mustMatchRow": true, "columns": {{{columns}}}, "rows": {{"A": {{"w": {cell}, "art": "A-1"}}, "B": {{"w": {{"q": "1", "u": "m"}}}}}}}}}}, {}"#,
            body(&unit_block(""))
        ))
    };
    let columns = r#""w": {"role": "input"}, "art": {"role": "article"}"#;
    let cell = r#"{"q": "2", "u": "m"}"#;
    assert!(Definition::load(&table(columns, cell)).is_ok());
    // `w` has a default, so its cell is neither null nor left out (Annex C item 168).
    assert_eq!(
        load_errors(&table(columns, "null")),
        ["invalid /tables/t/rows/A/w"]
    );
    let left_out = table(columns, cell).replace(r#","w":{"q":"2","u":"m"}"#, "");
    assert_eq!(load_errors(&left_out), ["invalid /tables/t/rows/A/w"]);
    assert_eq!(
        load_errors(&table(columns, "true")),
        ["invalid /tables/t/rows/A/w"]
    );
    assert_eq!(
        load_errors(&table(
            r#""v": {"role": "input"}, "art": {"role": "article"}"#,
            cell
        )),
        [
            "invalid /tables/t/columns/v",
            "invalid /tables/t/rows/A/w",
            "invalid /tables/t/rows/B/w"
        ]
    );
    assert_eq!(
        load_errors(&table(r#""w": {"role": "input"}"#, cell)),
        ["invalid /tables/t/rows/A/art"]
    );
    let read = definition(&format!(
        r#""tables": {{"t": {{"columns": {{{columns}}}, "rows": {{}}}}}}, "derived": {{"n": {{"type": "boolean", "expr": {{"op": "isSet", "args": [{}]}}}}}}, {}"#,
        r("t"),
        body(&unit_block(""))
    ));
    assert_eq!(load_errors(&read), ["invalid /derived/n/expr"]);
}
