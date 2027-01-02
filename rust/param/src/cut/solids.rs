// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The cut itself (`spec/cuts.md`, The cut): the stored meshes of a host's parts minus the stored voids of its
//! openings. Everything that can be refused without a kernel is refused before the first call.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::definition::{
    append, baked, checked_mesh, mesh_digest, stored_bytes, utf16_cmp, utf16_order, Bake,
    BakeError, BakedChild, Budget, Cut,
};
use crate::jcs::{write_number, write_string, Length};
use crate::kernel::{Kernel, KernelFailure, Mesh};

/// Canonical bytes of the `cuts` array. Count through the JCS writers without
/// building a JSON tree or copying a path for every void that uses it.
#[derive(Default)]
pub(crate) struct StampSize(u64);

impl StampSize {
    pub(crate) fn add(
        &mut self,
        child: &str,
        name: &str,
        digest: &str,
        transform: &[[f64; 4]; 4],
    ) -> Result<(), CutError> {
        const MAX: u64 = 4 * 1024 * 1024;
        // First entry pays for both brackets. Later entries pay for a comma.
        let mut bytes = Length(self.0 + if self.0 == 0 { 2 } else { 1 });
        bytes.0 += r#"{"child":,"digest":,"transform":,"void":}"#.len() as u64;
        for value in [child, name, digest] {
            if value.len() as u64 > MAX.saturating_sub(bytes.0) {
                return Err(CutError::LimitBytes);
            }
            write_string(&mut bytes, value);
        }
        // Matrix and four rows, each with two brackets and three commas.
        bytes.0 += 5 * 5;
        // A cell that is not finite has no canonical bytes. It is refused after this, as `voidPlacement`.
        for &cell in transform.iter().flatten().filter(|cell| cell.is_finite()) {
            write_number(&mut bytes, cell).map_err(|_| CutError::NonFinite)?;
        }
        if bytes.0 > MAX {
            return Err(CutError::LimitBytes);
        }
        self.0 = bytes.0;
        Ok(())
    }
}

/// `limitCutPairs` (`spec/limits.md`): a triangle of a part with one of a void, over all parts and voids of a host.
const MAX_PAIRS: u64 = 20_000_000;
/// `limitCutWork` (`spec/limits.md`): the work of the kernel calls of a host, counted before the first.
const MAX_WORK: u64 = 40_000_000;
/// The units of each triangle of a solid and its voids, which are most of a small cut.
const PER_TRIANGLE: u64 = 200;
/// Boxes of two voids this far apart or less, in metres, count as near in `limitCutWork`.
const TOGETHER: f64 = 0.0001;
/// How near a face of a void may come to a face of the host, in metres: 1 mm, less what rounding can take from it. A stored
/// coordinate is off by 0.5 x 10^-6 at most, so a point by 0.87 x 10^-6 in any direction, and there are two surfaces.
const NEAR: f64 = 0.001 - 0.000_002;
/// How much a face of a void may rise over a face of the host and still lie along it: 1 in 10.
const ALONG: f64 = 0.1;
/// How wide what two faces share has to be, in metres, for one to be over the other. Faces that only touch at an edge
/// share the width of a rounding.
const OVERLAP: f64 = 0.000_02;
/// How far the axes of a placement may be from unit length and from a right angle.
const UPRIGHT: f64 = 1e-6;

/// A void of an opening, as a host is cut with it.
#[derive(Debug, Clone)]
pub struct HostVoid<'a> {
    /// What the stamp says of it: the opening, the name of the void, its digest and its place in the host.
    pub cut: Cut,
    /// The stored mesh of the void, in the frame of the opening.
    pub mesh: &'a Mesh,
}

/// A connected solid of a part, and the places of the voids whose boxes reach it.
type Reached = (Mesh, Vec<usize>);
/// A part by its name, with its solids.
type Planned<'a> = (&'a String, &'a Mesh, Vec<Reached>);

