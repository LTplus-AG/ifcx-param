// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `difference` and `union` to procedural records, beside what the vectors pin (`load.json`,
//! `records.json`, `resolution.json`, `limits.json`, `file-limits.json`): operands that a `use` or
//! a slot value brings, nesting on a small stack, and that a boolean does not bake yet. The rules
//! of Annex C items 124 to 131 are provisional.

mod common;

use std::collections::BTreeMap;

use common::{bundle, canon, get, items, on_a_small_stack, slot_value, text};

use ifcx_param::definition::{Bake, BakeError, Definition, Evaluation, Failure, Stamp};
use ifcx_param::hash::digest;
use ifcx_param::jcs::{parse, Value};
use ifcx_param::kernel::{spec_mesh, Kernel, KernelFailure, Mesh, Outline};

/// A kernel that gives the rules' meshes.
struct Rules;

impl Kernel for Rules {
    fn extrude(&mut self, outline: &Outline, levels: [f64; 2]) -> Result<Mesh, KernelFailure> {
        spec_mesh(outline, levels)
    }
}

fn bake(eval: &Evaluation) -> Result<Bake, BakeError> {
    eval.bake(&mut Rules)
}

const TRIANGLE: &str = r#"{"faceVertexIndices":[0,1,2],"points":[[0,0,0],[1,0,0],[0,1,0]]}"#;
const MATERIAL: &str = r#""material": {"op": "ref", "args": ["mat"]}"#;
const NO: &str = r#""when": {"op": "lit", "args": [false]}"#;

const MAT: &str = r#""mat": {"type": "material", "default": {"uri": "https://example.org/any"}}"#;

/// A canonical definition with a material input `mat` and these ops in `Body`.
fn definition(id: &str, ops: &[String]) -> String {
    with_inputs(id, &MAT.replace("any", id), ops)
}

fn with_inputs(id: &str, inputs: &str, ops: &[String]) -> String {
    let source = format!(
        r#"{{"form": "canonical", "kind": "definition", "id": "example.org/test/{id}",
        "version": "1.0.0", "language": "ifcx-param/1.0", "class": "IfcBuildingElementProxy",
        "enums": {{"Side": [{{"id": "left"}}, {{"id": "right"}}]}}, "inputs": {{{inputs}}},
        "representations": [{{"identifier": "Body", "ops": [{}]}}]}}"#,
        ops.join(", ")
    );
    canon(&parse(&source).expect("test JSON"))
}

