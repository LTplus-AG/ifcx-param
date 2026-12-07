// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The seam between evaluation and a mesher (`docs/implementation.md`, Kernel seam, proposed).
//!
//! The crate turns records into kernel calls and keeps everything the spec fixes exactly: the
//! outlines (`spec/ops.md`, Outlines, with the pinned `sin` and `cos`), the placement through
//! the record's frames and the rounding of baked points. A [`Kernel`] builds the mesh of one
//! solid in its local frame. Meshes decide no conformance pass (ADR 0013), so another kernel
//! still passes the record suite.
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
    /// The mesh must be closed, each triangle counter-clockwise seen from outside, and not
    /// empty. The crate checks only that it is not empty, that every index names a point, that
    /// every placed point is finite (`nonFinite`), and that the instance's meshes stay within
    /// `limitOutput`.
    fn extrude(&mut self, outline: &Outline, levels: [f64; 2]) -> Result<Mesh, KernelFailure>;
}
