// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The cases of the op cost bench. The host names a case by its index and a size; the guest builds
//! the documents itself, so nothing but numbers crosses the boundary. [`prepare`] loads a case,
//! [`evaluate`] and [`bake`] then run the two phases the host counts, bake with a stub for the kernel.

use std::cell::RefCell;
use std::collections::BTreeMap;

use ifcx_param::definition::{Evaluation, Failure, Meshes, Resolve};
use ifcx_param::document::Document;
use ifcx_param::hash::digest;
use ifcx_param::jcs::{canonical_string, parse, Value};
use ifcx_param::kernel::{Kernel, KernelFailure, Mesh};
use ifcx_param::math;

const ZEROS: &str = "sha256-0000000000000000000000000000000000000000000000000000000000000000";

/// What one case repeats, and how the document holds it `n` times.
enum Kind {
    /// The body of one `repeat` of `n` iterations.
    Repeat(fn() -> String),
    /// As `Repeat`, the iterations keyed, as a `use` needs.
    Keyed(fn() -> String),
    /// `n` ops side by side, for a shared `use`, which v1.0 does not repeat; `ID` is the index.
    Copies(fn() -> String),
    /// An expression of `n` more nodes in the `when` of a group.
    Nodes(fn(u32) -> String),
    /// [`PLACES`] placements of one definition with `n` entries that each placement reads again.
    Placed(fn(u32) -> Case),
    /// Uses the walks reach and the expansion does not.
    Walk(fn(u32) -> Case),
    /// As `Walk`, for an instance that a charge of step 4 fails.
    Fails(fn(u32) -> Case),
    /// A document of docs/examples, at its defaults; `n` changes nothing.
    Example(&'static str),
    /// As `Example`, a document made here.
    Whole(fn() -> String),
}

struct Case {
    root: String,
    bundle: BTreeMap<String, String>,
    values: String,
}

struct Pinned {
    definitions: BTreeMap<String, String>,
    meshes: Meshes,
}

impl Resolve for Pinned {
    fn resolve(&self, definition: &str, _: &str) -> Option<String> {
        self.definitions.get(definition).cloned()
    }

    fn meshes(&self) -> Option<&Meshes> {
        Some(&self.meshes)
    }
}

/// A kernel that gives one box whatever it is asked, so a case with a boolean counts the crate's own
/// part: the records, the meshes of the operands, the checks of the result and its bake.
struct Stub;

/// The points and triangles of the box, in the order `spec/ops.md` gives those of a `block`.
const POINTS: [[f64; 3]; 8] = [
    [0.0, 0.0, 0.0],
    [0.125, 0.0, 0.0],
    [0.125, 0.36, 0.0],
    [0.0, 0.36, 0.0],
    [0.0, 0.0, 1.2],
    [0.125, 0.0, 1.2],
    [0.125, 0.36, 1.2],
    [0.0, 0.36, 1.2],
];
const TRIANGLES: [[u32; 3]; 12] = [
    [0, 2, 1],
    [0, 3, 2],
    [4, 5, 6],
    [4, 6, 7],
    [0, 1, 5],
    [0, 5, 4],
    [1, 2, 6],
    [1, 6, 5],
    [2, 3, 7],
    [2, 7, 6],
    [3, 0, 4],
    [3, 4, 7],
];

fn a_box() -> Result<Mesh, KernelFailure> {
    Ok(Mesh {
        points: POINTS.to_vec(),
        triangles: TRIANGLES.to_vec(),
    })
}

impl Kernel for Stub {
    fn difference(&mut self, _: &Mesh, _: &[Mesh]) -> Result<Mesh, KernelFailure> {
        a_box()
    }

    fn union(&mut self, _: &[Mesh]) -> Result<Mesh, KernelFailure> {
        a_box()
    }
}

/// `example.org/bench/<name>@1.0.0` with `ops` in `Body`.
fn definition(name: &str, inputs: &str, ops: &str) -> String {
    format!(
        r#"{{"form": "source", "kind": "definition", "id": "example.org/bench/{name}",
        "version": "1.0.0", "language": "ifcx-param/1.0", "class": "IfcBuildingElementProxy",
        "enums": {{"Side": ["left", "right"]}},
        "inputs": {{"side": {{"type": {{"enum": "Side"}}, "default": {{"enum": "Side", "member": "left"}}}},
            "w": {{"type": "length", "default": {{"q": "0.25", "u": "m"}}}}{inputs}}},
        "representations": [{{"identifier": "Body", "ops": [{ops}]}}]}}"#
    )
}

fn pin(name: &str) -> String {
    format!("example.org/bench/{name}@1.0.0")
}

const GROUP: &str = r#"{"op": "group", "id": "g", "ops": []}"#;
const BLOCK: &str = r#"{"op": "block", "id": "b", "x": "= [0 m, 0.125 m]", "y": "= [0 m, 0.36 m]", "z": "= [0 m, 1.2 m]"}"#;
/// A frame that turns by 30 deg about z, its numbers as sin and cos give them.
const FRAME: &str = r#""at": {"origin": "= [0.1 m, 0.2 m, 0.3 m]", "axis": [0, 0, 1], "refDirection": [0.8660254037844387, 0.5, 0]}"#;

