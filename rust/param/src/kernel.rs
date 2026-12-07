// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The seam between evaluation and a mesher (`docs/implementation.md`, Kernel seam, proposed).
//!
//! The crate turns records into kernel calls and keeps everything the spec fixes exactly: the
//! outlines (`spec/ops.md`, Outlines, with the pinned `sin` and `cos`), the placement through
//! the record's frames and the rounding of baked points. A [`Kernel`] builds the mesh of one
//! solid in its local frame. For `block` and `extrude` that mesh is fixed too (`spec/ops.md`,
//! Solids): the kernel must give exactly the rules' points and triangles, in their order, and
//! the crate rejects any other mesh, since the outputDigest hashes both lists. Meshes decide no
//! conformance pass (ADR 0013), so another kernel still passes the record suite.
//!
//! Provisional: the trait has one method, [`Kernel::extrude`], the only kernel op the slice
//! subset emits. `difference`, `union` and clip planes join it with the boolean records, with
//! default bodies so an existing kernel keeps compiling.

/// One profile's outlines in the profile plane, as `spec/ops.md` Outlines gives them.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Outline {
    /// A polygonal outline without a hole, counter-clockwise: a `rectangle` or a `block`.
    Polygon(Vec<[f64; 2]>),
    /// A `circle`: its ring of 16 points and its centre.
    Circle {
        /// The ring, point k at angle (2π × k) / 16.
        ring: Vec<[f64; 2]>,
        /// The centre, the profile's `origin`.
        centre: [f64; 2],
    },
    /// A `rectangleHollow` or `circleHollow`: the outer and the inner outline, with as many
    /// points each.
    Hollow {
        /// The outer outline.
        outer: Vec<[f64; 2]>,
        /// The inner outline.
        inner: Vec<[f64; 2]>,
    },
}

/// A triangle mesh: points and three point indices per triangle.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Mesh {
    /// The points, `[x, y, z]`.
    pub points: Vec<[f64; 3]>,
    /// The triangles, counter-clockwise seen from outside.
    pub triangles: Vec<[u32; 3]>,
}

/// Why a kernel call gives no mesh.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum KernelFailure {
    /// The kernel rejects the call: an evaluation error of the instance.
    Rejected(String),
    /// A watchdog or work budget stopped the call: the instance stays pending and nothing is
    /// baked (ADR 0017).
    Pending,
}

/// A mesher for the solids the records describe.
pub trait Kernel {
    /// The solid of `outline` swept along local z from `levels[0]` to `levels[1]`, in the
    /// profile's local frame, the outline at (u, v, z). The crate places and rounds the points.
    ///
    /// `spec/ops.md` (Solids) fixes this mesh exactly: its points and its triangles, each list
    /// in the order the rules give. The outputDigest and baked node path hash both lists, so
    /// any other mesh, even one with the same surface, bakes differently. The crate meters the
    /// mesh against `limitOutput`, then rejects any mesh but the rules' one, then reports a
    /// placed point that is not finite (`nonFinite`).
    fn extrude(&mut self, outline: &Outline, levels: [f64; 2]) -> Result<Mesh, KernelFailure>;
}

/// The mesh `spec/ops.md` (Solids) gives for `extrude` and `block`, or None when a polygonal
/// cap has no ear (Cap triangulation). Outline point counts are bounded far below u32::MAX
/// (`limitPoints`, `spec/limits.md`).
pub(crate) fn rules(outline: &Outline, [z0, z1]: [f64; 2]) -> Option<Mesh> {
    let mut m = Mesh::default();
    match outline {
        Outline::Polygon(o) => {
            let n = o.len() as u32;
            m.points.extend(level(o, z0).chain(level(o, z1)));
            let caps = ears(o)?;
            m.triangles.extend(caps.iter().map(|&[a, b, c]| [a, c, b]));
            m.triangles.extend(caps.iter().map(|t| t.map(|i| n + i)));
            for k in 0..n {
                let k1 = (k + 1) % n;
                m.triangles.extend([[k, k1, n + k1], [k, n + k1, n + k]]);
            }
        }
        Outline::Circle { ring, centre } => {
            let n = ring.len() as u32;
            let [cu, cv] = *centre;
            m.points.extend(level(ring, z0).chain(level(ring, z1)));
            m.points.extend([[cu, cv, z0], [cu, cv, z1]]);
            let (c0, c1) = (2 * n, 2 * n + 1);
            for k in 0..n {
                let k1 = (k + 1) % n;
                m.triangles.extend([
                    [k, k1, n + k1],
                    [k, n + k1, n + k],
                    [c0, k1, k],
                    [c1, n + k, n + k1],
                ]);
            }
        }
        Outline::Hollow { outer, inner } => {
            let n = outer.len() as u32;
            m.points.extend(level(outer, z0).chain(level(outer, z1)));
            m.points.extend(level(inner, z0).chain(level(inner, z1)));
            let o = |j: u32, k: u32| j * n + k % n;
            let i = |j: u32, k: u32| 2 * n + j * n + k % n;
            for k in 0..n {
                m.triangles.extend([
                    [o(0, k), o(0, k + 1), o(1, k + 1)],
                    [o(0, k), o(1, k + 1), o(1, k)],
                    [i(0, k), i(1, k + 1), i(0, k + 1)],
                    [i(0, k), i(1, k), i(1, k + 1)],
                    [o(0, k), i(0, k + 1), o(0, k + 1)],
                    [o(0, k), i(0, k), i(0, k + 1)],
                    [o(1, k), o(1, k + 1), i(1, k + 1)],
                    [o(1, k), i(1, k + 1), i(1, k)],
                ]);
            }
        }
    }
    Some(m)
}

