// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The seam between evaluation and a boolean kernel (`docs/implementation.md`, Kernel seam), and
//! the mesh rules bake applies itself.
//!
//! `spec/ops.md` (Solids) fixes the mesh of every `block`, `extrude` and `revolve`, points and
//! triangles in order, so the crate makes those meshes and calls no kernel for them (ruled
//! 2026-12-21, ADR 0005). A [`Kernel`] gives the mesh of a `difference` or a `union`, which no
//! rule fixes. It decides no conformance pass (ADR 0013).

use std::borrow::Cow;

pub(crate) mod polygon;

/// The kernel-steps watchdog of one instance (`spec/limits.md`, Watchdogs, a placeholder).
pub(crate) const STEPS: u64 = 10_000_000;

/// The steps left on the kernel-steps watchdog of one instance. What a step is, is the
/// implementation's: a polygonal outline charges one per corner or point an ear test reads, four
/// in the exact search that follows one without an ear, and one per pair of edges its
/// self-intersection test compares, that of its placed outline too. Once a charge is refused the
/// watchdog stays spent.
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

    /// No watchdog, for the ears of a rectangle or ears clipped again at bake. Evaluation charges
    /// a `polygon`'s clipping once. Bake clips its record and every copy a boolean holds, each for
    /// what evaluation charged, and `limitOutput` bounds the copies by the points of their meshes.
    pub(crate) const fn unmetered() -> Self {
        Self::new(u64::MAX)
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
/// the profile's own frame when it has one (Placed outlines).
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Outline {
    /// A polygonal outline without a hole, counter-clockwise: a `block`, or a `rectangle` or
    /// `polygon` without its own frame.
    Polygon(Vec<[f64; 2]>),
    /// A `rectangle` or `polygon` its own frame has placed, with the cap triangulated before the
    /// frame did (Cap triangulation). The placed points are never triangulated again: rounding in
    /// the placement can leave them with other ears, or none.
    PlacedPolygon {
        /// The placed outline, counter-clockwise.
        points: Vec<[f64; 2]>,
        /// The triangle list T, as indices into `points`; empty for a full turn, which has no
        /// caps.
        cap: Vec<[u32; 3]>,
    },
    /// A `circle`: its ring of 32 points and its centre.
    Circle {
        /// The ring, point k at angle (2π × k) / 32 before the profile's own frame places it.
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
            Self::Polygon(o) | Self::PlacedPolygon { points: o, .. } => (o, &[]),
            Self::Circle { ring, .. } => (ring, &[]),
            Self::Hollow { outer, inner } => (outer, inner),
        };
        outer.iter().chain(inner)
    }

    /// Whether a `revolve` has a solid for the outline (`spec/ops.md`, Ops): no point is at x < 0,
    /// and not every point of the outer outline is on the axis.
    pub(crate) fn revolves(&self) -> bool {
        let outer = match self {
            Self::Polygon(o) | Self::PlacedPolygon { points: o, .. } => o,
            Self::Circle { ring: o, .. } | Self::Hollow { outer: o, .. } => o,
        };
        self.points().all(|&[u, _]| u >= 0.0) && outer.iter().any(|&[u, _]| u > 0.0)
    }

    /// The triangle list T of a polygonal cap (`spec/ops.md`, Cap triangulation), or None when
    /// no ear is found, a placed outline's `cap` does not hold n - 2 triangles of its n points,
    /// or the outline is not a polygonal one.
    pub(crate) fn cap(&self) -> Option<Cow<'_, [[u32; 3]]>> {
        match self {
            Self::Polygon(o) => polygon::ears(o, &mut Steps::unmetered())
                .ok()
                .map(Cow::Owned),
            Self::PlacedPolygon { points, cap } => {
                let n = points.len();
                let inside = cap.iter().flatten().all(|&i| (i as usize) < n);
                (cap.len() + 2 == n && inside).then_some(Cow::Borrowed(cap))
            }
            _ => None,
        }
    }

    /// [`Outline::cap`], or no triangles when there is none, which evaluation reports.
    pub(crate) fn ears(&self) -> polygon::Cap {
        self.cap().map(Cow::into_owned).unwrap_or_default()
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
    /// The kernel rejects the boolean, with its reason: `kernelBoolean`, an evaluation error of
    /// the instance. A result the kernel knows to be degraded, such as a plain merge in place of
    /// a union, and one that a failure left empty are rejections too (ADR 0004).
    Rejected(String),
    /// The kernel's work budget or a watchdog stopped the call: the instance stays pending and
    /// nothing is baked (ADR 0017). A trip is never a rejection.
    Pending,
}

