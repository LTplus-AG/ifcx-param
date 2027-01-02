// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `place`, `mirror` and a shared `use` in a `repeat` (`spec/ops.md`, Placed ops;
//! `spec/transforms-identity.md`, Mirror planes): what an `of` may name, what it draws and in
//! which frames, and how a mirror plane reflects meshes, ports and generated children.

mod common;

use common::{canon, get, items, object, Boxes, NoKernel, ZEROS};
use ifcx_param::definition::{Evaluation, Failure};
use ifcx_param::kernel::Mesh;

/// A source definition `example.org/test/<name>@1.0.0` of 1.1 with a length input `w` (1 m), an
/// integer input `n` (2), a material input `mat`, the given further members and `ops` as its `Body`.
fn with(name: &str, members: &str, ops: &str) -> String {
    format!(
        r#"{{"form": "source", "kind": "definition", "id": "example.org/test/{name}",
        "version": "1.0.0", "language": "ifcx-param/1.1", "class": "IfcBuildingElementProxy",
        "inputs": {{"w": {{"type": "length", "default": {{"q": "1", "u": "m"}}}},
            "n": {{"type": "integer", "default": 2}},
            "mat": {{"type": "material", "default": {{"uri": "https://example.org/steel"}}}}}}{members},
        "representations": [{{"identifier": "Body", "ops": {ops}}}]}}"#
    )
}

fn root(ops: &str) -> String {
    with("root", "", ops)
}

/// A block `id` of `w` by 2 m by 3 m, with the given extra members.
fn block(id: &str, extra: &str) -> String {
    format!(
        r#"{{"op": "block", "id": "{id}", "material": "= mat"{extra}, "x": "= [0 m, w]", "y": "= [0 m, 2 m]", "z": "= [0 m, 3 m]"}}"#
    )
}

fn at(x: &str) -> String {
    format!(r#", "at": {{"origin": "= [{x}, 0 m, 0 m]"}}"#)
}

fn place(id: &str, of: &str, extra: &str) -> String {
    format!(r#"{{"op": "place", "id": "{id}", "of": [{of}]{extra}}}"#)
}

fn mirror(id: &str, of: &str, plane: &str, extra: &str) -> String {
    format!(r#"{{"op": "mirror", "id": "{id}", "of": [{of}], "plane": {{{plane}}}{extra}}}"#)
}

/// A shared `use` `id` of `leaf`, with the given extra members.
fn shared(id: &str, extra: &str) -> String {
    format!(
        r#"{{"op": "use", "id": "{id}", "shared": true, "values": {{"mat": "= mat"}}, "ref": {{"definition": "example.org/test/leaf@1.0.0", "digest": "{ZEROS}"}}{extra}}}"#
    )
}

/// A `leaf` with a block, and a port at x = 1 m that faces +x.
fn leaf() -> (&'static str, String) {
    let port = r#", "interface": {"ports": {"p": {"domain": "PIPE", "flow": "SINK", "size": "= 1 m",
        "frame": {"origin": "= [1 m, 2 m, 0 m]", "axis": "= [1, 0, 0]", "refDirection": "= [0, 1, 0]"}}}}"#;
    ("leaf", with("leaf", port, &format!("[{}]", block("b", ""))))
}

/// Every load error, `<code> <path>`, without the path to the ops.
fn errors(ops: &str) -> Vec<String> {
    errors_of(&root(ops))
}

fn errors_of(text: &str) -> Vec<String> {
    let Err(errors) = common::load(text, &[leaf()]) else {
        panic!("loads")
    };
    let short = |e: &String| e.replace("#/representations/0/ops/", "");
    errors.iter().map(short).collect()
}

