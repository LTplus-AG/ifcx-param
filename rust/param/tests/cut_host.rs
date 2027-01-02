// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The cut of a host (`spec/cuts.md`, The cut) from two definitions to the record: the children, the stamp, what is
//! refused before a kernel is called, and the limits. `spec/vectors/cuts.json` holds the worked volumes.

mod common;

use std::collections::BTreeMap;

use common::{canon, closed, get, text, volume, Boxes, NoKernel, Scripted};
use ifcx_param::cut::{cut_host, cut_parts, CutError, HostVoid};
use ifcx_param::definition::{check_record, Bake, BakedChild, Cut, Evaluation, Stamp};
use ifcx_param::jcs::Value;
use ifcx_param::kernel::{Kernel, KernelFailure, Mesh};

/// A wall of a core and a plaster, and a block as an envelope beside it.
const WALL: &str = r#"{"form": "source", "kind": "definition", "id": "example.org/test/wall", "version": "1.0.0",
    "language": "ifcx-param/1.1", "class": "IfcWall",
    "inputs": {
        "core": {"type": "material", "default": {"uri": "https://example.org/brick"}},
        "plaster": {"type": "material", "default": {"uri": "https://example.org/plaster"}}},
    "representations": [{"identifier":"FootPrint","targetView":"PLAN_VIEW","ops":[
        {"op":"line","class":"cut","style":"wall","from":["= 0 m","= 0 m"],"to":["= 4 m","= 0 m"]}]},
        {"identifier": "Body", "ops": [
        {"id": "a", "op": "block", "x": ["= 0 m", "= 4 m"], "y": ["= 0 m", "= 0.28 m"], "z": ["= 0 m", "= 3 m"], "material": "= core"},
        {"id": "b", "op": "block", "x": ["= 0 m", "= 4 m"], "y": ["= 0.28 m", "= 0.3 m"], "z": ["= 0 m", "= 3 m"], "material": "= plaster"}]}],
    "interface": {"envelopes": {"room": {"kind": "installation", "op": "block",
        "x": ["= 0 m", "= 4 m"], "y": ["= -1 m", "= 0 m"], "z": ["= 0 m", "= 3 m"]}}}}"#;

/// A window 1 m wide and high whose void reaches from `from` to 0.31 m.
fn window(from: &str) -> String {
    format!(
        r#"{{"form": "source", "kind": "definition", "id": "example.org/test/window", "version": "1.0.0",
        "language": "ifcx-param/1.1", "class": "IfcWindow",
        "interface": {{"voids": {{"hole": {{"id": "h", "op": "block", "x": ["= 0 m", "= 1 m"], "y": ["= {from}", "= 0.31 m"], "z": ["= 0 m", "= 1 m"]}}}}}}}}"#
    )
}

fn baked(definition: &str, profile: &[&str]) -> (Evaluation, Bake) {
    let doc = common::load(definition, &[]).expect("loads");
    let profile: Vec<String> = profile.iter().map(ToString::to_string).collect();
    let values = match definition == WALL {
        true => common::object(r#"{"core": {"ref": "brick"}, "plaster": {"ref": "plaster"}}"#),
        false => BTreeMap::new(),
    };
    let e = doc.definition().evaluate(&values, &profile);
    let e = e.expect("evaluates");
    let bake = e.bake(&mut NoKernel).expect("bakes");
    (e, bake)
}

fn at(x: f64, z: f64) -> [[f64; 4]; 4] {
    [
        [1.0, 0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
        [x, 0.0, z, 1.0],
    ]
}

fn void<'a>(child: &str, baked: &'a BakedChild, transform: [[f64; 4]; 4]) -> HostVoid<'a> {
    HostVoid {
        cut: Cut {
            child: child.into(),
            void: "Void".into(),
            digest: baked.output_digest.clone(),
            transform,
        },
        mesh: &baked.mesh,
    }
}

const STAMP: Stamp<'_> = Stamp {
    inputs_hash: common::ZEROS,
    evaluator: "ifcx-param@0.0.0",
};

