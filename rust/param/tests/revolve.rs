// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `revolve` end to end: its record, its conditions in O7's order, and its mesh. The
//! conformance runner checks the reference tool's segment counts, meshes and failing cases; the
//! mesh tests here check the rules' structure, and a digest pins the elbow on every target.

mod common;

use std::f64::consts::{FRAC_PI_2, TAU};

use common::{canon, get, items, number, pair, text};

use ifcx_param::definition::{Definition, Evaluation, Failure};
use ifcx_param::jcs::{parse, Value};
use ifcx_param::kernel::{spec_mesh, spec_revolve, Kernel, KernelFailure, Mesh, Outline};

/// A kernel written before `revolve`: it takes the trait's default `revolve`.
struct Rules;

impl Kernel for Rules {
    fn extrude(&mut self, outline: &Outline, levels: [f64; 2]) -> Result<Mesh, KernelFailure> {
        spec_mesh(outline, levels)
    }
}

/// A canonical definition with a material input `mat` and these ops in `Body`.
fn definition(ops: &[String]) -> String {
    let text = format!(
        r#"{{"form": "canonical", "kind": "definition", "id": "example.org/test/revolve",
        "version": "1.0.0", "language": "ifcx-param/1.0",
        "inputs": {{"mat": {{"type": "material", "default": {{"uri": "https://example.org/m"}}}}}},
        "representations": [{{"identifier": "Body", "ops": [{}]}}]}}"#,
        ops.join(", ")
    );
    canon(&parse(&text).expect("test JSON"))
}