/// A kernel for the boolean ops, `difference` and `union` (`spec/ops.md`, Geometry calls).
///
/// Bake makes one call for each boolean, an inner one before the one that holds it. It makes none for
/// a `difference` whose first operand is empty or where at most one operand is left. The operands are meshes in the object's frame, in
/// metres, each already placed through its own op's frames, and the result is in that frame too: no
/// other frame moves it. Their points are finite and not rounded. The result of an inner boolean is
/// an operand of the outer one as the kernel gave it, and only the outermost result is rounded, to
/// 10^-6 (provisional, Annex C item 132). Bake passes no empty operand, and no supplied mesh of a
/// `mesh` op, whose triangles need not enclose anything.
///
/// An operand from a `block`, `extrude` or `revolve` is a closed mesh by the rules of `spec/ops.md`
/// (Solids), its triangles counter-clockwise seen from outside, each edge shared by two of them through
/// the same two points. A `revolve` whose outline touches the axis has one point there, which can join
/// parts of the mesh that share nothing else, and a profile's own frame can round points so that an edge
/// on the axis belongs to four triangles. Its triangles have three corners at three places, but
/// placing can bring points together, and triangles then lose their area or turn over, where the
/// coordinates cannot hold it. A kernel must take such operands. One from an inner boolean is as the
/// kernel made it.
///
/// A result may be empty, which is a success. Its triangles index its points and are
/// counter-clockwise seen from outside. It should be closed. Its points and triangles, and their
/// order, are the kernel's own. Bake does not trust it: an index past the points or a point that is
/// not finite is `kernelBoolean`, and its points and triangles count against `limitOutput`. Bake tests
/// nothing else. It bakes an open mesh, one wound the wrong way and triangles without area as they
/// are, and it cannot see that a failure left a result empty or that it is a plain merge. The kernel
/// has to reject what it knows to be degraded itself. An informational note on a result it keeps is
/// not a failure.
///
/// A kernel's work budget is per call. The trait gives no sign when an instance starts, and one instance
/// can make many calls, so a kernel that is kept from one bake to the next cannot tell them apart. It
/// starts a new budget with each call and answers [`KernelFailure::Pending`] when that call spends it. A
/// host that wants a bound for a whole instance sets it outside the trait, around
/// [`Evaluation::bake`](crate::definition::Evaluation::bake) or around each item of
/// [`FileRun::evaluate`](crate::definition::FileRun::evaluate).
///
/// ```
/// use ifcx_param::kernel::{Kernel, KernelFailure, Mesh};
///
/// /// For a host that has no boolean kernel.
/// struct NoBooleans;
///
/// impl Kernel for NoBooleans {
///     fn difference(&mut self, _: &Mesh, _: &[Mesh]) -> Result<Mesh, KernelFailure> {
///         Err(KernelFailure::Rejected("no boolean kernel".into()))
///     }
///
///     fn union(&mut self, _: &[Mesh]) -> Result<Mesh, KernelFailure> {
///         Err(KernelFailure::Rejected("no boolean kernel".into()))
///     }
/// }
/// ```
pub trait Kernel {
    /// `first` minus each of `others`, at least one, in `of` order.
    fn difference(&mut self, first: &Mesh, others: &[Mesh]) -> Result<Mesh, KernelFailure>;

    /// The union of `operands`, at least two, in `of` order without the supplied meshes, which the
    /// crate appends to the result of the outermost boolean itself.
    fn union(&mut self, operands: &[Mesh]) -> Result<Mesh, KernelFailure>;
}

