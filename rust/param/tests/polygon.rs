// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `polygon` profiles end to end: the record, the load rules, and the kernel-steps watchdog.
//! The conformance runner bakes the reference tool's vectors.

mod common;

use std::f64::consts::{FRAC_PI_4, TAU};

use common::{canon, get, items};

use ifcx_param::definition::{Definition, Failure, LoadError};
use ifcx_param::jcs::{parse, Value};
use ifcx_param::kernel::{spec_mesh, spec_revolve, Kernel, KernelFailure, Mesh, Outline};
use ifcx_param::math::{cos, sin};

struct Rules;

impl Kernel for Rules {
    fn extrude(&mut self, outline: &Outline, levels: [f64; 2]) -> Result<Mesh, KernelFailure> {
        spec_mesh(outline, levels)
    }
}

/// A canonical definition with a material input `mat` and these ops in `Body`.
fn definition(ops: &[String]) -> String {
    definition_of("", ops)
}

/// [`definition`] with more inputs, each written with a comma after it.
fn definition_of(inputs: &str, ops: &[String]) -> String {
    let text = format!(
        r#"{{"form": "canonical", "kind": "definition", "id": "example.org/test/polygon",
        "version": "1.0.0", "language": "ifcx-param/1.0",
        "inputs": {{{inputs} "mat": {{"type": "material", "default": {{"uri": "https://example.org/m"}}}}}},
        "representations": [{{"identifier": "Body", "ops": [{}]}}]}}"#,
        ops.join(", ")
    );
    canon(&parse(&text).expect("test JSON"))
}

