// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Cut contract vectors (`spec/cuts.md`). A `compare` case's two lists must have the differences it states, a
//! `recut` case the recut or the refusal, a `plainSource` case its preimage and digest. A `protocol` case is a host with
//! its openings and a list of steps of the parties that write them: after each the host must be pending and current as
//! `expect` says, and at the end have the stamp of `record`. A `cut` case is a host and its voids as meshes: the cut must
//! leave the volumes and first moments worked out by hand, each part closed and without a face inside it, or fail with the error, in so many kernel calls. A `pairs` case is the arithmetic
//! of `limitCutPairs`, a `work` case that
//! of `limitCutWork` for one call, and a `near` case says which voids are near each other in it. A `host` case
//! gives the units of a whole host, its parts and voids as meshes.
//! A `settle` case has hosts with their openings and how each evaluates by itself: `outcome` says which has a
//! result, by what it is cut, and which opening a pending host waits for. The hosts of `uncut` are not cut.

use super::hashes::{parse_base, parse_cuts};
use super::*;
use crate::cut::{
    cut_parts, differences, first_unfinished, is_current, pairs_fit, plain_source_preimage, recut,
    voids_near, work_of_call, work_of_host, work_of_void, CutError, CutFrom, HostVoid, Recut,
};
use crate::definition::{baked, utf16_cmp, Cut};
use crate::hash::value_digest;
use crate::kernel::{Kernel, KernelFailure, Mesh};

const CASE: Shape = Shape::Object(
    &[
        ("name", Shape::Str),
        ("stored", Shape::Any),
        ("composed", Shape::Any),
        ("differs", Shape::Any),
        ("baseKnown", Shape::Bool),
        ("result", Shape::Any),
        ("base", Shape::Any),
        ("cuts", Shape::Any),
        ("preimage", Shape::Any),
        ("digest", Shape::Str),
        ("openings", Shape::Any),
        ("steps", Shape::List(&Shape::Any)),
        ("expect", Shape::List(&Shape::Any)),
        ("record", Shape::Any),
        ("hosts", Shape::Any),
        ("own", Shape::Any),
        ("uncut", Shape::Any),
        ("outcome", Shape::Any),
        ("parts", Shape::Any),
        ("voids", Shape::List(&Shape::Any)),
        ("calls", Shape::Any),
        ("same", Shape::List(&Shape::Str)),
        ("worked", Shape::Any),
        ("volumes", Shape::Any),
        ("moments", Shape::Any),
        ("error", Shape::Str),
        ("child", Shape::Str),
        ("void", Shape::Str),
        ("part", Shape::Str),
        ("triangles", Shape::Any),
        ("fits", Shape::Bool),
        ("host", Shape::Any),
        ("near", Shape::List(&Shape::Any)),
        ("units", Shape::Any),
    ],
    &["name"],
);

pub(super) fn run(list: &str, case: &Value) -> Outcome {
    let checked = check(case, CASE, "case").and_then(|()| match list {
        "compare" => compare(case),
        "recut" => recuts(case),
        "plainSource" => plain(case),
        "cut" => cut(case),
        "pairs" => pairs(case),
        "work" => work(case),
        "near" => near_voids(case),
        "host" => host(case),
        "settle" => settle(case),
        _ => protocol(case),
    });
    checked.map_or_else(Outcome::Fail, |()| Outcome::Pass)
}

fn object<const N: usize>(members: [(&str, Value); N]) -> Value {
    Value::Object(members.map(|(k, v)| (k.to_string(), v)).into())
}

fn string_value(s: &str) -> Value {
    Value::String(s.to_string())
}

/// That `got` is the member `key` of `of`.
fn same(of: &Value, key: &str, got: &Value) -> Result<(), String> {
    match differ(got, member(of, key)?, &format!("/{key}")) {
        Some(why) => Err(why),
        None => Ok(()),
    }
}

/// The member `key`, a list of cuts.
fn cuts(of: &Value, key: &str) -> Result<Vec<Cut>, String> {
    parse_cuts(Some(member(of, key)?))
}