/// The mesh `spec/ops.md` (Solids) gives for `extrude` and `block`, in the profile's local frame,
/// or None when the outline has no [`Outline::cap`], which evaluation reports before bake. Outline
/// point counts are bounded far below u32::MAX (`limitPoints`, `spec/limits.md`).
pub(crate) fn spec_mesh(outline: &Outline, [z0, z1]: [f64; 2]) -> Option<Mesh> {
    let mut m = Mesh::default();
    match outline {
        Outline::Polygon(o) | Outline::PlacedPolygon { points: o, .. } => {
            let n = o.len() as u32;
            m.points.extend(level(o, z0).chain(level(o, z1)));
            let caps = outline.cap()?;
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

/// The points [`spec_mesh`] gives `outline`.
pub(crate) fn spec_mesh_points(outline: &Outline) -> usize {
    match outline {
        Outline::Polygon(o) | Outline::PlacedPolygon { points: o, .. } => 2 * o.len(),
        Outline::Circle { ring, .. } => 2 * ring.len() + 2,
        Outline::Hollow { outer, inner } => 2 * (outer.len() + inner.len()),
    }
}

/// Whether an outline point lies on the axis of a `revolve`: exactly, a `-0` included. No test of a
/// placed outline has a tolerance.
fn on_axis([u, _]: &[f64; 2]) -> bool {
    *u == 0.0
}

/// The points [`spec_revolve`] gives `outline` at `angle`, which is in (0, 2π]: a full turn
/// shares ring 0 as its last ring and has no caps, and a point on the axis is in ring 0 only.
pub(crate) fn spec_revolve_points(outline: &Outline, angle: f64) -> usize {
    let full = angle == std::f64::consts::TAU;
    let rings = segments(angle).map_or(0, |m| m as usize) + usize::from(!full);
    let poles = outline.points().filter(|p| on_axis(p)).count();
    let swept = outline.points().count() - poles;
    let centres = match outline {
        Outline::Circle { .. } if !full => 2,
        _ => 0,
    };
    rings * swept + poles + centres
}

/// The sweep segments of a `revolve` of `angle` (`spec/ops.md`, Tessellation):
/// 8 × ceil(angle / (π / 2)), or None when `angle` is outside (0, 2π].
pub(crate) fn segments(angle: f64) -> Option<u32> {
    use std::f64::consts::{FRAC_PI_2, TAU};
    // A NaN angle fails both comparisons. The quotient is at most 4, so the cast is exact.
    (angle > 0.0 && angle <= TAU).then(|| 8 * (angle / FRAC_PI_2).ceil() as u32)
}

/// The mesh `spec/ops.md` (Solids) gives for `revolve`, in the profile's local frame: the outline
/// point (u, v) at sweep angle t lies at (u cos t, v, −u sin t). None for an `angle` outside
/// (0, 2π] and, in a partial turn, as for [`spec_mesh`]; evaluation reports both before bake. A full
/// turn builds no caps, so none is clipped or read (ruled 2026-12-11). A point on the axis is one
/// point of the mesh. A side triangle that would have it twice is left out, and so is a cap triangle
/// with all three corners there, in both caps (Annex C item 179).
pub(crate) fn spec_revolve(outline: &Outline, angle: f64) -> Option<Mesh> {
    let m = segments(angle)?;
    let (outer, inner) = match outline {
        Outline::Polygon(o)
        | Outline::PlacedPolygon { points: o, .. }
        | Outline::Circle { ring: o, .. } => (o, None),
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
    let sides = 2 * (m + 2) * n * if inner.is_some() { 2 } else { 1 };
    let mut mesh = Mesh {
        points: Vec::with_capacity(spec_revolve_points(outline, angle)),
        triangles: Vec::with_capacity(sides as usize),
    };
    // Every ring of a surface, a point on the axis in ring 0 only; the surface's index of it.
    let mut sweep = |surface: &[[f64; 2]]| {
        let first = mesh.points.len() as u32;
        mesh.points.extend(surface.iter().map(|&p| turn(p, 0)));
        // Each point's place among those a later ring holds, None on the axis.
        let mut swept = 0;
        let places: Vec<Option<u32>> = surface
            .iter()
            .map(|p| {
                (!on_axis(p)).then(|| {
                    swept += 1;
                    swept - 1
                })
            })
            .collect();
        for j in 1..rings {
            let ring = surface.iter().filter(|p| !on_axis(p));
            mesh.points.extend(ring.map(|&p| turn(p, j)));
        }
        move |j: u32, k: u32| match (j % rings, places[(k % n) as usize]) {
            (0, _) | (_, None) => first + k % n,
            (j, Some(place)) => first + n + (j - 1) * swept + place,
        }
    };
    let o = sweep(outer);
    let i = inner.map(|surface| sweep(surface));
    // Two corners of a side triangle are one point only where that point is on the axis.
    let mut side = |[a, b, c]: [u32; 3]| {
        if a != b && b != c && a != c {
            mesh.triangles.push([a, b, c]);
        }
    };
    for j in 0..m {
        for k in 0..n {
            side([o(j, k), o(j + 1, k), o(j + 1, k + 1)]);
            side([o(j, k), o(j + 1, k + 1), o(j, k + 1)]);
            if let Some(i) = &i {
                side([i(j, k), i(j + 1, k + 1), i(j + 1, k)]);
                side([i(j, k), i(j, k + 1), i(j + 1, k + 1)]);
            }
        }
    }
    if full {
        return Some(mesh);
    }
    // A circle's centre, turned to both ends of the sweep.
    let centres = mesh.points.len() as u32;
    if let Outline::Circle { centre, .. } = outline {
        mesh.points.extend([turn(*centre, 0), turn(*centre, m)]);
    }
    // A cap triangle with these three outline points as corners, unless all are on the axis.
    let mut cap = |corners: [&[f64; 2]; 3], t: [u32; 3]| {
        if !corners.into_iter().all(on_axis) {
            mesh.triangles.push(t);
        }
    };
    match outline {
        Outline::Hollow { outer, inner } => {
            let i = i?;
            for k in 0..n {
                let ends = |surface: &'_ [[f64; 2]]| [k, (k + 1) % n].map(|k| surface[k as usize]);
                let ([p, p1], [q, q1]) = (ends(outer), ends(inner));
                cap([&p, &p1, &q1], [o(0, k), o(0, k + 1), i(0, k + 1)]);
                cap([&p, &q1, &q], [o(0, k), i(0, k + 1), i(0, k)]);
                cap([&p, &q1, &p1], [o(m, k), i(m, k + 1), o(m, k + 1)]);
                cap([&p, &q, &q1], [o(m, k), i(m, k), i(m, k + 1)]);
            }
        }
        Outline::Circle { ring, centre } => {
            for k in 0..n {
                let (p, p1) = (&ring[k as usize], &ring[((k + 1) % n) as usize]);
                cap([centre, p, p1], [centres, o(0, k), o(0, k + 1)]);
                cap([centre, p1, p], [centres + 1, o(m, k + 1), o(m, k)]);
            }
        }
        Outline::Polygon(points) | Outline::PlacedPolygon { points, .. } => {
            let caps = outline.cap()?;
            let corners = |t: &[u32; 3]| t.map(|k| &points[k as usize]);
            for t in caps.iter() {
                cap(corners(t), t.map(|a| o(0, a)));
            }
            for t in caps.iter() {
                let [a, b, c] = *t;
                cap(corners(t), [o(m, a), o(m, c), o(m, b)]);
            }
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
            Outline::PlacedPolygon {
                points: square(1.0, 4.0),
                cap: vec![[0, 1, 2], [0, 2, 3]],
            },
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

    /// A cap triangle with its three corners on the axis has no area and is left out of both caps.
    #[test]
    fn no_cap_triangle_lies_on_the_axis() {
        let points = vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0], [0.0, 0.5]];
        let placed = |cap| Outline::PlacedPolygon {
            points: points.clone(),
            cap,
        };
        let outline = placed(vec![[0, 1, 2], [0, 2, 3], [0, 3, 4]]);
        let mesh = spec_revolve(&outline, 1.0).unwrap();
        // 8 segments: one side triangle at each of two edges, two at the third; two in each cap.
        assert_eq!(mesh.triangles.len(), 8 * 4 + 2 * 2);
        let poles = |t: &[u32; 3]| t.iter().all(|k| [0, 3, 4].contains(k));
        assert!(!mesh.triangles.iter().any(poles));
    }

    /// A point on the axis, `-0` too, is one point of the mesh. An edge there gives no side
    /// triangle, an edge that ends there one for each segment, and one near the axis its two.
    #[test]
    fn a_point_on_the_axis_is_one_point() {
        use std::f64::consts::{FRAC_PI_2, TAU};
        let square = |u: f64| Outline::Polygon(vec![[u, 0.0], [1.0, 0.0], [1.0, 1.0], [u, 1.0]]);
        let cone = |u: f64| Outline::Polygon(vec![[u, 0.0], [1.0, -1.0], [1.0, 1.0]]);
        for (outline, angle, points, triangles) in [
            (square(0.0), TAU, 66, 128),
            (square(-0.0), TAU, 66, 128),
            (square(0.0), FRAC_PI_2, 20, 36),
            (square(1e-300), TAU, 128, 256),
            (cone(0.0), TAU, 65, 128),
            (cone(1e-300), TAU, 96, 192),
        ] {
            let mesh = spec_revolve(&outline, angle).unwrap();
            assert_eq!(spec_revolve_points(&outline, angle), points, "{outline:?}");
            assert_eq!(
                (mesh.points.len(), mesh.triangles.len()),
                (points, triangles),
                "{outline:?}"
            );
            let last = mesh.triangles.iter().flatten().max();
            assert_eq!(last, Some(&(points as u32 - 1)), "{outline:?}");
        }
    }

    /// A 90 deg turn has 8 segments, so 9 rings of 4 points, 2 triangles per segment and edge and
    /// 2 per cap; a full turn has 32 rings and no caps.
    #[test]
    fn a_revolve_has_the_rings_of_its_segments() {
        use std::f64::consts::{FRAC_PI_2, TAU};
        let square = Outline::Polygon(vec![[1.0, 0.0], [2.0, 0.0], [2.0, 1.0], [1.0, 1.0]]);
        for (angle, points, triangles) in [(FRAC_PI_2, 36, 68), (TAU, 128, 256)] {
            let mesh = spec_revolve(&square, angle).unwrap();
            assert_eq!(
                (mesh.points.len(), mesh.triangles.len()),
                (points, triangles)
            );
        }
        for angle in [0.0, -1.0, 6.283185307179587, f64::NAN] {
            assert_eq!(spec_revolve(&square, angle), None, "{angle}");
        }
    }

    /// An outline without its cap has no mesh, rather than an open one: one with no ear, and a
    /// placed one that does not bring n - 2 triangles of its points. A full turn, which has no
    /// caps, needs none.
    #[test]
    fn an_outline_needs_its_cap() {
        let line = Outline::Polygon(vec![[0.0, 0.0], [1.0, 0.0], [2.0, 0.0]]);
        assert_eq!(spec_mesh(&line, [0.0, 1.0]), None);
        let placed = |cap: &[[u32; 3]]| Outline::PlacedPolygon {
            points: vec![[1.0, 0.0], [2.0, 0.0], [2.0, 1.0], [1.0, 1.0]],
            cap: cap.to_vec(),
        };
        let whole = placed(&[[0, 1, 2], [0, 2, 3]]);
        assert!(spec_mesh(&whole, [0.0, 1.0]).is_some() && spec_revolve(&whole, 1.0).is_some());
        for cap in [&[][..], &[[0, 1, 2]], &[[0, 1, 2], [0, 2, 4]]] {
            let outline = placed(cap);
            assert_eq!(spec_mesh(&outline, [0.0, 1.0]), None, "{cap:?}");
            assert_eq!(spec_revolve(&outline, 1.0), None, "{cap:?}");
        }
        assert!(spec_revolve(&placed(&[]), std::f64::consts::TAU).is_some());
    }

    /// Points rounded off a slanted line: turned over, the outline has no ear by binary64 orients,
    /// and the search with exact ones finds the same triangles. A frame that turns it over keeps
    /// the cap found before (`every_turn_of_a_section_meshes` in `tests/polygon.rs`).
    #[test]
    fn a_wedge_turned_over_needs_exact_orients() {
        let ears = |o: &[[f64; 2]]| Outline::Polygon(o.to_vec()).ears();
        for wedge in [
            [[0.0, 0.0], [0.5, 0.3], [1.0, 0.6], [1.5, 0.9], [-0.4, 0.0]],
            [[0.0, 0.0], [0.5, 0.6], [1.0, 1.2], [1.5, 1.8], [-0.3, 0.0]],
        ] {
            let mut turned = wedge.map(|[u, v]| [u, -v]);
            turned[1..].reverse();
            assert_eq!(ears(&wedge), [[1, 2, 3], [0, 1, 3], [0, 3, 4]]);
            // A rectangle's cap has the first search alone.
            assert!(polygon::rectangle_cap(&turned, &mut Steps::unmetered()).is_err());
            assert_eq!(ears(&turned), [[0, 1, 2], [2, 3, 4], [0, 2, 4]]);
        }
    }
}