/// Each part has its uncut base and its cut body, one call each; the record states the stamp and no digest that is not there.
#[test]
fn a_host_keeps_its_base_and_gets_a_body() {
    let (wall, uncut) = baked(WALL, &["Body", "Clearance", "FootPrint"]);
    let (_, opening) = baked(&window("-0.01 m"), &["Body"]);
    let hole = &opening.children()["Void"];
    let mut kernel = Boxes::default();
    let voids = [void("b", hole, at(2.5, 1.0)), void("a", hole, at(1.0, 1.0))];
    let host = cut_host(&uncut, &voids, &mut kernel).expect("cuts");
    let names: Vec<&str> = host.children.keys().map(String::as_str).collect();
    let want = [
        "Body.core",
        "Body.plaster",
        "BodyBase.core",
        "BodyBase.plaster",
        "Clearance.room",
        "FootPrint@PLAN_VIEW.wall.cut",
    ];
    let bytes = |child: &BakedChild| {
        let mut out = String::new();
        child.write_attributes(&mut out).unwrap();
        out
    };
    let plan = "FootPrint@PLAN_VIEW.wall.cut";
    assert_eq!(bytes(&uncut.children()[plan]), bytes(&host.children[plan]));
    assert_eq!(names, want);
    assert_eq!(kernel.calls.len(), 2);
    for (name, thick) in [("core", 0.28), ("plaster", 0.02)] {
        let body = &host.children[&format!("Body.{name}")];
        let base = &host.children[&format!("BodyBase.{name}")];
        assert!(closed(&body.mesh) && !body.envelope && base.envelope);
        let got = volume(&body.mesh) / 6.0;
        assert!((got - thick * (4.0 * 3.0 - 2.0)).abs() < 1e-9, "{got}");
        assert_eq!(base.mesh, uncut.children()[&format!("Body.{name}")].mesh);
        assert_eq!(host.base[&format!("BodyBase.{name}")], base.output_digest);
    }
    let order: Vec<&str> = host.cuts.iter().map(|c| c.child.as_str()).collect();
    assert_eq!(order, ["a", "b"]);

    let record = wall.derived_cut(&uncut, &host, STAMP);
    assert_eq!(
        get(&record, "baseKnown").map(canon).as_deref(),
        Some("true")
    );
    let Value::Object(digests) = get(&record, "outputDigest").expect("digests") else {
        panic!("an object");
    };
    let digests: BTreeMap<&str, &str> = (digests.iter())
        .map(|(name, d)| (name.as_str(), text(d)))
        .collect();
    let children = host.children.iter();
    let want: BTreeMap<&str, &str> = children
        .map(|(name, c)| (name.as_str(), c.output_digest.as_str()))
        .collect();
    assert_eq!(digests, want);
    let plain = wall.derived(&uncut, STAMP);
    assert_ne!(get(&record, "sourceHash"), get(&plain, "sourceHash"));
    assert_eq!(check_record(&record), Ok(()), "{}", canon(&record));
}

/// Without an opening there is no call, and `Body` is the uncut one to the digest.
#[test]
fn a_host_without_openings_is_the_uncut_one() {
    let (_, uncut) = baked(WALL, &["Body"]);
    let host = cut_host(&uncut, &[], &mut NoKernel).expect("cuts");
    for (name, child) in uncut.children() {
        assert_eq!(&host.children[name], child, "{name}");
    }
    assert!(host.cuts.is_empty() && host.base.len() == 2);
}

/// #180: a stamp must identify the geometry that actually entered the cut.
#[test]
fn a_void_cannot_carry_the_digest_of_another_mesh() {
    let (_, uncut) = baked(WALL, &["Body"]);
    let (_, first) = baked(&window("-0.01 m"), &["Body"]);
    let (_, other) = baked(&window("-0.02 m"), &["Body"]);
    let mut wrong = void("a", &first.children()["Void"], at(1.0, 1.0));
    wrong.mesh = &other.children()["Void"].mesh;
    let mut kernel = Boxes::default();
    let error = cut_host(&uncut, &[wrong], &mut kernel).unwrap_err();
    assert!(matches!(error, CutError::Input(reason) if reason.contains("digest")));
    assert!(kernel.calls.is_empty());
}

/// #180: count the actual canonical array, including separators, escaped paths and matrix numbers.
#[test]
fn the_cut_stamp_fits_at_four_mib_and_not_one_byte_over() {
    let (_, uncut) = baked(WALL, &["Body"]);
    let (_, opening) = baked(&window("-0.01 m"), &["Body"]);
    let hole = &opening.children()["Void"];
    let mut voids = [
        void("a\n\"é", hole, at(10.125, 0.0)),
        void("b", hole, at(12.0, 0.0)),
    ];
    let entries = voids.each_ref().map(|v| v.cut.clone());
    let pre = ifcx_param::cut::plain_source_preimage(None, &entries).unwrap();
    let used = canon(get(&pre, "cuts").unwrap()).len();
    voids[0]
        .cut
        .child
        .push_str(&"x".repeat(4 * 1024 * 1024 - used));
    assert!(cut_host(&uncut, &voids, &mut NoKernel).is_ok());
    voids[0].cut.child.push('x');
    let err = cut_host(&uncut, &voids, &mut NoKernel).unwrap_err();
    assert_eq!(err.code(), Some("limitCutBytes"));
}

