// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Mesh vectors (`spec/ops.md`, Vectors) and frame vectors (`spec/transforms-identity.md`,
//! Frames). A case's op or frames become a canonical definition, which loads, evaluates and, for
//! a mesh, bakes as any other document does; the
//! result is compared bit for bit. The helpers the pipeline itself calls (the rounding, the
//! segment count, the frame composition) also run on the case's own numbers, since a document
//! reads `-0` as `0`.
//!
//! An error case names a reason of the reference tool, where the crate gives a registry code and
//! a field path: [`expected`] maps one to the other. Reasons that share a code and path are told apart:
//! a `polygon`'s by the one its outline test gives, a `wall`'s by its value and a frame's by the
//! tests evaluation makes.

use super::*;
use crate::definition::{
    normal_length, orthogonal, round, triple, BakeError, Definition, Evaluation, Failure,
    LoadError, Placement,
};
use crate::kernel::polygon::{self, Invalid};
use crate::kernel::{segments, Steps, STEPS};

const NUMBERS: Shape = Shape::List(&Shape::Str);
const FRAME: Shape = Shape::Object(
    &[
        ("origin", NUMBERS),
        ("axis", NUMBERS),
        ("refDirection", NUMBERS),
    ],
    &[],
);
/// A frame, or the plane of a `mirror`: `{"mirror": {"x": c}}`.
const FRAMES: Shape = Shape::List(&Shape::Object(
    &[
        ("origin", NUMBERS),
        ("axis", NUMBERS),
        ("refDirection", NUMBERS),
        (
            "mirror",
            Shape::Object(
                &[("x", Shape::Str), ("y", Shape::Str), ("z", Shape::Str)],
                &[],
            ),
        ),
    ],
    &[],
));
const PROFILE: Shape = Shape::Object(
    &[
        ("op", Shape::Str),
        ("x", Shape::Str),
        ("y", Shape::Str),
        ("radius", Shape::Str),
        ("wall", Shape::Str),
        ("at", FRAME),
        ("origin", NUMBERS),
        ("points", Shape::List(&NUMBERS)),
    ],
    &["op"],
);
const OP: Shape = Shape::Object(
    &[
        ("op", Shape::Str),
        ("x", NUMBERS),
        ("y", NUMBERS),
        ("z", NUMBERS),
        ("depth", Shape::Str),
        ("angle", Shape::Str),
        ("profile", PROFILE),
    ],
    &["op"],
);
const AXES: Shape = Shape::Object(
    &[("x", NUMBERS), ("y", NUMBERS), ("z", NUMBERS)],
    &["x", "y", "z"],
);

/// The field path of the one op, or the outermost, of a case's document.
const OP_PATH: &str = "#/representations/0/ops/0";
const BAD_ANGLE: &str = "revolve angle outside (0, 360 deg]";
const ZEROS: &str = "sha256-0000000000000000000000000000000000000000000000000000000000000000";

/// A list's check of one case, whose shape is checked before.
type Check = fn(&Value) -> Result<(), String>;

pub(super) fn meshes(_: &Ctx, list: &str, case: &Value) -> Outcome {
    let (shape, check_one): (Shape, Check) = match list {
        "round6" => (
            Shape::Object(
                &[("v", Shape::Str), ("rounded", Shape::Str)],
                &["v", "rounded"],
            ),
            rounding,
        ),
        "segments" => (
            Shape::Object(
                &[("angle", Shape::Str), ("segments", Shape::Any)],
                &["angle", "segments"],
            ),
            segment_count,
        ),
        "segmentErrors" => (
            Shape::Object(
                &[("angle", Shape::Str), ("error", Shape::Str)],
                &["angle", "error"],
            ),
            segment_error,
        ),
        "cases" => (
            Shape::Object(
                &[
                    ("name", Shape::Str),
                    ("op", OP),
                    ("envelope", Shape::Str),
                    ("frames", FRAMES),
                    ("points", Shape::List(&NUMBERS)),
                    ("faceVertexIndices", Shape::List(&Shape::Any)),
                ],
                &["name", "op", "frames", "points", "faceVertexIndices"],
            ),
            mesh,
        ),
        _ => (
            Shape::Object(
                &[("name", Shape::Str), ("op", OP), ("error", Shape::Str)],
                &["name", "op", "error"],
            ),
            mesh_error,
        ),
    };
    outcome(check(case, shape, "case").and_then(|()| check_one(case)))
}

