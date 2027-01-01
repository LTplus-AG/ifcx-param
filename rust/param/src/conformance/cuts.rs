// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Cut contract vectors (`spec/cuts.md`). A `compare` case's two lists must have the differences it states, a
//! `recut` case the recut or the refusal, a `plainSource` case its preimage and digest. A `protocol` case is a host with
//! its openings and a list of steps of the parties that write them: after each the host must be pending and current as
//! `expect` says, and at the end have the stamp of `record`. A `cut` case is a host and its voids as meshes: the cut must
//! leave the volumes worked out by hand, or fail with the error, in so many kernel calls. A `pairs` case is the arithmetic
//! of `limitCutPairs`.

use super::hashes::{parse_base, parse_cuts};
use super::*;
use crate::cut::{
    cut_parts, differences, is_current, pairs_fit, plain_source_preimage, recut, CutError, CutFrom,
    HostVoid, Recut,
};
use crate::definition::{baked, Cut};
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
        ("parts", Shape::Any),
        ("voids", Shape::List(&Shape::Any)),
        ("calls", Shape::Any),
        ("same", Shape::List(&Shape::Str)),
        ("worked", Shape::Any),
        ("volumes", Shape::Any),
        ("error", Shape::Str),
        ("child", Shape::Str),
        ("void", Shape::Str),
        ("part", Shape::Str),
        ("triangles", Shape::Any),
        ("fits", Shape::Bool),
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