/// What can be refused without a kernel is, before a call for any part.
#[test]
fn a_refused_cut_makes_no_call() {
    let (_, uncut) = baked(WALL, &["Body"]);
    let code = |from: &str, transform| {
        let (_, opening) = baked(&window(from), &["Body"]);
        let voids = [void("a", &opening.children()["Void"], transform)];
        let e = cut_host(&uncut, &voids, &mut NoKernel).expect_err("refused");
        (e.code(), e.to_string())
    };
    let (found, message) = code("0 m", at(1.0, 1.0));
    assert_eq!(found, Some("voidOvershoot"));
    assert!(message.contains("BodyBase.core"), "{message}");
    // A niche whose back is where the layers meet.
    assert_eq!(code("0.28 m", at(1.0, 1.0)).0, Some("voidOvershoot"));
    let mut leaning = at(1.0, 1.0);
    (leaning[1], leaning[2]) = ([0.0, 0.8, 0.6, 0.0], [0.0, -0.6, 0.8, 0.0]);
    assert_eq!(code("-0.01 m", leaning).0, Some("voidPlacement"));
}

/// A kernel that gives up leaves nothing to write; one that rejects is an error at the part.
#[test]
fn a_kernel_that_fails_gives_no_host() {
    let (_, uncut) = baked(WALL, &["Body"]);
    let (_, opening) = baked(&window("-0.01 m"), &["Body"]);
    let voids = [void("a", &opening.children()["Void"], at(1.0, 1.0))];
    let part = || "BodyBase.core".to_string();
    for (failure, want) in [
        (KernelFailure::Pending, CutError::Pending { part: part() }),
        (
            KernelFailure::Rejected("no".into()),
            CutError::Rejected {
                part: part(),
                reason: "no".into(),
            },
        ),
    ] {
        let mut kernel = Scripted::new([Err(failure)]);
        assert_eq!(cut_host(&uncut, &voids, &mut kernel), Err(want));
    }
}

/// A number that is not finite stands in no canonical byte, and hides no error that comes before it: the order is that
/// of `spec/cuts.md`, the same for a host and for its parts.
#[test]
fn a_placement_that_is_not_finite_is_refused_in_order() {
    let (_, uncut) = baked(WALL, &["Body"]);
    let (_, opening) = baked(&window("-0.01 m"), &["Body"]);
    let hole = &opening.children()["Void"];
    let body = &uncut.children()["Body.core"].mesh;
    let parts = BTreeMap::from([("BodyBase.core".to_string(), body)]);
    let placement = |child: &str| CutError::Placement {
        child: child.into(),
    };
    let twice = CutError::Duplicate {
        child: "a".into(),
        void: "Void".into(),
    };
    for bad in [f64::NAN, f64::INFINITY] {
        for (row, column) in [(3, 0), (0, 0), (0, 3)] {
            let mut off = at(1.0, 1.0);
            off[row][column] = bad;
            let one = void("a", hole, off);
            let other = void("b", hole, at(2.5, 1.0));
            for (voids, want) in [
                (vec![one.clone()], placement("a")),
                (vec![other.clone(), one.clone()], placement("a")),
                (vec![other, one.clone(), one.clone()], twice.clone()),
            ] {
                let host = cut_host(&uncut, &voids, &mut NoKernel);
                assert_eq!(host.map(|_| ()), Err(want.clone()));
                let left = cut_parts(&parts, &voids, &mut NoKernel);
                assert_eq!(left.map(|_| ()), Err(want));
            }
            // The stamp is counted before either.
            let long = void(&"x".repeat(4 * 1024 * 1024), hole, at(2.5, 1.0));
            let voids = [one.clone(), one, long];
            let host = cut_host(&uncut, &voids, &mut NoKernel);
            assert_eq!(host.map(|_| ()), Err(CutError::LimitBytes));
        }
    }
}

/// Parts are taken by their names in UTF-16 code units, in which U+1F6AA comes before U+FF5E; in UTF-8 it comes after.
#[test]
fn the_first_part_is_that_of_the_specification() {
    let (_, uncut) = baked(WALL, &["Body"]);
    let (_, opening) = baked(&window("-0.01 m"), &["Body"]);
    let voids = [void("a", &opening.children()["Void"], at(1.0, 1.0))];
    let names = ["BodyBase.\u{ff5e}", "BodyBase.\u{1f6aa}"];
    let parts = BTreeMap::from([
        (names[0].to_string(), &uncut.children()["Body.core"].mesh),
        (names[1].to_string(), &uncut.children()["Body.plaster"].mesh),
    ]);
    let mut kernel = Scripted::new([Err(KernelFailure::Pending)]);
    let pending = CutError::Pending {
        part: names[1].to_string(),
    };
    assert_eq!(cut_parts(&parts, &voids, &mut kernel), Err(pending));
}