pub(super) fn transforms(_: &Ctx, list: &str, case: &Value) -> Outcome {
    let (shape, check_one): (Shape, Check) = match list {
        "cases" => (
            Shape::Object(
                &[
                    ("name", Shape::Str),
                    ("frames", FRAMES),
                    ("point", NUMBERS),
                    ("axes", Shape::List(&AXES)),
                    ("result", NUMBERS),
                ],
                &["name", "frames", "point", "axes", "result"],
            ),
            transform,
        ),
        "placements" => (
            Shape::Object(
                &[
                    ("name", Shape::Str),
                    ("frames", FRAMES),
                    ("transform", Shape::List(&NUMBERS)),
                ],
                &["name", "frames", "transform"],
            ),
            placement,
        ),
        _ => (
            Shape::Object(
                &[
                    ("name", Shape::Str),
                    ("frame", FRAME),
                    ("error", Shape::Str),
                ],
                &["name", "frame", "error"],
            ),
            frame_error,
        ),
    };
    outcome(check(case, shape, "case").and_then(|()| check_one(case)))
}

fn outcome(result: Result<(), String>) -> Outcome {
    result.map_or_else(Outcome::Fail, |()| Outcome::Pass)
}

// The lists of `meshes.json`.

fn rounding(case: &Value) -> Result<(), String> {
    let got = round(number(case, "v")?).ok_or("not finite")?;
    same(
        &Value::Number(got),
        &Value::Number(number(case, "rounded")?),
        "rounded",
    )
}

fn segment_count(case: &Value) -> Result<(), String> {
    let got = segments(number(case, "angle")?).ok_or(BAD_ANGLE)?;
    same(
        &Value::Number(f64::from(got)),
        member(case, "segments")?,
        "segments",
    )
}

/// The angle has no segment count, and a `revolve` by it fails as the reason says.
fn segment_error(case: &Value) -> Result<(), String> {
    if let Some(m) = segments(number(case, "angle")?) {
        return Err(format!("{m} segments, expected an error"));
    }
    let text = |s: &str| Value::String(s.into());
    let square = object([
        ("op", text("rectangle")),
        ("x", text("1")),
        ("y", text("1")),
    ]);
    let revolve = object([
        ("op", text("revolve")),
        ("angle", member(case, "angle")?.clone()),
        ("profile", square),
    ]);
    raises(&revolve, reason(case))
}

fn mesh(case: &Value) -> Result<(), String> {
    let (op, frames) = (solid(member(case, "op")?)?, frames(case)?);
    let child = match get(case, "envelope") {
        None => counted(op, &frames)?,
        Some(kind) => envelope(kind, op, &frames)?,
    };
    same(
        member(&child, "points")?,
        &numbers(member(case, "points")?)?,
        "points",
    )?;
    same(
        member(&child, "faceVertexIndices")?,
        member(case, "faceVertexIndices")?,
        "faceVertexIndices",
    )
}

fn mesh_error(case: &Value) -> Result<(), String> {
    raises(member(case, "op")?, reason(case))
}

