// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `difference` and `union` to procedural records, beside what the vectors pin (`load.json`,
//! `records.json`, `resolution.json`): what stays unsupported, the readings the spec leaves open
//! (marked provisional), nesting, limits, and that a boolean does not bake yet.

mod common;

use std::collections::BTreeMap;

use common::{bundle, canon, get, items, on_a_small_stack, text};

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

/// A canonical definition with a material input `mat` and these ops in `Body`.
fn definition(id: &str, ops: &[String]) -> String {
    let source = format!(
        r#"{{"form": "canonical", "kind": "definition", "id": "example.org/test/{id}",
        "version": "1.0.0", "language": "ifcx-param/1.0",
        "inputs": {{"mat": {{"type": "material", "default": {{"uri": "https://example.org/{id}"}}}}}},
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

/// What the spec gives no record or no rule for is unsupported, not a load error: an operand
/// that expands other ops, an op named twice, and `emit: false` on an op that expands others.
#[test]
fn what_stays_unsupported() {
    let count = r#""count": {"op": "lit", "args": [1]}, "max": 1, "index": "i""#;
    let repeat = |id: &str| {
        let body = format!(r#""body": {}"#, block("in", &[]));
        op("repeat", id, &[count, &body])
    };
    let leaf = definition("leaf", &[block("a", &[])]);
    let at = |i: usize, member: &str| format!("unsupported /representations/0/ops/{i}/{member}");
    let nested = [("leaf", leaf.as_str())];
    for operand in [
        group("o", &[block("in", &[])], &[]),
        repeat("o"),
        use_op("o", "leaf", &leaf, &[]),
    ] {
        let doc = definition("d", &[boolean("union", "u", "o", &[]), operand]);
        assert_eq!(load(&doc, &nested).err(), Some(vec![at(0, "of")]));
    }
    let a = block("a", &[]);
    assert_eq!(
        errors(&[a.clone(), boolean("union", "u", "a a", &[])]),
        [at(1, "of")]
    );
    assert_eq!(
        errors(&[
            a.clone(),
            boolean("union", "u", "a", &[]),
            boolean("union", "v", "a", &[])
        ]),
        [at(2, "of")]
    );
    assert_eq!(
        errors(&[group("g", &[a], &[r#""emit": false"#])]),
        [at(0, "emit")]
    );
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
/// included, and the frames around it reach them all.
#[test]
fn operand_paths_go_under_the_use_site() {
    let leaf = definition(
        "leaf",
        &[
            boolean("difference", "d", "u", &[]),
            boolean("union", "u", "a", &[]),
            block("a", &[]),
        ],
    );
    let zero = r#"{"op": "lit", "args": [0, {"m": 1}]}"#;
    let at = format!(r#""at": {{"origin": {{"op": "list", "args": [{zero}, {zero}, {zero}]}}}}"#);
    let root = definition("root", &[use_op("s", "leaf", &leaf, &[&at])]);
    let def = load(&root, &[("leaf", &leaf)]).expect("loads");
    let eval = evaluate(&def).expect("evaluates");
    assert_eq!(shapes(body(&eval)), ["s0[s1[s2]]"]);
    let mut record = &body(&eval)[0];
    for _ in 0..3 {
        assert_eq!(items(get(record, "frames")).len(), 1);
        record = items(get(record, "operands")).first().unwrap_or(record);
    }
}

/// The part of a boolean whose operand comes after it: a record before it with another material
/// makes it `partMaterial`. With one between them the spec does not say which record is tested
/// first, so the instance is unsupported.
#[test]
fn a_late_boolean_and_its_part() {
    // Its own default URI, not the root's `steel`.
    let leaf = definition("leaf", &[block("a", &[MATERIAL])]);
    let trim = use_op("s", "leaf", &leaf, &[]);
    let union = boolean("union", "u", "b", &[MATERIAL]);
    let b = block("b", &[MATERIAL]);
    let run = |ops: &[String]| {
        let def = load(&definition("d", ops), &[("leaf", &leaf)]).expect("loads");
        evaluate(&def).expect_err("two materials in one part")
    };
    match run(&[trim.clone(), union.clone(), b.clone()]) {
        Failure::Evaluation { code, path, .. } => assert_eq!(
            (code, path.as_str()),
            ("partMaterial", "#/representations/0/ops/1")
        ),
        other => panic!("{other:?}"),
    }
    match run(&[union, trim, b]) {
        Failure::Unsupported { path, .. } => assert_eq!(path, "#/representations/0/ops/0"),
        other => panic!("{other:?}"),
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

/// 256 booleans nest on a 1 MB stack, written and dropped included; one more is unsupported,
/// reported once.
#[test]
fn deep_booleans() {
    on_a_small_stack(|| {
        let records = records(&chain(256));
        assert_eq!(records.len(), 1);
        assert_eq!(canon(&records[0]).matches(r#""union""#).count(), 256);
        assert_eq!(
            errors(&chain(257)),
            ["unsupported /representations/0/ops/0/of"]
        );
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
    // One that is not drawn is not placed, so `dependencies` does not list it.
    let ops = [block("a", &[]), mesh(r#""emit": false"#)];
    let eval = evaluate(&load(&definition("d", &ops), &[]).unwrap()).unwrap();
    let baked = bake(&eval).expect("bakes");
    let stamp = Stamp {
        inputs_hash: "sha256-x",
        evaluator: "ifcx-param@0.0.0",
    };
    let derived = eval.derived(&baked, stamp);
    assert!(get(get(&derived, "dependencies").unwrap(), "meshes").is_none());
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