fn known(case: &Value) -> bool {
    get(case, "baseKnown") == Some(&Value::Bool(true))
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
fn refusal(e: &crate::cut::BaseUnknown) -> Value {
    object([
        ("error", string_value(crate::cut::BaseUnknown::CODE)),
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
        known(case),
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
    let known = known(case);
    // What the host evaluates to now, its openings, each with whether it is stale, and its stamp.
    let mut now = parse_base(member(case, "base")?)?;
    let openings = cuts(case, "openings")?;
    let mut stamp = (now.clone(), crate::cut::sorted(&openings));
    let mut openings: Vec<(Cut, bool)> = openings.into_iter().map(|c| (c, false)).collect();
    let mut job: Option<(BTreeMap<String, String>, Recut)> = None;
    let composed = |openings: &[(Cut, bool)]| -> Vec<Cut> {
        openings.iter().map(|(cut, _)| cut.clone()).collect()
    };
    let (steps, expected) = (items(get(case, "steps")), items(get(case, "expect")));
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

fn cut(case: &Value) -> Result<(), String> {
    let Value::Object(parts) = member(case, "parts")? else {
        return Err("parts is no object".into());
    };
    let parts = parts.iter().map(|(name, v)| Ok((name.clone(), mesh(v)?)));
    let parts = parts.collect::<Result<BTreeMap<String, Mesh>, String>>()?;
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
    for (name, want) in want {
        let got = volume(&left[name]);
        // Each point is rounded to 10^-6 m, over faces of some square metres.
        if !matches!(want, Value::Number(want) if (got - want).abs() < 1e-5) {
            return Err(format!("{name} has the volume {got}"));
        }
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

/// A kernel for the cut cases: a convex solid minus convex solids. It splits the first into tetrahedra and takes from each the
/// part behind every face of an operand. What it gives is a mesh of tetrahedra side by side, with the right volume and
/// inner faces: it decides the volume of a case and is no kernel for a host.
#[derive(Default)]
struct Convex {
    calls: usize,
}

type Point = [f64; 3];
type Tet = [Point; 4];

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

/// Six times the signed volume of a tetrahedron.
fn six([a, b, c, d]: &Tet) -> f64 {
    dot(minus(*b, *a), cross(minus(*c, *a), minus(*d, *a)))
}

fn corners(mesh: &Mesh) -> impl Iterator<Item = [Point; 3]> + '_ {
    let triangles = mesh.triangles.iter();
    triangles.map(|t| t.map(|i| mesh.points[i as usize]))
}

fn volume(mesh: &Mesh) -> f64 {
    corners(mesh)
        .map(|[a, b, c]| dot(a, cross(b, c)) / 6.0)
        .sum()
}

/// The plane of a face: its unit normal and how far it lies along it.
type Plane = (Point, f64);

/// The planes of a convex solid, or a rejection of one that is not.
fn planes(mesh: &Mesh) -> Result<Vec<Plane>, KernelFailure> {
    let plane = |[a, b, c]: [Point; 3]| {
        let normal = cross(minus(b, a), minus(c, a));
        let length = dot(normal, normal).sqrt();
        let normal = normal.map(|v| v / length);
        (normal, dot(normal, a))
    };
    let planes: Vec<Plane> = corners(mesh).map(plane).collect();
    let behind = |p: &Point| planes.iter().all(|plane| side(plane, p) < 1e-9);
    match mesh.points.iter().all(behind) {
        true => Ok(planes),
        false => Err(KernelFailure::Rejected("a solid that is not convex".into())),
    }
}

fn side((normal, at): &Plane, p: &Point) -> f64 {
    dot(*normal, *p) - at
}

/// The prism between the triangles `a` and `b`, as tetrahedra.
fn wedge(a: [Point; 3], b: [Point; 3]) -> Vec<Tet> {
    vec![
        [a[0], a[1], a[2], b[0]],
        [a[1], a[2], b[0], b[1]],
        [a[2], b[0], b[1], b[2]],
    ]
}

/// What of `tet` lies in front of `plane` and what behind it.
fn split(tet: Tet, plane: &Plane) -> (Vec<Tet>, Vec<Tet>) {
    let (front, back): (Vec<Point>, Vec<Point>) = tet.iter().partition(|p| side(plane, p) > 1e-12);
    let at = |p: Point, q: Point| {
        let (a, b) = (side(plane, &p), side(plane, &q));
        [0, 1, 2].map(|i| p[i] + (q[i] - p[i]) * (a / (a - b)))
    };
    // The corner `p`, alone on its side, and the other three.
    let corner = |p: Point, rest: [Point; 3]| {
        let cut = rest.map(|q| at(p, q));
        (vec![[p, cut[0], cut[1], cut[2]]], wedge(rest, cut))
    };
    match (&front[..], &back[..]) {
        ([], _) => (Vec::new(), vec![tet]),
        (_, back) if back.iter().all(|p| side(plane, p) > -1e-12) => (vec![tet], Vec::new()),
        (&[p], &[q, r, s]) => corner(p, [q, r, s]),
        (&[q, r, s], &[p]) => {
            let (back, front) = corner(p, [q, r, s]);
            (front, back)
        }
        (&[p, q], &[r, s]) => {
            let [pr, ps, qr, qs] = [at(p, r), at(p, s), at(q, r), at(q, s)];
            (
                wedge([p, pr, ps], [q, qr, qs]),
                wedge([r, pr, qr], [s, ps, qs]),
            )
        }
        _ => unreachable!("four corners"),
    }
}

impl Kernel for Convex {
    fn difference(&mut self, first: &Mesh, others: &[Mesh]) -> Result<Mesh, KernelFailure> {
        self.calls += 1;
        planes(first)?;
        let n = first.points.len() as f64;
        let sum = first.points.iter().fold([0.0; 3], |sum, p| {
            [sum[0] + p[0], sum[1] + p[1], sum[2] + p[2]]
        });
        let middle = sum.map(|v| v / n);
        let mut tets: Vec<Tet> = corners(first).map(|[a, b, c]| [middle, a, b, c]).collect();
        for other in others {
            let planes = planes(other)?;
            let mut kept = Vec::new();
            for tet in tets {
                let mut inside = vec![tet];
                for plane in &planes {
                    let halves: Vec<_> = inside.into_iter().map(|t| split(t, plane)).collect();
                    inside = Vec::new();
                    for (front, back) in halves {
                        kept.extend(front);
                        inside.extend(back);
                    }
                }
            }
            tets = kept;
        }
        let mut out = Mesh::default();
        for mut tet in tets.into_iter().filter(|tet| six(tet).abs() > 1e-15) {
            if six(&tet) < 0.0 {
                tet.swap(2, 3);
            }
            let at = out.points.len() as u32;
            out.points.extend(tet);
            let faces = [[0, 2, 1], [0, 1, 3], [0, 3, 2], [1, 2, 3]];
            out.triangles.extend(faces.map(|t| t.map(|i| i + at)));
        }
        Ok(out)
    }

    fn union(&mut self, _: &[Mesh]) -> Result<Mesh, KernelFailure> {
        Err(KernelFailure::Rejected("a cut makes no union".into()))
    }
}