/// `op` fails with the code and path that [`expected`] gives for `reason`.
fn raises(op: &Value, reason: &str) -> Result<(), String> {
    let want = expected(op, reason)?;
    // Only a reason of the polygon's own: another condition of the op may come first (O7).
    let own = want.path == format!("{OP_PATH}/profile/points");
    let points = get(op, "profile").and_then(|p| get(p, "points"));
    if let Some(points) = points.filter(|_| own) {
        let points = items(Some(points))
            .iter()
            .map(|p| match floats(p)?[..] {
                [u, v] => Ok([u, v]),
                _ => Err("a point that is not a pair".to_string()),
            })
            .collect::<Result<_, _>>()?;
        match polygon::outline(points, &mut Steps::new(STEPS)) {
            Err(Invalid::Polygon(got) | Invalid::NonFinite(got)) if got != reason => {
                return Err(format!(
                    "the outline test says {got:?}, expected {reason:?}"
                ));
            }
            _ => {}
        }
    }
    match bake(solid(op)?, &[]) {
        Ok(_) => Err(format!("bakes, expected {want:?}")),
        Err(got) if got == want => Ok(()),
        Err(got) => Err(format!("got {got:?}, expected {want:?}")),
    }
}

/// The evaluation error of `op` that the reference tool's `reason` stands for: its code and
/// path (`spec/ops.md`, Ops and Decisions, O7).
fn expected(op: &Value, reason: &str) -> Result<Raised, String> {
    let kind = string(get(op, "op")).unwrap_or_default();
    let profile = get(op, "profile")
        .and_then(|p| string(get(p, "op")))
        .unwrap_or_default();
    let (code, at) = match reason {
        "interval bounds not increasing" => {
            let mut bad = None;
            for k in ["x", "y", "z"] {
                let [lo, hi] = floats(member(op, k)?)?[..] else {
                    return Err(format!("{k} is not a pair"));
                };
                if lo >= hi {
                    bad = bad.or(Some(k));
                }
            }
            let bad = bad.ok_or("every interval increases")?;
            ("interval", format!("/{bad}"))
        }
        "depth not positive" => ("nonPositiveSize", "/depth".into()),
        BAD_ANGLE => ("revolveAngle", "/angle".into()),
        "profile reaches x < 0" | "profile on the axis" => ("revolveProfile", "/profile".into()),
        "wall not positive" | "wall not below half the smaller side" | "wall not below radius" => {
            // One code and path for the three, so the case's own wall tells them apart.
            let said = match number(member(op, "profile")?, "wall")? > 0.0 {
                false => "wall not positive",
                _ if profile == "circleHollow" => "wall not below radius",
                _ => "wall not below half the smaller side",
            };
            if said != reason {
                return Err(format!("{said}, expected {reason:?}"));
            }
            ("hollowWall", "/profile/wall".into())
        }
        "x not positive" | "y not positive" | "radius not positive" => {
            let (k, _) = reason.split_once(' ').unwrap_or_default();
            ("nonPositiveSize", format!("/profile/{k}"))
        }
        "signed area not finite" | "outline extent overflows" => {
            ("nonFinite", "/profile/points".into())
        }
        "profile axis out of the plane" => ("profileFrame", "/profile/at/axis".into()),
        "profile origin out of the plane" => ("profileFrame", "/profile/at/origin".into()),
        "profile refDirection out of the plane" => {
            ("profileFrame", "/profile/at/refDirection".into())
        }
        // The outline its profile's own frame placed.
        "placed point not finite" | "placed cap extent overflows" => {
            ("nonFinite", "/profile".into())
        }
        "placed cap has no ear" => ("capTriangulation", "/profile".into()),
        // A placed point, before or after the scaling for rounding: the op's own (E1).
        "mesh point not finite" => ("nonFinite", String::new()),
        "point not finite" | "cap extent not finite" => {
            let at = match (kind, profile) {
                ("block", _) => "",
                (_, "polygon") => "/profile/points",
                _ => "/profile",
            };
            ("nonFinite", at.into())
        }
        "no ear" if kind == "block" => ("capTriangulation", String::new()),
        "no ear" if profile != "polygon" => ("capTriangulation", "/profile".into()),
        "fewer than 3 points"
        | "two points equal"
        | "zero area"
        | "outline intersects itself"
        | "no ear" => ("polygon", "/profile/points".into()),
        _ => return Err(format!("no registry code for the reason {reason:?}")),
    };
    Ok(Raised::evaluation(code, format!("{OP_PATH}{at}")))
}

