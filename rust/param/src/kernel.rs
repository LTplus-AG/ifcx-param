// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The seam between evaluation and a mesher (`docs/implementation.md`, Kernel seam, proposed).
//!
//! The crate turns records into kernel calls and keeps everything the spec fixes exactly: the
//! outlines (`spec/ops.md`, Outlines, with the pinned `sin` and `cos`), the placement through
//! the record's frames and the rounding of baked points. A [`Kernel`] builds the mesh of one
//! solid in its local frame. For `block`, `extrude` and `revolve` that mesh is fixed too
//! (`spec/ops.md`, Solids): the kernel must give exactly the rules' points and triangles, in
//! their order, and the crate rejects any other mesh, since the outputDigest hashes both lists.
//! Meshes decide no conformance pass (ADR 0013), so another kernel still passes the record
//! suite.
//!
//! [`spec_mesh`] and [`spec_revolve`] give those meshes, so a kernel can return them in place of
//! its own.
//!
//! Provisional: the trait has [`Kernel::extrude`] and [`Kernel::revolve`], the kernel ops the
//! slice subset emits. `difference`, `union` and clip planes join them with the boolean records,
//! with default bodies so an existing kernel keeps compiling, as `revolve` has.

pub(crate) mod polygon;

/// The kernel-steps watchdog of one instance (`spec/limits.md`, Watchdogs, a placeholder).
pub(crate) const STEPS: u64 = 10_000_000;

/// The steps left on the kernel-steps watchdog of one instance. What a step is, is the
/// implementation's: a `polygon` charges one per corner or point an ear test reads and one per
/// pair of edges its self-intersection test compares. Once a charge is refused the watchdog
/// stays spent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Steps {
    left: u64,
    spent: bool,
}

/// The watchdog tripped: the instance stays pending.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Tripped;

impl Steps {
    pub(crate) const fn new(steps: u64) -> Self {
        Self {
            left: steps,
            spent: false,
        }
    }

    /// The steps left; 0 once the watchdog is spent.
    #[cfg(test)]
    pub(crate) fn left(&self) -> u64 {
        self.left
    }

    pub(crate) fn charge(&mut self, n: u64) -> Result<(), Tripped> {
        match self.left.checked_sub(n).filter(|_| !self.spent) {
            Some(left) => {
                self.left = left;
                Ok(())
            }
            None => {
                (self.left, self.spent) = (0, true);
                Err(Tripped)
            }
        }
    }
}