fn known(case: &Value) -> Result<bool, String> {
    match member(case, "baseKnown")? {
        Value::Bool(b) => Ok(*b),
        _ => Err("baseKnown is not a boolean".into()),
    }
}

fn compare(case: &Value) -> Result<(), String> {
    let found = differences(&cuts(case, "stored")?, &cuts(case, "composed")?);
    let found = found.iter().map(|d| {
        object([
            ("child", string_value(&d.child)),
            ("void", string_value(&d.void)),
            ("change", string_value(d.change.as_str())),
        ])
    });
    same(case, "differs", &Value::Array(found.collect()))
}

/// A refused recut as the vectors write one.
fn refusal(e: &crate::cut::RecutError) -> Value {
    object([
        ("error", string_value(e.code)),
        ("child", string_value(&e.child)),
        ("void", string_value(&e.void)),
    ])
}

fn recuts(case: &Value) -> Result<(), String> {
    // Preserve the order returned by the recut. The stamp serializer would sort it again.
    let entries = |cuts: &[Cut]| {
        let entry = |c: &Cut| {
            let rows = c
                .transform
                .map(|row| Value::Array(row.map(Value::Number).into()));
            object([
                ("child", string_value(&c.child)),
                ("void", string_value(&c.void)),
                ("digest", string_value(&c.digest)),
                ("transform", Value::Array(rows.into())),
            ])
        };
        Value::Array(cuts.iter().map(entry).collect())
    };
    let got = match recut(
        known(case)?,
        &cuts(case, "stored")?,
        &cuts(case, "composed")?,
    ) {
        Ok(Recut { from, voids, cuts }) => {
            let from = match from {
                CutFrom::BodyBase => "BodyBase",
                CutFrom::Body => "Body",
            };
            object([
                ("from", string_value(from)),
                ("voids", entries(&voids)),
                ("cuts", entries(&cuts)),
            ])
        }
        Err(e) => refusal(&e),
    };
    same(case, "result", &got)
}

fn plain(case: &Value) -> Result<(), String> {
    let base = get(case, "base").map(parse_base).transpose()?;
    let preimage = plain_source_preimage(base.as_ref(), &cuts(case, "cuts")?);
    let preimage = preimage.ok_or("no preimage")?;
    same(case, "preimage", &preimage)?;
    let digest = value_digest(&preimage).map_err(|e| e.to_string())?;
    same(case, "digest", &string_value(&digest))
}

fn protocol(case: &Value) -> Result<(), String> {
    let known = known(case)?;
    // What the host evaluates to now, its openings, each with whether it is stale, and its stamp.
    let mut now = parse_base(member(case, "base")?)?;
    let openings = cuts(case, "openings")?;
    let mut stamp = (now.clone(), crate::cut::sorted(&openings));
    let mut openings: Vec<(Cut, bool)> = openings.into_iter().map(|c| (c, false)).collect();
    let mut job: Option<(BTreeMap<String, String>, Recut)> = None;
    let composed = |openings: &[(Cut, bool)]| -> Vec<Cut> {
        openings.iter().map(|(cut, _)| cut.clone()).collect()
    };
    let steps = items(Some(member(case, "steps")?));
    let expected = items(Some(member(case, "expect")?));
    if steps.len() != expected.len() {
        return Err("expect has not one entry for each step".into());
    }
    for (i, (step, expect)) in steps.iter().zip(expected).enumerate() {
        let mut refused = None;
        match text(step, "do")? {
            "host" => {
                now = parse_base(member(step, "base")?)?;
                let stale = items(get(step, "stale"));
                for (cut, old) in &mut openings {
                    *old = stale
                        .iter()
                        .any(|s| string(Some(s)) == Some(cut.child.as_str()));
                }
            }
            "opening" => {
                let child = text(step, "child")?;
                openings.retain(|(cut, _)| cut.child != child);
                if get(step, "digest").is_some() {
                    let list = Value::Array(vec![step.clone()]);
                    openings.extend(parse_cuts(Some(&list))?.into_iter().map(|c| (c, false)));
                }
            }
            "read" => match recut(known, &stamp.1, &composed(&openings)) {
                Ok(plan) => job = Some((now.clone(), plan)),
                Err(e) => refused = Some(refusal(&e)),
            },
            "write" => {
                if let Some((base, plan)) = job.take() {
                    stamp = (base, plan.cuts);
                }
            }
            "stop" => job = None,
            other => return Err(format!("no step {other}")),
        }
        let there = composed(&openings);
        let stale = openings.iter().any(|(_, stale)| *stale);
        let pending = !differences(&stamp.1, &there).is_empty();
        let current = is_current(stamp.0 != now, &stamp.1, &there, stale);
        let mut got = BTreeMap::from([
            ("pending".to_string(), Value::Bool(pending)),
            ("current".to_string(), Value::Bool(current)),
        ]);
        got.extend(refused.map(|r| ("refused".to_string(), r)));
        if let Some(why) = differ(&Value::Object(got), expect, &format!("/expect/{i}")) {
            return Err(why);
        }
    }
    let record = member(case, "record")?;
    same(record, "base", &crate::cut::base_value(&stamp.0))?;
    let list = crate::definition::cuts_value(&stamp.1).map_err(|e| e.to_string())?;
    same(record, "cuts", &list)
}