// The lists of `transforms.json`.

/// Each frame's axes, and the point taken through every frame; then the frames as evaluation
/// keeps them in a record.
fn transform(case: &Value) -> Result<(), String> {
    let frames = frames(case)?;
    let placements: Vec<Placement> = frames.iter().map(Placement::of).collect();
    let vector = |v: [f64; 3]| Value::Array(v.map(Value::Number).to_vec());
    let axes = placements
        .iter()
        .map(|p| {
            let [x, y, z] = p.axes.map(vector);
            object([("x", x), ("y", y), ("z", z)])
        })
        .collect();
    same(
        &Value::Array(axes),
        &numbers(member(case, "axes")?)?,
        "axes",
    )?;
    let point = triple(Some(&numbers(member(case, "point")?)?)).ok_or("point is not a triple")?;
    let result = placements.iter().fold(point, |p, f| f.apply(p));
    same(
        &vector(result),
        &numbers(member(case, "result")?)?,
        "result",
    )?;
    let eval = evaluate(cube(), &frames).map_err(|e| e.to_string())?;
    let records = eval.records();
    let record = get(&records, "representations")
        .and_then(|r| items(get(r, "Body")).first())
        .ok_or("no record")?;
    let (got, want) = (
        canon(member(record, "frames")?),
        canon(&Value::Array(frames)),
    );
    match got == want {
        true => Ok(()),
        false => Err(format!("the record's frames: got {got}, expected {want}")),
    }
}

/// The stored placement of a shared `use` in the case's frames.
fn placement(case: &Value) -> Result<(), String> {
    let frames = frames(case)?;
    let want = numbers(member(case, "transform")?)?;
    let shared = object([
        ("op", Value::String("use".into())),
        ("id", Value::String("u".into())),
        ("shared", Value::Bool(true)),
        (
            "ref",
            object([
                (
                    "definition",
                    Value::String("example.org/test/leaf@1.0.0".into()),
                ),
                ("digest", Value::String(ZEROS.into())),
            ]),
        ),
    ]);
    let eval = evaluate(shared, &frames).map_err(|e| e.to_string())?;
    let placements: Vec<Placement> = frames.iter().map(Placement::of).collect();
    // Local x is negated where the frames mirror, so the placement is a rigid one.
    let mut composed = Placement::composed(&placements);
    let planes = frames.iter().filter(|f| get(f, "mirror").is_some());
    if planes.count() % 2 == 1 {
        composed.axes[0] = composed.axes[0].map(|v| -v);
    }
    // The document's frames hold `0` for a `-0`, so the case's own are composed as well.
    for (what, got) in [
        ("shared_transform", eval.shared_transform("u")),
        ("the frames composed", composed.transform()),
    ] {
        let got = got.ok_or_else(|| format!("{what}: no finite transform"))?;
        same(member(&got, "transform")?, &want, what)?;
    }
    Ok(())
}

fn frame_error(case: &Value) -> Result<(), String> {
    let reason = reason(case);
    let frame = numbers(member(case, "frame")?)?;
    let at = |m: &str| format!("{OP_PATH}/at/{m}");
    let want = match (
        triple(get(&frame, "axis")),
        triple(get(&frame, "refDirection")),
    ) {
        (Some(a), Some(r)) => {
            let (said, m) = match (normal_length(&a), normal_length(&r)) {
                (false, _) => ("length not normal", "axis"),
                (_, false) => ("length not normal", "refDirection"),
                _ if !orthogonal(&a, &r) => ("not orthogonal", "refDirection"),
                _ => return Err("a valid frame".into()),
            };
            if said != reason {
                return Err(format!("the frame tests say {said:?}, expected {reason:?}"));
            }
            Raised::evaluation("frameAxis", at(m))
        }
        (a, r) if a.is_some() != r.is_some() => {
            if reason != "axis without refDirection, or the reverse" {
                return Err(format!("one direction alone, expected {reason:?}"));
            }
            let missing = if a.is_some() { "refDirection" } else { "axis" };
            Raised::load("load", at(missing))
        }
        _ => return Err("a frame without directions".into()),
    };
    match evaluate(cube(), &[frame]) {
        Ok(_) => Err(format!("evaluates, expected {want:?}")),
        Err(got) if got == want => Ok(()),
        Err(got) => Err(format!("got {got:?}, expected {want:?}")),
    }
}