fn lit(x: f64, metres: bool) -> String {
    let unit = if metres { r#"{"m": 1}"# } else { "{}" };
    format!(r#"{{"op": "lit", "args": [{x:?}, {unit}]}}"#)
}

fn list(items: impl IntoIterator<Item = String>) -> String {
    let items: Vec<String> = items.into_iter().collect();
    format!(r#"{{"op": "list", "args": [{}]}}"#, items.join(", "))
}

fn points(points: &[[f64; 2]]) -> String {
    list(points.iter().map(|p| list(p.map(|v| lit(v, true)))))
}

/// An `extrude` of a polygon, with an `at` when given.
fn extrude(id: &str, depth: f64, polygon: &str, at: Option<&str>) -> String {
    let at = at.map_or(String::new(), |a| format!(r#", "at": {a}"#));
    format!(
        r#"{{"op": "extrude", "id": "{id}", "material": {{"op": "ref", "args": ["mat"]}},
        "depth": {}, "profile": {{"op": "polygon", "points": {polygon}}}{at}}}"#,
        lit(depth, true)
    )
}

fn evaluate(text: &str) -> Result<ifcx_param::definition::Evaluation, Failure> {
    let def = Definition::load(text).expect("loads");
    let values = [("mat".to_string(), parse(r#"{"ref": "m"}"#).unwrap())].into();
    def.evaluate(&values, &[])
}

/// The record holds the outline: the closing point dropped, a clockwise polygon reversed.
#[test]
fn the_record_holds_the_outline() {
    let cw = points(&[[0.0, 0.0], [0.0, 2.0], [1.0, 2.0], [1.0, 0.0], [0.0, 0.0]]);
    let eval = evaluate(&definition(&[extrude("e", 1.0, &cw, None)])).expect("evaluates");
    let profile = get(eval.records(), "representations")
        .and_then(|r| get(r, "Body"))
        .and_then(|b| items(Some(b)).first())
        .and_then(|r| get(r, "profile"))
        .expect("a profile record");
    assert_eq!(
        canon(profile),
        r#"{"points":[[0,0],[1,0],[1,2],[0,2]],"profile":"polygon"}"#
    );
}

fn load_errors(text: &str) -> Vec<(&'static str, String)> {
    match Definition::load(text) {
        Err(errors) => errors
            .iter()
            .map(|e| match e {
                LoadError::Invalid { code, path, .. } => (*code, path.clone()),
                other => panic!("{other:?}"),
            })
            .collect(),
        Ok(_) => panic!("loads"),
    }
}

#[test]
fn polygon_load_rules() {
    let path = "/representations/0/ops/0/profile/points".to_string();
    // limitPoints: the length of the list, a closing point included.
    let doc = |p: &[[f64; 2]]| definition(&[extrude("e", 1.0, &points(p), None)]);
    assert!(Definition::load(&doc(&comb(10_000))).is_ok());
    assert_eq!(
        load_errors(&doc(&comb(10_001))),
        [("limitPoints", path.clone())]
    );
    // Points of three coordinates, or of numbers that are not lengths.
    let three = list([list([lit(0.0, true), lit(0.0, true), lit(0.0, true)])]);
    let plain = list([list([lit(0.0, false), lit(0.0, false)])]);
    for bad in [three, plain, lit(1.0, true)] {
        let errors = load_errors(&definition(&[extrude("e", 1.0, &bad, None)]));
        assert_eq!(errors, [("load", path.clone())], "{bad}");
    }
    // A polygon has no `origin`.
    let square = points(&[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0]]);
    let with_origin = extrude("e", 1.0, &square, None).replace(
        r#""op": "polygon","#,
        &format!(r#""op": "polygon", "origin": {},"#, points(&[[0.0, 0.0]])),
    );
    let errors = load_errors(&definition(&[with_origin]));
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].1, "/representations/0/ops/0/profile/origin");
}

/// A comb: points along y = 0 and teeth of height 1 and 2.
fn comb(n: usize) -> Vec<[f64; 2]> {
    let w = (n - 2) as f64;
    let mut o = vec![[0.0, 0.0], [w, 0.0]];
    o.extend((0..n - 2).map(|k| [w - k as f64, if k % 2 == 0 { 2.0 } else { 1.0 }]));
    o
}

/// The watchdog is per instance: two combs of 3,000 points fit, a third trips it, and the
/// instance is pending at the polygon that tripped it, with no marker.
#[test]
fn the_watchdog_leaves_the_instance_pending() {
    let tooth = points(&comb(3_000));
    let ops = |n: usize| -> Vec<String> {
        (0..n)
            .map(|i| extrude(&format!("e{i}"), 1.0, &tooth, None))
            .collect()
    };
    let two = evaluate(&definition(&ops(2))).expect("two combs fit");
    two.bake(&mut Rules).expect("and bake");
    let f = evaluate(&definition(&ops(3))).expect_err("a third trips the watchdog");
    let path = "#/representations/0/ops/2/profile/points".to_string();
    assert_eq!(f, Failure::Pending { path });
    assert_eq!(f.marker(), None);
}

/// [`Rules`], keeping the meshes of a bake, in record order, before they are rounded.
#[derive(Default)]
struct Keep(Vec<Mesh>);

impl Kernel for Keep {
    fn extrude(&mut self, outline: &Outline, levels: [f64; 2]) -> Result<Mesh, KernelFailure> {
        assert!(matches!(outline, Outline::PlacedPolygon { .. }));
        self.0.push(spec_mesh(outline, levels)?);
        Ok(self.0[self.0.len() - 1].clone())
    }

    fn revolve(&mut self, outline: &Outline, angle: f64) -> Result<Mesh, KernelFailure> {
        assert!(matches!(outline, Outline::PlacedPolygon { .. }));
        self.0.push(spec_revolve(outline, angle)?);
        Ok(self.0[self.0.len() - 1].clone())
    }
}

/// The signed volume of a mesh whose every directed edge appears once, as does its reverse: it
/// is closed and its triangles agree on a side.
fn closed_volume(mesh: &Mesh) -> f64 {
    let mut edges: Vec<[u32; 2]> = mesh
        .triangles
        .iter()
        .flat_map(|&[a, b, c]| [[a, b], [b, c], [c, a]])
        .collect();
    edges.sort_unstable();
    assert!(edges.windows(2).all(|w| w[0] != w[1]), "an edge twice");
    for &[a, b] in &edges {
        assert!(edges.binary_search(&[b, a]).is_ok(), "an open edge");
    }
    let volume = |t: &[u32; 3]| {
        let [a, b, c] = t.map(|i| mesh.points[i as usize]);
        a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
            + a[2] * (b[0] * c[1] - b[1] * c[0])
    };
    mesh.triangles.iter().map(volume).sum::<f64>() / 6.0
}

/// The area and the area times the mean u of a counter-clockwise outline.
fn area_and_moment(o: &[[f64; 2]]) -> [f64; 2] {
    (0..o.len()).fold([0.0; 2], |[s, m], i| {
        let ([u0, v0], [u1, v1]) = (o[i], o[(i + 1) % o.len()]);
        let cross = u0 * v1 - u1 * v0;
        [s + cross / 2.0, m + (u0 + u1) * cross / 6.0]
    })
}

/// Sections with collinear points, turned and turned over by every fifth degree from 1, among them
/// seven of the eight whole degrees at which the placed points of the centred I have no ear,
/// extruded and revolved: no turn leaves a cap without an ear, and each mesh is closed, faces outward and
/// has the section's volume.
#[test]
fn every_turn_of_a_section_meshes() {
    let (b, h, w, f) = (0.2, 0.19, 0.0065, 0.01);
    let (l, r) = ((b - w) / 2.0, (b + w) / 2.0);
    let i_section = [
        [0.0, 0.0],
        [b, 0.0],
        [b, f],
        [r, f],
        [r, h - f],
        [b, h - f],
        [b, h],
        [0.0, h],
        [0.0, h - f],
        [l, h - f],
        [l, f],
        [0.0, f],
    ];
    let centred = i_section.map(|[u, v]| [u - b / 2.0, v - h / 2.0]);
    let t_section = [
        [l, 0.0],
        [r, 0.0],
        [r, h - f],
        [b, h - f],
        [b, h],
        [0.0, h],
        [0.0, h - f],
        [l, h - f],
    ];
    let l_section = [[0.0, 0.0], [b, 0.0], [b, f], [w, f], [w, h], [0.0, h]];
    let u_section = [
        [0.0, 0.0],
        [b, 0.0],
        [b, f],
        [w, f],
        [w, h - f],
        [b, h - f],
        [b, h],
        [0.0, h],
    ];
    // A door frame: two posts and a head, with a point where each post meets the head.
    let frame = [
        [0.0, 0.0],
        [0.05, 0.0],
        [0.05, 2.05],
        [0.95, 2.05],
        [0.95, 0.0],
        [1.0, 0.0],
        [1.0, 2.05],
        [1.0, 2.1],
        [0.0, 2.1],
        [0.0, 2.05],
    ];
    let sections: [&[[f64; 2]]; 6] = [
        &i_section, &centred, &t_section, &l_section, &u_section, &frame,
    ];
    let sweep = FRAC_PI_4;
    for section in sections {
        let outline = points(section);
        let [area, _] = area_and_moment(section);
        for side in [1.0, -1.0] {
            let vector = |v: [f64; 3], metres| list(v.map(|x| lit(x, metres)));
            // The extrude turns about the origin, the revolve clear of its axis.
            let profile = |u: f64| {
                format!(
                    r#""profile": {{"op": "polygon", "points": {outline}, "at": {{"origin": {},
                    "axis": {}, "refDirection": {}}}}}"#,
                    vector([u, 0.0, 0.0], true),
                    vector([0.0, 0.0, side], false),
                    list([
                        r#"{"op": "cos", "args": [{"op": "ref", "args": ["turn"]}]}"#.into(),
                        r#"{"op": "sin", "args": [{"op": "ref", "args": ["turn"]}]}"#.into(),
                        lit(0.0, false)
                    ])
                )
            };
            let ops = [
                format!(
                    r#"{{"op": "extrude", "depth": {}, {}}}"#,
                    lit(1.0, true),
                    profile(0.0)
                ),
                format!(
                    r#"{{"op": "revolve", "angle": {{"op": "lit", "args": [{sweep:?}, {{"rad": 1}}]}}, {}}}"#,
                    profile(3.0)
                ),
            ];
            let inputs = r#""turn": {"type": "angle", "default": {"q": "0", "u": "rad"}},"#;
            let def = Definition::load(&definition_of(inputs, &ops)).expect("loads");
            for degree in (1..360).step_by(5) {
                let what = format!("{section:?} by {degree}, {side}");
                let t = f64::from(degree).to_radians();
                let (s, c) = (sin(t), cos(t));
                let placed: Vec<[f64; 2]> = section
                    .iter()
                    .map(|[u, v]| [3.0 + u * c - side * v * s, u * s + side * v * c])
                    .collect();
                // Between two rings the solid's section at height v is a triangle fan of angle
                // sweep / 8, so a segment holds sin(sweep / 8) times the moment.
                let swept = 8.0 * sin(sweep / 8.0) * side * area_and_moment(&placed)[1];
                let mut kernel = Keep::default();
                let mat = parse(r#"{"ref": "m"}"#).unwrap();
                let values = [("mat".into(), mat), ("turn".into(), Value::Number(t))];
                def.evaluate(&values.into(), &[])
                    .unwrap_or_else(|e| panic!("{what}: {e:?}"))
                    .bake(&mut kernel)
                    .unwrap_or_else(|e| panic!("{what}: {e:?}"));
                assert_eq!(kernel.0.len(), 2, "{what}");
                for (mesh, want) in kernel.0.iter().zip([area, swept]) {
                    let got = closed_volume(mesh);
                    assert!(
                        (got - want).abs() <= 1e-11 * want,
                        "{what}: {got}, not {want}"
                    );
                }
            }
        }
    }
}

/// A placed outline brings its cap: one that would leave the mesh open is rejected, and a full
/// turn, which has no caps, needs none.
#[test]
fn a_placed_outline_needs_its_cap() {
    let placed = |cap: &[[u32; 3]]| Outline::PlacedPolygon {
        points: vec![[1.0, 0.0], [2.0, 0.0], [2.0, 1.0], [1.0, 1.0]],
        cap: cap.to_vec(),
    };
    let whole = placed(&[[0, 1, 2], [0, 2, 3]]);
    assert!(spec_mesh(&whole, [0.0, 1.0]).is_ok() && spec_revolve(&whole, 1.0).is_ok());
    for cap in [&[][..], &[[0, 1, 2]], &[[0, 1, 2], [0, 2, 4]]] {
        let outline = placed(cap);
        for mesh in [spec_mesh(&outline, [0.0, 1.0]), spec_revolve(&outline, 1.0)] {
            assert!(matches!(mesh, Err(KernelFailure::Rejected(_))), "{cap:?}");
        }
    }
    assert!(spec_revolve(&placed(&[]), TAU).is_ok());
}