/// The numbers of a list.
fn numbers(v: Option<&Value>) -> Result<Vec<f64>, String> {
    let number = |v: &Value| match v {
        Value::Number(x) => Ok(*x),
        _ => Err("not a number".to_string()),
    };
    items(v).iter().map(number).collect()
}

fn mesh(v: &Value) -> Result<Mesh, String> {
    let three = |v: &Value| -> Result<[f64; 3], String> {
        let list = numbers(Some(v))?;
        list.try_into().map_err(|_| "not three numbers".to_string())
    };
    let triangle = |v: &Value| three(v).map(|t| t.map(|i| i as u32));
    Ok(Mesh {
        points: (items(get(v, "points")).iter())
            .map(three)
            .collect::<Result<_, _>>()?,
        triangles: (items(get(v, "triangles")).iter())
            .map(triangle)
            .collect::<Result<_, _>>()?,
    })
}

/// The parts of a host by name.
fn parts_of(case: &Value) -> Result<BTreeMap<String, Mesh>, String> {
    let Value::Object(parts) = member(case, "parts")? else {
        return Err("parts is no object".into());
    };
    let parts = parts.iter().map(|(name, v)| Ok((name.clone(), mesh(v)?)));
    parts.collect()
}

fn cut(case: &Value) -> Result<(), String> {
    let parts = parts_of(case)?;
    let given: BTreeMap<String, &Mesh> = parts.iter().map(|(k, m)| (k.clone(), m)).collect();
    let voids = items(get(case, "voids"));
    let meshes = voids.iter().map(|v| mesh(member(v, "mesh")?));
    let meshes = meshes.collect::<Result<Vec<Mesh>, String>>()?;
    let mut stamps = Vec::new();
    for (v, mesh) in voids.iter().zip(&meshes) {
        let Value::Object(mut entry) = v.clone() else {
            return Err("a void is no object".into());
        };
        entry.remove("mesh");
        let stamp = parse_cuts(Some(&Value::Array(vec![Value::Object(entry)])))?;
        let child = baked(mesh.clone(), true, BTreeMap::new(), "Void");
        let digest = child.map_err(|e| e.to_string())?.output_digest;
        if stamp.iter().any(|cut| cut.digest != digest) {
            return Err(format!("a void has the digest {digest}"));
        }
        stamps.extend(stamp);
    }
    let voids = stamps.into_iter().zip(&meshes);
    let voids: Vec<HostVoid<'_>> = voids.map(|(cut, mesh)| HostVoid { cut, mesh }).collect();
    let mut kernel = Convex::default();
    let result = cut_parts(&given, &voids, &mut kernel);
    same(case, "calls", &Value::Number(kernel.calls as f64))?;
    let left = match (result, get(case, "error")) {
        (Ok(left), None) => left,
        (Ok(_), Some(_)) => return Err("the host is cut".into()),
        (Err(e), None) => return Err(e.to_string()),
        (Err(e), Some(_)) => {
            same(case, "error", &string_value(e.code().unwrap_or_default()))?;
            return match e {
                CutError::Placement { child } => same(case, "child", &string_value(&child)),
                CutError::Duplicate { child, void } => {
                    same(case, "child", &string_value(&child))?;
                    same(case, "void", &string_value(&void))
                }
                CutError::Overshoot { child, void, part } => {
                    same(case, "child", &string_value(&child))?;
                    same(case, "void", &string_value(&void))?;
                    same(case, "part", &string_value(&part))
                }
                _ => Ok(()),
            };
        }
    };
    let Value::Object(want) = member(case, "volumes")? else {
        return Err("volumes is no object".into());
    };
    if !left.keys().eq(want.keys()) {
        return Err(format!("{:?} are left", left.keys()));
    }
    let moments = member(case, "moments")?;
    for (name, want) in want {
        let mesh = &left[name];
        let mut want = numbers(Some(&Value::Array(vec![want.clone()])))?;
        want.extend(numbers(get(moments, name))?);
        // Each point is rounded to 10^-6 m, over faces of some square metres and some metres from the origin.
        for (k, (got, want)) in measures(mesh).into_iter().zip(&want).enumerate() {
            let off = if k == 0 { 1e-5 } else { 4e-5 };
            if (got - want).abs() >= off {
                return Err(format!(
                    "{name}: {got} of {k}, volume and moments, not {want}"
                ));
            }
        }
        boundary(mesh).map_err(|what| format!("{name}: {what}"))?;
    }
    for name in items(get(case, "same")) {
        let name = string(Some(name)).unwrap_or_default();
        if left.get(name) != parts.get(name) {
            return Err(format!("{name} is not as it was"));
        }
    }
    Ok(())
}

