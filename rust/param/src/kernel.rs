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
//! [`spec_mesh`] gives that mesh, so a kernel can return it in place of its own.
//!
//! Provisional: the trait has one method, [`Kernel::extrude`], the only kernel op the slice
//! subset emits. `difference`, `union` and clip planes join it with the boolean records, with
//! default bodies so an existing kernel keeps compiling.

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

/// One profile's outlines in the profile plane, as `spec/ops.md` Outlines gives them.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Outline {
    /// A polygonal outline without a hole, counter-clockwise: a `rectangle`, a `polygon` or a
    /// `block`.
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

/// The mesh [`Kernel::extrude`] must return for `outline` and `levels`: the `block` and
/// `extrude` mesh of `spec/ops.md` (Solids), in the profile's local frame, points and triangles
/// in the rules' order. A polygonal cap with no ear (Cap triangulation) gives
/// [`KernelFailure::Rejected`]; bake finds that case before it calls the kernel. The cap
/// assumes an outline that passed the polygon tests of O7, the extent bound among them: past
/// it, an orientation can overflow and the cap is not the rules' one.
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

/// An outline's points at local z.
fn level(o: &[[f64; 2]], z: f64) -> impl Iterator<Item = [f64; 3]> + '_ {
    o.iter().map(move |&[u, v]| [u, v, z])
}