fn lit(x: f64, unit: &str) -> String {
    let unit = match unit {
        "" => ", {}".to_string(),
        u => format!(r#", {{"{u}": 1}}"#),
    };
    format!(r#"{{"op": "lit", "args": [{x:?}{unit}]}}"#)
}

fn list(items: impl IntoIterator<Item = String>) -> String {
    let items: Vec<String> = items.into_iter().collect();
    format!(r#"{{"op": "list", "args": [{}]}}"#, items.join(", "))
}

/// A profile op from a vector's `profile`, its members as metre literals, with `when` when
/// given.
fn profile(p: &Value, when: Option<bool>) -> String {
    let mut members = vec![format!(r#""op": "{}""#, text(get(p, "op").expect("op")))];
    if let Some(w) = when {
        members.push(format!(r#""when": {{"op": "lit", "args": [{w}]}}"#));
    }
    for k in ["x", "y", "radius", "wall"] {
        if let Some(v) = get(p, k) {
            members.push(format!(r#""{k}": {}"#, lit(number(v), "m")));
        }
    }
    if let Some(o) = get(p, "origin") {
        let [u, v] = pair(Some(o));
        members.push(format!(r#""origin": {}"#, list([lit(u, "m"), lit(v, "m")])));
    }
    if let Some(points) = get(p, "points") {
        let points = items(Some(points)).iter().map(|q| {
            let [u, v] = pair(Some(q));
            list([lit(u, "m"), lit(v, "m")])
        });
        members.push(format!(r#""points": {}"#, list(points)));
    }
    format!("{{{}}}", members.join(", "))
}

fn revolve(angle: f64, profile: &str) -> String {
    placed(angle, profile, None)
}

/// A `revolve`, with an `at` when given.
fn placed(angle: f64, profile: &str, at: Option<&str>) -> String {
    let at = at.map_or(String::new(), |a| format!(r#", "at": {a}"#));
    format!(
        r#"{{"op": "revolve", "id": "r", "material": {{"op": "ref", "args": ["mat"]}},
        "angle": {}, "profile": {profile}{at}}}"#,
        lit(angle, "rad")
    )
}

fn evaluate(text: &str) -> Result<Evaluation, Failure> {
    let def = Definition::load(text).expect("loads");
    let values = [("mat".to_string(), parse(r#"{"ref": "m"}"#).unwrap())].into();
    def.evaluate(&values, &[])
}

/// The records of `Body`.
fn body(eval: &Evaluation) -> &[Value] {
    items(get(eval.records(), "representations").and_then(|r| get(r, "Body")))
}

fn json(text: &str) -> Value {
    parse(text).expect("test JSON")
}

/// The code and path of an evaluation failure.
fn failure(r: Result<Evaluation, Failure>) -> (&'static str, String) {
    match r {
        Err(Failure::Evaluation { code, path, .. }) => (code, path),
        other => panic!("not an evaluation error: {other:?}"),
    }
}

const OP: &str = "#/representations/0/ops/0";

fn circle(origin: f64, radius: f64) -> Value {
    json(&format!(
        r#"{{"op": "circle", "radius": {radius:?}, "origin": [{origin:?}, 0]}}"#
    ))
}

#[test]
fn the_record_holds_the_profile_and_the_angle() {
    let doc = definition(&[revolve(FRAC_PI_2, &profile(&circle(0.1, 0.05), None))]);
    let eval = evaluate(&doc).expect("evaluates");
    assert_eq!(
        canon(&body(&eval)[0]),
        canon(&json(
            r##"{"angle": 1.5707963267948966, "frames": [], "material": {"ref": "m"},
            "part": "mat", "path": "#/representations/0/ops/0",
            "profile": {"origin": [0.1, 0], "profile": "circle", "radius": 0.05},
            "record": "revolve"}"##
        ))
    );
}

/// The profile op `p` with its own `at`, the members `at` gives.
fn framed(p: &str, at: &str) -> String {
    let members = p.strip_suffix('}').expect("an object");
    format!(r#"{members}, "at": {{{at}}}}}"#)
}

/// The `axis` and `refDirection` members of a frame.
fn directions(axis: [f64; 3], reference: [f64; 3]) -> String {
    let list = |v: [f64; 3]| list(v.map(|c| lit(c, "")));
    format!(
        r#""axis": {}, "refDirection": {}"#,
        list(axis),
        list(reference)
    )
}

/// H1: a profile op's own `at` is the `frame` of its profile record, the other members as they
/// are without it, and the solid's `frames` empty; `at: {}` writes the zero origin.
#[test]
fn the_profile_record_holds_its_own_frame() {
    let record = |at: &str| {
        let p = framed(&profile(&circle(0.1, 0.05), None), at);
        let eval = evaluate(&definition(&[revolve(FRAC_PI_2, &p)])).expect("evaluates");
        let solid = &body(&eval)[0];
        assert!(items(get(solid, "frames")).is_empty());
        canon(get(solid, "profile").expect("a profile"))
    };
    let want = |frame: &str| {
        canon(&json(&format!(
            r#"{{"frame": {frame}, "origin": [0.1, 0], "profile": "circle", "radius": 0.05}}"#
        )))
    };
    assert_eq!(record(""), want(r#"{"origin": [0, 0, 0]}"#));
    assert_eq!(
        record(&directions([0.0, 0.0, -1.0], [1.0, 0.0, 0.0])),
        want(r#"{"axis": [0, 0, -1], "origin": [0, 0, 0], "refDirection": [1, 0, 0]}"#)
    );
}

/// O7: the profile, then the angle, then x < 0; the angle is tested when the profile's `when`
/// is false (O1), which then gives no record.
#[test]
fn conditions_in_o7_order() {
    let run = |angle: f64, p: &Value, when: Option<bool>| {
        evaluate(&definition(&[revolve(angle, &profile(p, when))]))
    };
    let at = |m: &str| format!("{OP}/{m}");
    let fine = circle(0.1, 0.05);
    let negative = circle(0.01, 0.05);
    let zero = circle(0.1, 0.0);
    for bad in [0.0, -0.0, -1.0, 6.283185307179587] {
        assert_eq!(
            failure(run(bad, &fine, None)),
            ("revolveAngle", at("angle")),
            "{bad}"
        );
        assert_eq!(
            failure(run(bad, &negative, Some(false))),
            ("revolveAngle", at("angle"))
        );
        assert_eq!(
            failure(run(bad, &zero, None)),
            ("nonPositiveSize", at("profile/radius"))
        );
        assert_eq!(
            failure(run(bad, &negative, None)),
            ("revolveAngle", at("angle"))
        );
    }
    assert_eq!(
        failure(run(FRAC_PI_2, &negative, None)),
        ("revolveProfile", at("profile"))
    );
    let empty = run(FRAC_PI_2, &negative, Some(false)).expect("evaluates");
    assert!(body(&empty).is_empty());
    // A ring that touches the axis, and a full turn, revolve.
    assert!(run(TAU, &circle(0.05, 0.05), None).is_ok());
    // An outline point that is not finite is the profile's failure, before the angle.
    assert_eq!(
        failure(run(7.0, &circle(1e308, 1e308), None)),
        ("nonFinite", at("profile"))
    );
}

/// O7's tests follow every member, so a material a use site leaves unset comes before the
/// angle (ruled 2026-12-11; `revolve-material-before-angle` in resolution.json).
#[test]
fn an_unset_material_comes_before_the_angle() {
    let source = |name: &str, mat: &str, ops: &str| {
        format!(
            r#"{{"form": "source", "kind": "definition", "id": "example.org/test/{name}",
            "version": "1.0.0", "language": "ifcx-param/1.0", "class": "IfcBuildingElementProxy",
            "inputs": {{"mat": {mat}}}, "representations": [{{"identifier": "Body", "ops": {ops}}}]}}"#
        )
    };
    let bend = source(
        "bend",
        r#"{"type": "material", "optional": true}"#,
        r#"[{"op": "revolve", "material": "= mat", "angle": "= 400 deg",
            "profile": {"op": "circle", "radius": "= 50 mm", "origin": ["= 100 mm", "= 0 m"]}}]"#,
    );
    let zeros = "0".repeat(64);
    let host = source(
        "host",
        r#"{"type": "material", "default": {"uri": "https://example.org/m"}}"#,
        &format!(
            r#"[{{"op": "use", "id": "u", "ref": {{"definition": "example.org/test/bend@1.0.0",
            "digest": "sha256-{zeros}"}}}}]"#
        ),
    );
    let doc = common::load(&host, &[("bend", bend)]).expect("loads");
    let given = [("mat".to_string(), json(r#"{"ref": "m"}"#))].into();
    assert_eq!(
        failure(doc.definition().evaluate(&given, &[])),
        ("unsetInput", "u#/representations/0/ops/0/material".into())
    );
}

/// `spec_revolve` itself gives the rings of the reference tool's segment counts and rejects its
/// bad angles; the runner checks the count and the evaluation error.
#[test]
fn spec_revolve_follows_the_reference_segments() {
    let vectors = parse(include_str!("../../../spec/vectors/meshes.json")).expect("parses");
    let square = Outline::Polygon(vec![[1.0, 0.0], [2.0, 0.0], [2.0, 1.0], [1.0, 1.0]]);
    for case in items(get(&vectors, "segments")) {
        let angle = number(get(case, "angle").expect("angle"));
        let m = number(get(case, "segments").expect("segments")) as usize;
        let rings = if angle == TAU { m } else { m + 1 };
        let mesh = spec_revolve(&square, angle).expect("revolves");
        assert_eq!(mesh.points.len(), rings * 4, "{angle}");
    }
    for case in items(get(&vectors, "segmentErrors")) {
        let angle = number(get(case, "angle").expect("angle"));
        assert!(spec_revolve(&square, angle).is_err(), "{angle}");
    }
}

/// Each directed edge once and its reverse once: the mesh is closed and consistently wound.
fn closed(mesh: &Mesh) -> bool {
    let mut edges = std::collections::BTreeMap::new();
    for t in &mesh.triangles {
        for e in 0..3 {
            *edges.entry((t[e], t[(e + 1) % 3])).or_insert(0) += 1;
        }
    }
    edges
        .iter()
        .all(|(&(a, b), &c)| c == 1 && edges.get(&(b, a)) == Some(&1))
}

/// Six times the signed volume, by the divergence theorem.
fn volume(mesh: &Mesh) -> f64 {
    mesh.triangles
        .iter()
        .map(|t| {
            let [a, b, c] = t.map(|i| mesh.points[i as usize]);
            a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
                + a[2] * (b[0] * c[1] - b[1] * c[0])
        })
        .sum()
}

/// The checks `tools/vectors.mjs` runs with V8's trig, here with the pinned trig: every profile
/// kind, revolved by 30, 90, 200 and 360 deg, in no frame of its own, turned in its plane and
/// turned over, gives a closed mesh with positive volume.
#[test]
fn every_profile_revolves_closed_and_outward() {
    /// Checks each revolve mesh as bake asks for it.
    struct Checked(String);
    impl Kernel for Checked {
        fn extrude(&mut self, _: &Outline, _: [f64; 2]) -> Result<Mesh, KernelFailure> {
            unreachable!("only revolve records")
        }
        fn revolve(&mut self, outline: &Outline, angle: f64) -> Result<Mesh, KernelFailure> {
            let mesh = spec_revolve(outline, angle)?;
            assert!(closed(&mesh), "{}: not closed", self.0);
            assert!(volume(&mesh) > 0.0, "{}: not outward", self.0);
            Ok(mesh)
        }
    }
    let profiles = [
        r#"{"op": "rectangle", "x": 2, "y": 1, "origin": [1, 0.5]}"#,
        r#"{"op": "rectangleHollow", "x": 2, "y": 1, "wall": 0.2, "origin": [1, 0.5]}"#,
        r#"{"op": "circle", "radius": 0.5, "origin": [1, 0.5]}"#,
        r#"{"op": "circleHollow", "radius": 0.5, "wall": 0.1, "origin": [1, 0.5]}"#,
        r#"{"op": "polygon", "points": [[0, 0], [0.1, 0], [0.1, 1.9], [0.9, 1.9], [0.9, 0], [1, 0], [1, 2], [0, 2]]}"#,
    ];
    // Its own frame turns the profile, or turns it over, 5 m from the axis.
    let origin = format!(
        r#""origin": {}"#,
        list([5.0, 1.0, 0.0].map(|v| lit(v, "m")))
    );
    let turned = directions([0.0, 0.0, 1.0], [0.6, 0.8, 0.0]);
    let over = directions([0.0, 0.0, -1.0], [0.6, 0.8, 0.0]);
    let frames = ["", &turned, &over];
    for p in profiles {
        let p = json(p);
        for (deg, at) in [30.0, 90.0, 200.0, 360.0]
            .into_iter()
            .flat_map(|deg| frames.map(|at| (deg, at)))
        {
            let angle = deg * 0.017_453_292_519_943_295;
            let name = format!("{} {deg} deg {at}", text(get(&p, "op").expect("op")));
            let mut op = profile(&p, None);
            if !at.is_empty() {
                op = framed(&op, &format!("{origin}, {at}"));
            }
            evaluate(&definition(&[revolve(angle, &op)]))
                .expect("evaluates")
                .bake(&mut Checked(name))
                .expect("bakes");
        }
    }
}

/// A kernel that returns another mesh is rejected, as for `extrude`.
#[test]
fn a_kernel_mesh_must_be_the_rules_one() {
    struct Shuffled;
    impl Kernel for Shuffled {
        fn extrude(&mut self, outline: &Outline, levels: [f64; 2]) -> Result<Mesh, KernelFailure> {
            spec_mesh(outline, levels)
        }
        fn revolve(&mut self, outline: &Outline, angle: f64) -> Result<Mesh, KernelFailure> {
            let mut mesh = spec_revolve(outline, angle)?;
            mesh.triangles.reverse();
            Ok(mesh)
        }
    }
    let doc = definition(&[revolve(FRAC_PI_2, &profile(&circle(0.1, 0.05), None))]);
    let err = evaluate(&doc)
        .expect("evaluates")
        .bake(&mut Shuffled)
        .expect_err("rejected");
    assert!(err.to_string().contains("not the mesh"), "{err}");
}

/// The elbow of the examples, DN 25 at 90 deg in its frame, baked with the pinned trig: its
/// outputDigest is the same on every target (ADR 0004).
#[test]
fn the_elbow_digest_is_pinned() {
    let p =
        json(r#"{"op": "circleHollow", "radius": 0.014, "wall": 0.0012, "origin": [0.042, 0]}"#);
    let at = format!(
        r#"{{"origin": {}, "axis": {}, "refDirection": {}}}"#,
        list([-0.042, -0.041_999_999_999_999_996, 0.0].map(|v| lit(v, "m"))),
        list([0.0, -1.0, 0.0].map(|v| lit(v, ""))),
        list([1.0, 0.0, 0.0].map(|v| lit(v, "")))
    );
    let op = placed(FRAC_PI_2, &profile(&p, None), Some(&at));
    let bake = evaluate(&definition(&[op]))
        .expect("evaluates")
        .bake(&mut Rules)
        .expect("bakes");
    let body = &bake.children()["Body"];
    let mesh = &body.attributes["usd::usdgeom::mesh"];
    // 9 rings of 16 points on each surface; 8 × 16 × 4 side triangles and 16 × 4 cap ones.
    assert_eq!(items(get(mesh, "points")).len(), 288);
    assert_eq!(items(get(mesh, "faceVertexIndices")).len(), 3 * (512 + 64));
    assert_eq!(
        body.output_digest,
        "sha256-c1cdaeb0bee128f2912a520b0f64e9e5053bcb85b76dffc470579a7e8a93e703"
    );
}

/// A rectangle whose sides collapse in binary64 (1e17 + 1 is 1e17) has no ear. A full turn has
/// no caps, so it evaluates and bakes. A partial turn fails at evaluation (#57).
#[test]
fn a_full_turn_clips_no_cap() {
    let flat = json(r#"{"op": "rectangle", "x": 1, "y": 1, "origin": [1e17, 0]}"#);
    let full = evaluate(&definition(&[revolve(TAU, &profile(&flat, None))])).expect("evaluates");
    full.bake(&mut Rules).expect("a full turn bakes");
    let partial = evaluate(&definition(&[revolve(FRAC_PI_2, &profile(&flat, None))]));
    assert_eq!(
        failure(partial),
        ("capTriangulation", format!("{OP}/profile"))
    );
}

/// The same for a rectangle that only its own frame collapses.
#[test]
fn a_full_turn_clips_no_placed_cap() {
    let at =
        r#", "at": {"origin": "#.to_string() + &list([1e17, 0.0, 0.0].map(|v| lit(v, "m"))) + "}}";
    let square = profile(&json(r#"{"op": "rectangle", "x": 1, "y": 1}"#), None);
    let flat = square.strip_suffix('}').expect("an object").to_string() + &at;
    let full = evaluate(&definition(&[revolve(TAU, &flat)])).expect("evaluates");
    full.bake(&mut Rules).expect("a full turn bakes");
    let partial = evaluate(&definition(&[revolve(FRAC_PI_2, &flat)]));
    assert_eq!(
        failure(partial),
        ("capTriangulation", format!("{OP}/profile"))
    );
}