fn pairs(case: &Value) -> Result<(), String> {
    let triangles = member(case, "triangles")?;
    let count = |key| numbers(get(triangles, key)).map(|list| list.into_iter().map(|n| n as u64));
    let fits = pairs_fit(count("parts")?, count("voids")?);
    same(case, "fits", &Value::Bool(fits))
}

/// One call: the triangles of its host and of all its voids, and for each void its own, the number of those near it and theirs.
fn work(case: &Value) -> Result<(), String> {
    let count = |key| match member(case, key)? {
        Value::Number(n) => Ok(*n as u64),
        _ => Err(format!("{key} is no number")),
    };
    let mut units = work_of_call(count("host")?, count("triangles")?);
    for near in items(get(case, "near")) {
        let [own, near, triangles]: [f64; 3] = numbers(Some(near))?
            .try_into()
            .map_err(|_| "not three numbers".to_string())?;
        units += work_of_void(own as u64, near as u64, triangles as u64);
    }
    // The number of every count over the limit.
    let units = units.min(40_000_001);
    same(case, "units", &Value::Number(units as f64))
}

/// A mesh and the matrix that places it.
type Placed = (Mesh, [[f64; 4]; 4]);

/// The voids of a case.
fn voids_of(case: &Value) -> Result<Vec<Placed>, String> {
    let void = |v: &Value| -> Result<Placed, String> {
        let rows = items(get(v, "transform")).iter().map(|row| {
            let row: Result<[f64; 4], _> = numbers(Some(row))?.try_into();
            row.map_err(|_| "not four numbers".to_string())
        });
        let rows = rows.collect::<Result<Vec<_>, String>>()?;
        let transform = rows.try_into().map_err(|_| "not four rows".to_string())?;
        Ok((mesh(member(v, "mesh")?)?, transform))
    };
    items(get(case, "voids")).iter().map(void).collect()
}

fn host(case: &Value) -> Result<(), String> {
    let units = work_of_host(&parts_of(case)?, &voids_of(case)?).map_err(|e| e.to_string())?;
    same(case, "units", &Value::Number(units as f64))
}

/// For each void its triangles, the number of those near it and theirs.
fn near_voids(case: &Value) -> Result<(), String> {
    let voids = voids_of(case)?;
    let found = voids_near(&voids).map_err(|e| e.to_string())?;
    let found = voids.iter().zip(found).map(|((mesh, _), (count, theirs))| {
        let row = [mesh.triangles.len() as u64, count, theirs];
        Value::Array(row.map(|n| Value::Number(n as f64)).into())
    });
    same(case, "near", &Value::Array(found.collect()))
}