/// An outline's points at local z.
fn level(o: &[[f64; 2]], z: f64) -> impl Iterator<Item = [f64; 3]> + '_ {
    o.iter().map(move |&[u, v]| [u, v, z])
}

/// Cap triangulation by ear clipping (`spec/ops.md`, Cap triangulation): the list T, or None
/// when a pass finds no ear.
fn ears(o: &[[f64; 2]]) -> Option<Vec<[u32; 3]>> {
    let orient = |a: usize, b: usize, c: usize| {
        let (a, b, c) = (o[a], o[b], o[c]);
        (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
    };
    let mut r: Vec<usize> = (0..o.len()).collect();
    let mut out = Vec::new();
    while r.len() >= 3 {
        let m = r.len();
        let (s, ear) = (1..=m).find_map(|s| {
            let (a, b, c) = (r[s - 1], r[s % m], r[(s + 1) % m]);
            let clear = orient(a, b, c) > 0.0
                && !r.iter().any(|&q| {
                    q != a
                        && q != b
                        && q != c
                        && orient(a, b, q) >= 0.0
                        && orient(b, c, q) >= 0.0
                        && orient(c, a, q) >= 0.0
                });
            clear.then_some((s, [a, b, c]))
        })?;
        out.push(ear.map(|i| i as u32));
        r.remove(s % m);
    }
    Some(out)
}

// It reads spec/vectors, which only a checkout has. The package drops the path dev-dependency
// that turns `conformance` on, so the unit tests still build from it.
#[cfg(all(test, feature = "conformance"))]
mod tests {
    use super::*;
    use crate::jcs::{parse, Value};

    fn items(v: Option<&Value>) -> &[Value] {
        match v {
            Some(Value::Array(a)) => a,
            _ => &[],
        }
    }

    fn get<'a>(v: &'a Value, key: &str) -> Option<&'a Value> {
        match v {
            Value::Object(m) => m.get(key),
            _ => None,
        }
    }

    fn num(v: &Value) -> f64 {
        match v {
            Value::String(s) => s.parse().expect("a number"),
            _ => panic!("a number string"),
        }
    }

    fn pair(v: Option<&Value>) -> [f64; 2] {
        match items(v) {
            [a, b] => [num(a), num(b)],
            _ => panic!("a pair"),
        }
    }

    fn member(v: &Value, key: &str) -> f64 {
        num(get(v, key).expect(key))
    }

    /// The rectangle (x0, y0), (x1, y0), (x1, y1), (x0, y1).
    fn corners(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<[f64; 2]> {
        vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
    }

    /// The triangles of `rules` are the reference tool's in `spec/vectors/meshes.json`, for
    /// every case. Polygons are first taken as `spec/ops.md` Outlines says: a last point equal
    /// to the first dropped, a clockwise one reversed. Triangles depend only on the outline,
    /// so the frame and depth are left out.
    #[test]
    fn rules_give_the_vector_triangles() {
        let vectors = parse(include_str!("../../../spec/vectors/meshes.json")).expect("parses");
        let cases = items(get(&vectors, "cases"));
        for case in cases {
            let op = get(case, "op").expect("op");
            let outline = match get(op, "profile") {
                None => {
                    let ([x0, x1], [y0, y1]) = (pair(get(op, "x")), pair(get(op, "y")));
                    Outline::Polygon(corners(x0, y0, x1, y1))
                }
                Some(p) => match get(p, "op") {
                    Some(Value::String(k)) if k == "rectangle" => {
                        let [ou, ov] = pair(get(p, "origin"));
                        let (x, y) = (member(p, "x"), member(p, "y"));
                        Outline::Polygon(corners(ou, ov, ou + x, ov + y))
                    }
                    Some(Value::String(k)) if k == "rectangleHollow" => {
                        let (x, y, w) = (member(p, "x"), member(p, "y"), member(p, "wall"));
                        Outline::Hollow {
                            outer: corners(0.0, 0.0, x, y),
                            inner: corners(w, w, x - w, y - w),
                        }
                    }
                    Some(Value::String(k)) if k == "polygon" => {
                        let mut points: Vec<[f64; 2]> = items(get(p, "points"))
                            .iter()
                            .map(|q| pair(Some(q)))
                            .collect();
                        if points.len() > 1 && points.first() == points.last() {
                            points.pop();
                        }
                        let n = points.len();
                        let area: f64 = (0..n)
                            .map(|i| {
                                let (a, b) = (points[i], points[(i + 1) % n]);
                                a[0] * b[1] - b[0] * a[1]
                            })
                            .sum();
                        if area < 0.0 {
                            // p0, pn−1, …, p1
                            points[1..].reverse();
                        }
                        Outline::Polygon(points)
                    }
                    other => panic!("a profile the vectors do not use: {other:?}"),
                },
            };
            let mesh = rules(&outline, [0.0, 1.0]).expect("an ear");
            let want: Vec<u32> = items(get(case, "faceVertexIndices"))
                .iter()
                .map(|i| match i {
                    Value::Number(i) => *i as u32,
                    _ => panic!("an index"),
                })
                .collect();
            let got: Vec<u32> = mesh.triangles.iter().flatten().copied().collect();
            assert_eq!(got, want, "{:?}", get(case, "name"));
        }
        assert!(!cases.is_empty());
    }
}