fn wrapped(levels: u32, inner: &str) -> String {
    (0..levels).fold(inner.to_string(), |op, i| {
        format!(r#"{{"op": "group", "id": "f{i}", {FRAME}, "ops": [{op}]}}"#)
    })
}

fn rectangle() -> String {
    r#"{"op": "rectangle", "x": "= 0.125 m", "y": "= 0.36 m", "origin": "= [0.05 m, 0.02 m]"}"#
        .into()
}
fn rectangle_hollow() -> String {
    r#"{"op": "rectangleHollow", "x": "= 0.125 m", "y": "= 0.36 m", "wall": "= 0.008 m", "origin": "= [0.05 m, 0.02 m]"}"#.into()
}
fn circle() -> String {
    r#"{"op": "circle", "radius": "= 0.05 m", "origin": "= [0.075 m, 0.02 m]"}"#.into()
}
fn circle_hollow() -> String {
    r#"{"op": "circleHollow", "radius": "= 0.05 m", "wall": "= 0.0015 m", "origin": "= [0.075 m, 0.02 m]"}"#.into()
}
/// A cog of `n` points about (0.2, 0): every second corner is reflex, as in a rolled section.
fn polygon(n: u32) -> String {
    let points: Vec<String> = (0..n)
        .map(|k| {
            let t = 2.0 * std::f64::consts::PI * f64::from(k) / f64::from(n);
            let r = if k % 2 == 0 { 0.1 } else { 0.07 };
            let (x, y) = (0.2 + r * math::cos(t), r * math::sin(t));
            format!("[{x:.4} m, {y:.4} m]")
        })
        .collect();
    format!(
        r#"{{"op": "polygon", "points": "= [{}]"}}"#,
        points.join(", ")
    )
}

/// A polygon of these points, in metres, each number as the decimal that gives it exactly.
fn drawn(points: &[[f64; 2]]) -> String {
    let length = |x: f64| format!(r#"{{"q": "{x}", "u": "m"}}"#);
    let points: Vec<String> = points
        .iter()
        .map(|p| format!("[{}, {}]", length(p[0]), length(p[1])))
        .collect();
    let points = points.join(", ");
    format!(r#"{{"op": "polygon", "points": [{points}]}}"#)
}

/// A circle of 1e-160 m drawn with 2,200 points. Its corners have no area in binary64, so its ears
/// take the second search of `spec/ops.md`, which spends most of the kernel steps.
fn tiny() -> String {
    let n = 2200;
    let points: Vec<[f64; 2]> = (0..n)
        .map(|k| {
            let t = 2.0 * std::f64::consts::PI * f64::from(k) / f64::from(n);
            [1e-160 * math::cos(t), 1e-160 * math::sin(t)]
        })
        .collect();
    drawn(&points)
}

/// Five corners, one side of them bent outwards by 1,988 points so little that binary64 leaves
/// about 2,000,000 signs of the second search open. It spends 9,900,000 kernel steps.
fn doubtful() -> String {
    // In units of 2^-51 m. Each step along the side adds `BEND` to the step before.
    const CORNERS: [[i64; 2]; 5] = [
        [3377699720527872, 2026619832316723],
        [1125899906842624, 4728779608739021],
        [1125899906842624, 900719925474099],
        [4503599627370496, 675539944105574],
        [5854679515581645, 5179139571476070],
    ];
    const FIRST: [i64; 2] = [-1002285113, -1275635598];
    const BEND: [i64; 2] = [-1252856394, -1594544501];
    let mut points = CORNERS.to_vec();
    let mut last = CORNERS[4];
    for k in 0..1988 {
        last = [0, 1].map(|i| last[i] + FIRST[i] + k * BEND[i]);
        points.push(last);
    }
    let unit = 1.0 / (1_i64 << 51) as f64;
    let points: Vec<[f64; 2]> = points.iter().map(|p| p.map(|x| x as f64 * unit)).collect();
    drawn(&points)
}

fn extrude(profile: &str) -> String {
    format!(r#"{{"op": "extrude", "id": "e", "depth": "= 1.2 m", "profile": {profile}}}"#)
}
fn revolve(profile: &str, deg: u32) -> String {
    format!(r#"{{"op": "revolve", "id": "e", "angle": "= {deg} deg", "profile": {profile}}}"#)
}
/// A profile whose `when` is false, so its solid is empty.
fn off(profile: String) -> String {
    profile.replacen('{', r#"{"when": "= false", "#, 1)
}
fn at(op: String) -> String {
    op.replacen('{', &format!("{{{FRAME}, "), 1)
}

/// A supplied mesh of `n` points, its bytes canonical.
fn mesh_bytes(n: u32) -> String {
    let points: Vec<String> = (0..n)
        .map(|k| {
            format!(
                "[{},{},{}]",
                0.125 * f64::from(k),
                0.25 * f64::from(k % 7),
                0.5
            )
        })
        .collect();
    let faces: Vec<String> = (0..2 * n)
        .map(|k| format!("{},{},{}", k % n, (k + 1) % n, (k + 2) % n))
        .collect();
    let text = format!(
        r#"{{"faceVertexIndices":[{}],"points":[{}]}}"#,
        faces.join(","),
        points.join(",")
    );
    canonical_string(&parse(&text).expect("JSON")).expect("canonical")
}
const MESHES: [u32; 2] = [8, 200];
fn mesh(n: u32) -> String {
    format!(
        r#"{{"op": "mesh", "id": "m", "digest": "{}"}}"#,
        digest(mesh_bytes(n).as_bytes())
    )
}

fn using(name: &str, extra: &str) -> String {
    format!(
        r#"{{"op": "use", "id": "uID", "ref": {{"definition": "{}", "digest": "{ZEROS}"}}{extra}}}"#,
        pin(name)
    )
}

/// `n` blocks, `b0` and on.
fn blocks(n: u32) -> String {
    let one = |i: u32| BLOCK.replace("\"b\"", &format!("\"b{i}\""));
    (0..n).map(one).collect::<Vec<_>>().join(", ")
}
/// A boolean over `n` blocks.
fn boolean(op: &str, n: u32) -> String {
    let of: Vec<String> = (0..n).map(|i| format!("\"b{i}\"")).collect();
    format!(
        r#"{{"op": "{op}", "id": "o", "of": [{}]}}, {}"#,
        of.join(", "),
        blocks(n)
    )
}

fn nested(op: &str) -> String {
    format!(r#"{{"op": "repeat", "id": "s", "index": "j", "count": 1, "max": 1, "body": {op}}}"#)
}

/// `n` terms joined by `op`, split into sums of 100 so that no expression is too deep.
fn terms(n: u32, term: &str) -> String {
    let sums: Vec<String> = (0..n.div_ceil(100))
        .map(|i| vec![term; (n - i * 100).min(100) as usize].join(" + "))
        .collect();
    format!("= max({}) == 0", sums.join(", "))
}

/// `n` uses the walks reach: none is expanded, since a `max` of 0 repeats them.
fn unreached(id: &str, uses: impl Iterator<Item = String>) -> String {
    let uses: Vec<String> = uses.collect();
    format!(
        r#"{{"op": "repeat", "id": "r{id}", "index": "i", "count": 0, "max": 0, "key": "= format(i, \"0\")", "keyKind": "ordinal", "body": [{}]}}"#,
        uses.join(", ")
    )
}

fn sites(n: u32) -> Case {
    let uses = (0..n).map(|i| using("empty", "").replace("uID", &format!("u{i}")));
    Case {
        root: definition("root", "", &unreached("", uses)),
        bundle: leaves(),
        values: "{}".into(),
    }
}

/// Eight levels of `n` definitions, each using every one of the next level: 7 n² + n sites and
/// 8 n + 1 nodes.
fn layers(n: u32) -> Case {
    let name = |level: u32, i: u32| format!("l{level}x{i}");
    let all = |level: u32| {
        (0..n).map(move |i| using(&name(level, i), "").replace("uID", &format!("u{i}")))
    };
    let mut bundle = BTreeMap::new();
    for level in 0..8 {
        for i in 0..n {
            let ops = match level {
                7 => GROUP.to_string(),
                _ => unreached("", all(level + 1)),
            };
            bundle.insert(pin(&name(level, i)), definition(&name(level, i), "", &ops));
        }
    }
    Case {
        root: definition("root", "", &unreached("", all(0))),
        bundle,
        values: "{}".into(),
    }
}

/// `n` slot inputs that name one candidate, which holds `each` uses the walks reach: `n` nodes of
/// it, since each keeps the input that selected it.
fn slots(n: u32, each: u32) -> Case {
    let slot = r#"{"slot": {"class": "IfcBuildingElementProxy", "requires": {}}}"#;
    let inputs: String = (0..n)
        .map(|i| format!(r#", "s{i}": {{"type": {slot}, "optional": true}}"#))
        .collect();
    let value = format!(
        r#"{{"definition": "{}", "digest": "{ZEROS}"}}"#,
        pin("candidate")
    );
    let values: Vec<String> = (0..n).map(|i| format!(r#""s{i}": {value}"#)).collect();
    let uses = (0..each).map(|i| using("empty", "").replace("uID", &format!("u{i}")));
    let mut bundle = leaves();
    let candidate = definition("candidate", "", &unreached("", uses));
    bundle.insert(pin("candidate"), candidate);
    Case {
        root: definition("root", &inputs, GROUP),
        bundle,
        values: format!("{{{}}}", values.join(", ")),
    }
}

/// The placements of a [`Kind::Placed`] case.
pub const PLACES: u32 = 100;

const SLOT: &str = r#"{"slot": {"class": "IfcBuildingElementProxy", "requires": {}}}"#;
const KEYED: &str = r#""key": "= format(i, \"0\")", "keyKind": "ordinal""#;

/// `n` members, each what `one` gives for its index, each after a comma.
fn members(n: u32, one: impl Fn(u32) -> String) -> String {
    (0..n).map(|i| format!(", {}", one(i))).collect()
}

/// [`PLACES`] uses of `target`, shared ones side by side and others in a `repeat`.
fn placements(target: &str, shared: bool) -> String {
    let one = |id: u32| format!(r#"{{"op": "use", "id": "u{id}", {target}, "shared": {shared}}}"#);
    match shared {
        true => (0..PLACES).map(one).collect::<Vec<_>>().join(", "),
        false => format!(
            r#"{{"op": "repeat", "id": "r", "index": "i", "count": {PLACES}, "max": {PLACES}, {KEYED}, "body": [{}]}}"#,
            one(0)
        ),
    }
}

/// [`PLACES`] placements of a definition with `inputs` and `ops`, and what `more` adds to its bundle.
fn placed(shared: bool, text: String, more: impl IntoIterator<Item = (String, String)>) -> Case {
    let target = format!(
        r#""ref": {{"definition": "{}", "digest": "{ZEROS}"}}"#,
        pin("placed")
    );
    let mut bundle = leaves();
    bundle.insert(pin("placed"), text);
    bundle.extend(more);
    Case {
        root: definition("root", "", &placements(&target, shared)),
        bundle,
        values: "{}".into(),
    }
}

/// Placements of a definition with `n` more inputs, as `input` writes each.
fn inputs(n: u32, shared: bool, input: impl Fn(u32) -> String) -> Case {
    let text = definition("placed", &members(n, input), GROUP);
    placed(shared, text, [])
}
fn integer(i: u32) -> String {
    format!(r#""n{i}": {{"type": "integer", "default": 0}}"#)
}
fn long_integer(i: u32) -> String {
    let id = long(&format!("n{i}_"));
    format!(r#""{id}": {{"type": "integer", "default": 0}}"#)
}
fn short_text(i: u32) -> String {
    format!(r#""n{i}": {{"type": "string", "scope": "instance", "default": ""}}"#)
}
fn text(i: u32) -> String {
    let text = "x".repeat(1000);
    format!(r#""n{i}": {{"type": "string", "scope": "instance", "default": "{text}"}}"#)
}

/// A JSON string of `n` characters.
fn quoted(n: usize) -> String {
    format!("\"{}\"", "x".repeat(n))
}

/// An id of 250 characters.
fn long(id: &str) -> String {
    format!("{id:x<250}")
}

/// Placements of a definition with `n` ops that no iteration reaches, `ID` the index in each.
fn idle(n: u32, shared: bool, op: &str) -> Case {
    let ops = (0..n).map(|i| op.replace("ID", &i.to_string()));
    placed(shared, definition("placed", "", &unreached("", ops)), [])
}

/// Shared placements of a definition that reaches `n` ops of another, none of them drawn.
fn idle_below(n: u32) -> Case {
    let ops = (0..n).map(|i| GROUP.replace("\"g\"", &format!("\"g{i}\"")));
    let below = definition("below", "", &unreached("", ops));
    let using = unreached("", std::iter::once(using("below", "")));
    let text = definition("placed", "", &using);
    placed(true, text, [(pin("below"), below)])
}

/// Shared placements of a definition that reads `n` tables of one row, each inline or a data package.
fn tables(n: u32, package: bool) -> Case {
    let body = r#""columns": {"k": {"role": "lookup", "type": "integer"}, "v": {"role": "lookup", "type": "integer"}}, "keys": ["k"], "rows": {"r": {"k": 1, "v": 1}}"#;
    let one = |i: u32| {
        let text = format!(
            r#"{{{body}, "for": "example.org/bench/placed", "form": "canonical", "id": "example.org/bench/t{i}", "kind": "package", "language": "ifcx-param/1.0", "licence": "CC0-1.0", "outputGrant": "ifcx-param-output-1.0", "version": "1.0.0"}}"#
        );
        canonical_string(&parse(&text).expect("JSON")).expect("canonical")
    };
    let table = |i: u32| match package {
        true => format!(
            r#""t{i}": {{"package": "{}", "digest": "{}"}}"#,
            pin(&format!("t{i}")),
            digest(one(i).as_bytes())
        ),
        false => format!(r#""t{i}": {{{body}}}"#),
    };
    let reads = (0..n).map(|i| {
        format!(
            r#"{{"op": "group", "id": "g{i}", "when": "= lookup(t{i}, [1], \"v\", \"exact\") == 1", "ops": []}}"#
        )
    });
    let text = definition("placed", "", &reads.collect::<Vec<_>>().join(", "));
    let declared = members(n, table);
    let declared = format!(
        r#""tables": {{{}}}, "representations""#,
        declared.trim_start_matches(", ")
    );
    let text = text.replacen("\"representations\"", &declared, 1);
    placed(true, text, (0..n).map(|i| (pin(&format!("t{i}")), one(i))))
}

/// Placements that set the `inputs` of a definition with inline tables that check them: `n` tables of
/// `inputs` columns, or one of `n` columns, for `n` inputs, when `inputs` is 0. Every table has `rows` rows,
/// which only the last column tells apart, and the values are those of the last row, so the search
/// for a row compares whole rows. Without rows there is no table: the inputs alone.
fn checked(n: u32, inputs: u32, rows: u32) -> Case {
    let (tables, inputs) = match inputs {
        0 => (1, n),
        _ => (n, inputs),
    };
    let row = |r: u32| {
        let cell = |i: u32| format!(r#""n{i}": {}"#, if i + 1 == inputs { r + 1 } else { 1 });
        let cells: Vec<String> = (0..inputs).map(cell).collect();
        format!(r#""r{r}": {{{}}}"#, cells.join(", "))
    };
    let columns: Vec<String> = (0..inputs)
        .map(|i| format!(r#""n{i}": {{"role": "input"}}"#))
        .collect();
    let body = format!(
        r#"{{"columns": {{{}}}, "rows": {{{}}}}}"#,
        columns.join(", "),
        (0..rows).map(row).collect::<Vec<_>>().join(", ")
    );
    let declared: Vec<String> = (0..tables).map(|t| format!(r#""t{t}": {body}"#)).collect();
    let declared = format!(
        r#""tables": {{{}}}, "representations""#,
        declared.join(", ")
    );
    let mut text = definition("placed", &members(inputs, integer), GROUP);
    if rows > 0 {
        text = text.replacen("\"representations\"", &declared, 1);
    }
    let set: Vec<String> = (0..inputs)
        .map(|i| {
            format!(
                r#""n{i}": {}"#,
                if i + 1 == inputs { rows.max(1) } else { 1 }
            )
        })
        .collect();
    let mut case = placed(false, text, []);
    let target = format!(r#""ref": {{"definition": "{}""#, pin("placed"));
    let with = format!(r#""values": {{{}}}, {target}"#, set.join(", "));
    case.root = case.root.replacen(&target, &with, 1);
    case
}

/// Placements of a slot value with `n` members of `value`, each of an input its candidate declares as
/// `input` writes it.
fn slot_members(n: u32, shared: bool, input: impl Fn(u32) -> String, value: &str) -> Case {
    let mut bundle = leaves();
    let candidate = definition("placed", &members(n, input), GROUP);
    bundle.insert(pin("placed"), candidate);
    let set = members(n, |i| format!(r#""n{i}": {value}"#));
    let slot = format!(r#", "s": {{"type": {SLOT}, "optional": true}}"#);
    Case {
        root: definition("root", &slot, &placements(r#""slot": "s""#, shared)),
        bundle,
        values: format!(
            r#"{{"s": {{"definition": "{}", "digest": "{ZEROS}", "values": {{{}}}}}}}"#,
            pin("placed"),
            set.trim_start_matches(", ")
        ),
    }
}

/// The slot keys an instance of the step 4 cases gives.
const KEYS: u32 = 64;

/// A failed charge of step 4: [`KEYS`] slot keys or half as many, and as many nodes of one
/// definition, `mid`, each with `n` of what `one` adds to its inputs or to ops that no iteration
/// reaches. Every node of `mid` reaches the candidate of every key, so each is measured again for each
/// key. With `fails` it uses each slot five times, so that Uses passes its limit also with one key left
/// out, and there are 32 keys, whose product with the ops stays within the bound past which a charge names
/// no key: 642,048 with 400 entries.
fn step4(n: u32, fails: bool, padded: bool, one: impl Fn(u32) -> (String, String)) -> Case {
    let given = if fails { KEYS / 2 } else { KEYS };
    let id = |id: String| match padded {
        true => long(&format!("{id}_")),
        false => id,
    };
    let key = |i: u32| id(format!("k{i}"));
    let keys = members(given, |i| {
        format!(r#""{}": {{"type": {SLOT}, "optional": true}}"#, key(i))
    });
    let (inputs, ops): (Vec<String>, Vec<String>) = (0..n).map(one).unzip();
    let ops = ops.into_iter().filter(|op| !op.is_empty());
    let mut mid = vec![unreached("", ops)];
    if fails {
        mid.extend((0..5 * given).map(|i| {
            let slot = key(i % given);
            format!(r#"{{"op": "use", "id": "v{i}", "slot": "{slot}"}}"#)
        }));
    }
    let mid = definition(
        "mid",
        &format!("{keys}{}", inputs.concat()),
        &mid.join(", "),
    );
    // Each use passes the slots on turned by one more, so that each reaches a node of its own.
    let uses = (0..given).map(|u| {
        let set = members(given, |i| {
            format!(r#""{}": "= {}""#, key(i), key((i + u) % given))
        });
        let set = format!(r#", "values": {{{}}}"#, set.trim_start_matches(", "));
        using("mid", &set).replace("uID", &format!("u{u}"))
    });
    let mut bundle = leaves();
    bundle.insert(pin("mid"), mid);
    Case {
        root: definition("root", &keys, &uses.collect::<Vec<_>>().join(", ")),
        bundle,
        values: slot_values(given, key, |_| "empty".into()),
    }
}

/// `n` slot values, by the slot inputs `key` names, each of the definition `candidate` names.
fn slot_values(n: u32, key: impl Fn(u32) -> String, candidate: impl Fn(u32) -> String) -> String {
    let values = members(n, |i| {
        let candidate = pin(&candidate(i));
        format!(
            r#""{}": {{"definition": "{candidate}", "digest": "{ZEROS}"}}"#,
            key(i)
        )
    });
    format!("{{{}}}", values.trim_start_matches(", "))
}

fn idle_group(i: u32) -> (String, String) {
    let op = GROUP.replace("\"g\"", &format!("\"g{i}\""));
    (String::new(), op)
}
fn idle_use(i: u32) -> (String, String) {
    let op = using("empty", "").replace("uID", &format!("w{i}"));
    (String::new(), op)
}
fn slot_default(id: String) -> (String, String) {
    let input = format!(
        r#", "{id}": {{"type": {SLOT}, "default": {{"definition": "{}", "digest": "{ZEROS}"}}}}"#,
        pin("empty")
    );
    (input, String::new())
}
fn short_default(i: u32) -> (String, String) {
    slot_default(format!("d{i}"))
}
fn long_default(i: u32) -> (String, String) {
    slot_default(long(&format!("d{i}_")))
}

/// [`KEYS`] slot values, each of a candidate that uses `hub`, which uses `n` definitions. With `twins`
/// the first candidate also names one of these under another digest, so the cycle check goes over the
/// refs below each candidate.
fn candidates(n: u32, twins: bool) -> Case {
    let mut bundle = leaves();
    let leaf = |i: u32| format!("l{i}");
    for i in 0..n {
        bundle.insert(pin(&leaf(i)), definition(&leaf(i), "", ""));
    }
    let uses = (0..n).map(|i| using(&leaf(i), "").replace("uID", &format!("u{i}")));
    bundle.insert(pin("hub"), definition("hub", "", &unreached("", uses)));
    for i in 0..KEYS {
        let mut uses = vec![using("hub", "")];
        if twins && i == 0 {
            let other = using(&leaf(0), "").replace("uID", "v");
            uses.push(other.replace(ZEROS, &ZEROS.replace('0', "1")));
        }
        let name = format!("c{i}");
        let text = definition(&name, "", &unreached("", uses.into_iter()));
        bundle.insert(pin(&name), text);
    }
    let key = |i: u32| format!("k{i}");
    let keys = members(KEYS, |i| {
        format!(r#""{}": {{"type": {SLOT}, "optional": true}}"#, key(i))
    });
    Case {
        root: definition("root", &keys, GROUP),
        bundle,
        values: slot_values(KEYS, key, |i| format!("c{i}")),
    }
}

fn leaves() -> BTreeMap<String, String> {
    BTreeMap::from([
        (pin("empty"), definition("empty", "", "")),
        (pin("block"), definition("block", "", BLOCK)),
        (
            "example.org/pipe/copper-elbow-dims@1.0.0".into(),
            include_str!("../../../../docs/examples/pipe-elbow-dims.json").into(),
        ),
    ])
}

const CASES: &[(&str, Kind)] = &[
    // The baselines: an iteration, and the cheapest op.
    ("repeat iteration", Kind::Repeat(String::new)),
    ("repeat iteration, keyed", Kind::Keyed(String::new)),
    ("group", Kind::Repeat(|| GROUP.into())),
    ("group, keyed", Kind::Keyed(|| GROUP.into())),
    // Structure.
    (
        "two groups",
        Kind::Repeat(|| format!("{GROUP}, {}", GROUP.replace("\"g\"", "\"h\""))),
    ),
    ("group with at", Kind::Repeat(|| wrapped(1, ""))),
    (
        "switch",
        Kind::Repeat(|| {
            r#"{"op": "switch", "id": "s", "on": "= side", "cases": {"left": [], "right": []}}"#
                .into()
        }),
    ),
    ("repeat of 1", Kind::Repeat(|| nested("[]"))),
    ("repeat of 1 over a group", Kind::Repeat(|| nested(GROUP))),
    (
        "use of an empty definition",
        Kind::Keyed(|| using("empty", "")),
    ),
    ("use of a block", Kind::Keyed(|| using("block", ""))),
    (
        "use of a block, one value",
        Kind::Keyed(|| using("block", r#", "values": {"w": "= 1 m"}"#)),
    ),
    (
        "shared use of an empty definition",
        Kind::Copies(|| using("empty", r#", "shared": true"#)),
    ),
    (
        "shared use of a block",
        Kind::Copies(|| using("block", r#", "shared": true"#)),
    ),
    // Solids.
    ("block", Kind::Repeat(|| BLOCK.into())),
    ("block with at", Kind::Repeat(|| at(BLOCK.into()))),
    (
        "block in 4 framed groups",
        Kind::Repeat(|| wrapped(4, BLOCK)),
    ),
    (
        "block, copies",
        Kind::Copies(|| BLOCK.replace("\"b\"", "\"bID\"")),
    ),
    (
        "extrude, profile off",
        Kind::Repeat(|| extrude(&off(rectangle()))),
    ),
    ("extrude rectangle", Kind::Repeat(|| extrude(&rectangle()))),
    (
        "extrude rectangle with at",
        Kind::Repeat(|| {
            extrude(&at(rectangle()).replace("[0.1 m, 0.2 m, 0.3 m]", "[0.1 m, 0.2 m, 0 m]"))
        }),
    ),
    (
        "extrude rectangleHollow",
        Kind::Repeat(|| extrude(&rectangle_hollow())),
    ),
    ("extrude circle", Kind::Repeat(|| extrude(&circle()))),
    (
        "extrude circleHollow",
        Kind::Repeat(|| extrude(&circle_hollow())),
    ),
    ("extrude polygon 4", Kind::Repeat(|| extrude(&polygon(4)))),
    ("extrude polygon 8", Kind::Repeat(|| extrude(&polygon(8)))),
    ("extrude polygon 16", Kind::Repeat(|| extrude(&polygon(16)))),
    ("extrude polygon 64", Kind::Repeat(|| extrude(&polygon(64)))),
    (
        "revolve, profile off",
        Kind::Repeat(|| revolve(&off(rectangle()), 90)),
    ),
    (
        "revolve rectangle 90",
        Kind::Repeat(|| revolve(&rectangle(), 90)),
    ),
    (
        "revolve rectangle 360",
        Kind::Repeat(|| revolve(&rectangle(), 360)),
    ),
    (
        "revolve rectangleHollow 90",
        Kind::Repeat(|| revolve(&rectangle_hollow(), 90)),
    ),
    (
        "revolve rectangleHollow 360",
        Kind::Repeat(|| revolve(&rectangle_hollow(), 360)),
    ),
    ("revolve circle 90", Kind::Repeat(|| revolve(&circle(), 90))),
    (
        "revolve circle 360",
        Kind::Repeat(|| revolve(&circle(), 360)),
    ),
    (
        "revolve circleHollow 90",
        Kind::Repeat(|| revolve(&circle_hollow(), 90)),
    ),
    (
        "revolve circleHollow 360",
        Kind::Repeat(|| revolve(&circle_hollow(), 360)),
    ),
    (
        "revolve polygon 16 90",
        Kind::Repeat(|| revolve(&polygon(16), 90)),
    ),
    ("mesh of 8 points", Kind::Repeat(|| mesh(MESHES[0]))),
    ("mesh of 200 points", Kind::Repeat(|| mesh(MESHES[1]))),
    // Booleans and the blocks they take, with a stub for the kernel. A `union` of one block calls none.
    ("two blocks", Kind::Repeat(|| blocks(2))),
    ("three blocks", Kind::Repeat(|| blocks(3))),
    ("union of 1 block", Kind::Repeat(|| boolean("union", 1))),
    ("union of 2 blocks", Kind::Repeat(|| boolean("union", 2))),
    ("union of 3 blocks", Kind::Repeat(|| boolean("union", 3))),
    (
        "difference of 2 blocks",
        Kind::Repeat(|| boolean("difference", 2)),
    ),
    (
        "difference of 3 blocks",
        Kind::Repeat(|| boolean("difference", 3)),
    ),
    (
        "union of a block and a union of 2",
        Kind::Repeat(|| {
            let inner = r#"{"op": "union", "id": "i", "of": ["b1", "b2"]}"#;
            let outer = r#"{"op": "union", "id": "o", "of": ["b0", "i"]}"#;
            format!("{outer}, {inner}, {}", blocks(3))
        }),
    ),
    // One node more in an expression evaluated once.
    (
        "node: literal argument",
        Kind::Nodes(|n| format!("= max({}) == 0", vec!["0"; n as usize].join(", "))),
    ),
    ("node: 1 + 1", Kind::Nodes(|n| terms(n, "1"))),
    (
        "node: 0.5 m + 0.5 m",
        Kind::Nodes(|n| terms(n, "0.5 m").replace(" == 0", " == 0 m")),
    ),
    (
        "node: ref to an input",
        Kind::Nodes(|n| terms(n, "w").replace(" == 0", " == 0 m")),
    ),
    ("node: sin(1 rad)", Kind::Nodes(|n| terms(n, "sin(1 rad)"))),
    (
        "node: format and compare",
        Kind::Nodes(|n| {
            format!(
                "= {}",
                vec![r#"format(1, \"0\") == \"1\""#; n.min(200) as usize].join(" && ")
            )
        }),
    ),
    // What each placement of a definition reads again, per entry and placement.
    ("input", Kind::Placed(|n| inputs(n, false, integer))),
    ("input, shared", Kind::Placed(|n| inputs(n, true, integer))),
    (
        "input, id of 250 characters, shared",
        Kind::Placed(|n| inputs(n, true, long_integer)),
    ),
    (
        "input, default of 1,000 characters",
        Kind::Placed(|n| inputs(n, false, text)),
    ),
    (
        "input, default of 1,000 characters, shared",
        Kind::Placed(|n| inputs(n, true, text)),
    ),
    (
        "use not reached",
        Kind::Placed(|n| idle(n, false, &using("empty", ""))),
    ),
    (
        "use not reached, shared",
        Kind::Placed(|n| idle(n, true, &using("empty", ""))),
    ),
    (
        "group not reached, shared",
        Kind::Placed(|n| idle(n, true, &GROUP.replace("\"g\"", "\"gID\""))),
    ),
    (
        "group not reached, one definition further down, shared",
        Kind::Placed(idle_below),
    ),
    (
        "inline table with its lookup, shared",
        Kind::Placed(|n| tables(n, false)),
    ),
    (
        "data package with its lookup, shared",
        Kind::Placed(|n| tables(n, true)),
    ),
    // An inline table that checks the inputs it has columns for.
    (
        "table of 1 input column, 1 row",
        Kind::Placed(|n| checked(n, 1, 1)),
    ),
    (
        "table of 1 input column, 100 rows",
        Kind::Placed(|n| checked(n, 1, 100)),
    ),
    (
        "table of 8 input columns, 100 rows",
        Kind::Placed(|n| checked(n, 8, 100)),
    ),
    ("input, set", Kind::Placed(|n| checked(n, 0, 0))),
    (
        "input, set, and its column, 1 row",
        Kind::Placed(|n| checked(n, 0, 1)),
    ),
    (
        "input, set, and its column, 1,000 rows",
        Kind::Placed(|n| checked(n, 0, 1000)),
    ),
    (
        "input and slot value member",
        Kind::Placed(|n| slot_members(n, false, integer, "1")),
    ),
    (
        "input and slot value member, shared",
        Kind::Placed(|n| slot_members(n, true, integer, "1")),
    ),
    (
        "input and slot value member of 1,000 characters",
        Kind::Placed(|n| slot_members(n, false, short_text, &quoted(1000))),
    ),
    (
        "input and slot value member of 1,000 characters, shared",
        Kind::Placed(|n| slot_members(n, true, short_text, &quoted(1000))),
    ),
    // The walks over uses.
    ("walk: sites", Kind::Walk(sites)),
    ("walk: 8 layers", Kind::Walk(layers)),
    (
        "walk: slot nodes, no site each",
        Kind::Walk(|n| slots(n, 0)),
    ),
    (
        "walk: slot nodes, 100 sites each",
        Kind::Walk(|n| slots(n, 100)),
    ),
    // Step 4 on 64 nodes, each with one more op or input of a kind.
    (
        "step 4: group",
        Kind::Walk(|n| step4(n, false, false, idle_group)),
    ),
    (
        "step 4: group, failed charge",
        Kind::Fails(|n| step4(n, true, false, idle_group)),
    ),
    (
        "step 4: use",
        Kind::Walk(|n| step4(n, false, false, idle_use)),
    ),
    (
        "step 4: use, failed charge",
        Kind::Fails(|n| step4(n, true, false, idle_use)),
    ),
    (
        "step 4: slot default",
        Kind::Walk(|n| step4(n, false, false, short_default)),
    ),
    (
        "step 4: slot default, failed charge",
        Kind::Fails(|n| step4(n, true, false, short_default)),
    ),
    (
        "step 4: slot default, ids of 250 characters",
        Kind::Walk(|n| step4(n, false, true, long_default)),
    ),
    (
        "step 4: slot default, ids of 250 characters, failed charge",
        Kind::Fails(|n| step4(n, true, true, long_default)),
    ),
    (
        "step 4: 64 candidates over definitions",
        Kind::Walk(|n| candidates(n, false)),
    ),
    (
        "step 4: 64 candidates over definitions, one with two digests",
        Kind::Walk(|n| candidates(n, true)),
    ),
    // Real content.
    (
        "lever-handle",
        Kind::Example(include_str!("../../../../docs/examples/lever-handle.json")),
    ),
    (
        "pipe-elbow",
        Kind::Example(include_str!("../../../../docs/examples/pipe-elbow.json")),
    ),
    (
        "splitter-silencer",
        Kind::Example(include_str!(
            "../../../../docs/examples/splitter-silencer.json"
        )),
    ),
    (
        "wall-basin",
        Kind::Example(include_str!("../../../../docs/examples/wall-basin.json")),
    ),
    // The most work the kernel-steps watchdog lets ear clipping do.
    (
        "ears: 2,200 points, 1e-160 m",
        Kind::Whole(|| extrude(&tiny())),
    ),
    (
        "ears: 1,993 points, signs in doubt",
        Kind::Whole(|| extrude(&doubtful())),
    ),
];

/// How many cases there are, and each one's name and group: `op`, `node`, `placed`, `walk` or `example`.
pub fn cases() -> impl Iterator<Item = (&'static str, &'static str)> {
    CASES.iter().map(|(name, kind)| {
        let group = match kind {
            Kind::Repeat(_) | Kind::Keyed(_) | Kind::Copies(_) => "op",
            Kind::Nodes(_) => "node",
            Kind::Placed(_) => "placed",
            Kind::Walk(_) | Kind::Fails(_) => "walk",
            Kind::Example(_) | Kind::Whole(_) => "example",
        };
        (*name, group)
    })
}

fn case(index: u32, n: u32) -> Case {
    let repeat = |body: String, key: &str| {
        format!(
            r#"{{"op": "repeat", "id": "r", "index": "i", "count": {n}, "max": {n}{key}, "body": [{}]}}"#,
            body.replace("uID", "u")
        )
    };
    let ops = match &CASES[index as usize].1 {
        Kind::Repeat(body) => repeat(body(), ""),
        Kind::Keyed(body) => repeat(
            body(),
            r#", "key": "= format(i, \"0\")", "keyKind": "ordinal""#,
        ),
        Kind::Copies(op) => {
            let op = op();
            let copies: Vec<String> = (0..n).map(|i| op.replace("ID", &i.to_string())).collect();
            copies.join(", ")
        }
        Kind::Nodes(when) => GROUP.replacen('{', &format!(r#"{{"when": "{}", "#, when(n)), 1),
        Kind::Placed(case) | Kind::Walk(case) | Kind::Fails(case) => return case(n),
        Kind::Whole(ops) => ops(),
        Kind::Example(text) => {
            return Case {
                root: (*text).into(),
                bundle: leaves(),
                values: r#"{"material": {"ref": "m"}}"#.into(),
            }
        }
    };
    Case {
        root: definition("root", "", &ops),
        bundle: leaves(),
        values: "{}".into(),
    }
}

fn given(json: &str) -> BTreeMap<String, Value> {
    match parse(json).expect("JSON") {
        Value::Object(m) => m,
        _ => panic!("values are an object"),
    }
}

/// A case loaded: the document, what it pins, and its values.
pub struct Loaded {
    pub document: Document,
    pub resolver: Box<dyn Resolve>,
    pub values: BTreeMap<String, Value>,
    /// Whether a charge of step 4 fails the instance.
    fails: bool,
}

/// Loads case `index` at size `n`.
pub fn load(index: u32, n: u32) -> Loaded {
    let case = case(index, n);
    let mut meshes = Meshes::new();
    if CASES[index as usize].0.starts_with("mesh") {
        for bytes in MESHES.map(mesh_bytes) {
            let digest = digest(bytes.as_bytes());
            meshes.pin(digest.clone());
            meshes.insert(digest, &bytes).expect("within the limits");
        }
    }
    let resolver = Pinned {
        definitions: case.bundle,
        meshes,
    };
    let document = Document::load_with(&case.root, &resolver)
        .unwrap_or_else(|e| panic!("{}: {:?}", CASES[index as usize].0, e.iter().next()));
    let values = given(&case.values)
        .into_iter()
        .filter(|(id, _)| case.root.contains(&format!("\"{id}\"")))
        .collect();
    Loaded {
        document,
        resolver: Box::new(resolver),
        values,
        fails: matches!(CASES[index as usize].1, Kind::Fails(_)),
    }
}

thread_local! {
    static LOADED: RefCell<Option<Loaded>> = const { RefCell::new(None) };
    static EVALUATED: RefCell<Option<Evaluation>> = const { RefCell::new(None) };
    static BAKED: RefCell<Option<ifcx_param::definition::Bake>> = const { RefCell::new(None) };
}

/// Loads a case for the phases below. What a phase makes is kept, so its count has no drop.
#[no_mangle]
pub extern "C" fn prepare(index: u32, n: u32) {
    BAKED.take();
    EVALUATED.take();
    LOADED.replace(Some(load(index, n)));
}

/// Steps 4 to 6.
#[no_mangle]
pub extern "C" fn evaluate() {
    LOADED.with_borrow(|l| {
        let l = l.as_ref().expect("prepared");
        let made = l
            .document
            .definition()
            .evaluate_with(&l.values, &[], &*l.resolver);
        EVALUATED.replace(match made {
            Ok(_) if l.fails => panic!("evaluates, though a charge should fail"),
            Ok(made) => Some(made),
            Err(Failure::Charge { key: None, .. }) if l.fails => None,
            Err(f) => panic!("{f:?}"),
        });
    });
}

/// Step 7, digests of the baked nodes included. Nothing where a charge failed the instance.
#[no_mangle]
pub extern "C" fn bake() {
    EVALUATED.with_borrow(|e| {
        let made = e.as_ref().map(|e| e.bake(&mut Stub));
        BAKED.replace(made.map(|m| m.unwrap_or_else(|f| panic!("{f}"))));
    });
}

/// The points of every mesh the last [`bake`] made.
#[no_mangle]
pub extern "C" fn points() -> u32 {
    fn of(bake: &ifcx_param::definition::Bake) -> u32 {
        let own = bake.children().values();
        let own = own.map(|c| c.mesh.points.len() as u32);
        own.sum::<u32>() + bake.shared_children().values().map(of).sum::<u32>()
    }
    BAKED.with_borrow(|b| b.as_ref().map_or(0, of))
}