fn try_values(ops: &str, values: &str) -> Result<Evaluation, Failure> {
    let mut given = object(values);
    let steel = object(r#"{"mat": {"ref": "steel"}}"#);
    given.extend(steel);
    let doc = common::load(&root(ops), &[leaf()]).expect("loads");
    doc.definition()
        .evaluate_with(&given, &[], &common::resolver(&[leaf()]))
}

fn evaluate(ops: &str) -> Evaluation {
    try_values(ops, "{}").expect("evaluates")
}

/// The code and the path of an evaluation error, the path without that of the ops.
fn fails(ops: &str) -> String {
    match try_values(ops, "{}") {
        Err(Failure::Evaluation { code, path, .. }) => {
            format!("{code} {}", path.replace("#/representations/0/ops/", ""))
        }
        other => panic!("not an evaluation error: {other:?}"),
    }
}

/// The `Body` records, each as `<path> <frames>`, the path without that of the ops.
fn records(eval: &Evaluation) -> Vec<String> {
    let records = eval.records();
    let body = get(&records, "representations").and_then(|r| get(r, "Body"));
    let text = |r| {
        let path = common::text(get(r, "path").expect("a path"));
        let frames = canon(get(r, "frames").expect("frames"));
        let path = path.replace("#/representations/0/ops/", "");
        format!("{path} {frames}")
    };
    items(body).iter().map(text).collect()
}

/// The stored placement of the generated child at `site`.
fn placement(eval: &Evaluation, site: &str) -> String {
    let op = eval.shared_transform(site).expect("placed");
    canon(get(&op, "transform").expect("a transform"))
}

fn mesh(eval: &Evaluation) -> Mesh {
    let bake = eval.bake(&mut NoKernel).expect("bakes");
    bake.children()["Body"].mesh.clone()
}

/// Six times the volume a closed mesh encloses, positive when its faces point outwards.
fn volume(mesh: &Mesh) -> f64 {
    let tetra = |t: &[u32; 3]| {
        let [a, b, c] = t.map(|i| mesh.points[i as usize]);
        a[0] * (b[1] * c[2] - b[2] * c[1])
            + a[1] * (b[2] * c[0] - b[0] * c[2])
            + a[2] * (b[0] * c[1] - b[1] * c[0])
    };
    mesh.triangles.iter().map(tetra).sum()
}

/// The range of the mesh along x.
fn width(mesh: &Mesh) -> [f64; 2] {
    let x = || mesh.points.iter().map(|p| p[0]);
    [
        x().fold(f64::INFINITY, f64::min),
        x().fold(f64::NEG_INFINITY, f64::max),
    ]
}

/// Each name is drawn where the `place` stands, in `of` order, in its `at` and the op's own. An op
/// that only a `place` names is not drawn where it stands, with `emit: false` or without, and every
/// `place` of it draws it again.
#[test]
fn a_place_draws_what_it_names_in_its_frame() {
    let ops = format!(
        "[{}, {}, {}, {}, {}]",
        block("a", &at("1 m")),
        block("b", r#", "emit": false"#),
        block("c", ""),
        place("p", r#""b", "a""#, &at("10 m")),
        place("q", r#""a""#, "")
    );
    assert_eq!(
        records(&evaluate(&ops)),
        [
            "2 []",
            r#"1 [{"origin":[10,0,0]}]"#,
            r#"0 [{"origin":[1,0,0]},{"origin":[10,0,0]}]"#,
            r#"0 [{"origin":[1,0,0]}]"#,
        ]
    );
}

/// One named before it stands, one in an enclosing list, and a `place` of a `place`. A `when` that is
/// false switches off the op it is on, where it is drawn; a hidden `place` draws nothing.
#[test]
fn a_place_reaches_out_of_its_group() {
    let inner = format!(
        r#"{{"op": "group", "id": "g", "ops": [{}, {}]{}}}"#,
        place("p", r#""a", "b""#, ""),
        place("q", r#""p""#, &at("5 m")),
        at("10 m")
    );
    let ops = format!(
        "[{inner}, {}, {}, {}, {}]",
        block("a", ""),
        block("b", r#", "when": "= w > 1 m""#),
        block("c", ""),
        place("r", r#""c""#, r#", "emit": false"#)
    );
    assert_eq!(
        records(&evaluate(&ops)),
        [r#"1 [{"origin":[5,0,0]},{"origin":[10,0,0]}]"#]
    );
}

/// A plane is one frame of the record, `{"mirror": {"x": c}}`, between the frame of the op drawn and the
/// `at` of the `mirror`. Each point goes to 2c − p on that axis, and the faces still point outwards.
#[test]
fn a_mirror_reflects_the_mesh_and_keeps_it_outward() {
    let solid = block("a", &at("0.5 m"));
    let ops =
        |plane: &str, extra: &str| format!("[{solid}, {}]", mirror("m", r#""a""#, plane, extra));
    let eval = evaluate(&ops(r#""x": "= 3 m""#, &at("10 m")));
    assert_eq!(
        records(&eval),
        [r#"0 [{"origin":[0.5,0,0]},{"mirror":{"x":3}},{"origin":[10,0,0]}]"#]
    );
    let plain = mesh(&evaluate(&format!("[{solid}]")));
    let reflected = mesh(&eval);
    assert_eq!(width(&plain), [0.5, 1.5]);
    assert_eq!(width(&reflected), [14.5, 15.5]);
    assert_eq!(volume(&plain), 36.0);
    assert_eq!(volume(&reflected), 36.0);
    for (p, q) in plain.points.iter().zip(&reflected.points) {
        assert_eq!([16.0 - p[0], p[1], p[2]], *q);
    }
    for (&[a, b, c], t) in plain.triangles.iter().zip(&reflected.triangles) {
        assert_eq!([a, c, b], *t);
    }
    // The other two axes; a length of 0 gives a zero, never -0.
    for (plane, axis) in [(r#""y": "= 1 m""#, 1), (r#""z": "= 1 m""#, 2)] {
        let reflected = mesh(&evaluate(&ops(plane, "")));
        assert_eq!(volume(&reflected), 36.0);
        for (p, q) in plain.points.iter().zip(&reflected.points) {
            let mut expected = *p;
            expected[axis] = 2.0 - p[axis];
            assert_eq!(expected, *q);
        }
    }
    let at_zero = mesh(&evaluate(&format!(
        "[{}, {}]",
        block("a", ""),
        mirror("m", r#""a""#, r#""x": "= 0 m""#, "")
    )));
    assert!(at_zero
        .points
        .iter()
        .flatten()
        .all(|v| *v != 0.0 || v.is_sign_positive()));
}

/// Two planes give a translation or a turn, so the triangles are those of the op itself.
#[test]
fn two_mirrors_keep_the_triangles() {
    let ops = format!(
        "[{}, {}, {}]",
        block("a", ""),
        mirror("m", r#""a""#, r#""x": "= 1 m""#, r#", "emit": false"#),
        mirror("k", r#""m""#, r#""x": "= 5 m""#, "")
    );
    let twice = mesh(&evaluate(&ops));
    let plain = mesh(&evaluate(&format!("[{}]", block("a", ""))));
    assert_eq!(width(&twice), [8.0, 9.0]);
    assert_eq!(twice.triangles, plain.triangles);
}

/// The operands of a boolean that a `mirror` draws come along, and the kernel gets them reflected and
/// outward; what is a cutter there is drawn nowhere else.
#[test]
fn a_boolean_is_drawn_with_its_operands() {
    let ops = format!(
        r#"[{}, {}, {{"op": "difference", "id": "d", "material": "= mat", "of": ["a", "t"]}}, {}]"#,
        block("a", ""),
        block("t", &at("0.5 m")),
        mirror("m", r#""d""#, r#""x": "= 0 m""#, "")
    );
    let eval = evaluate(&ops);
    assert_eq!(records(&eval), [r#"2 [{"mirror":{"x":0}}]"#]);
    let mut boxes = Boxes::default();
    let bake = eval.bake(&mut boxes).expect("bakes");
    let [(name, operands)] = &boxes.calls[..] else {
        panic!("one call")
    };
    assert_eq!(*name, "difference");
    assert_eq!(width(&operands[0]), [-1.0, 0.0]);
    assert_eq!(width(&operands[1]), [-1.5, -0.5]);
    assert!(operands.iter().all(|m| volume(m) == 36.0));
    assert_eq!(width(&bake.children()["Body"].mesh), [-0.5, 0.0]);
}

/// What an `of` may name: an op of a list around the `place`, once, never itself; its booleans with
/// operands beside it. Each other one is a load error at the `of`.
#[test]
fn an_of_names_ops_of_the_lists_around_it() {
    let a = block("a", "");
    let b = block("b", "");
    let in_group = |ops: &str| format!(r#"{{"op": "group", "id": "g", "ops": [{ops}]}}"#);
    let cut = |of: &str| {
        format!(r#"{{"op": "difference", "id": "d", "material": "= mat", "of": [{of}]}}"#)
    };
    let p = |of: &str| place("p", of, "");
    for (ops, expected) in [
        (format!("[{a}, {}]", p("")), "load 1/of"),
        (format!("[{a}, {}]", p(r#""x""#)), "load 1/of"),
        (format!("[{a}, {}]", p(r#""a", "a""#)), "load 1/of"),
        (format!("[{a}, {}]", p("1")), "load 1/of/0"),
        (format!("[{}, {}]", in_group(&a), p(r#""a""#)), "load 1/of"),
        (format!("[{}]", p(r#""p""#)), "load 0/of"),
        (format!("[{}]", in_group(&p(r#""g""#))), "load 0/ops/0/of"),
        (
            format!("[{}, {}]", p(r#""q""#), place("q", r#""p""#, "")),
            "load 1/of",
        ),
        // An operand that stands in another list than the boolean drawn, which brings another frame.
        (
            format!(
                "[{}, {b}, {}, {}]",
                in_group(&a),
                cut(r#""a", "b""#),
                p(r#""d""#)
            ),
            "load 3/of",
        ),
        // A boolean outside a group that only a place draws, naming an op in it.
        (
            format!(
                "[{}, {b}, {}, {}]",
                in_group(&a),
                cut(r#""a", "b""#),
                p(r#""g""#)
            ),
            "load 2/of",
        ),
    ] {
        assert_eq!(errors(&ops), [expected], "{ops}");
    }
    // The same operand in the group that is drawn is no error.
    let inside = in_group(&format!("{a}, {b}, {}", cut(r#""a", "b""#)));
    common::load(&root(&format!("[{inside}, {}]", p(r#""g""#))), &[leaf()]).expect("loads");
}

/// A plane is an object with exactly one of x, y and z, a length. No expression gives one.
#[test]
fn a_plane_has_one_axis() {
    let with = |plane: &str| {
        let op = format!(r#"{{"op": "mirror", "id": "m", "of": ["a"]{plane}}}"#);
        errors(&format!("[{}, {op}]", block("a", "")))
    };
    for (plane, expected) in [
        ("", "load 1/plane"),
        (r#", "plane": {}"#, "load 1/plane"),
        (r#", "plane": {"x": "= 0 m", "y": "= 0 m"}"#, "load 1/plane"),
        (r#", "plane": "= w""#, "load 1/plane"),
        (r#", "plane": {"x": "= 1"}"#, "load 1/plane/x"),
    ] {
        assert_eq!(with(plane), [expected], "{plane}");
    }
}

/// A `place`, a `mirror` and a shared `use` in a `repeat` are 1.1: a load error in a 1.0 document.
#[test]
fn a_document_of_1_0_has_none_of_them() {
    let keyed = format!(
        r#"[{{"op": "repeat", "id": "r", "index": "i", "max": 3, "count": 1, "key": "= \"k\"", "body": {}}}]"#,
        shared("u", "")
    );
    for (ops, expected) in [
        (
            format!("[{}, {}]", block("a", ""), place("p", r#""a""#, "")),
            "load 1/op",
        ),
        (
            format!(
                "[{}, {}]",
                block("a", ""),
                mirror("m", r#""a""#, r#""x": "= 0 m""#, "")
            ),
            "load 1/op",
        ),
        (keyed, "load 0/body/shared"),
    ] {
        common::load(&root(&ops), &[leaf()]).expect("loads in 1.1");
        let old = root(&ops).replace("ifcx-param/1.1", "ifcx-param/1.0");
        assert_eq!(errors_of(&old), [expected], "{ops}");
    }
}

/// A shared `use` in a keyed `repeat` gives a child for each key, placed by its own frames.
#[test]
fn a_keyed_repeat_generates_a_child_for_each_key() {
    let post = shared("post", r#", "at": {"origin": "= [i * 2 m, 0 m, 0 m]"}"#);
    let inner = format!(
        r#"{{"op": "repeat", "id": "c", "index": "j", "max": 3, "count": 1, "key": "= format(j + 7, \"0\")", "body": {post}}}"#
    );
    let ops = format!(
        r#"[{{"op": "repeat", "id": "r", "index": "i", "max": 3, "count": "= n", "key": "= format(i, \"0\")", "body": {inner}}}]"#
    );
    let eval = evaluate(&ops);
    let children = eval.generated_children("0b9e3c52-7f0a-4d4e-9a51-3c1f8e2d6a70");
    let sites: Vec<&String> = children.keys().collect();
    assert_eq!(sites, ["post:0:7", "post:1:7"]);
    assert_eq!(
        placement(&eval, "post:1:7"),
        "[[1,0,0,0],[0,1,0,0],[0,0,1,0],[2,0,0,1]]"
    );
    assert_ne!(children["post:0:7"].path, children["post:1:7"].path);
}

/// A child of a mirrored `use` keeps a rigid placement: the reflected frame with local x negated. It
/// reads `handedness` as `mirrored`, and its mesh and ports are reflected through x = 0 of its own
/// frame. Placed, both halves of a door meet.
#[test]
fn a_mirrored_use_gives_a_mirrored_child() {
    let place_at = r#", "at": {"origin": "= [1 m, 0 m, 0 m]", "axis": "= [0, 1, 0]", "refDirection": "= [1, 0, 0]"}"#;
    let ops = format!(
        "[{}, {}]",
        shared("u", place_at),
        mirror("m", r#""u""#, r#""x": "= 3 m""#, "")
    );
    let eval = evaluate(&ops);
    assert_eq!(
        placement(&eval, "u"),
        "[[1,0,0,0],[0,0,-1,0],[0,1,0,0],[5,0,0,1]]"
    );
    let (_, child) = &eval.shared_children()["u"];
    let context = get(child.source_preimage(), "context").expect("a context");
    assert_eq!(
        canon(context),
        r#"{"$mirrorX":true,"handedness":"mirrored"}"#
    );
    let key = get(child.body_key_preimage("Body").expect("a key"), "context").expect("a context");
    assert_eq!(canon(key), r#"{"$mirrorX":true,"handedness":"mirrored"}"#);
    assert_eq!(records(child), [r#"0 [{"mirror":{"x":0}}]"#]);
    let bake = eval.bake(&mut NoKernel).expect("bakes");
    let body = &bake.shared_children()["u"].children()["Body"].mesh;
    assert_eq!(width(body), [-1.0, 0.0]);
    assert_eq!(volume(body), 36.0);
    let frame = items(Some(
        child.ports().and_then(|p| get(p, "p")).expect("the port"),
    ));
    assert!(frame.is_empty(), "a port is an object");
    let port = get(child.ports().expect("ports"), "p").expect("the port");
    assert_eq!(
        canon(get(port, "frame").expect("a frame")),
        r#"{"axis":[-1,0,0],"origin":[-1,2,0],"refDirection":[0,1,0]}"#
    );
    // Two planes: the child is the plain one, turned or moved.
    let twice = format!(
        "[{}, {}, {}]",
        shared("u", ""),
        mirror("m", r#""u""#, r#""x": "= 0 m""#, ""),
        mirror("k", r#""m""#, r#""y": "= 0 m""#, "")
    );
    let eval = evaluate(&twice);
    assert_eq!(
        placement(&eval, "u"),
        "[[-1,0,0,0],[0,-1,0,0],[0,0,1,0],[0,0,0,1]]"
    );
    let (_, child) = &eval.shared_children()["u"];
    assert_eq!(records(child), ["0 []"]);
}

/// What a non-shared `use` merges in under a `mirror` is reflected with it, and reads the other side.
#[test]
fn a_mirrored_plain_use_is_merged_reflected() {
    let side = format!(
        r#"[{}]"#,
        block(
            "b",
            r#", "at": {"origin": "= [if(handedness == \"mirrored\", 7 m, 1 m), 0 m, 0 m]"}"#
        )
    );
    let bundle = [("leaf", with("leaf", "", &side))];
    let used = shared("u", "").replace(r#""shared": true"#, r#""shared": false"#);
    let ops = format!("[{used}, {}]", mirror("m", r#""u""#, r#""x": "= 0 m""#, ""));
    let doc = common::load(&root(&ops), &bundle).expect("loads");
    let given = object(r#"{"mat": {"ref": "steel"}}"#);
    let eval = doc.definition().evaluate(&given, &[]).expect("evaluates");
    assert_eq!(width(&mesh(&eval)), [-8.0, -7.0]);
}

/// Placing one `use` twice gives one address twice, which is `duplicateKey` at its `id`, shared or not.
#[test]
fn a_use_is_placed_once() {
    for more in [true, false] {
        let used = match more {
            true => shared("u", ""),
            false => shared("u", "").replace(r#""shared": true"#, r#""shared": false"#),
        };
        let ops = format!(
            "[{used}, {}, {}]",
            place("p", r#""u""#, ""),
            mirror("m", r#""u""#, r#""x": "= 3 m""#, "")
        );
        assert_eq!(fails(&ops), "duplicateKey 0/id");
    }
    // In a repeat each iteration has its own key, so placing it once in each is fine.
    let body = format!("[{}, {}]", shared("u", ""), place("p", r#""u""#, ""));
    let ops = format!(
        r#"[{{"op": "repeat", "id": "r", "index": "i", "max": 3, "count": "= n", "key": "= format(i, \"0\")", "body": {{"op": "group", "id": "g", "ops": {body}}}}}]"#
    );
    assert_eq!(evaluate(&ops).shared_children().len(), 2);
    // A keyed repeat that places a use outside it draws that one again.
    let ops = format!(
        r#"[{}, {{"op": "repeat", "id": "r", "index": "i", "max": 3, "count": "= n", "key": "= format(i, \"0\")", "body": {}}}]"#,
        shared("u", ""),
        place("p", r#""u""#, "")
    );
    assert_eq!(fails(&ops), "duplicateKey 0/id");
}

/// An op is evaluated as where it stands: one drawn from a `repeat` does not see its index or its
/// keys, and what follows the `place` there sees them again, though the op drawn is a `repeat` that
/// binds the same name.
#[test]
fn a_place_restores_the_index_around_it() {
    let inner = format!(
        r#"{{"op": "repeat", "id": "s", "index": "i", "max": 9, "count": 2, "body": {}}}"#,
        block("a", r#", "at": {"origin": "= [(i + 5) * 1 m, 0 m, 0 m]"}"#)
    );
    let ops = format!(
        r#"[{inner}, {{"op": "repeat", "id": "r", "index": "i", "max": 3, "count": "= n", "body": {{"op": "group", "id": "g", "ops": [{}, {}]}}}}]"#,
        place("p", r#""s""#, ""),
        block("b", r#", "at": {"origin": "= [i * 1 m, 0 m, 0 m]"}"#)
    );
    let x: Vec<String> = records(&evaluate(&ops))
        .iter()
        .map(|r| r.split(r#""origin":["#).nth(1).expect("an origin")[..1].to_string())
        .collect();
    assert_eq!(x, ["5", "6", "0", "5", "6", "1"]);
}

/// `emit: false` on a shared `use` hides it only where a `place` or `mirror` draws it, in every release.
#[test]
fn a_hidden_shared_use_is_drawn_by_a_place() {
    let hidden = shared("u", r#", "emit": false"#);
    assert_eq!(errors(&format!("[{hidden}]")), ["load 0/emit"]);
    let eval = evaluate(&format!("[{hidden}, {}]", place("p", r#""u""#, &at("4 m"))));
    assert_eq!(
        placement(&eval, "u"),
        "[[1,0,0,0],[0,1,0,0],[0,0,1,0],[4,0,0,1]]"
    );
}

/// The plane counts as one frame around what the `mirror` draws (`limitFrames`, 64).
#[test]
fn a_mirror_plane_is_a_frame() {
    let nested = |groups: usize| {
        let mut op = mirror("m", r#""a""#, r#""x": "= 0 m""#, "");
        for i in 0..groups {
            op = format!(
                r#"{{"op": "group", "id": "g{i}", "ops": [{op}]{}}}"#,
                at("0 m")
            );
        }
        format!("[{}, {op}]", block("a", ""))
    };
    for groups in [1, 30] {
        assert_eq!(evaluate(&nested(groups)).frame_count(), groups + 1);
    }
}

#[test]
fn a_generated_side_is_independent_of_the_local_reflection() {
    use ifcx_param::definition::{Context, Handedness};
    let ops = format!(
        "[{}]",
        block("b", r#", "when": "= handedness == \"mirrored\"""#)
    );
    let source = with("leaf", "", &ops).replace("ifcx-param/1.1", "ifcx-param/1.0");
    let docs = [("leaf", source.clone())];
    let given = object(r#"{"mat":{"ref":"steel"}}"#);
    let run = |text: &str, context: Context| {
        common::load(text, &docs)
            .expect("loads")
            .definition()
            .evaluate_in(&given, &[], &context, &common::resolver(&docs))
            .expect("evaluates")
    };
    let side = Context {
        handedness: Handedness::Mirrored,
        ..Context::default()
    };
    let u = shared("u", "");
    let plain = run(&root(&format!("[{u}]")), side.clone());
    let reflected = run(
        &root(&format!(
            "[{u},{}]",
            mirror("m", r#""u""#, r#""x": "= 0 m""#, "")
        )),
        Context::default(),
    );
    let a = &plain.shared_children()["u"].1;
    let b = &reflected.shared_children()["u"].1;
    assert_eq!(width(&mesh(a)), [0.0, 1.0]);
    assert_eq!(width(&mesh(b)), [-1.0, 0.0]);
    assert_ne!(a.body_key_preimage("Body"), b.body_key_preimage("Body"));
    assert_ne!(a.source_preimage(), b.source_preimage());
    for child in [a, b] {
        let context = get(child.source_preimage(), "context").expect("context");
        let replay = run(
            &source,
            Context {
                generated: true,
                mirror_x: get(context, "$mirrorX").is_some(),
                ..side.clone()
            },
        );
        assert_eq!(records(&replay), records(child));
        assert_eq!(width(&mesh(&replay)), width(&mesh(child)));
    }
}

/// #170: a placed repeat can reuse a key slot and index without changing
/// the address or index read by the next name in the same placement.
#[test]
fn a_placed_repeat_leaves_the_next_siblings_keys_and_index_intact() {
    let a = shared("a", "");
    let b = shared("b", r#", "at": {"origin": "= [i * 1 m, 0 m, 0 m]"}"#);
    let place = place("p", r#""s","b""#, "");
    let ops = format!(
        r#"[
        {{"op":"repeat","id":"s","index":"i","max":2,"count":2,"key":"= format(i + 7, \"0\")","body":{a}}},
        {{"op":"repeat","id":"r","index":"i","max":1,"count":1,"key":"= \"outer\"",
          "body":{{"op":"group","id":"g","ops":[{b},{place}]}}}}]"#
    );
    let eval = evaluate(&ops);
    let children = eval.generated_children("0b9e3c52-7f0a-4d4e-9a51-3c1f8e2d6a70");
    let sites: Vec<_> = children.keys().collect();
    assert_eq!(sites, ["a:7", "a:8", "b:outer"]);
    assert_eq!(
        placement(&eval, "b:outer"),
        "[[1,0,0,0],[0,1,0,0],[0,0,1,0],[0,0,0,1]]"
    );
}

/// #173: the inner repeat belongs to the element, outside the repeat
/// that places it. Only the second outer iteration draws it.
#[test]
fn an_element_restores_a_shadowed_placement_index() {
    let ops = format!(
        r#"[{{"op":"element","id":"flight","class":"IfcStairFlight",
            "representations":[{{"identifier":"Body","ops":[
            {{"op":"repeat","index":"i","max":3,"count":3,"body":{}}}]}}]}},
            {{"op":"repeat","index":"i","max":2,"count":2,"key":"= format(i, \"0\")",
            "body":{{"op":"group","when":"= i == 1","ops":[{},{}]}}}}]"#,
        block("tread", &at("i * 1 m")),
        place("draw", r#""flight""#, ""),
        block("after", &at("i * 1 m"))
    );
    let result = evaluate(&ops);
    let child = &result.shared_children()["flight"].1;
    assert_eq!(records(child).len(), 3);
    let outer = records(&result);
    assert_eq!(outer.len(), 1);
    assert!(outer[0].contains(r#""origin":[1,0,0]"#), "{outer:?}");
}

/// #173: a failure aborts the walk. The next target of the same place
/// must not replace the error of an element being drawn.
#[test]
fn a_placed_element_fails_in_draw_order() {
    let ops = format!(
        r#"[{{"op":"element","id":"flight","class":"IfcStairFlight",
            "representations":[{{"identifier":"Body","ops":[{},{}]}}]}},
            {},{},{}]"#,
        block("tread", ""),
        block("bad", r#", "when":"= w / (n - 2) > w""#),
        block("before", ""),
        block("later", r#", "when":"= w / (n - 2) < w""#),
        place("draw", r#""before","flight","later""#, "")
    );
    assert_eq!(fails(&ops), "divisionByZero 0/representations/0/ops/1/when");
    let next = try_values(&ops, r#"{"n":3}"#).expect("a fresh walk");
    assert_eq!(records(&next).len(), 1);
    assert_eq!(records(&next.shared_children()["flight"].1).len(), 1);
}