/// Hosts are settled after the openings in them, whichever the case has first. Those of `uncut` are not cut, so no opening changes what they have.
fn settle(case: &Value) -> Result<(), String> {
    let (Value::Object(hosts), Value::Object(own)) = (member(case, "hosts")?, member(case, "own")?)
    else {
        return Err("hosts or own is no object".into());
    };
    let uncut: Vec<&str> = (items(get(case, "uncut")).iter())
        .filter_map(|path| string(Some(path)))
        .collect();
    let status = |path: &str| own.get(path).and_then(|v| string(Some(v)));
    let mut unfinished = BTreeSet::new();
    let mut done: BTreeMap<&str, Value> = BTreeMap::new();
    while done.len() < own.len() {
        let before = done.len();
        for path in own.keys() {
            let openings = items(hosts.get(path))
                .iter()
                .filter_map(|o| string(Some(o)));
            let mut openings: Vec<&str> = openings.collect();
            if done.contains_key(path.as_str()) || openings.iter().any(|o| !done.contains_key(o)) {
                continue;
            }
            openings.sort_by(|a, b| utf16_cmp(a, b));
            let waits = first_unfinished(openings.iter().copied(), &unfinished);
            let cut = !uncut.contains(&path.as_str());
            let waits = waits.filter(|_| cut && status(path) == Some("result"));
            let mut outcome = BTreeMap::new();
            let is = waits.map_or(status(path).unwrap_or_default(), |_| "pending");
            outcome.insert("status".to_string(), string_value(is));
            if !["result", "failed"].contains(&is) {
                unfinished.insert(path.clone());
            }
            if let Some(opening) = waits {
                outcome.insert("opening".to_string(), string_value(opening));
            }
            if cut && is == "result" && hosts.contains_key(path) {
                let result = |o: &&str| get(&done[o], "status") == Some(&string_value("result"));
                let cuts = openings.into_iter().filter(result).map(string_value);
                outcome.insert("cuts".to_string(), Value::Array(cuts.collect()));
            }
            done.insert(path, Value::Object(outcome));
        }
        if done.len() == before {
            return Err("an opening in itself, or without an `own`".into());
        }
    }
    let done = done.into_iter().map(|(path, v)| (path.to_string(), v));
    same(case, "outcome", &Value::Object(done.collect()))
}

/// A kernel for the cut cases: a convex solid minus convex solids. It cuts the faces of each down to what bounds the result: those of
/// the first outside all others, and those of the others inside the first, turned round. It decides the volume of a case and is no kernel
/// for a host: corners may lie along the edges of other triangles.
#[derive(Default)]
struct Convex {
    calls: usize,
}

type Point = [f64; 3];
/// A convex polygon.
type Ring = Vec<Point>;

fn minus(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: Point, b: Point) -> Point {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn length(a: Point) -> f64 {
    dot(a, a).sqrt()
}

fn corners(mesh: &Mesh) -> impl Iterator<Item = [Point; 3]> + '_ {
    let triangles = mesh.triangles.iter();
    triangles.map(|t| t.map(|i| mesh.points[i as usize]))
}

/// The volume and the three first moments of what `mesh` bounds: the sums over the tetrahedra between its triangles and the origin.
fn measures(mesh: &Mesh) -> [f64; 4] {
    corners(mesh).fold([0.0; 4], |sum, [a, b, c]| {
        let volume = dot(a, cross(b, c)) / 6.0;
        let moment = |k: usize| volume * (a[k] + b[k] + c[k]) / 4.0;
        [
            sum[0] + volume,
            sum[1] + moment(0),
            sum[2] + moment(1),
            sum[3] + moment(2),
        ]
    })
}

/// How far a stored point may be off where points are compared, in metres, and the least length and breadth looked at.
const OFF: f64 = 3e-6;
const SMALL: f64 = 1e-4;