/// A host that is cut ([`cut_host`]).
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct CutHost {
    /// Every baked child of the host by name: for each `Body` its uncut `BodyBase`, invisible, and the cut `Body`, which
    /// is missing where nothing is left of it, and the others as they were.
    pub children: BTreeMap<String, BakedChild>,
    /// The `base` of the stamp: each `BodyBase` child to its digest.
    pub base: BTreeMap<String, String>,
    /// The `cuts` of the stamp, in order.
    pub cuts: Vec<Cut>,
}

/// Why a host is not cut. Nothing is written then (`spec/cuts.md`, Recutting).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum CutError {
    /// `duplicateCut`: a pair of opening and void is given twice, and a stamp names each once.
    Duplicate {
        /// The node path of the opening.
        child: String,
        /// The name of its void child.
        void: String,
    },
    /// `voidPlacement`: the opening does not stand upright in its host.
    Placement {
        /// The node path of the opening.
        child: String,
    },
    /// `voidOvershoot`: a face of the void lies on a face of the host, or less than 1 mm from it.
    Overshoot {
        /// The node path of the opening.
        child: String,
        /// The name of its void child.
        void: String,
        /// The part of the host, as the cut was given it.
        part: String,
    },
    /// `limitCutBytes`: a canonical cut stamp over 4 MiB.
    LimitBytes,
    /// `limitCutPairs`: more than 20,000,000 pairs of triangles.
    LimitPairs,
    /// `limitCutWork`: the kernel calls of the host are more than 40,000,000 units of work.
    LimitWork,
    /// `limitOutput`, over the points the cut reads and makes and the bytes it stores.
    LimitOutput,
    /// `nonFinite`: a point of the void or of the cut part is not finite once it is placed or rounded.
    NonFinite,
    /// `kernelBoolean`: the kernel rejected the cut of a part, or gave a mesh that is none.
    Rejected {
        /// The part of the host.
        part: String,
        /// The kernel's reason.
        reason: String,
    },
    /// The work budget of the kernel ended the cut of a part, or a limit of the file the cut before it: the host is
    /// pending.
    Pending {
        /// The part of the host, `#` for a limit of the file.
        part: String,
    },
    /// An invalid mesh, or a digest that does not identify the supplied void.
    Input(String),
}

impl CutError {
    /// The registry code (`spec/error-codes.md`); none for a pending host or invalid input.
    pub fn code(&self) -> Option<&'static str> {
        Some(match self {
            Self::Duplicate { .. } => "duplicateCut",
            Self::Placement { .. } => "voidPlacement",
            Self::Overshoot { .. } => "voidOvershoot",
            Self::LimitBytes => "limitCutBytes",
            Self::LimitPairs => "limitCutPairs",
            Self::LimitWork => "limitCutWork",
            Self::LimitOutput => "limitOutput",
            Self::NonFinite => "nonFinite",
            Self::Rejected { .. } => "kernelBoolean",
            Self::Pending { .. } | Self::Input(_) => return None,
        })
    }
}

impl fmt::Display for CutError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Duplicate { child, void } => {
                write!(f, "duplicateCut: {void} of {child} is given twice")
            }
            Self::Placement { child } => {
                write!(
                    f,
                    "voidPlacement: {child} does not stand upright in its host"
                )
            }
            Self::Overshoot { child, void, part } => write!(
                f,
                "voidOvershoot: {void} of {child} has a face less than 1 mm from one of {part}"
            ),
            Self::LimitWork => f.write_str(
                "limitCutWork: the openings are more than 40,000,000 units of work for one host; give them fewer \
                 corners, or make the host of several solids side by side, each with some of the openings",
            ),
            Self::Rejected { part, reason } => write!(f, "kernelBoolean at {part}: {reason}"),
            Self::Pending { part } => write!(f, "pending at {part}"),
            Self::Input(what) => write!(f, "invalid cut input: {what}"),
            _ => f.write_str(self.code().unwrap_or_default()),
        }
    }
}

impl std::error::Error for CutError {}

impl From<BakeError> for CutError {
    /// Those a budget and an [`append`] give, which name no part.
    fn from(e: BakeError) -> Self {
        match e {
            BakeError::LimitOutput => Self::LimitOutput,
            // Of a budget that charges a file, whose limit is passed.
            BakeError::Pending { .. } => Self::Pending { part: "#".into() },
            BakeError::Evaluation { .. } => Self::NonFinite,
            other => Self::Input(other.to_string()),
        }
    }
}