/// An op with `members` after its id.
fn op(name: &str, id: &str, members: &[&str]) -> String {
    let members: String = members.iter().map(|m| format!(", {m}")).collect();
    format!(r#"{{"op": "{name}", "id": "{id}"{members}}}"#)
}

/// A block from 0 to `size` metres on each axis.
fn sized(id: &str, size: f64, members: &[&str]) -> String {
    let side = format!(
        r#"{{"op": "list", "args": [{{"op": "lit", "args": [0, {{"m": 1}}]}}, {{"op": "lit", "args": [{size}, {{"m": 1}}]}}]}}"#
    );
    let axes = format!(r#""x": {side}, "y": {side}, "z": {side}"#);
    op("block", id, &[&[axes.as_str()], members].concat())
}

fn block(id: &str, members: &[&str]) -> String {
    sized(id, 1.0, members)
}

/// A `difference` or `union` of the ops `of`, separated by spaces.
fn boolean(name: &str, id: &str, of: &str, members: &[&str]) -> String {
    let of: Vec<String> = of.split(' ').map(|id| format!("{id:?}")).collect();
    let of = format!(r#""of": [{}]"#, of.join(", "));
    op(name, id, &[&[of.as_str()], members].concat())
}

fn group(id: &str, ops: &[String], members: &[&str]) -> String {
    let ops = format!(r#""ops": [{}]"#, ops.join(", "));
    op("group", id, &[&[ops.as_str()], members].concat())
}

fn use_op(id: &str, name: &str, of: &str, members: &[&str]) -> String {
    let pin = format!(
        r#""ref": {{"definition": "example.org/test/{name}@1.0.0", "digest": "{}"}}"#,
        digest(of.as_bytes())
    );
    op("use", id, &[&[pin.as_str()], members].concat())
}

/// `doc` loaded with the definitions `nested`, by name, and the triangle pinned.
fn load(doc: &str, nested: &[(&str, &str)]) -> Result<Definition, Vec<String>> {
    let d = digest(TRIANGLE.as_bytes());
    let mut b = bundle(&[&d], &[(&d, TRIANGLE)]);
    for (name, doc) in nested {
        let pin = format!("example.org/test/{name}@1.0.0");
        b.definitions.insert(pin, doc.to_string());
    }
    Definition::load_with(doc, &b).map_err(|errors| {
        let line =
            |e: &ifcx_param::definition::LoadError| format!("{} {}", e.registry_code(), e.path());
        errors.iter().map(line).collect()
    })
}

/// The errors of a definition with these ops.
fn errors(ops: &[String]) -> Vec<String> {
    load(&definition("d", ops), &[]).err().unwrap_or_default()
}

fn evaluate(def: &Definition) -> Result<Evaluation, Failure> {
    let mat = parse(r#"{"ref": "steel"}"#).unwrap();
    let values = BTreeMap::from([("mat".to_string(), mat)]);
    def.evaluate(&values, &["Body".to_string()])
}

/// The `Body` records of a definition with these ops, loaded and evaluated.
fn records(ops: &[String]) -> Vec<Value> {
    let def = load(&definition("d", ops), &[]).expect("loads");
    body(&evaluate(&def).expect("evaluates")).to_vec()
}

fn body(eval: &Evaluation) -> &[Value] {
    items(get(eval.records(), "representations").and_then(|r| get(r, "Body")))
}

/// A record as `<path of its op>` and, for a boolean, its operands in brackets.
fn shape(r: &Value) -> String {
    let path = text(get(r, "path").expect("a path"));
    let path = path.replace("#/representations/0/ops/", "");
    match get(r, "operands") {
        None => path,
        operands => {
            let operands: Vec<String> = items(operands).iter().map(shape).collect();
            format!("{path}[{}]", operands.join(" "))
        }
    }
}

fn shapes(records: &[Value]) -> Vec<String> {
    records.iter().map(shape).collect()
}

/// Provisional: neither the load check for split and unsplit solids nor the partition counts an
/// operand, whose record is not in the key's list.
#[test]
fn an_operand_without_a_material_joins_no_part() {
    let records = records(&[
        boolean("difference", "d", "a b", &[MATERIAL]),
        block("a", &[]),
        block("b", &[]),
        block("c", &[MATERIAL]),
        block("hidden", &[r#""emit": false"#]),
    ]);
    assert_eq!(shapes(&records), ["0[1 2]", "3"]);
    assert!(items(get(&records[0], "operands"))
        .iter()
        .all(|r| get(r, "part").is_none()));
    let part = get(&records[0], "part").map(text);
    assert_eq!(part, Some("mat"));
}

/// `n` blocks, `a0` on.
fn blocks(n: usize) -> Vec<String> {
    (0..n).map(|i| block(&format!("a{i}"), &[])).collect()
}

/// An operand that expands other ops is the union of the records it draws, the one record it has,
/// or empty, for each of the four ops that expand others (Annex C item 124).
#[test]
fn an_operand_that_expands_others() {
    let list = |member: &str, ops: &[String]| format!(r#""{member}": [{}]"#, ops.join(", "));
    let repeat = |n: usize| {
        let count = format!(r#""count": {{"op": "lit", "args": [{n}]}}, "max": 2, "index": "i""#);
        op("repeat", "o", &[&count, &list("body", &blocks(1))])
    };
    let switch = |n: usize| {
        let on = r#""on": {"op": "lit", "args": [{"enum": "Side", "member": "left"}]}"#;
        let cases = format!(r#""cases": {{{}, "right": []}}"#, list("left", &blocks(n)));
        op("switch", "o", &[on, &cases])
    };
    for n in 0..3 {
        let leaf = definition("leaf", &blocks(n));
        for (operand, inside) in [
            (group("o", &blocks(n), &[]), "1/ops/"),
            (switch(n), "1/cases/left/"),
            (repeat(n), "1/body/"),
            (use_op("o", "leaf", &leaf, &[]), "o"),
        ] {
            let root = definition("d", &[boolean("union", "u", "o", &[]), operand]);
            let def = load(&root, &[("leaf", &leaf)]).expect("loads");
            let given = shapes(body(&evaluate(&def).expect("evaluates")));
            // Every iteration of the repeat gives a record of its one op.
            let one = |i: usize| match inside {
                "1/body/" => "1/body/0".to_string(),
                _ => format!("{inside}{i}"),
            };
            let expected = match n {
                0 => vec![],
                1 => vec![format!("0[{}]", one(0))],
                _ => vec![format!("0[1[{} {}]]", one(0), one(1))],
            };
            assert_eq!(given, expected, "{inside} {n}");
        }
    }
}

/// `emit: false` on a `use` hides its records or its generated child, which it still evaluates
/// (Annex C item 126).
#[test]
fn a_hidden_use() {
    let leaf = definition("leaf", &blocks(2));
    for shared in ["true", "false"] {
        let hidden = [r#""emit": false"#, &format!(r#""shared": {shared}"#)];
        let ops = [use_op("s", "leaf", &leaf, &hidden), block("a", &[])];
        let def = load(&definition("d", &ops), &[("leaf", &leaf)]).expect("loads");
        let eval = evaluate(&def).expect("evaluates");
        assert_eq!(shapes(body(&eval)), ["1"], "shared {shared}");
        assert_eq!(bake(&eval).expect("bakes").children().len(), 1);
    }
    let flat = definition("flat", &[sized("a", 0.0, &[])]);
    let hidden = use_op("s", "flat", &flat, &[r#""emit": false"#]);
    let def = load(&definition("d", &[hidden]), &[("flat", &flat)]).expect("loads");
    let failure = evaluate(&def).expect_err("a flat block");
    assert!(matches!(
        failure,
        Failure::Evaluation {
            code: "interval",
            ..
        }
    ));
}

/// What only a slot value brings into an operand is found in evaluation: a shared `use`, at the `of`
/// that names the operand (Annex C item 128), and booleans past `limitBooleanDepth`, an evaluation
/// error of the slot's key (item 127).
#[test]
fn an_operand_through_a_slot() {
    let inputs = format!(
        r#"{MAT}, "s": {{"type": {{"slot": {{"class": "IfcBuildingElementProxy", "requires": {{}}}}}}, "optional": true}}"#
    );
    let ops = [
        boolean("union", "u", "o", &[]),
        op("use", "o", &[r#""slot": "s""#]),
    ];
    let root = with_inputs("root", &inputs, &ops);
    let leaf = definition("leaf", &blocks(1));
    let shared = use_op("i", "leaf", &leaf, &[r#""shared": true"#]);
    let bundle = [
        ("leaf", leaf),
        ("sharing", definition("sharing", &[shared])),
        ("deep", definition("deep", &chain(254))),
        ("deeper", definition("deeper", &chain(255))),
    ];
    let run = |name: &str| {
        let values = format!(
            r#"{{"mat": {{"ref": "steel"}}, "s": {}}}"#,
            slot_value(name, "")
        );
        common::evaluate(&root, &bundle, &values)
    };
    assert_eq!(shapes(body(&run("leaf").expect("evaluates"))), ["0[o0]"]);
    match run("sharing") {
        Err(Failure::Evaluation { code, path, .. }) => {
            assert_eq!(
                (code, path.as_str()),
                ("sharedOperand", "#/representations/0/ops/0/of")
            )
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(body(&run("deep").expect("evaluates")).len(), 1);
    let (code, key) = ("limitBooleanDepth", Some("s".to_string()));
    assert_eq!(run("deeper"), Err(Failure::Charge { code, key }));
}

/// A cycle through several `of`s is one error, at the `of` that closes it, and an `of` that names
/// an op that failed to load adds no error of its own.
#[test]
fn one_mistake_is_one_error() {
    let at = |i: usize, m: &str| format!("load /representations/0/ops/{i}/{m}");
    assert_eq!(
        errors(&[
            boolean("union", "a", "b", &[]),
            boolean("union", "b", "c", &[]),
            boolean("union", "c", "a", &[]),
        ]),
        [at(2, "of")]
    );
    let bad = op("mesh", "m", &[]);
    assert_eq!(
        errors(&[boolean("union", "u", "m", &[]), bad.clone()]),
        [at(1, "digest")]
    );
    // A mesh that fails to load is still a mesh.
    assert_eq!(
        errors(&[boolean("difference", "d", "m", &[]), bad]),
        [at(0, "of"), at(1, "digest")]
    );
}

/// Provisional: an operand is evaluated where it stands, so its error is the instance's even when
/// its boolean's `when` is false or its first operand is empty.
#[test]
fn an_operand_is_evaluated_where_it_stands() {
    let flat = sized("b", 0.0, &[]);
    let path = "#/representations/0/ops/2/x";
    for (boolean_when, first_when) in [(true, false), (false, true)] {
        let when = |off: bool| if off { vec![NO] } else { vec![] };
        let ops = [
            boolean("difference", "d", "a b", &when(boolean_when)),
            block("a", &when(first_when)),
            flat.clone(),
        ];
        let def = load(&definition("d", &ops), &[]).expect("loads");
        match evaluate(&def) {
            Err(Failure::Evaluation { code, path: p, .. }) => {
                assert_eq!((code, p.as_str()), ("interval", path))
            }
            other => panic!("{other:?}"),
        }
    }
    let with = |when: &[&str]| {
        shapes(&records(&[
            boolean("difference", "d", "a", when),
            block("a", &[]),
        ]))
    };
    assert_eq!(with(&[]), ["0[1]"]);
    assert_eq!(with(&[NO]), [""; 0], "the operand is consumed all the same");
}

/// A non-shared `use` writes its site before the path of every record, operands at any depth
/// included, and the frames around it reach them all. The union an operand stands for has the path
/// and the frames of a solid in the operand's place, and no material.
#[test]
fn operand_paths_go_under_the_use_site() {
    let length = |x: u8| format!(r#"{{"op": "lit", "args": [{x}, {{"m": 1}}]}}"#);
    let at = |x: u8| {
        let origin = [length(x), length(0), length(0)].join(", ");
        format!(r#""at": {{"origin": {{"op": "list", "args": [{origin}]}}}}"#)
    };
    let leaf = definition(
        "leaf",
        &[
            boolean("difference", "d", "u", &[]),
            boolean("union", "u", "g", &[&at(1)]),
            group("g", &blocks(2), &[&at(2)]),
        ],
    );
    let root = definition("root", &[use_op("s", "leaf", &leaf, &[&at(3)])]);
    let def = load(&root, &[("leaf", &leaf)]).expect("loads");
    let eval = evaluate(&def).expect("evaluates");
    assert_eq!(shapes(body(&eval)), ["s0[s1[s2[s2/ops/0 s2/ops/1]]]"]);
    let origins = |r: &Value| -> Vec<String> {
        let frames = items(get(r, "frames")).iter();
        frames.map(|f| canon(get(f, "origin").unwrap())).collect()
    };
    let difference = &body(&eval)[0];
    let union = &items(get(difference, "operands"))[0];
    let stands = &items(get(union, "operands"))[0];
    let block = &items(get(stands, "operands"))[0];
    assert_eq!(origins(difference), ["[3,0,0]"]);
    assert_eq!(origins(union), ["[1,0,0]", "[3,0,0]"]);
    assert_eq!(origins(stands), ["[2,0,0]", "[3,0,0]"]);
    assert_eq!(origins(block), ["[2,0,0]", "[3,0,0]"]);
    let Value::Object(members) = stands else {
        panic!("a record")
    };
    let names: Vec<&str> = members.keys().map(String::as_str).collect();
    assert_eq!(names, ["frames", "operands", "operation", "path", "record"]);
    assert_eq!(get(stands, "operation").map(text), Some("union"));
}

/// The part of a boolean is tested where the boolean stands, before an op between it and its
/// operand, and even when it turns out empty (Annex C item 129).
#[test]
fn a_boolean_joins_its_part_where_it_stands() {
    // Its own default URI, not the root's `steel`.
    let leaf = definition("leaf", &[block("a", &[MATERIAL])]);
    let trim = use_op("s", "leaf", &leaf, &[]);
    let union = boolean("union", "u", "b", &[MATERIAL]);
    let b = block("b", &[MATERIAL]);
    let none = block("b", &[NO]);
    for (ops, at) in [
        ([&trim, &union, &b], "#/representations/0/ops/1"),
        ([&union, &trim, &b], "s#/representations/0/ops/0"),
        ([&trim, &union, &none], "#/representations/0/ops/1"),
        ([&union, &trim, &none], "s#/representations/0/ops/0"),
    ] {
        let ops = ops.map(String::clone);
        let def = load(&definition("d", &ops), &[("leaf", &leaf)]).expect("loads");
        match evaluate(&def) {
            Err(Failure::Evaluation { code, path, .. }) => {
                assert_eq!((code, path.as_str()), ("partMaterial", at))
            }
            other => panic!("{other:?}"),
        }
    }
}

/// `n` unions, each naming the next, then a block.
fn chain(n: usize) -> Vec<String> {
    let mut ops: Vec<String> = (0..n)
        .map(|i| boolean("union", &format!("u{i}"), &format!("u{}", i + 1), &[]))
        .collect();
    ops.push(block(&format!("u{n}"), &[]));
    ops
}

/// 256 booleans nest on a 1 MB stack, written and dropped included; one more is a load error of the
/// document (Annex C item 127).
#[test]
fn deep_booleans() {
    on_a_small_stack(|| {
        let records = records(&chain(256));
        assert_eq!(records.len(), 1);
        assert_eq!(canon(&records[0]).matches(r#""union""#).count(), 256);
        assert_eq!(errors(&chain(257)), ["limitBooleanDepth "]);
    });
}

/// `limitRecords` counts the records in `operands` too (provisional).
#[test]
fn operand_records_count() {
    let repeats = |outer: usize| {
        let count = |n: usize| format!(r#""count": {{"op": "lit", "args": [{n}]}}, "max": {n}"#);
        let body = [
            boolean("union", "u", "a b c", &[]),
            block("a", &[]),
            block("b", &[]),
            block("c", &[]),
        ];
        let body = format!(r#""body": [{}]"#, body.join(", "));
        let inner = op("repeat", "r", &[&count(1_000), r#""index": "i""#, &body]);
        let inner = format!(r#""body": {inner}"#);
        let outer = op("repeat", "s", &[&count(outer), r#""index": "j""#, &inner]);
        evaluate(&load(&definition("d", &[outer]), &[]).expect("loads"))
    };
    assert_eq!(body(&repeats(25).expect("100,000 records")).len(), 25_000);
    let code = "limitRecords";
    assert_eq!(repeats(26), Err(Failure::Limit { code }));
}

/// A union keeps a supplied mesh's record among its operands.
#[test]
fn a_mesh_in_a_union() {
    let d = digest(TRIANGLE.as_bytes());
    let digest = format!(r#""digest": {{"op": "lit", "args": ["{d}"]}}"#);
    let mesh = |more: &str| op("mesh", "m", &[&digest, more]);
    let union = boolean("union", "u", "a m", &[]);
    let records = records(&[block("a", &[]), mesh(r#""emit": true"#), union]);
    assert_eq!(shapes(&records), ["2[0 1]"]);
    let placed = &items(get(&records[0], "operands"))[1];
    assert_eq!(get(placed, "digest").map(text), Some(d.as_str()));
    // `dependencies` lists every one that evaluation resolves, hidden and dropped ones included, not
    // one it does not reach (Annex C item 131).
    const HIDDEN: &str = r#""emit": false"#;
    const SHARED: &str = r#""shared": true"#;
    let drawn = r#""emit": true"#;
    let switched = |member: &str| {
        let on =
            format!(r#""on": {{"op": "lit", "args": [{{"enum": "Side", "member": "{member}"}}]}}"#);
        let cases = format!(r#""cases": {{"left": [{}], "right": []}}"#, mesh(drawn));
        op("switch", "w", &[&on, &cases])
    };
    let leaf = definition("leaf", &[mesh(drawn)]);
    let outer = definition("outer", &[use_op("i", "leaf", &leaf, &[SHARED, HIDDEN])]);
    for (ops, listed) in [
        (vec![mesh(drawn)], true),
        (vec![mesh(HIDDEN)], true),
        (vec![mesh(NO)], false),
        (vec![group("g", &[mesh(drawn)], &[HIDDEN])], true),
        (vec![group("g", &[mesh(drawn)], &[NO])], false),
        (
            vec![boolean("union", "u", "m", &[HIDDEN]), mesh(drawn)],
            true,
        ),
        (vec![switched("left")], true),
        (vec![switched("right")], false),
        // A child that is placed lists its own meshes in its own record. A hidden one has none, so
        // those it resolves, its own children's too, are listed by the instance that holds the use.
        (vec![use_op("s", "outer", &outer, &[SHARED])], false),
        (vec![use_op("s", "outer", &outer, &[SHARED, HIDDEN])], true),
        (vec![use_op("s", "outer", &outer, &[HIDDEN])], true),
    ] {
        let ops = [vec![block("a", &[])], ops].concat();
        let nested = [("leaf", leaf.as_str()), ("outer", outer.as_str())];
        let eval = evaluate(&load(&definition("d", &ops), &nested).unwrap()).unwrap();
        let baked = bake(&eval).expect("bakes");
        let stamp = Stamp {
            inputs_hash: "sha256-x",
            evaluator: "ifcx-param@0.0.0",
        };
        let derived = eval.derived(&baked, stamp);
        let meshes = get(get(&derived, "dependencies").unwrap(), "meshes");
        let expected: &[&str] = if listed { &[&d] } else { &[] };
        let meshes: Vec<&str> = items(meshes).iter().map(text).collect();
        assert_eq!(meshes, expected, "{ops:?}");
    }
}

/// Baking a boolean is unsupported, at its path, through a shared use too: no mesh, no marker and
/// no panic. One that is empty or hidden does not stop the bake.
#[test]
fn a_boolean_does_not_bake_yet() {
    let ops = [boolean("union", "u", "a", &[]), block("a", &[])];
    let unsupported = |doc: &str, nested: &[(&str, &str)], at: &str| {
        let eval = evaluate(&load(doc, nested).expect("loads")).expect("evaluates");
        assert!(!eval.exceeds_output_vertices());
        let error = bake(&eval).expect_err("does not bake");
        assert!(error.marker().is_none());
        match error {
            BakeError::Unsupported { path, .. } => assert_eq!(path, at),
            other => panic!("{other:?}"),
        }
    };
    let leaf = definition("leaf", &ops);
    unsupported(&leaf, &[], "#/representations/0/ops/0");
    let shared = use_op("s", "leaf", &leaf, &[r#""shared": true"#]);
    let root = definition("root", &[shared]);
    let nested = [("leaf", leaf.as_str())];
    unsupported(&root, &nested, "s#/representations/0/ops/0");
    let ops = [
        boolean("union", "u", "a", &[r#""emit": false"#]),
        boolean("union", "v", "b", &[]),
        block("a", &[]),
        block("b", &[NO]),
        block("c", &[]),
    ];
    let eval = evaluate(&load(&definition("d", &ops), &[]).unwrap()).unwrap();
    assert_eq!(shapes(body(&eval)), ["4"]);
    assert_eq!(bake(&eval).expect("bakes").children().len(), 1);
}