// The document of a case.

/// The error that stops a case's document: its kind, code and field path.
#[derive(Debug, PartialEq)]
struct Raised {
    kind: &'static str,
    code: String,
    path: String,
}

impl Raised {
    fn evaluation(code: &str, path: String) -> Self {
        Self {
            kind: "evaluation",
            code: code.into(),
            path,
        }
    }

    fn load(code: &str, path: String) -> Self {
        Self {
            kind: "load",
            code: code.into(),
            path,
        }
    }

    /// An outcome no vector expects, as `what` describes it.
    fn other(what: impl fmt::Debug) -> Self {
        Self {
            kind: "other",
            code: format!("{what:?}"),
            path: String::new(),
        }
    }
}

impl fmt::Display for Raised {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} error {} at {}", self.kind, self.code, self.path)
    }
}

/// The baked `Body` mesh of `op` in `frames`.
fn bake(op: Value, frames: &[Value]) -> Result<Value, Raised> {
    child(&evaluate(op, frames)?, "Body")
}

/// [`bake`], whose mesh has the points that the count without meshes gives (`limitOutput`).
fn counted(op: Value, frames: &[Value]) -> Result<Value, String> {
    let eval = evaluate(op, frames).map_err(|e| e.to_string())?;
    let mesh = child(&eval, "Body").map_err(|e| e.to_string())?;
    let (count, points) = (eval.vertices(0), items(get(&mesh, "points")).len());
    if count != Some(points) {
        return Err(format!("{count:?} points counted, {points} baked"));
    }
    Ok(mesh)
}

/// The baked mesh of the child `name`.
fn child(eval: &Evaluation, name: &str) -> Result<Value, Raised> {
    let bake = eval.bake(&mut NoBooleans).map_err(|e| match e {
        BakeError::Evaluation { code, path } => Raised::evaluation(code, path),
        e => Raised::other(e),
    })?;
    bake.children()
        .get(name)
        .and_then(|c| c.to_attributes().remove("usd::usdgeom::mesh"))
        .ok_or_else(|| Raised::other(format!("no {name} mesh")))
}

/// The baked mesh of `op` as an envelope of `kind`, which has no frame but its own `at`. The
/// `Body` beside it, a cube, must be the cube's mesh: an envelope is subtracted from nothing.
fn envelope(kind: &Value, op: Value, frames: &[Value]) -> Result<Value, String> {
    let Value::Object(mut op) = op else {
        return Err("op is not an object".into());
    };
    op.insert("kind".into(), kind.clone());
    match frames {
        [] => {}
        [frame] => {
            op.insert("at".into(), at(frame));
        }
        _ => return Err("an envelope in more than one frame".into()),
    }
    let interface = object([("envelopes", object([("e", Value::Object(op))]))]);
    let run = || {
        let text = document("case", vec![cube()], Some(interface))?;
        let def = Definition::load(&text).map_err(Raised::other)?;
        let eval = def
            .evaluate(&BTreeMap::new(), &["Clearance".into()])
            .map_err(Raised::other)?;
        Ok((child(&eval, "Clearance.e")?, child(&eval, "Body")?))
    };
    let (mesh, body) = run().map_err(|e: Raised| e.to_string())?;
    let alone = bake(cube(), &[]).map_err(|e| e.to_string())?;
    same(&body, &alone, "the Body beside it")?;
    Ok(mesh)
}