/// Cuts a host that is baked as `bake`, whose `Body` is therefore uncut, with `voids`.
///
/// # Errors
///
/// [`CutError::LimitBytes`], then those of [`cut_parts`] in its order, with a part named as its `BodyBase` child. A
/// digest that does not identify its stored void mesh is [`CutError::Input`], after the limits and before a void that falls short.
pub fn cut_host(
    bake: &Bake,
    voids: &[HostVoid<'_>],
    kernel: &mut dyn Kernel,
) -> Result<CutHost, CutError> {
    cut_host_in(bake, voids, kernel, &mut Budget::default())
}

/// [`cut_host`] with `budget`, which also charges a file.
pub(crate) fn cut_host_in(
    bake: &Bake,
    voids: &[HostVoid<'_>],
    kernel: &mut dyn Kernel,
    budget: &mut Budget<'_>,
) -> Result<CutHost, CutError> {
    let mut size = StampSize::default();
    for v in voids {
        let cut = &v.cut;
        size.add(&cut.child, &cut.void, &cut.digest, &cut.transform)?;
    }
    let base_of = |name: &str| {
        let suffix = name.strip_prefix("Body")?;
        (suffix.is_empty() || suffix.starts_with(['.', '@'])).then(|| format!("BodyBase{suffix}"))
    };
    let own = bake.children().iter();
    let bodies: BTreeMap<String, (&String, &BakedChild)> = own
        .filter_map(|(name, child)| Some((base_of(name)?, (name, child))))
        .collect();
    let parts = bodies.iter();
    let parts = parts.map(|(base, (_, child))| (base.clone(), &child.mesh));
    let mut left = cut_parts_in(&parts.collect(), voids, kernel, budget, true)?;
    let mut children = bake.children().clone();
    let mut base = BTreeMap::new();
    for (name, (body, child)) in bodies {
        children.remove(body);
        if let Some(mesh) = left.remove(&name) {
            let cut = baked(mesh, false, child.inherits.clone(), body)?;
            children.insert(body.clone(), cut);
        }
        let uncut = baked(child.mesh.clone(), true, child.inherits.clone(), &name)?;
        base.insert(name.clone(), uncut.output_digest.clone());
        children.insert(name, uncut);
    }
    let mut cuts: Vec<Cut> = voids.iter().map(|v| v.cut.clone()).collect();
    cuts.sort_by(|a, b| utf16_cmp(&a.child, &b.child).then_with(|| utf16_cmp(&a.void, &b.void)));
    Ok(CutHost {
        children,
        base,
        cuts,
    })
}

/// Each of `parts`, the stored meshes of a host by name, minus every one of `voids`. A part without a triangle left is
/// not in the result, and one that no void reaches is as it was. `kernel` gets one `difference` for each connected
/// solid of a part that a void reaches, with the voids that reach it in the order of `cuts`. The parts are taken in the order of
/// their names by UTF-16 code units.
///
/// # Errors
///
/// In this order: a void given twice, an opening that is not upright, the limits, a void that falls short, all of them before the first
/// call; then what a call gives.
pub fn cut_parts(
    parts: &BTreeMap<String, &Mesh>,
    voids: &[HostVoid<'_>],
    kernel: &mut dyn Kernel,
) -> Result<BTreeMap<String, Mesh>, CutError> {
    cut_parts_in(parts, voids, kernel, &mut Budget::default(), false)
}

fn cut_parts_in(
    parts: &BTreeMap<String, &Mesh>,
    voids: &[HostVoid<'_>],
    kernel: &mut dyn Kernel,
    budget: &mut Budget<'_>,
    stamping: bool,
) -> Result<BTreeMap<String, Mesh>, CutError> {
    let mut order: Vec<&HostVoid<'_>> = voids.iter().collect();
    order.sort_by(|a, b| {
        let (a, b) = (&a.cut, &b.cut);
        utf16_cmp(&a.child, &b.child).then_with(|| utf16_cmp(&a.void, &b.void))
    });
    let same =
        |v: &&[&HostVoid<'_>]| v[0].cut.child == v[1].cut.child && v[0].cut.void == v[1].cut.void;
    if let Some(twice) = order.windows(2).find(same) {
        let Cut { child, void, .. } = twice[0].cut.clone();
        return Err(CutError::Duplicate { child, void });
    }
    if let Some(v) = order.iter().find(|v| !upright(&v.cut.transform)) {
        let child = v.cut.child.clone();
        return Err(CutError::Placement { child });
    }
    let parts = utf16_order(parts);
    let of_parts = parts.iter().map(|(_, mesh)| triangles(mesh));
    if !pairs_fit(of_parts, order.iter().map(|v| triangles(v.mesh))) {
        return Err(CutError::LimitPairs);
    }
    // What is read, once; the operands of the calls follow.
    let given = (parts.iter().map(|(_, mesh)| **mesh)).chain(order.iter().map(|v| v.mesh));
    for mesh in given {
        budget.vertices(mesh.points.len(), "")?;
        sound(mesh)?;
    }
    // Only cut_host writes a stamp. Hash the stored, unplaced mesh with
    // the same invisibility and empty inheritance as a baked void.
    if stamping {
        for v in &order {
            if mesh_digest(v.mesh, true, &BTreeMap::new(), &v.cut.void)? != v.cut.digest {
                return Err(CutError::Input(format!(
                    "digest of {} of {} does not match its mesh",
                    v.cut.void, v.cut.child
                )));
            }
        }
    }
    // A void without a triangle cuts nothing and nothing is left of such a part. Neither is in the pairs counted above, so
    // neither may cost a comparison below.
    order.retain(|v| !v.mesh.triangles.is_empty());
    let parts = parts.into_iter().map(|(name, mesh)| (name, *mesh));
    let parts: Vec<(&String, &Mesh)> = parts.filter(|(_, m)| !m.triangles.is_empty()).collect();
    let placed = order.iter().map(|v| place(v.mesh, &v.cut.transform));
    let placed = placed.collect::<Result<Vec<Mesh>, _>>()?;
    for (v, mesh) in order.iter().zip(&placed) {
        for (part, host) in &parts {
            if falls_short(mesh, host) {
                let Cut { child, void, .. } = v.cut.clone();
                let part = (*part).clone();
                return Err(CutError::Overshoot { child, void, part });
            }
        }
    }
    let boxes: Vec<Box3> = placed.iter().map(Box3::of).collect();
    let plan = planned(parts, &boxes);
    let units = work_of_plan(&plan, &placed, &boxes);
    if units > MAX_WORK {
        return Err(CutError::LimitWork);
    }
    budget.cut_work(units)?;
    for (solid, reach) in plan.iter().flat_map(|(_, _, solids)| solids) {
        if !reach.is_empty() {
            let voids = reach.iter().map(|&i| placed[i].points.len());
            budget.vertices(solid.points.len() + voids.sum::<usize>(), "")?;
        }
    }
    let mut out = BTreeMap::new();
    for (name, mesh, solids) in plan {
        if solids.iter().all(|(_, reach)| reach.is_empty()) {
            budget.bytes(stored_bytes(mesh)?)?;
            out.insert(name.clone(), mesh.clone());
            continue;
        }
        let mut left = Mesh::default();
        for (solid, reach) in solids {
            let solid = match reach.is_empty() {
                true => solid,
                false => {
                    let voids: Vec<Mesh> = reach.iter().map(|&i| placed[i].clone()).collect();
                    let result = kernel.difference(&solid, &voids).and_then(checked_mesh);
                    let result = result.map_err(|e| match e {
                        KernelFailure::Rejected(reason) => CutError::Rejected {
                            part: name.clone(),
                            reason,
                        },
                        KernelFailure::Pending => CutError::Pending { part: name.clone() },
                    })?;
                    budget.returned(&result, "")?;
                    result
                }
            };
            if !solid.triangles.is_empty() {
                append(&solid, (&[], false), "", &mut left, budget)?;
            }
        }
        if !left.triangles.is_empty() {
            out.insert(name.clone(), left);
        }
    }
    Ok(out)
}

fn triangles(mesh: &Mesh) -> u64 {
    mesh.triangles.len() as u64
}

/// For each part its solids, each with the voids that reach it.
fn planned<'a>(parts: Vec<(&'a String, &'a Mesh)>, voids: &[Box3]) -> Vec<Planned<'a>> {
    let reached = |solid: Mesh| {
        let own = Box3::of(&solid);
        let reach = (0..voids.len()).filter(|&i| own.meets(&voids[i]));
        let reach: Vec<usize> = reach.collect();
        (solid, reach)
    };
    let parts = parts.into_iter();
    let parts = parts.map(|(name, mesh)| {
        let solids = solids(mesh).into_iter().map(reached);
        (name, mesh, solids.collect())
    });
    parts.collect()
}

/// The [`work`] of the calls of a plan, one for each solid that a void reaches.
fn work_of_plan(plan: &[Planned<'_>], placed: &[Mesh], boxes: &[Box3]) -> u64 {
    let calls = plan.iter().flat_map(|(_, _, solids)| solids);
    let calls = calls.filter(|(_, reach)| !reach.is_empty());
    let calls = calls.map(|(solid, reach)| {
        let voids = reach.iter().map(|&i| (triangles(&placed[i]), &boxes[i]));
        (triangles(solid), voids.collect())
    });
    work(&calls.collect::<Vec<_>>())
}

/// Whether the triangles of the parts, each with each of the voids, are within `limitCutPairs`.
pub(crate) fn pairs_fit(
    parts: impl Iterator<Item = u64>,
    voids: impl Iterator<Item = u64>,
) -> bool {
    let sum = |n: u64, more: u64| n.saturating_add(more);
    parts.fold(0, sum).saturating_mul(voids.fold(0, sum)) <= MAX_PAIRS
}

/// A count of `limitCutWork`, where all above the limit are one number. Two of them multiply to less than 2^53, so the
/// arithmetic is exact in every reader.
fn capped(n: u64) -> u64 {
    n.min(MAX_WORK + 1)
}

fn times(a: u64, b: u64) -> u64 {
    capped(capped(a) * capped(b))
}

/// What a call takes by its triangles: those of the voids squared, those of the host squared over 100, rounded down, and 200 for
/// each of both.
pub(crate) fn work_of_call(host: u64, voids: u64) -> u64 {
    let host = capped(host);
    let triangles = times(PER_TRIANGLE, host + capped(voids));
    capped(times(voids, voids) + capped(host * host / 100) + triangles)
}

/// What a void of `own` triangles adds to its call, with the number of voids near it and their triangles, its own included.
pub(crate) fn work_of_void(own: u64, near: u64, triangles: u64) -> u64 {
    times(times(own, triangles), times(near, near))
}

/// The work of the calls of a host (`limitCutWork`), each its triangles and the triangles and box of every void. The boxes are
/// compared only once the voids alone fit, so at most half as many pairs of them as the limit has units.
fn work(calls: &[(u64, Vec<(u64, &Box3)>)]) -> u64 {
    let sum = |n: u64, more: u64| capped(n + more);
    let of_call = |(host, voids): &(u64, Vec<(u64, &Box3)>)| {
        work_of_call(*host, voids.iter().map(|(n, _)| *n).fold(0, sum))
    };
    let mut all = calls.iter().map(of_call).fold(0, sum);
    if all > MAX_WORK {
        return all;
    }
    for (_, voids) in calls {
        let own = voids.iter().map(|(n, _)| *n).zip(near_boxes(voids));
        let own = own.map(|(n, (count, triangles))| work_of_void(n, count, triangles));
        all = own.fold(all, sum);
    }
    all
}

/// For each void, by its triangles and its box, the number of those near it and their triangles, its own included.
fn near_boxes(voids: &[(u64, &Box3)]) -> Vec<(u64, u64)> {
    let mut near: Vec<(u64, u64)> = voids.iter().map(|(n, _)| (1, *n)).collect();
    for (i, (own, around)) in voids.iter().enumerate() {
        for (k, (other, more)) in voids[..i].iter().enumerate() {
            if around.within(more, TOGETHER) {
                near[i] = (near[i].0 + 1, near[i].1 + other);
                near[k] = (near[k].0 + 1, near[k].1 + own);
            }
        }
    }
    near
}

/// [`near_boxes`] of voids that are placed by these matrices.
#[cfg(feature = "conformance")]
pub(crate) fn voids_near(voids: &[(Mesh, [[f64; 4]; 4])]) -> Result<Vec<(u64, u64)>, CutError> {
    let placed = voids.iter().map(|(mesh, transform)| place(mesh, transform));
    let placed = placed.collect::<Result<Vec<Mesh>, _>>()?;
    let boxes: Vec<Box3> = placed.iter().map(Box3::of).collect();
    let count = placed.iter().map(triangles);
    Ok(near_boxes(&count.zip(&boxes).collect::<Vec<_>>()))
}

/// The units of the host `parts`, cut with voids that are placed by these matrices.
#[cfg(feature = "conformance")]
pub(crate) fn work_of_host(
    parts: &BTreeMap<String, Mesh>,
    voids: &[(Mesh, [[f64; 4]; 4])],
) -> Result<u64, CutError> {
    let placed = voids.iter().map(|(mesh, transform)| place(mesh, transform));
    let placed = placed.collect::<Result<Vec<Mesh>, _>>()?;
    let boxes: Vec<Box3> = placed.iter().map(Box3::of).collect();
    let plan = planned(parts.iter().collect(), &boxes);
    Ok(work_of_plan(&plan, &placed, &boxes))
}

/// Whether the matrix, its rows the axes and the origin of the opening, turns about z and moves, and nothing else.
fn upright(m: &[[f64; 4]; 4]) -> bool {
    let fixed = [(0, 2), (1, 2), (2, 0), (2, 1), (0, 3), (1, 3), (2, 3)];
    let [[a, b, ..], [c, d, ..], ..] = *m;
    fixed.iter().all(|&(row, column)| m[row][column] == 0.0)
        && m[2][2] == 1.0
        && m[3][3] == 1.0
        && m[3].iter().all(|v| v.is_finite())
        && ((a * a + b * b).sqrt() - 1.0).abs() <= UPRIGHT
        && ((c * c + d * d).sqrt() - 1.0).abs() <= UPRIGHT
        && (a * c + b * d).abs() <= UPRIGHT
        && a * d - b * c > 0.0
}

/// Fails for a mesh with an index past its points or a point that is not finite.
fn sound(mesh: &Mesh) -> Result<(), CutError> {
    let points = mesh.points.len();
    let mut indices = mesh.triangles.iter().flatten();
    if indices.any(|&i| i as usize >= points) {
        return Err(CutError::Input("an index past its points".into()));
    }
    if !mesh.points.iter().flatten().all(|v| v.is_finite()) {
        return Err(CutError::Input("a point that is not finite".into()));
    }
    Ok(())
}

/// The void in the frame of the host, not rounded: p′i = ((oi + p0 × x̂i) + p1 × ŷi) + p2 × ẑi.
fn place(mesh: &Mesh, [x, y, z, o]: &[[f64; 4]; 4]) -> Result<Mesh, CutError> {
    let at = |p: &[f64; 3]| [0, 1, 2].map(|i| ((o[i] + p[0] * x[i]) + p[1] * y[i]) + p[2] * z[i]);
    let points: Vec<[f64; 3]> = mesh.points.iter().map(at).collect();
    if !points.iter().flatten().all(|v| v.is_finite()) {
        return Err(CutError::NonFinite);
    }
    Ok(Mesh {
        points,
        triangles: mesh.triangles.clone(),
    })
}

/// An axis-parallel box, empty for no points.
struct Box3 {
    low: [f64; 3],
    high: [f64; 3],
}

impl Box3 {
    fn of(mesh: &Mesh) -> Self {
        let corners = mesh.triangles.iter().flatten();
        Self::around(corners.map(|&i| mesh.points[i as usize]))
    }

    fn around(points: impl Iterator<Item = [f64; 3]>) -> Self {
        let empty = Self {
            low: [f64::INFINITY; 3],
            high: [f64::NEG_INFINITY; 3],
        };
        points.fold(empty, |b, p| Self {
            low: [0, 1, 2].map(|i| b.low[i].min(p[i])),
            high: [0, 1, 2].map(|i| b.high[i].max(p[i])),
        })
    }

    /// Whether the two share more than a face.
    fn meets(&self, other: &Self) -> bool {
        (0..3).all(|i| self.low[i] < other.high[i] && other.low[i] < self.high[i])
    }

    /// Whether they are at most `by` apart on every axis.
    fn within(&self, other: &Self, by: f64) -> bool {
        (0..3).all(|i| self.low[i] - by <= other.high[i] && other.low[i] - by <= self.high[i])
    }
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    (a[0] * b[0] + a[1] * b[1]) + a[2] * b[2]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// A triangle with its normal, whose length is twice its area.
struct Face {
    corners: [[f64; 3]; 3],
    normal: [f64; 3],
    length: f64,
}

/// The triangles of `mesh` that have an area.
fn faces(mesh: &Mesh) -> impl Iterator<Item = Face> + '_ {
    mesh.triangles.iter().filter_map(|t| {
        let corners = t.map(|i| mesh.points[i as usize]);
        let normal = cross(sub(corners[1], corners[0]), sub(corners[2], corners[0]));
        let length = dot(normal, normal).sqrt();
        (length > 0.0 && length.is_finite()).then_some(Face {
            corners,
            normal,
            length,
        })
    })
}

/// Whether a face of `void` lies on one of `host` or less than 1 mm from it (`spec/cuts.md`, Overshoot).
fn falls_short(void: &Mesh, host: &Mesh) -> bool {
    let around = Box3::of(host);
    let near: Vec<(Box3, Face)> = (faces(void))
        .map(|face| (Box3::around(face.corners.into_iter()), face))
        .filter(|(own, _)| own.within(&around, NEAR))
        .collect();
    if near.is_empty() {
        return false;
    }
    faces(host).any(|h| {
        let around = Box3::around(h.corners.into_iter());
        let mut near = near.iter();
        near.any(|(own, v)| own.within(&around, NEAR) && short_at(v, &h))
    })
}

/// Whether the face `v` of a void lies along the face `h` of the host and over it, and is nearer to it than 1 mm
/// at a point of `h` under it. Distances are measured along the normal of `h`, and only where both faces are: past
/// its corners the plane of a rounded triangle says nothing.
fn short_at(v: &Face, h: &Face) -> bool {
    let turned = cross(h.normal, v.normal);
    if dot(turned, turned).sqrt() > ALONG * dot(h.normal, v.normal).abs() {
        return false;
    }
    let unit = |a: [f64; 3]| {
        let length = dot(a, a).sqrt();
        a.map(|x| x / length)
    };
    let n = h.normal.map(|x| x / h.length);
    let along = unit(sub(h.corners[1], h.corners[0]));
    let across = cross(n, along);
    // Each corner as its place in the plane of `h` and its height over it, so the height is carried along the cuts.
    let seen = |p: [f64; 3]| {
        let p = sub(p, h.corners[0]);
        [dot(p, along), dot(p, across), dot(p, n)]
    };
    let mut shared: Vec<[f64; 3]> = v.corners.map(seen).into();
    let on = h.corners.map(seen);
    for k in 0..3 {
        let (a, b) = (on[k], on[(k + 1) % 3]);
        shared = left_of(&shared, a, b);
    }
    if width(&shared) <= OVERLAP {
        return false;
    }
    let heights = shared.iter().map(|p| p[2]);
    let (low, high) = heights.fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), z| {
        (low.min(z), high.max(z))
    });
    low < NEAR && high > -NEAR
}

/// Twice the area of the triangle that `p` makes with the line from `a` to `b`, positive to the left of it.
fn beside(a: [f64; 3], b: [f64; 3], p: [f64; 3]) -> f64 {
    (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
}

/// What of the convex polygon `ring` is left of the line from `a` to `b`.
fn left_of(ring: &[[f64; 3]], a: [f64; 3], b: [f64; 3]) -> Vec<[f64; 3]> {
    let mut out = Vec::with_capacity(ring.len() + 1);
    for (i, &p) in ring.iter().enumerate() {
        let q = ring[(i + 1) % ring.len()];
        let (at, next) = (beside(a, b, p), beside(a, b, q));
        if at >= 0.0 {
            out.push(p);
        }
        if (at > 0.0 && next < 0.0) || (at < 0.0 && next > 0.0) {
            let t = at / (at - next);
            out.push([0, 1, 2].map(|k| p[k] + (q[k] - p[k]) * t));
        }
    }
    out
}

/// The least distance between two parallel lines that hold the convex polygon `ring`, one of them along an edge of it.
fn width(ring: &[[f64; 3]]) -> f64 {
    let of = |(i, &a): (usize, &[f64; 3])| {
        let b = ring[(i + 1) % ring.len()];
        let length = ((b[0] - a[0]) * (b[0] - a[0]) + (b[1] - a[1]) * (b[1] - a[1])).sqrt();
        let reach = ring.iter().map(|&p| beside(a, b, p).abs());
        (length > 0.0).then(|| reach.fold(0.0, f64::max) / length)
    };
    let least = ring.iter().enumerate().filter_map(of);
    let least = least.fold(f64::INFINITY, f64::min);
    match least.is_finite() {
        true => least,
        false => 0.0,
    }
}

/// The connected solids of a part, in the order of their first triangles and each with the points it uses in the order of
/// the part; or the whole part where one of them is not a closed solid by itself, such as the inner shell of a hollow.
fn solids(mesh: &Mesh) -> Vec<Mesh> {
    // Each point to one it is connected with, the first of them to itself.
    let mut of: Vec<usize> = (0..mesh.points.len()).collect();
    fn root(of: &mut [usize], mut i: usize) -> usize {
        while of[i] != i {
            of[i] = of[of[i]];
            i = of[i];
        }
        i
    }
    for t in &mesh.triangles {
        let [a, b, c] = t.map(|i| root(&mut of, i as usize));
        let first = a.min(b).min(c);
        for i in [a, b, c] {
            of[i] = first;
        }
    }
    let mut at: BTreeMap<usize, usize> = BTreeMap::new();
    let mut out: Vec<Mesh> = Vec::new();
    for t in &mesh.triangles {
        let root = root(&mut of, t[0] as usize);
        let n = *at.entry(root).or_insert(out.len());
        if n == out.len() {
            out.push(Mesh::default());
        }
        out[n].triangles.push(*t);
    }
    if out.len() < 2 {
        return vec![mesh.clone()];
    }
    let mut new = vec![0u32; mesh.points.len()];
    for solid in &mut out {
        let used: BTreeSet<u32> = solid.triangles.iter().flatten().copied().collect();
        for i in used {
            new[i as usize] = solid.points.len() as u32;
            solid.points.push(mesh.points[i as usize]);
        }
        for t in &mut solid.triangles {
            *t = t.map(|i| new[i as usize]);
        }
    }
    match out.iter().all(is_solid) {
        true => out,
        false => vec![mesh.clone()],
    }
}

/// Whether `mesh` is closed, each edge once in each direction, with its inside behind its faces.
fn is_solid(mesh: &Mesh) -> bool {
    let edges = |t: &[u32; 3]| [[t[0], t[1]], [t[1], t[2]], [t[2], t[0]]];
    let all: BTreeSet<[u32; 2]> = mesh.triangles.iter().flat_map(edges).collect();
    let volume = |t: &[u32; 3]| {
        let [a, b, c] = t.map(|i| sub(mesh.points[i as usize], mesh.points[0]));
        dot(a, cross(b, c))
    };
    all.len() == mesh.triangles.len() * 3
        && all.iter().all(|&[a, b]| all.contains(&[b, a]))
        && mesh.triangles.iter().map(volume).sum::<f64>() > 0.0
}