/// Fails for a mesh that does not bound a solid: where the triangles along a line do not cancel each other's edges, or
/// two triangles lie on each other face to face.
fn boundary(mesh: &Mesh) -> Result<(), String> {
    let triangles: Vec<[Point; 3]> = corners(mesh).collect();
    let edges: Vec<[Point; 2]> = triangles
        .iter()
        .flat_map(|[a, b, c]| [[*a, *b], [*b, *c], [*c, *a]])
        .collect();
    for [a, b] in &edges {
        let long = length(minus(*b, *a));
        if long < SMALL {
            continue;
        }
        let along = minus(*b, *a).map(|v| v / long);
        // Each edge on this line as where it starts and ends along it. The longer of two tells where the line runs.
        let spans: Vec<[f64; 2]> = edges
            .iter()
            .filter(|[p, q]| match length(minus(*q, *p)) > long {
                true => near(p, q, a) && near(p, q, b),
                false => near(a, b, p) && near(a, b, q),
            })
            .map(|edge| edge.map(|p| dot(minus(p, *a), along)))
            .collect();
        let mut stops: Vec<f64> = spans.iter().flatten().copied().collect();
        stops.sort_by(f64::total_cmp);
        for pair in stops.windows(2) {
            let middle = (pair[0] + pair[1]) / 2.0;
            if pair[1] - pair[0] < SMALL || middle < 0.0 || middle > long {
                continue;
            }
            let over = spans.iter().map(|&[from, to]| {
                i32::from(from < middle && middle < to) - i32::from(to < middle && middle < from)
            });
            if over.sum::<i32>() != 0 {
                return Err(format!("it is open between {a:?} and {b:?}"));
            }
        }
    }
    for (i, s) in triangles.iter().enumerate() {
        let Some(normal) = normal(s) else { continue };
        for t in &triangles[i + 1..] {
            let faces = self::normal(t).is_some_and(|other| dot(normal, other) < -0.999_999);
            if !faces || t.iter().any(|p| dot(normal, minus(*p, s[0])).abs() > OFF) {
                continue;
            }
            // What of `t` is inside all three edges of `s`, by more than a rounding.
            let mut shared = t.to_vec();
            for k in 0..3 {
                let (a, b) = (s[k], s[(k + 1) % 3]);
                let out = cross(minus(b, a), normal);
                let out = out.map(|v| v / length(out));
                shared = split(&shared, &(out, dot(out, a) - SMALL)).1;
            }
            if !shared.is_empty() {
                return Err(format!("it has a face inside it, at {:?}", shared[0]));
            }
        }
    }
    Ok(())
}

/// Whether `p` is on the line from `a` to `b`.
fn near(a: &Point, b: &Point, p: &Point) -> bool {
    let along = minus(*b, *a);
    length(cross(minus(*p, *a), along)) < OFF * length(along)
}

/// The unit normal of a triangle that is not too thin to have one.
fn normal([a, b, c]: &[Point; 3]) -> Option<Point> {
    let (u, v) = (minus(*b, *a), minus(*c, *a));
    let n = cross(u, v);
    let size = length(n);
    let longest = length(u).max(length(v)).max(length(minus(*c, *b)));
    (size > SMALL * longest).then(|| n.map(|v| v / size))
}

/// The plane of a face: its unit normal and how far it lies along it.
type Plane = (Point, f64);

/// The planes of a convex solid, or a rejection of one that is not.
fn planes(mesh: &Mesh) -> Result<Vec<Plane>, KernelFailure> {
    let plane = |[a, b, c]: [Point; 3]| {
        let normal = cross(minus(b, a), minus(c, a));
        let size = length(normal);
        let normal = normal.map(|v| v / size);
        (normal, dot(normal, a))
    };
    let planes: Vec<Plane> = corners(mesh).map(plane).collect();
    // The points of a wall that stands at an angle are rounded, so a face of two triangles is bent by that.
    let behind = |p: &Point| planes.iter().all(|plane| side(plane, p) < ON);
    match mesh.points.iter().all(behind) {
        true => Ok(planes),
        false => Err(KernelFailure::Rejected("a solid that is not convex".into())),
    }
}

/// How near a point is on a plane, in metres.
const ON: f64 = 2e-6;

fn side((normal, at): &Plane, p: &Point) -> f64 {
    dot(*normal, *p) - at
}