/// One profile's outlines in the profile plane, as `spec/ops.md` Outlines gives them, placed by
/// the profile's own frame when it has one (Placed outlines): a kernel never sees that frame.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Outline {
    /// A polygonal outline without a hole, counter-clockwise: a `rectangle`, whose sides its own
    /// frame may turn off the axes, a `polygon` or a `block`.
    Polygon(Vec<[f64; 2]>),
    /// A `circle`: its ring of 16 points and its centre.
    Circle {
        /// The ring, point k at angle (2π × k) / 16 before the profile's own frame places it.
        ring: Vec<[f64; 2]>,
        /// The centre, the profile's `origin`, placed as the ring is.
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

impl Outline {
    /// Every outline point, outer then inner; a circle's centre is not one.
    pub(crate) fn points(&self) -> impl Iterator<Item = &[f64; 2]> {
        let (outer, inner): (&[_], &[_]) = match self {
            Self::Polygon(o) => (o, &[]),
            Self::Circle { ring, .. } => (ring, &[]),
            Self::Hollow { outer, inner } => (outer, inner),
        };
        outer.iter().chain(inner)
    }

    /// Whether every point is finite, a circle's centre included.
    pub(crate) fn is_finite(&self) -> bool {
        let centre = match self {
            Self::Circle { centre, .. } => Some(centre),
            _ => None,
        };
        self.points().chain(centre).flatten().all(|v| v.is_finite())
    }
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
    /// any other mesh, even one with the same surface, bakes differently. Before it calls the
    /// kernel, the crate places the rules' mesh, reports a point that is not finite
    /// (`nonFinite`) and counts the mesh against `limitOutput` and the per-file vertices, so
    /// none of these depends on the kernel. Then it rejects any mesh but the rules' one
    /// ([`BakeError`](crate::definition::BakeError) says which error it gives).
    fn extrude(&mut self, outline: &Outline, levels: [f64; 2]) -> Result<Mesh, KernelFailure>;

    /// The solid of `outline` turned by `angle` radians about local y, by the right-hand rule,
    /// in the profile's local frame: the outline point (u, v) at sweep angle t lies at
    /// (u cos t, v, −u sin t) (`spec/ops.md`, Revolve orientation). The crate places and rounds
    /// the points, as for [`Kernel::extrude`], and rejects any mesh but [`spec_revolve`]'s.
    ///
    /// The default body returns [`spec_revolve`], so a kernel written before `revolve` keeps
    /// compiling.
    fn revolve(&mut self, outline: &Outline, angle: f64) -> Result<Mesh, KernelFailure> {
        spec_revolve(outline, angle)
    }
}

/// The mesh [`Kernel::extrude`] must return for `outline` and `levels`: the `block` and
/// `extrude` mesh of `spec/ops.md` (Solids), in the profile's local frame, points and triangles
/// in the rules' order. A polygonal cap with no ear (Cap triangulation) gives
/// [`KernelFailure::Rejected`]; bake finds that case before it calls the kernel. The cap
/// assumes an outline that passed its tests: a `polygon` those of O7, the extent bound among
/// them, a `rectangle` or `block` a finite width and height, and any outline its profile's own
/// frame placed the extent bound of a `polygon`. Past them an orientation can overflow and the
/// cap is not the rules' one.
///
/// [`Evaluation::bake`](crate::definition::Evaluation::bake) checks every kernel mesh against
/// exactly this result with exact `f64` equality, so a kernel may return it unchanged.
///
/// ```
/// use ifcx_param::kernel::{spec_mesh, Kernel, KernelFailure, Mesh, Outline};
///
/// struct Rules;
///
/// impl Kernel for Rules {
///     fn extrude(&mut self, outline: &Outline, levels: [f64; 2]) -> Result<Mesh, KernelFailure> {
///         spec_mesh(outline, levels)
///     }
/// }
///
/// let square = Outline::Polygon(vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]);
/// let mesh = Rules.extrude(&square, [0.0, 1.0]).unwrap();
/// assert_eq!((mesh.points.len(), mesh.triangles.len()), (8, 12));
/// ```
pub fn spec_mesh(outline: &Outline, levels: [f64; 2]) -> Result<Mesh, KernelFailure> {
    rules(outline, levels).ok_or_else(|| {
        KernelFailure::Rejected("a cap with no ear (spec/ops.md, Cap triangulation)".into())
    })
}

/// The mesh `spec/ops.md` (Solids) gives for `extrude` and `block`, or None when a polygonal
/// cap has no ear (Cap triangulation). Outline point counts are bounded far below u32::MAX
/// (`limitPoints`, `spec/limits.md`).
fn rules(outline: &Outline, [z0, z1]: [f64; 2]) -> Option<Mesh> {
    let mut m = Mesh::default();
    match outline {
        Outline::Polygon(o) => {
            let n = o.len() as u32;
            m.points.extend(level(o, z0).chain(level(o, z1)));
            // Unmetered. Bake meshes only records evaluation made, whose clipping evaluation
            // already charged and which costs the same here, since it is deterministic; a
            // direct caller of `spec_mesh` gets no watchdog.
            let caps = polygon::ears(o, &mut Steps::new(u64::MAX)).ok()?;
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

/// The mesh [`Kernel::revolve`] must return for `outline` and `angle`: the `revolve` mesh of
/// `spec/ops.md` (Solids), in the profile's local frame, with the sweep segments of
/// Tessellation and the pinned `sin` and `cos`. An `angle` outside (0, 2π] and a partial turn's
/// polygonal cap with no ear give [`KernelFailure::Rejected`]. Evaluation finds a bad angle and a `polygon`
/// with no ear (O7). A full turn builds no caps, so no cap is clipped (Cap triangulation, ruled
/// 2026-12-11). A partial turn's cap with no ear, of a `rectangle` or of a `polygon` its own
/// frame placed, fails evaluation with `capTriangulation` at the profile (#57).
///
/// ```
/// use ifcx_param::kernel::{spec_revolve, Outline};
///
/// let square = Outline::Polygon(vec![[1.0, 0.0], [2.0, 0.0], [2.0, 1.0], [1.0, 1.0]]);
/// let quarter = spec_revolve(&square, std::f64::consts::FRAC_PI_2).unwrap();
/// // 8 segments, so 9 rings of 4 points; 2 triangles per segment and edge, 2 per cap.
/// assert_eq!((quarter.points.len(), quarter.triangles.len()), (36, 68));
/// ```
pub fn spec_revolve(outline: &Outline, angle: f64) -> Result<Mesh, KernelFailure> {
    let m = segments(angle).ok_or_else(|| {
        KernelFailure::Rejected("a revolve angle outside (0, 360 deg] (spec/ops.md, Solids)".into())
    })?;
    revolve_rules(outline, angle, m).ok_or_else(|| {
        KernelFailure::Rejected("a cap with no ear (spec/ops.md, Cap triangulation)".into())
    })
}

/// The points [`spec_mesh`] gives `outline`.
pub(crate) fn spec_mesh_points(outline: &Outline) -> usize {
    match outline {
        Outline::Polygon(o) => 2 * o.len(),
        Outline::Circle { ring, .. } => 2 * ring.len() + 2,
        Outline::Hollow { outer, inner } => 2 * (outer.len() + inner.len()),
    }
}

/// The points [`spec_revolve`] gives `outline` at `angle`, which is in (0, 2π]: a full turn
/// shares ring 0 as its last ring and has no caps.
pub(crate) fn spec_revolve_points(outline: &Outline, angle: f64) -> usize {
    let full = angle == std::f64::consts::TAU;
    let rings = segments(angle).map_or(0, |m| m as usize) + usize::from(!full);
    match outline {
        Outline::Polygon(o) => rings * o.len(),
        Outline::Circle { ring, .. } => rings * ring.len() + if full { 0 } else { 2 },
        Outline::Hollow { outer, inner } => rings * (outer.len() + inner.len()),
    }
}

/// The sweep segments of a `revolve` of `angle` (`spec/ops.md`, Tessellation):
/// 8 × ceil(angle / (π / 2)), or None when `angle` is outside (0, 2π].
pub(crate) fn segments(angle: f64) -> Option<u32> {
    use std::f64::consts::{FRAC_PI_2, TAU};
    // A NaN angle fails both comparisons. The quotient is at most 4, so the cast is exact.
    (angle > 0.0 && angle <= TAU).then(|| 8 * (angle / FRAC_PI_2).ceil() as u32)
}

/// The mesh `spec/ops.md` (Solids) gives for `revolve` with `m` sweep segments, or None when a
/// polygonal cap has no ear.
fn revolve_rules(outline: &Outline, angle: f64, m: u32) -> Option<Mesh> {
    let (outer, inner) = match outline {
        Outline::Polygon(o) | Outline::Circle { ring: o, .. } => (o, None),
        Outline::Hollow { outer, inner } => (outer, Some(inner)),
    };
    // A full turn shares ring 0 as ring m.
    let full = angle == std::f64::consts::TAU;
    let rings = if full { m } else { m + 1 };
    // Ring j at tj = (a × j) / m, j = 0 to m.
    let turns: Vec<[f64; 2]> = (0..=m)
        .map(|j| {
            let t = (angle * f64::from(j)) / f64::from(m);
            [crate::math::cos(t), crate::math::sin(t)]
        })
        .collect();
    let turn = |[u, v]: [f64; 2], j: u32| {
        let [c, s] = turns[j as usize];
        [u * c, v, -(u * s)]
    };
    let n = outer.len() as u32;
    let o = |j: u32, k: u32| (j % rings) * n + k % n;
    let i = |j: u32, k: u32| rings * n + (j % rings) * n + k % n;
    let surfaces = if inner.is_some() { 2 } else { 1 };
    let mut mesh = Mesh {
        points: Vec::with_capacity((surfaces * rings * n + 2) as usize),
        triangles: Vec::with_capacity((2 * surfaces * (m + 2) * n) as usize),
    };
    for surface in std::iter::once(outer).chain(inner) {
        for j in 0..rings {
            mesh.points.extend(surface.iter().map(|&p| turn(p, j)));
        }
    }
    for j in 0..m {
        for k in 0..n {
            mesh.triangles.extend([
                [o(j, k), o(j + 1, k), o(j + 1, k + 1)],
                [o(j, k), o(j + 1, k + 1), o(j, k + 1)],
            ]);
            if inner.is_some() {
                mesh.triangles.extend([
                    [i(j, k), i(j + 1, k + 1), i(j + 1, k)],
                    [i(j, k), i(j, k + 1), i(j + 1, k + 1)],
                ]);
            }
        }
    }
    if full {
        return Some(mesh);
    }
    match outline {
        Outline::Hollow { .. } => {
            for k in 0..n {
                mesh.triangles.extend([
                    [o(0, k), o(0, k + 1), i(0, k + 1)],
                    [o(0, k), i(0, k + 1), i(0, k)],
                    [o(m, k), i(m, k + 1), o(m, k + 1)],
                    [o(m, k), i(m, k), i(m, k + 1)],
                ]);
            }
        }
        Outline::Circle { centre, .. } => {
            let (cs, ce) = (rings * n, rings * n + 1);
            mesh.points.extend([turn(*centre, 0), turn(*centre, m)]);
            for k in 0..n {
                mesh.triangles
                    .extend([[cs, o(0, k), o(0, k + 1)], [ce, o(m, k + 1), o(m, k)]]);
            }
        }
        Outline::Polygon(_) => {
            // Unmetered, as in `rules`.
            let caps = polygon::ears(outer, &mut Steps::new(u64::MAX)).ok()?;
            mesh.triangles
                .extend(caps.iter().map(|t| t.map(|a| o(0, a))));
            mesh.triangles
                .extend(caps.iter().map(|&[a, b, c]| [o(m, a), o(m, c), o(m, b)]));
        }
    }
    Some(mesh)
}

/// An outline's points at local z.
fn level(o: &[[f64; 2]], z: f64) -> impl Iterator<Item = [f64; 3]> + '_ {
    o.iter().map(move |&[u, v]| [u, v, z])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_counted_points_are_those_of_the_mesh() {
        let square = |a: f64, b: f64| vec![[a, a], [b, a], [b, b], [a, b]];
        let outlines = [
            Outline::Polygon(square(1.0, 4.0)),
            Outline::Circle {
                ring: square(1.0, 4.0),
                centre: [2.5, 2.5],
            },
            Outline::Hollow {
                outer: square(1.0, 4.0),
                inner: square(2.0, 3.0),
            },
        ];
        for o in &outlines {
            let mesh = spec_mesh(o, [0.0, 1.0]).unwrap();
            assert_eq!(spec_mesh_points(o), mesh.points.len());
            for angle in [0.1, 2.0, std::f64::consts::PI, std::f64::consts::TAU] {
                let mesh = spec_revolve(o, angle).unwrap();
                assert_eq!(spec_revolve_points(o, angle), mesh.points.len(), "{angle}");
            }
        }
    }
}
