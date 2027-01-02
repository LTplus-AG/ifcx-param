// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `difference` and `union` to procedural records, beside what the vectors pin (`load.json`,
//! `records.json`, `resolution.json`, `limits.json`, `file-limits.json`): operands that a `use` or
//! a slot value brings and nesting on a small stack; and their bake, with a kernel exact for boxes
//! or one that answers as a test says. The rules are Annex C items 124 to 134.

mod common;

use std::collections::BTreeMap;

use common::{
    bundle, canon, closed, get, items, on_a_small_stack, slot_value, text, volume, Boxes, NoKernel,
    Scripted,
};

use ifcx_param::definition::{
    Bake, BakeError, Context, Definition, Evaluation, Failure, FileLimit, FileLimits, FileRun,
    Given, Instance, InstanceFailure, Stamp,
};
use ifcx_param::document::Document;
use ifcx_param::hash::digest;
use ifcx_param::jcs::{parse, Value};
use ifcx_param::kernel::{Kernel, KernelFailure, Mesh};

fn bake(eval: &Evaluation) -> Result<Bake, BakeError> {
    eval.bake(&mut NoKernel)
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
    body(&evaluate(&def).expect("evaluates"))
}

fn body(eval: &Evaluation) -> Vec<Value> {
    let records = eval.records();
    items(get(&records, "representations").and_then(|r| get(r, "Body"))).to_vec()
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

/// Neither the load check for split and unsplit solids nor the partition counts an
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
            let given = shapes(&body(&evaluate(&def).expect("evaluates")));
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

/// `emit: false` on a non-shared `use` hides its records, which it still evaluates, and on a shared one
/// it is a load error (Annex C item 126).
#[test]
fn a_hidden_use() {
    const HIDDEN: &str = r#""emit": false"#;
    const SHARED: &str = r#""shared": true"#;
    let leaf = definition("leaf", &blocks(2));
    let with = |members: &[&str]| {
        let ops = [use_op("s", "leaf", &leaf, members), block("a", &[])];
        load(&definition("d", &ops), &[("leaf", &leaf)])
    };
    let eval = evaluate(&with(&[HIDDEN]).expect("loads")).expect("evaluates");
    assert_eq!(shapes(&body(&eval)), ["1"]);
    assert_eq!(bake(&eval).expect("bakes").children().len(), 1);
    let at = |p: &str| Some(vec![format!("load /representations/0/ops/{p}")]);
    assert_eq!(with(&[HIDDEN, SHARED]).err(), at("0/emit"));
    // Switched off, it is no error and there is no child.
    let off = evaluate(&with(&[SHARED, NO]).expect("loads")).expect("evaluates");
    assert!(off.shared_children().is_empty());
    // Under an `emit: false`, once, however deep, and not where an `of` names the op.
    let grouped = |id: &str| {
        let shared = use_op("s", "leaf", &leaf, &[SHARED]);
        let ops = [
            group("g", &[group("h", &[shared], &[])], &[HIDDEN]),
            boolean("union", "u", id, &[]),
            block("a", &[]),
        ];
        load(&definition("d", &ops), &[("leaf", &leaf)]).err()
    };
    assert_eq!(grouped("a"), at("0/emit"));
    assert_eq!(grouped("g"), at("1/of"));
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
    assert_eq!(shapes(&body(&run("leaf").expect("evaluates"))), ["0[o0]"]);
    let failure = |run: Result<Evaluation, Failure>| match run {
        Err(Failure::Evaluation { code, path, .. }) => (code, path),
        other => panic!("{other:?}"),
    };
    let at = |code, m: &str| (code, format!("#/representations/0/ops/0/{m}"));
    assert_eq!(failure(run("sharing")), at("sharedOperand", "of"));
    // And under an `emit: false`, at that member (item 126), also where the definition of the hidden
    // `use` holds the slot.
    let hidden = [op("use", "o", &[r#""slot": "s""#, r#""emit": false"#])];
    let hidden = with_inputs("root", &inputs, &hidden);
    let mut bundle = bundle.to_vec();
    let values = |s: &str| format!(r#"{{"mat": {{"ref": "steel"}}, "s": {s}}}"#);
    let sharing = values(&slot_value("sharing", ""));
    let run_hidden = common::evaluate(&hidden, &bundle, &sharing);
    assert_eq!(failure(run_hidden), at("sharedHidden", "emit"));
    let inner = with_inputs("inner", &inputs, &[op("use", "o", &[r#""slot": "s""#])]);
    let pass = r#""values": {"s": {"op": "ref", "args": ["s"]}}"#;
    let outer = [use_op("i", "inner", &inner, &[pass, r#""emit": false"#])];
    let outer = with_inputs("root", &inputs, &outer);
    bundle.push(("inner", inner));
    let run_outer = common::evaluate(&outer, &bundle, &sharing);
    assert_eq!(failure(run_outer), at("sharedHidden", "emit"));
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

/// An operand is evaluated where it stands, so its error is the instance's even when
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
    assert_eq!(shapes(&body(&eval)), ["s0[s1[s2[s2/ops/0 s2/ops/1]]]"]);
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

/// `limitRecords` counts the records in `operands` too.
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
    let outer = definition("outer", &[use_op("i", "leaf", &leaf, &[HIDDEN])]);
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
        // A shared child lists its own meshes in its own record.
        (vec![use_op("s", "outer", &outer, &[SHARED])], false),
        (vec![use_op("s", "outer", &outer, &[HIDDEN])], true),
    ] {
        let ops = [vec![block("a", &[])], ops].concat();
        let nested = [("leaf", leaf.as_str()), ("outer", outer.as_str())];
        let eval = evaluate(&load(&definition("d", &ops), &nested).unwrap()).unwrap();
        let baked = eval.bake(&mut Boxes::default()).expect("bakes");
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

/// A length in metres as JSON.
fn metres(v: f64) -> String {
    format!(r#"{{"op": "lit", "args": [{v:?}, {{"m": 1}}]}}"#)
}

/// An `at` with this origin and the object axes.
fn at(origin: [f64; 3]) -> String {
    let origin = origin.map(metres).join(", ");
    format!(r#""at": {{"origin": {{"op": "list", "args": [{origin}]}}}}"#)
}

/// A `mesh` op that places the triangle.
fn triangle(id: &str, members: &[&str]) -> String {
    let d = digest(TRIANGLE.as_bytes());
    let digest = format!(r#""digest": {{"op": "lit", "args": ["{d}"]}}"#);
    op("mesh", id, &[&[digest.as_str()], members].concat())
}

/// The evaluation of a definition with these ops.
fn evaluated(ops: &[String]) -> Evaluation {
    evaluate(&load(&definition("d", ops), &[]).expect("loads")).expect("evaluates")
}

/// The one baked child of a definition with these ops, and the kernel calls.
fn baked(ops: &[String]) -> (Mesh, Vec<(&'static str, Vec<Mesh>)>) {
    let mut kernel = Boxes::default();
    let bake = evaluated(ops).bake(&mut kernel).expect("bakes");
    assert_eq!(bake.children().len(), 1);
    let child = bake.children().values().next().expect("a child");
    (child.mesh.clone(), kernel.calls)
}

/// The least and the greatest coordinate of a mesh on each axis.
fn bounds(mesh: &Mesh) -> [[f64; 2]; 3] {
    [0, 1, 2].map(|axis| {
        let values = mesh.points.iter().map(|p| p[axis]);
        values.fold([f64::INFINITY, f64::NEG_INFINITY], |[a, b], v| {
            [a.min(v), b.max(v)]
        })
    })
}

/// A cube of side `size` at `origin`, as [`bounds`].
fn cube(origin: [f64; 3], size: f64) -> [[f64; 2]; 3] {
    origin.map(|o| [o, o + size])
}

fn evaluation(code: &'static str, path: &str) -> BakeError {
    let path = path.into();
    BakeError::Evaluation { code, path }
}

/// One kernel call per boolean, an inner one first, with the operands in `of` order, each in the
/// object's frame through its own frames.
#[test]
fn a_boolean_calls_the_kernel_once() {
    let (mesh, calls) = baked(&[
        boolean("difference", "d", "u b", &[]),
        boolean("union", "u", "a c", &[]),
        sized("b", 1.0, &[&at([1.0, 1.0, 1.0])]),
        sized("a", 2.0, &[]),
        sized("c", 2.0, &[&at([2.0, 0.0, 0.0])]),
    ]);
    let calls: Vec<_> = calls
        .iter()
        .map(|(name, meshes)| (*name, meshes.iter().map(bounds).collect::<Vec<_>>()))
        .collect();
    let bar = [[0.0, 4.0], [0.0, 2.0], [0.0, 2.0]];
    let expected = [
        (
            "union",
            vec![cube([0.0; 3], 2.0), cube([2.0, 0.0, 0.0], 2.0)],
        ),
        ("difference", vec![bar, cube([1.0; 3], 1.0)]),
    ];
    assert_eq!(calls, expected);
    assert_eq!(bounds(&mesh), bar);
    assert!(closed(&mesh));
    assert_eq!(volume(&mesh), 6.0 * 15.0);

    // Two booleans may name one op: each has its own copy and its own call.
    let (mesh, calls) = baked(&[
        boolean("difference", "d", "a b", &[]),
        boolean("union", "u", "b a", &[]),
        sized("a", 2.0, &[]),
        block("b", &[]),
    ]);
    let names: Vec<_> = calls.iter().map(|(name, m)| (*name, m.len())).collect();
    assert_eq!(names, [("difference", 2), ("union", 2)]);
    assert_eq!(volume(&mesh), 6.0 * 15.0);
}

/// The solids of a part follow in record order with a boolean among them. The frames of a `use`
/// around it reach its operands, and its own `at` places nothing (H2).
#[test]
fn a_boolean_bakes_in_its_place() {
    let leaf = definition(
        "leaf",
        &[
            block("before", &[MATERIAL]),
            boolean("difference", "d", "a b", &[MATERIAL, &at([9.0; 3])]),
            sized("a", 2.0, &[]),
            sized("b", 1.0, &[&at([1.0; 3])]),
            block("after", &[MATERIAL]),
        ],
    );
    let place = use_op("s", "leaf", &leaf, &[&at([3.0, 0.0, 0.0])]);
    let def = load(&definition("root", &[place]), &[("leaf", &leaf)]).expect("loads");
    let mut kernel = Boxes::default();
    let bake = evaluate(&def)
        .expect("evaluates")
        .bake(&mut kernel)
        .expect("bakes");
    let mesh = &bake.children().values().next().expect("a child").mesh;
    assert_eq!(bounds(&kernel.calls[0].1[0]), cube([3.0, 0.0, 0.0], 2.0));
    let n = mesh.points.len();
    let part = |points: std::ops::Range<usize>| {
        let points = mesh.points[points].to_vec();
        bounds(&Mesh {
            points,
            triangles: vec![],
        })
    };
    let unit = cube([3.0, 0.0, 0.0], 1.0);
    assert_eq!(
        [part(0..8), part(8..n - 8), part(n - 8..n)],
        [unit, cube([3.0, 0.0, 0.0], 2.0), unit]
    );
    assert!(closed(mesh));
    assert_eq!(volume(mesh), 6.0 * 9.0);
}

/// The kernel takes the operands placed and unrounded, an inner result as it came, and the result
/// is rounded once (Annex C item 132).
#[test]
fn only_the_result_is_rounded() {
    let third = 1.0 / 3.0;
    let (mesh, calls) = baked(&[
        boolean("union", "u", "i b", &[]),
        boolean("union", "i", "a c", &[]),
        block("a", &[&at([third, 0.0, 0.0])]),
        block("b", &[&at([third, 0.0, 1.0])]),
        block("c", &[&at([third, 1.0, 0.0])]),
    ]);
    for (_, operands) in &calls {
        for operand in operands {
            assert_eq!(bounds(operand)[0], [third, third + 1.0]);
        }
    }
    assert_eq!(calls.len(), 2);
    assert_eq!(bounds(&mesh)[0], [0.333333, 1.333333]);
}

/// Empty operands (O6): a `difference` whose first operand is empty is empty and an empty one after
/// it changes nothing; a `union` drops them and is empty with no other. The kernel gets no empty
/// mesh, and no call where the empty operands decide the result or leave one operand.
#[test]
fn empty_operands() {
    // The kernel finds `none` empty; load and evaluation do not.
    let none = [
        boolean("difference", "none", "x y", &[]),
        block("x", &[]),
        block("y", &[]),
    ];
    for (name, of, calls, size) in [
        ("difference", "none a", vec!["difference"], 0.0),
        ("difference", "a none", vec!["difference"], 1.0),
        ("union", "none", vec!["difference"], 0.0),
        ("union", "none a", vec!["difference"], 1.0),
    ] {
        let mut ops = vec![boolean(name, "u", of, &[])];
        ops.extend(none.clone());
        if of.contains('a') {
            ops.push(block("a", &[]));
        }
        let mut kernel = Boxes::default();
        let bake = evaluated(&ops).bake(&mut kernel).expect("bakes");
        let made: Vec<_> = kernel.calls.iter().map(|(name, _)| *name).collect();
        assert_eq!(made, calls, "{name} {of}");
        let meshes = kernel.calls.iter().flat_map(|(_, meshes)| meshes);
        assert!(meshes.into_iter().all(|m| !m.triangles.is_empty()));
        let volumes: f64 = bake.children().values().map(|c| volume(&c.mesh)).sum();
        assert_eq!(volumes, 6.0 * size, "{name} {of}");
        assert_eq!(bake.children().len(), usize::from(size > 0.0));
    }
}

/// An empty result is a success: it adds nothing beside other solids, and a part it leaves without
/// triangles has no baked child and no `outputDigest`.
#[test]
fn an_empty_result() {
    let none = |members: &[&str]| {
        [
            boolean("difference", "none", "x y", members),
            block("x", &[]),
            block("y", &[]),
        ]
    };
    let stamp = Stamp {
        inputs_hash: "sha256-x",
        evaluator: "ifcx-param@0.0.0",
    };
    let digests = |eval: &Evaluation, bake: &Bake| {
        let derived = eval.derived(bake, stamp);
        common::entries(get(&derived, "outputDigest")).len()
    };
    let eval = evaluated(&none(&[]));
    let bake = eval.bake(&mut Boxes::default()).expect("bakes");
    assert_eq!((bake.children().len(), digests(&eval, &bake)), (0, 0));
    // Points without a triangle are an empty result too.
    let points = Mesh {
        points: vec![[0.0; 3]; 3],
        triangles: vec![],
    };
    let bake = eval.bake(&mut Scripted::new([Ok(points)])).expect("bakes");
    assert!(bake.children().is_empty());

    let ops = [&none(&[])[..], &[block("a", &[])]].concat();
    let eval = evaluated(&ops);
    let bake = eval.bake(&mut Boxes::default()).expect("bakes");
    assert_eq!((bake.children().len(), digests(&eval, &bake)), (1, 1));
    let alone = evaluated(&[block("a", &[])]).bake(&mut NoKernel);
    let mesh = |bake: &Bake| bake.children().values().next().expect("a child").clone();
    assert_eq!(mesh(&bake).mesh, mesh(&alone.expect("bakes")).mesh);
}

/// An operand takes part whatever its `emit`, and is not drawn on its own; one whose `when` is
/// false is empty.
#[test]
fn hidden_and_absent_operands() {
    const HIDDEN: &str = r#""emit": false"#;
    let with = |members: &[&str]| {
        baked(&[
            sized("a", 2.0, &[]),
            block("b", members),
            boolean("difference", "d", "a b", &[]),
        ])
    };
    let (drawn, calls) = with(&[]);
    assert_eq!(volume(&drawn), 6.0 * 7.0);
    assert_eq!(calls.len(), 1);
    assert_eq!(with(&[HIDDEN]).0, drawn);
    let (whole, calls) = with(&[NO]);
    assert_eq!((volume(&whole), calls.len()), (6.0 * 8.0, 0));

    // No operand that is left, or a hidden boolean: no record, so no call.
    for ops in [
        [boolean("union", "u", "a", &[]), block("a", &[NO])],
        [
            boolean("difference", "u", "a", &[HIDDEN]),
            block("a", &[MATERIAL]),
        ],
        [boolean("union", "u", "a", &[NO]), block("a", &[])],
    ] {
        let bake = evaluated(&ops).bake(&mut NoKernel).expect("bakes");
        assert!(bake.children().is_empty());
    }
}

/// The result goes to the part and the material that the boolean's own `material` gives, whatever
/// those of its operands. The material input names the part, not the op's `part`
/// (`spec/hashes-records.md`, Procedural records).
#[test]
fn a_boolean_takes_the_part_of_its_own_material() {
    let inputs = [("mat", "steel"), ("glass", "glass")].map(|(id, uri)| {
        format!(
            r#""{id}": {{"type": "material", "default": {{"uri": "https://example.org/{uri}"}}}}"#
        )
    });
    let glass = r#""material": {"op": "ref", "args": ["glass"]}"#;
    let ops = [
        boolean("difference", "d", "a b", &[glass, r#""part": "pane""#]),
        sized("a", 2.0, &[MATERIAL]),
        block("b", &[]),
        block("c", &[MATERIAL]),
    ];
    let def = load(&with_inputs("d", &inputs.join(", "), &ops), &[]).expect("loads");
    let values = common::object(r#"{"mat": {"ref": "steel"}, "glass": {"ref": "glass"}}"#);
    let eval = def.evaluate(&values, &[]).expect("evaluates");
    let bake = eval.bake(&mut Boxes::default()).expect("bakes");
    let children: Vec<_> = bake
        .children()
        .iter()
        .map(|(name, child)| {
            let material = child.inherits["material"].as_str();
            (name.as_str(), material, volume(&child.mesh))
        })
        .collect();
    let expected = [
        ("Body.glass", "glass", 6.0 * 7.0),
        ("Body.mat", "steel", 6.0),
    ];
    assert_eq!(children, expected);
}

/// `n` as a mesh: a tetrahedron, with points no triangle reads beside its four.
fn tetrahedron(n: usize) -> Mesh {
    let mut points = vec![[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    points.resize(n, [0.0; 3]);
    Mesh {
        points,
        triangles: vec![[0, 2, 1], [0, 1, 3], [1, 2, 3], [0, 3, 2]],
    }
}

/// A rejection is `kernelBoolean` at the `of`, and a budget trip leaves the instance pending: the
/// bake gives no child, also when only a later boolean fails and in a generated child.
#[test]
fn a_kernel_failure_bakes_nothing() {
    let ops = [
        block("before", &[]),
        boolean("union", "o", "i b", &[]),
        boolean("difference", "i", "a b", &[]),
        block("a", &[]),
        block("b", &[]),
    ];
    let leaf = definition("leaf", &ops);
    let shared = use_op("s", "leaf", &leaf, &[r#""shared": true"#]);
    let root = definition("root", &[shared]);
    let child = evaluate(&load(&root, &[("leaf", &leaf)]).expect("loads")).expect("evaluates");
    for (eval, site) in [(evaluated(&ops), ""), (child, "s")] {
        for (inner, op) in [(true, 2), (false, 1)] {
            let fail = |failure: KernelFailure| {
                let first = (!inner).then(|| Ok(tetrahedron(4)));
                let mut kernel = Scripted::new(first.into_iter().chain([Err(failure)]));
                eval.bake(&mut kernel).expect_err("a failure")
            };
            let path = format!("{site}#/representations/0/ops/{op}");
            let rejected = fail(KernelFailure::Rejected("no".into()));
            assert_eq!(
                rejected,
                BakeError::Rejected {
                    path: format!("{path}/of"),
                    reason: "no".into(),
                }
            );
            let marker = rejected.marker().expect("a marker");
            assert_eq!(get(&marker, "reason").map(text), Some("kernelBoolean"));
            let pending = fail(KernelFailure::Pending);
            assert_eq!(pending, BakeError::Pending { path });
            assert_eq!(pending.marker(), None);
        }
    }
}

/// The `union` of the records of an op that an `of` names has no `of`, so a rejection of it is at the
/// op itself, also in a definition a non-shared `use` expands (Annex C item 132). One of
/// the boolean around it is at that one's `of`.
#[test]
fn a_rejected_operand_union_is_at_its_op() {
    let pair = definition("pair", &blocks(2));
    let cut = |operand: String| {
        [
            boolean("difference", "d", "a g", &[]),
            block("a", &[]),
            operand,
        ]
    };
    let grouped = cut(group("g", &blocks(2), &[]));
    let used = cut(use_op("g", "pair", &pair, &[]));
    let repeated = cut(revolves(2).replace(r#""id": "r""#, r#""id": "g""#));
    let leaf = definition("leaf", &grouped);
    let inside = [use_op("s", "leaf", &leaf, &[])];
    for (ops, site) in [
        (&grouped[..], ""),
        (&used, ""),
        (&repeated, ""),
        (&inside, "s"),
    ] {
        let nested = [("pair", pair.as_str()), ("leaf", &leaf)];
        let def = load(&definition("root", ops), &nested).expect("loads");
        let eval = evaluate(&def).expect("evaluates");
        let failure = |before: usize, failure| {
            let results = vec![Ok(tetrahedron(4)); before];
            let mut kernel = Scripted::new(results.into_iter().chain([Err(failure)]));
            eval.bake(&mut kernel).expect_err("a failure")
        };
        let rejected = |path: String| BakeError::Rejected {
            path,
            reason: "no".into(),
        };
        let no = || KernelFailure::Rejected("no".into());
        let path = |rest: &str| format!("{site}#/representations/0/ops/{rest}");
        assert_eq!(failure(0, no()), rejected(path("2")));
        assert_eq!(failure(1, no()), rejected(path("0/of")));
        let pending = BakeError::Pending { path: path("2") };
        assert_eq!(failure(0, KernelFailure::Pending), pending);
    }
}

/// For a host that has no boolean kernel.
struct Rejecting;

impl Kernel for Rejecting {
    fn difference(&mut self, _: &Mesh, _: &[Mesh]) -> Result<Mesh, KernelFailure> {
        Err(KernelFailure::Rejected("no boolean kernel".into()))
    }

    fn union(&mut self, _: &[Mesh]) -> Result<Mesh, KernelFailure> {
        Err(KernelFailure::Rejected("no boolean kernel".into()))
    }
}

/// A boolean with one operand left bakes without a kernel to what the operand gives when it is drawn
/// in its place: the same baked child, digest and path included, when the solid has the boolean's
/// material (Annex C item 132). The records differ, so the `sourceHash` does.
#[test]
fn one_operand_left_needs_no_kernel() {
    let third = 1.0 / 3.0;
    let place = at([third, 0.0, 2.0 * third]);
    let solid = |members: &[&str]| sized("a", 2.0, &[&[place.as_str()], members].concat());
    let hole = block("hole", &[NO]);
    let around = at([0.0, third, 0.0]);
    let bake = |ops: &[String]| {
        let eval = evaluated(ops);
        let bake = eval.bake(&mut Rejecting).expect("bakes");
        (bake, eval.source_hash().to_string())
    };
    let drawn = [solid(&[MATERIAL])];
    let moved = [group("g", &drawn, &[&around])];
    for (ops, plain) in [
        (
            // The only hole is switched off. The operand's own frame places it, not the boolean's.
            vec![
                boolean("difference", "d", "a hole", &[MATERIAL, &at([9.0; 3])]),
                solid(&[]),
                hole.clone(),
            ],
            &drawn,
        ),
        (
            vec![boolean("union", "u", "a", &[MATERIAL]), solid(&[])],
            &drawn,
        ),
        (
            vec![
                boolean("union", "o", "hole i", &[MATERIAL]),
                boolean("difference", "i", "u hole", &[]),
                boolean("union", "u", "a", &[]),
                solid(&[]),
                hole.clone(),
            ],
            &drawn,
        ),
        (
            vec![
                boolean("difference", "d", "g hole", &[MATERIAL]),
                group("g", &[solid(&[])], &[&around]),
                hole.clone(),
            ],
            &moved,
        ),
    ] {
        let [(baked, hash), (alone, plain_hash)] = [bake(&ops), bake(plain)];
        assert_eq!(baked.children().len(), 1);
        assert_eq!(baked.children(), alone.children(), "{ops:?}");
        assert_ne!(hash, plain_hash);
    }

    // The part has the material of the boolean: without one the digest differs from the solid's.
    let (bare, _) = bake(&[boolean("union", "u", "a", &[]), solid(&[MATERIAL])]);
    let (alone, _) = bake(&drawn);
    let child = |bake: &Bake| bake.children()["Body"].clone();
    assert_eq!(child(&bare).mesh, child(&alone).mesh);
    assert_ne!(child(&bare).output_digest, child(&alone).output_digest);

    // An empty first operand is no hole: the `difference` stays empty whatever is left.
    let (empty, _) = bake(&[
        boolean("difference", "d", "hole a", &[]),
        hole.clone(),
        solid(&[]),
    ]);
    assert!(empty.children().is_empty());
    // With two left the kernel decides.
    let two = evaluated(&[
        boolean("union", "u", "a b", &[]),
        solid(&[]),
        block("b", &[]),
    ]);
    let error = two.bake(&mut Rejecting).expect_err("a rejection");
    assert!(matches!(error, BakeError::Rejected { .. }), "{error:?}");
}

/// What the kernel returns is untrusted, an inner result too: an index past its points and a point
/// that is not finite are rejections, and a finite one that the scaling for rounding takes past
/// the range is `nonFinite` where it is baked.
#[test]
fn a_kernel_mesh_is_checked() {
    let eval = evaluated(&[
        boolean("union", "o", "i b", &[]),
        boolean("union", "i", "a b", &[]),
        block("a", &[]),
        block("b", &[]),
    ]);
    let with = |edit: &dyn Fn(&mut Mesh)| {
        let mut mesh = tetrahedron(4);
        edit(&mut mesh);
        mesh
    };
    for mesh in [
        with(&|m| m.triangles[3][2] = 4),
        with(&|m| m.triangles[0][0] = u32::MAX),
        with(&|m| m.points.clear()),
        with(&|m| m.points[3][2] = f64::NAN),
        with(&|m| m.points[0][0] = f64::NEG_INFINITY),
        // A point no triangle reads.
        with(&|m| m.points.push([f64::INFINITY; 3])),
    ] {
        for (before, op) in [(0, 1), (1, 0)] {
            let results = vec![Ok(tetrahedron(4)); before];
            let mut kernel = Scripted::new(results.into_iter().chain([Ok(mesh.clone())]));
            match eval.bake(&mut kernel) {
                Err(BakeError::Rejected { path, .. }) => {
                    assert_eq!(path, format!("#/representations/0/ops/{op}/of"))
                }
                other => panic!("{other:?}"),
            }
        }
    }
    let far = with(&|m| m.points[0][0] = 1e305);
    let mut kernel = Scripted::new([Ok(far.clone()), Ok(far)]);
    let error = eval.bake(&mut kernel).expect_err("past the range");
    assert_eq!(error, evaluation("nonFinite", "#/representations/0/ops/0"));
}

/// A placed operand point that is not finite is `nonFinite` at the operand, before the call. One
/// that is finite goes to the kernel however far it is, since it is not rounded. The one operand left
/// is rounded, and is `nonFinite` at its own op as when it is drawn.
#[test]
fn an_operand_point_past_the_range() {
    let at_z = |z: f64, other: &[&str]| {
        let side = |end: f64| {
            let ends = [metres(0.0), metres(end)].join(", ");
            format!(r#"{{"op": "list", "args": [{ends}]}}"#)
        };
        let [unit, far] = [side(1.0), side(1e308)];
        let axes = format!(r#""x": {unit}, "y": {unit}, "z": {far}"#);
        evaluated(&[
            boolean("union", "u", "a b", &[]),
            op("block", "a", &[&axes, &at([0.0, 0.0, z])]),
            block("b", other),
        ])
    };
    for eval in [at_z(1e308, &[]), at_z(1e308, &[NO]), at_z(0.0, &[NO])] {
        let error = eval.bake(&mut NoKernel).expect_err("not finite");
        assert_eq!(error, evaluation("nonFinite", "#/representations/0/ops/1"));
    }
    let mut kernel = Scripted::new([Ok(tetrahedron(4))]);
    assert!(at_z(0.0, &[]).bake(&mut kernel).is_ok());
}

/// `n` revolves of 2,048 points each, as one operand: a `circleHollow` in full turns.
fn revolves(n: usize) -> String {
    let turn = std::f64::consts::TAU;
    let profile = format!(
        r#""profile": {{"op": "circleHollow", "radius": {}, "wall": {}, "origin": {{"op": "list", "args": [{}, {}]}}}}"#,
        metres(1.0),
        metres(0.5),
        metres(2.0),
        metres(0.0)
    );
    let angle = format!(r#""angle": {{"op": "lit", "args": [{turn:?}, {{"rad": 1}}]}}"#);
    let body = format!(r#""body": [{}]"#, op("revolve", "o", &[&angle, &profile]));
    let count = format!(r#""count": {{"op": "lit", "args": [{n}]}}, "max": 1000, "index": "i""#);
    op("repeat", "r", &[&count, &body])
}

/// The points of every operand and of every result, inner ones too, count against `limitOutput`
/// when they are made (Annex C item 133).
#[test]
fn operands_and_results_count() {
    let union = |n: usize| {
        evaluated(&[
            boolean("union", "u", "r b", &[]),
            revolves(n),
            block("b", &[]),
        ])
    };
    // The first is stopped before the kernel is called.
    let over = union(489);
    assert!(over.exceeds_output_vertices());
    assert_eq!(over.bake(&mut NoKernel), Err(BakeError::LimitOutput));
    // 488 and the block leave 568 points for the union the `repeat` stands for and the one that
    // names it.
    let eval = union(488);
    assert!(!eval.exceeds_output_vertices());
    let results = |inner, outer| Scripted::new([Ok(tetrahedron(inner)), Ok(tetrahedron(outer))]);
    let bake = eval.bake(&mut results(500, 68)).expect("bakes");
    let points = |bake: &Bake| {
        bake.children()
            .values()
            .next()
            .expect("a child")
            .mesh
            .points
            .len()
    };
    assert_eq!(points(&bake), 68);
    for (inner, outer) in [(500, 69), (569, 4)] {
        let error = eval.bake(&mut results(inner, outer));
        assert_eq!(error, Err(BakeError::LimitOutput), "{inner} {outer}");
    }
}

/// The triangles of every result count at 6 bytes each against the 64 MiB, inner ones too, and the
/// bytes of the baked mesh as those of any other.
#[test]
fn the_triangles_of_results_count() {
    let eval = evaluated(&[
        boolean("union", "o", "i b", &[]),
        boolean("union", "i", "a b", &[]),
        block("a", &[]),
        block("b", &[]),
    ]);
    let many = |n: usize| {
        let mut mesh = tetrahedron(4);
        mesh.triangles = vec![[0, 1, 2]; n];
        mesh
    };
    const MOST: usize = (64 << 20) / 6;
    let mut kernel = Scripted::new([Ok(many(MOST - 4)), Ok(tetrahedron(4))]);
    assert!(eval.bake(&mut kernel).is_ok());
    let mut kernel = Scripted::new([Ok(many(MOST - 3)), Ok(tetrahedron(4))]);
    assert_eq!(eval.bake(&mut kernel), Err(BakeError::LimitOutput));
    // The least triangles take 6 bytes each, and the mesh its brackets and points.
    let mut kernel = Scripted::new([Ok(tetrahedron(4)), Ok(many(MOST - 4))]);
    assert_eq!(eval.bake(&mut kernel), Err(BakeError::LimitOutput));
}

/// Operands and results count against the vertices of the file too, which stops there. The one
/// operand left is the result and counts once.
#[test]
fn the_file_counts_operands_and_results() {
    let union = |other: &[&str]| {
        let ops = [
            boolean("union", "u", "a b", &[]),
            block("a", &[]),
            block("b", other),
        ];
        Document::load(&definition("d", &ops)).expect("loads")
    };
    let [both, one] = [union(&[]), union(&[NO])];
    let values = common::object(r#"{"mat": {"ref": "steel"}}"#);
    let context = Context::default();
    for (document, vertices, stopped, calls) in [
        (&both, 24, false, 1),
        (&both, 23, true, 1),
        (&both, 15, true, 0),
        (&one, 8, false, 0),
        (&one, 7, true, 0),
    ] {
        let mut limits = FileLimits::default();
        limits.vertices = vertices;
        let mut run = FileRun::new(limits);
        let instance = Instance {
            path: "o",
            definition: document.definition(),
            given: Given::Values(&values, &context),
        };
        let mut kernel = Boxes::default();
        let resolver = |_: &str, _: &str| None;
        let results: Vec<_> = run
            .evaluate(vec![instance], &[], &resolver, &mut kernel)
            .map(|(_, result)| result.map(|_| ()))
            .collect();
        let expected = if stopped {
            Err(InstanceFailure::Stopped)
        } else {
            Ok(())
        };
        assert_eq!(results, [expected], "{vertices}");
        let limit = run.stopped().map(|stop| stop.limit);
        assert_eq!(limit, stopped.then_some(FileLimit::Vertices));
        assert_eq!(kernel.calls.len(), calls, "{vertices}");
    }
}

/// A supplied mesh in a `union` never reaches the kernel, at any depth: it follows the result of the
/// outermost boolean, in `of` order, placed and rounded once (Annex C item 134). A
/// `union` of nothing else, or of one solid beside it, makes no call.
#[test]
fn supplied_meshes_follow_the_result() {
    let place = |id: &str, x: f64| triangle(id, &[&at([x, 0.0, 0.0])]);
    let third = 1.0 / 3.0;
    let (mesh, calls) = baked(&[
        boolean("union", "o", "m i g", &[]),
        boolean("union", "i", "n a", &[]),
        group("g", &[place("p", 7.0), block("b", &[])], &[]),
        place("m", 5.0 + third),
        place("n", 6.0),
        block("a", &[]),
    ]);
    let sizes: Vec<_> = calls.iter().map(|(name, m)| (*name, m.len())).collect();
    assert_eq!(sizes, [("union", 2)]);
    let mut own = mesh.points.iter().skip(8).map(|p| p[0]);
    assert_eq!(mesh.points.len(), 8 + 9);
    for x in [5.333333, 6.0, 7.0] {
        assert_eq!(own.by_ref().take(3).collect::<Vec<_>>(), [x, x + 1.0, x]);
    }
    let last = &mesh.triangles[mesh.triangles.len() - 3..];
    assert_eq!(last, [[8, 9, 10], [11, 12, 13], [14, 15, 16]]);

    let only = evaluated(&[
        boolean("union", "o", "i", &[]),
        boolean("union", "i", "m", &[]),
        place("m", 1.0),
    ]);
    let bake = only.bake(&mut NoKernel).expect("bakes");
    let child = bake.children().values().next().expect("a child");
    assert_eq!(child.mesh.points.len(), 3);
}

/// A supplied mesh that only a slot value brings into an operand of a `difference` is
/// `meshDifference` at its `of`, before any kernel work of the instance, in a union in the operand
/// and in a generated child too. The document API finds it without a kernel. Beside the `difference`,
/// or in a `union`, the same slot value bakes.
#[test]
fn a_slot_value_brings_a_mesh_into_a_difference() {
    let inputs = format!(
        r#"{MAT}, "s": {{"type": {{"slot": {{"class": "IfcBuildingElementProxy", "requires": {{}}}}}}, "optional": true}}"#
    );
    let slot = op("use", "o", &[r#""slot": "s""#]);
    let first = [boolean("union", "k", "x a", &[]), block("x", &[])];
    let direct = [boolean("difference", "d", "a o", &[]), slot.clone()];
    let nested = [
        boolean("difference", "e", "d", &[]),
        boolean("difference", "d", "v a", &[]),
        boolean("union", "v", "o", &[]),
        slot.clone(),
    ];
    let in_union = [boolean("union", "v", "o a", &[]), slot];
    let mut b = {
        let d = digest(TRIANGLE.as_bytes());
        bundle(&[&d], &[(&d, TRIANGLE)])
    };
    let mut add = |name: &str, doc: &str| {
        let pin = format!("example.org/test/{name}@1.0.0");
        b.definitions.insert(pin, doc.to_string());
    };
    add("basin", &definition("basin", &[triangle("m", &[])]));
    add("leaf", &definition("leaf", &blocks(1)));
    let with = |ops: &[String]| {
        let ops = [&first[..], ops, &[block("a", &[])]].concat();
        with_inputs("cut", &inputs, &ops)
    };
    let cut = with(&direct);
    add("cut", &cut);
    let values = r#""values": {"s": {"op": "ref", "args": ["s"]}}"#;
    let shared = use_op("c", "cut", &cut, &[r#""shared": true"#, values]);
    let sharing = with_inputs(
        "sharing",
        &inputs,
        &[first[0].clone(), first[1].clone(), shared, block("a", &[])],
    );
    let union = with(&in_union);
    let nested = with(&nested);
    for (root, at, calls) in [
        (&cut, Some("#/representations/0/ops/2/of"), 0),
        (&nested, Some("#/representations/0/ops/3/of"), 0),
        // The parent's kernel work comes before its child's.
        (&sharing, Some("c#/representations/0/ops/2/of"), 1),
        (&union, None, 0),
    ] {
        let document = Document::load_with(root, &b).expect("loads");
        for (name, at) in [("basin", at), ("leaf", None)] {
            let given = |mat: &str| {
                let slot = slot_value(name, "");
                common::object(&format!(r#"{{"mat": {mat}, "s": {slot}}}"#))
            };
            let node = given(r#"{"ref": "steel"}"#);
            let eval = document.definition().evaluate_with(&node, &[], &b);
            let eval = eval.expect("evaluates");
            let mut kernel = Boxes::default();
            let error = eval.bake(&mut kernel).err();
            assert_eq!(error, at.map(|at| evaluation("meshDifference", at)));
            if at.is_some() {
                assert_eq!(kernel.calls.len(), calls);
            }
            let flex = document.flex_with(&given(r#""https://example.org/m""#), &[], &b);
            let diagnostics = flex.diagnostics();
            let found: Vec<_> = diagnostics
                .iter()
                .map(|d| (d.kind, d.code, d.path.as_deref()))
                .collect();
            let expected = at.map(|at| (Some("evaluation"), Some("meshDifference"), Some(at)));
            assert_eq!(found, Vec::from_iter(expected), "{name}");
        }
    }
}

/// A parent whose own meshes pass `limitOutput` fails before a `meshDifference` in its shared child,
/// so the document API does not give that one, and `geometry_json` finds the limit.
#[test]
fn a_parent_over_the_limit_comes_before_its_child() {
    let inputs = format!(
        r#"{MAT}, "s": {{"type": {{"slot": {{"class": "IfcBuildingElementProxy", "requires": {{}}}}}}, "optional": true}}"#
    );
    let d = digest(TRIANGLE.as_bytes());
    let mut b = bundle(&[&d], &[(&d, TRIANGLE)]);
    let ops = [
        boolean("difference", "d", "a o", &[]),
        block("a", &[]),
        op("use", "o", &[r#""slot": "s""#]),
    ];
    let cut = with_inputs("cut", &inputs, &ops);
    let basin = definition("basin", &[triangle("m", &[])]);
    let pins = [("cut", cut.clone()), ("basin", basin)];
    b.definitions
        .extend(pins.map(|(name, doc)| (format!("example.org/test/{name}@1.0.0"), doc)));
    let values = r#""values": {"s": {"op": "ref", "args": ["s"]}}"#;
    let shared = use_op("c", "cut", &cut, &[r#""shared": true"#, values]);
    // One revolve has 2,048 points. 472 are the most whose bytes fit too, which a bake counts and the
    // document API does not.
    for (n, first) in [(472, "meshDifference"), (489, "limitOutput")] {
        let root = with_inputs("root", &inputs, &[revolves(n), shared.clone()]);
        let document = Document::load_with(&root, &b).expect("loads");
        let given = |mat: &str| {
            let slot = slot_value("basin", "");
            common::object(&format!(r#"{{"mat": {mat}, "s": {slot}}}"#))
        };
        let node = given(r#"{"ref": "steel"}"#);
        let eval = document.definition().evaluate_with(&node, &[], &b);
        let error = eval.expect("evaluates").bake(&mut NoKernel);
        let expected = match first {
            "limitOutput" => BakeError::LimitOutput,
            code => evaluation(code, "c#/representations/0/ops/0/of"),
        };
        assert_eq!(error, Err(expected));
        let flex = document.flex_with(&given(r#""https://example.org/m""#), &[], &b);
        let report = canon(&flex.geometry_json(1 << 20));
        assert!(report.contains(first), "{first}: {report}");
        assert_eq!(flex.diagnostics().is_empty(), first == "limitOutput");
    }
}

/// 256 nested booleans bake on a 1 MB stack, one call each, or none when each has one operand.
#[test]
fn deep_booleans_bake() {
    on_a_small_stack(|| {
        let bake = evaluated(&chain(256)).bake(&mut NoKernel).expect("bakes");
        assert_eq!(volume(&bake.children()["Body"].mesh), 6.0);
        let mut ops: Vec<String> = chain(256)
            .iter()
            .map(|op| op.replace("\"]", "\", \"b\"]"))
            .collect();
        ops.push(block("b", &[]));
        let (mesh, calls) = baked(&ops);
        assert_eq!(calls.len(), 256);
        assert_eq!(volume(&mesh), 6.0);
    });
}