/// What has no triangle is in no pair of `limitCutPairs`, so it must cost no comparison: 9 x 10^10 of them would not end.
#[test]
fn what_has_no_triangle_is_not_compared() {
    const MANY: usize = 300_000;
    let empty = Mesh::default();
    let holes: Vec<HostVoid<'_>> = (0..MANY)
        .map(|n| HostVoid {
            cut: Cut {
                child: n.to_string(),
                void: "Void".into(),
                digest: common::ZEROS.into(),
                transform: at(0.0, 0.0),
            },
            mesh: &empty,
        })
        .collect();
    let body = dust(1, MANY);
    let one = BTreeMap::from([("BodyBase".to_string(), &body)]);
    let left = cut_parts(&one, &holes, &mut NoKernel).expect("cuts nothing");
    assert_eq!(left["BodyBase"], body);
    let names = (0..MANY).map(|n| (format!("BodyBase.{n}"), &empty));
    let left = cut_parts(&names.collect(), &holes, &mut NoKernel);
    assert_eq!(left, Ok(BTreeMap::new()));
}

/// `limitCutWork` is the sum over the calls of a host, and is counted before the first call and before the points of the operands.
/// A void of 4,422 triangles and its host of 12 take 2 x 4,422^2 + 200 x 4,434 + 1 = 39,994,969 units.
#[test]
fn the_work_of_a_cut_is_counted_before_a_call() {
    let (_, uncut) = baked(WALL, &["Body"]);
    let (_, opening) = baked(&window("-0.01 m"), &["Body"]);
    let core = &uncut.children()["Body.core"].mesh;
    // The hole with more triangles, none of them with an area, and points in no triangle.
    let hole = |triangles: usize, points: usize| {
        let mut mesh = opening.children()["Void"].mesh.clone();
        mesh.triangles.resize(triangles, [0, 0, 0]);
        mesh.points.resize(points, [0.5, 0.1, 0.5]);
        mesh
    };
    let cut = |parts: &[&Mesh], hole: &Mesh, kernel: &mut dyn Kernel| {
        let voids = [HostVoid {
            cut: Cut {
                child: "a".into(),
                void: "Void".into(),
                digest: common::ZEROS.into(),
                transform: at(1.0, 1.0),
            },
            mesh: hole,
        }];
        let parts = parts.iter().enumerate();
        let parts = parts.map(|(n, mesh)| (format!("BodyBase.{n}"), *mesh));
        cut_parts(&parts.collect(), &voids, kernel).map(|left| left.len())
    };
    // The script ends the one call that is made.
    let mut called = Scripted::new([Err(KernelFailure::Pending)]);
    let part = "BodyBase.0".to_string();
    let pending = Err(CutError::Pending { part });
    assert_eq!(cut(&[core], &hole(4422, 8), &mut called), pending);
    let work = Err(CutError::LimitWork);
    assert_eq!(cut(&[core], &hole(4423, 8), &mut NoKernel), work);
    // Each of two calls fits, and their sum does not.
    assert_eq!(cut(&[core, core], &hole(4422, 8), &mut NoKernel), work);
    // 500,000 points are read once and would be an operand once more, which is over `limitOutput`.
    let many = hole(4423, 500_000);
    assert_eq!(cut(&[core], &many, &mut NoKernel), work);
    let fewer = hole(12, 500_000);
    let points = Err(CutError::LimitOutput);
    assert_eq!(cut(&[core], &fewer, &mut NoKernel), points);
    assert!(CutError::LimitWork
        .to_string()
        .starts_with("limitCutWork: "));
}

/// A mesh of `points` points and `triangles` triangles, none of them with an area, 10 m off.
fn dust(points: usize, triangles: usize) -> Mesh {
    Mesh {
        points: vec![[10.0; 3]; points],
        triangles: vec![[0, 0, 0]; triangles],
    }
}

/// `limitCutPairs` and the points of `limitOutput`, each at the limit and one past it, before a call.
#[test]
fn the_limits_of_a_cut_are_counted_first() {
    let cut = |host: &Mesh, hole: &Mesh| {
        let voids = [HostVoid {
            cut: Cut {
                child: "a".into(),
                void: "Void".into(),
                digest: common::ZEROS.into(),
                transform: at(0.0, 0.0),
            },
            mesh: hole,
        }];
        let parts = BTreeMap::from([("BodyBase".to_string(), host)]);
        cut_parts(&parts, &voids, &mut NoKernel).map(|left| left.len())
    };
    assert_eq!(cut(&dust(1, 20), &dust(1, 1_000_000)), Ok(1));
    // 20,000,001 is 21 × 952,381.
    assert_eq!(
        cut(&dust(1, 21), &dust(1, 952_381)),
        Err(CutError::LimitPairs)
    );
    assert_eq!(cut(&dust(400_000, 1), &dust(600_000, 1)), Ok(1));
    assert_eq!(
        cut(&dust(400_001, 1), &dust(600_000, 1)),
        Err(CutError::LimitOutput)
    );
}