/// What of `ring` lies in front of `plane` and what behind it, each empty without an area there. One on the plane is behind it.
fn split(ring: &[Point], plane: &Plane) -> (Ring, Ring) {
    let sides: Vec<f64> = ring.iter().map(|p| side(plane, p)).collect();
    if sides.iter().all(|&s| s <= ON) {
        return (Vec::new(), ring.to_vec());
    }
    if sides.iter().all(|&s| s >= -ON) {
        return (ring.to_vec(), Vec::new());
    }
    let (mut front, mut back) = (Vec::new(), Vec::new());
    for (i, (&p, &s)) in ring.iter().zip(&sides).enumerate() {
        let next = (i + 1) % ring.len();
        if s >= 0.0 {
            front.push(p);
        }
        if s <= 0.0 {
            back.push(p);
        }
        if (s > 0.0 && sides[next] < 0.0) || (s < 0.0 && sides[next] > 0.0) {
            let at = [0, 1, 2].map(|k| p[k] + (ring[next][k] - p[k]) * (s / (s - sides[next])));
            front.push(at);
            back.push(at);
        }
    }
    (front, back)
}

/// What of `ring`, a face with the normal `normal`, is outside the convex solid of `planes`. Where it lies on a face of the solid,
/// it is outside when the two face each other, and when they face the same way if `same`.
fn outside(ring: Ring, normal: Point, planes: &[Plane], [facing, same]: [bool; 2]) -> Vec<Ring> {
    let mut out = Vec::new();
    let mut inside = ring;
    for plane in planes {
        if inside.iter().all(|p| side(plane, p).abs() <= ON) {
            let keep = if dot(normal, plane.0) < 0.0 {
                facing
            } else {
                same
            };
            if keep {
                out.push(inside);
                return out;
            }
            continue;
        }
        let (front, back) = split(&inside, plane);
        if !front.is_empty() {
            out.push(front);
        }
        inside = back;
        if inside.is_empty() {
            break;
        }
    }
    out
}

impl Kernel for Convex {
    fn difference(&mut self, first: &Mesh, others: &[Mesh]) -> Result<Mesh, KernelFailure> {
        self.calls += 1;
        let host = planes(first)?;
        let cutters: Vec<Vec<Plane>> = others.iter().map(planes).collect::<Result<_, _>>()?;
        let mut faces: Vec<Ring> = Vec::new();
        for (t, plane) in corners(first).zip(&host) {
            let mut left = vec![t.to_vec()];
            for cutter in &cutters {
                let cut = |ring| outside(ring, plane.0, cutter, [true, false]);
                left = left.into_iter().flat_map(cut).collect();
            }
            faces.extend(left);
        }
        for (i, (other, planes)) in others.iter().zip(&cutters).enumerate() {
            for (t, plane) in corners(other).zip(planes) {
                // What of it is inside the first and not on a face of it.
                let mut ring = t.to_vec();
                for of in &host {
                    let on = ring.iter().all(|p| side(of, p).abs() <= ON);
                    ring = if on { Vec::new() } else { split(&ring, of).1 };
                }
                if ring.is_empty() {
                    continue;
                }
                let mut left = vec![ring];
                for (j, cutter) in cutters.iter().enumerate().filter(|(j, _)| *j != i) {
                    // Of two faces that lie on each other, one stays when they face the same way and none when not.
                    let cut = |ring| outside(ring, plane.0, cutter, [false, i < j]);
                    left = left.into_iter().flat_map(cut).collect();
                }
                faces.extend(
                    left.into_iter()
                        .map(|ring| ring.into_iter().rev().collect()),
                );
            }
        }
        let mut out = Mesh::default();
        for ring in faces {
            let at = out.points.len() as u32;
            let n = ring.len() as u32;
            out.points.extend(ring);
            (out.triangles).extend((1..n.saturating_sub(1)).map(|k| [at, at + k, at + k + 1]));
        }
        Ok(out)
    }

    fn union(&mut self, _: &[Mesh]) -> Result<Mesh, KernelFailure> {
        Err(KernelFailure::Rejected("a cut makes no union".into()))
    }
}