/// `op`, the only op of a definition, evaluated with `frames` around it, innermost first: the
/// first its own `at`, each other the `at` of a `group` around the ones before. A plane is that of a
/// `mirror` beside the op or `group` before, which it draws.
fn evaluate(op: Value, frames: &[Value]) -> Result<Evaluation, Raised> {
    let text = |s: &str| Value::String(s.into());
    let placed = |op: Value, frame: Option<&Value>| match (op, frame) {
        (Value::Object(mut op), Some(frame)) => {
            op.insert("at".into(), at(frame));
            Value::Object(op)
        }
        (op, _) => op,
    };
    let plane = |frame: &Value| get(frame, "mirror").cloned();
    let first = frames.first().filter(|f| plane(f).is_none());
    let mut ops = vec![placed(op, first)];
    for (i, frame) in frames.iter().enumerate().skip(usize::from(first.is_some())) {
        let Some(at) = plane(frame) else {
            let group = object([("op", text("group")), ("ops", Value::Array(ops))]);
            ops = vec![placed(group, Some(frame))];
            continue;
        };
        let Some(Value::Object(drawn)) = ops.last_mut() else {
            return Err(Raised::other("an op is an object"));
        };
        let id = drawn.entry("id".into()).or_insert(text(&format!("o{i}")));
        let members = entries(Some(&at)).into_iter();
        let at = members.map(|(k, v)| (k.clone(), literal(v, Some("m"))));
        let mirror = object([
            ("op", text("mirror")),
            ("of", Value::Array(vec![id.clone()])),
            ("plane", Value::Object(at.collect())),
        ]);
        ops.push(mirror);
    }
    let leaf = document("leaf", vec![cube()], None)?;
    let resolve = |_: &str, _: &str| Some(leaf.clone());
    let def = Definition::load_with(&document("case", ops, None)?, &resolve).map_err(|errors| {
        match &errors[..] {
            [LoadError::Invalid { code, path, .. }] => Raised::load(code, format!("#{path}")),
            _ => Raised::other(errors),
        }
    })?;
    def.evaluate(&BTreeMap::new(), &[]).map_err(|e| match e {
        Failure::Evaluation { code, path, .. } => Raised::evaluation(code, path),
        e => Raised::other(e),
    })
}

/// The canonical definition `example.org/test/<name>@1.0.0` with `ops` as its `Body`, and an
/// `interface`. It is of 1.0, and of 1.1 where a `mirror` is among the ops, at any depth.
fn document(name: &str, ops: Vec<Value>, interface: Option<Value>) -> Result<String, Raised> {
    let text = |s: &str| Value::String(s.into());
    let release = match ops.iter().any(mirrors) {
        true => "1.1",
        false => "1.0",
    };
    let body = object([("identifier", text("Body")), ("ops", Value::Array(ops))]);
    let mut doc = object([
        ("form", text("canonical")),
        ("kind", text("definition")),
        ("id", text(&format!("example.org/test/{name}"))),
        ("version", text("1.0.0")),
        ("language", text(&format!("ifcx-param/{release}"))),
        ("representations", Value::Array(vec![body])),
    ]);
    if let (Value::Object(m), Some(interface)) = (&mut doc, interface) {
        m.insert("interface".into(), interface);
    }
    canonical_string(&doc).map_err(Raised::other)
}

/// Whether an op is a `mirror`, or holds one.
fn mirrors(op: &Value) -> bool {
    let Value::Object(op) = op else { return false };
    let held = ["ops", "body"].iter().filter_map(|k| op.get(*k));
    matches!(op.get("op"), Some(Value::String(s)) if s == "mirror")
        || held.into_iter().any(|v| match v {
            Value::Array(ops) => ops.iter().any(mirrors),
            one => mirrors(one),
        })
}

/// A case's op as a canonical op: its numbers as literals, in metres or, an `angle`, radians.
fn solid(op: &Value) -> Result<Value, String> {
    let mut out = BTreeMap::new();
    for (k, v) in entries(Some(op)) {
        let v = match k.as_str() {
            "op" => v.clone(),
            "profile" => solid(v)?,
            "angle" => literal(&numbers(v)?, Some("rad")),
            "at" => at(&numbers(v)?),
            _ => literal(&numbers(v)?, Some("m")),
        };
        out.insert(k.clone(), v);
    }
    Ok(Value::Object(out))
}

/// A frame's numbers as an `at`, its members literals: the origin in metres.
fn at(frame: &Value) -> Value {
    let unit = |k: &str| (k == "origin").then_some("m");
    let members = entries(Some(frame)).into_iter();
    Value::Object(
        members
            .map(|(k, v)| (k.clone(), literal(v, unit(k))))
            .collect(),
    )
}

/// A block of 1 m.
fn cube() -> Value {
    let side = || {
        let unit = Value::Array(vec![Value::Number(0.0), Value::Number(1.0)]);
        literal(&unit, Some("m"))
    };
    object([
        ("op", Value::String("block".into())),
        ("x", side()),
        ("y", side()),
        ("z", side()),
    ])
}

/// Numbers, in lists at any depth, as the literal node of their value in `unit`, `m` or `rad`,
/// or dimensionless.
fn literal(v: &Value, unit: Option<&str>) -> Value {
    let (op, args) = match v {
        Value::Array(a) => ("list", a.iter().map(|v| literal(v, unit)).collect()),
        v => {
            let dimension = unit.map(|u| (u.to_string(), Value::Number(1.0)));
            let dimension = Value::Object(dimension.into_iter().collect());
            ("lit", vec![v.clone(), dimension])
        }
    };
    object([
        ("op", Value::String(op.into())),
        ("args", Value::Array(args)),
    ])
}

// Values.

fn object<const N: usize>(members: [(&str, Value); N]) -> Value {
    Value::Object(members.map(|(k, v)| (k.to_string(), v)).into())
}

fn reason(case: &Value) -> &str {
    string(get(case, "error")).unwrap_or_default()
}

/// The case's `frames`, innermost first, their numbers read.
fn frames(case: &Value) -> Result<Vec<Value>, String> {
    items(get(case, "frames")).iter().map(numbers).collect()
}

fn number(case: &Value, key: &str) -> Result<f64, String> {
    match numbers(member(case, key)?)? {
        Value::Number(v) => Ok(v),
        _ => Err(format!("{key} is not a number")),
    }
}

fn floats(v: &Value) -> Result<Vec<f64>, String> {
    items(Some(&numbers(v)?))
        .iter()
        .map(|v| match v {
            Value::Number(v) => Ok(*v),
            _ => Err("not a list of numbers".to_string()),
        })
        .collect()
}

/// `v` with each string, at any depth, read as the number it holds in shortest round-trip form,
/// `-0` included.
fn numbers(v: &Value) -> Result<Value, String> {
    Ok(match v {
        Value::String(s) => {
            let x: f64 = s.parse().map_err(|_| format!("{s:?} is not a number"))?;
            let shortest = if s == "-0" { "0" } else { s };
            if !x.is_finite() || canon(&Value::Number(x)) != shortest {
                return Err(format!("{s:?} is not a number in shortest form"));
            }
            Value::Number(x)
        }
        Value::Array(a) => Value::Array(a.iter().map(numbers).collect::<Result<_, _>>()?),
        Value::Object(m) => Value::Object(
            m.iter()
                .map(|(k, v)| Ok((k.clone(), numbers(v)?)))
                .collect::<Result<_, String>>()?,
        ),
        v => v.clone(),
    })
}

/// `got` and `want` hold the same numbers bit for bit, `-0` apart from `0`.
fn same(got: &Value, want: &Value, what: &str) -> Result<(), String> {
    differ(got, want, "").map_or(Ok(()), |at| Err(format!("{what}: {at}")))
}
