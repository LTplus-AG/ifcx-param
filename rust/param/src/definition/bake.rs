// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Baking an evaluation through a [`Kernel`] and writing its derived record.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

use super::eval::Evaluation;
use super::file::{self, FileLimit, FileMeter};
use super::{utf16_order, Member};
use crate::hash::{baked_node_path, output_digest_in_place};
use crate::jcs::{write_number, JcsError, Value};
use crate::kernel::polygon::Cap;
use crate::kernel::{
    spec_mesh, spec_mesh_points, spec_revolve, spec_revolve_points, Kernel, KernelFailure, Mesh,
    Outline,
};
use crate::math;

/// `limitOutput` (`spec/limits.md`): the points of every mesh of one instance.
const LIMIT_VERTICES: usize = 1_000_000;
/// `limitOutput`: the RFC 8785 bytes of every mesh of one instance, as the baked nodes store
/// them.
const LIMIT_BYTES: u64 = 64 << 20;

/// Why an evaluation did not bake.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum BakeError {
    /// An evaluation error of the instance: `nonFinite` for a placed point that is not finite
    /// before or after the scaling for rounding.
    Evaluation {
        /// The registry code.
        code: &'static str,
        /// The field path of the record whose solid raised it.
        path: String,
    },
    /// `limitOutput`: the instance's meshes exceed 1,000,000 points or 64 MiB. A limit metered
    /// per instance carries no field path (`spec/evaluation.md`, Diagnostics). Each mesh is
    /// counted before the next is made. A kernel's mesh that is not the rules' one gives this
    /// instead of `Rejected` when its points, or a lower bound on its bytes, exceed what is left.
    LimitOutput,
    /// The kernel rejected a solid, or gave a mesh other than the one `spec/ops.md` (Solids)
    /// fixes, points and triangles in their order: an evaluation error of the instance with no
    /// registry code yet (provisional). Required rectangle and block caps are checked at evaluation.
    Rejected {
        /// The field path of the record.
        path: String,
        /// The kernel's reason, or the rule the mesh breaks.
        reason: String,
    },
    /// The kernel stopped on a watchdog or work budget: the instance stays pending and nothing
    /// is baked.
    Pending {
        /// The field path of the record.
        path: String,
    },
    /// A baked child name that two partition entries share, or that holds `/`, which an
    /// `outputDigest` key cannot (`record-1.schema.json`). Annex C item 56 settles only the
    /// envelope names (a load error), so this is provisional and has no registry code.
    ChildName {
        /// The child name.
        name: String,
        /// Which of the cases it is.
        reason: &'static str,
    },
    /// A record this crate does not bake yet: a boolean. Not a failure of the document or the
    /// instance (registry code `unsupported`).
    Unsupported {
        /// The field path of the record.
        path: String,
        /// What it is.
        what: &'static str,
    },
    /// The evaluation's own records and partition disagree, or a record is one bake cannot
    /// read: a bug in this crate, never a property of the definition.
    Internal(String),
}

impl fmt::Display for BakeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Evaluation { code, path } => write!(f, "{code} at {path}"),
            Self::LimitOutput => f.write_str("limitOutput"),
            Self::Rejected { path, reason } => write!(f, "{path} did not mesh: {reason}"),
            Self::Pending { path } => write!(f, "pending at {path}"),
            Self::ChildName { name, reason } => write!(f, "baked child name {name}: {reason}"),
            Self::Unsupported { path, what } => write!(f, "unsupported at {path}: {what}"),
            Self::Internal(what) => write!(f, "internal error: {what}"),
        }
    }
}

impl std::error::Error for BakeError {}

/// One baked child of an occurrence (spec sketch, Baked children).
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct BakedChild {
    /// Its own attributes: `usd::usdgeom::mesh`, `usd::usdgeom::visibility` on an envelope,
    /// and the `ifcxparam::baked` marker.
    pub attributes: BTreeMap<String, Value>,
    /// Its `inherits`: `material` to the material node, empty for an envelope.
    pub inherits: BTreeMap<String, String>,
    /// Its outputDigest.
    pub output_digest: String,
    /// Its node path, UUIDv5 of `baked/` and the digest.
    pub path: String,
}

/// The baked children of one evaluation, by child name.
#[derive(Debug, Clone, PartialEq)]
pub struct Bake {
    shared: BTreeMap<String, Bake>,
    children: BTreeMap<String, BakedChild>,
}

impl Bake {
    /// Generated instances by use site, separate from this instance's material partition.
    pub fn shared_children(&self) -> &BTreeMap<String, Bake> {
        &self.shared
    }

    /// Each baked child by name; a representation or part with no triangles has none.
    pub fn children(&self) -> &BTreeMap<String, BakedChild> {
        &self.children
    }
}

/// What the derived record takes from outside the evaluation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stamp<'a> {
    /// The composed node's `inputsHash` ([`crate::hash::inputs_hash`]).
    pub inputs_hash: &'a str,
    /// The evaluator, `<name>@<semver>` as `ifcx-param@0.2.0` (Annex C item 21). It is
    /// informational and in no hash; the record schema checks its form.
    pub evaluator: &'a str,
}

/// The `ifcxparam::stale` marker a writer sets on a node whose inputs or effective bake profile
/// changed and that it has not re-evaluated: `{"status": "stale", "reason": "stale"}`, the marker
/// reason that names no error (Annex C item 41). A writer clears the marker on any successful
/// emit in its own layer.
pub fn stale_marker() -> Value {
    marker("stale", "stale")
}

pub(super) fn marker(status: &str, reason: &str) -> Value {
    Value::Object(BTreeMap::from([
        ("status".to_string(), Value::String(status.into())),
        ("reason".into(), Value::String(reason.into())),
    ]))
}

impl BakeError {
    /// The `ifcxparam::stale` marker a writer sets after this failure, as
    /// [`Failure::marker`](super::Failure::marker):
    /// `failed` with the registry code. `None` for a pending bake, which writes nothing, for
    /// [`BakeError::Unsupported`], and for a failure with no registry code yet.
    pub fn marker(&self) -> Option<Value> {
        match self {
            Self::Evaluation { code, .. } => Some(marker("failed", code)),
            Self::LimitOutput => Some(marker("failed", "limitOutput")),
            _ => None,
        }
    }
}

impl Evaluation {
    /// Bakes the records through `kernel`: one child per entry of the material partition, its
    /// solids concatenated in record order (`spec/ops.md`, Assembly), a supplied mesh placed
    /// without a kernel call, each point placed through
    /// the record's frames and rounded to 10^-6 (`spec/ops.md`, Numbers). The kernel is called
    /// in the canonical order (`spec/evaluation.md`, step 7): the representation entries in the
    /// definition's order, each record in op order, then the envelopes in id order (UTF-16).
    /// Shared children follow in use-site order, all under the same output limits.
    pub fn bake(&self, kernel: &mut dyn Kernel) -> Result<Bake, BakeError> {
        self.bake_in(kernel, None)
    }

    /// As [`Evaluation::bake`], each mesh also charged to `file`.
    pub(super) fn bake_in(
        &self,
        kernel: &mut dyn Kernel,
        file: Option<&FileMeter>,
    ) -> Result<Bake, BakeError> {
        let mut budget = Budget {
            file,
            ..Budget::default()
        };
        self.bake_with(kernel, &mut budget)
    }

    fn bake_with(
        &self,
        kernel: &mut dyn Kernel,
        budget: &mut Budget<'_>,
    ) -> Result<Bake, BakeError> {
        let records = self.records();
        let slash = members(Some(self.partition()))
            .map(|(name, _)| (name.clone(), "it holds '/'"))
            .find(|(name, _)| name.contains('/'));
        let shared = self
            .collision
            .clone()
            .map(|name| (name, "two partition entries share it"));
        if let Some((name, reason)) = shared.or(slash) {
            return Err(BakeError::ChildName { name, reason });
        }
        // The partition and records are the evaluator's own: a lookup that misses is a bug,
        // reported rather than baked as nothing.
        let missing = |what: &str| {
            BakeError::Internal(format!(
                "{what}: a record the partition does not place, or the reverse"
            ))
        };
        let mut placed: BTreeMap<(&str, usize), &str> = BTreeMap::new();
        let mut envelope_of: BTreeMap<&str, &str> = BTreeMap::new();
        for (name, part) in members(Some(self.partition())) {
            match part.get_member("envelope") {
                Some(Value::String(id)) => {
                    envelope_of.insert(id, name);
                }
                _ => {
                    let key = text(part.get_member("representation"));
                    for i in items(part.get_member("records")) {
                        let Value::Number(i) = i else {
                            return Err(missing(name));
                        };
                        placed.insert((key, *i as usize), name);
                    }
                }
            }
        }
        let mut add =
            |record: &Value, mesh: &mut Mesh| solid(record, kernel, &self.meshes, mesh, budget);
        let mut meshes: BTreeMap<&str, Mesh> = BTreeMap::new();
        let representations = records.get_member("representations");
        for (key, range) in &self.entries {
            let list = items(representations.and_then(|r| r.get_member(key)));
            for i in range.clone() {
                let record = list.get(i).ok_or_else(|| missing(key))?;
                let name = placed.get(&(key.as_str(), i)).ok_or_else(|| missing(key))?;
                add(record, meshes.entry(name).or_default())?;
            }
        }
        let envelopes = match records.get_member("envelopes") {
            Some(Value::Object(m)) => utf16_order(m),
            _ => Vec::new(),
        };
        for (id, record) in envelopes {
            let name = envelope_of.get(id.as_str()).ok_or_else(|| missing(id))?;
            add(record, meshes.entry(name).or_default())?;
        }
        // Every mesh is counted by now, so a definition over `limitOutput` stops before it
        // allocates a mesh tree.
        let mut children = BTreeMap::new();
        for (name, part) in members(Some(self.partition())) {
            let Some(mesh) = meshes.remove(name.as_str()) else {
                continue;
            };
            let inherits: BTreeMap<String, String> = members(part.get_member("inherits"))
                .map(|(k, v)| (k.clone(), text(Some(v)).to_string()))
                .collect();
            let envelope = part.get_member("envelope").is_some();
            let child = baked(mesh, envelope, inherits, name)?;
            children.insert(name.clone(), child);
        }
        // Visit sites in expansion order, independently of how the result map sorts them.
        let mut shared = BTreeMap::new();
        for site in &self.child_order {
            let child = &self.shared_children()[site].1;
            let bake = child.bake_with(kernel, budget).map_err(|mut e| {
                match &mut e {
                    BakeError::Pending { path }
                    | BakeError::Rejected { path, .. }
                    | BakeError::Unsupported { path, .. }
                    | BakeError::Evaluation { path, .. } => *path = super::eval::under(site, path),
                    _ => {}
                }
                e
            })?;
            shared.insert(site.clone(), bake);
        }
        Ok(Bake { children, shared })
    }

    /// Whether [`Evaluation::bake`] would make more points than `limitOutput` allows, placed
    /// supplied meshes and shared children included, counted from the records without a kernel
    /// and only until the limit is passed. The byte half of the limit needs the meshes.
    pub fn exceeds_output_vertices(&self) -> bool {
        self.vertices(0).is_none()
    }

    /// `total` and the points of this instance's meshes, or None past the limit.
    fn vertices(&self, mut total: usize) -> Option<usize> {
        let records = self.records();
        let representations =
            members(records.get_member("representations")).flat_map(|(_, list)| items(Some(list)));
        let envelopes = members(records.get_member("envelopes")).map(|(_, record)| record);
        for record in representations.chain(envelopes) {
            total += match text(record.get_member("record")) {
                "mesh" => self
                    .meshes
                    .get(text(record.get_member("digest")))
                    .map_or(0, |mesh| mesh.points.len()),
                _ => unplaced_outline(record).map_or(0, |(outline, sweep)| match sweep {
                    Sweep::Levels(_) => spec_mesh_points(&outline),
                    Sweep::Angle(angle) => spec_revolve_points(&outline, angle),
                }),
            };
            if total > LIMIT_VERTICES {
                return None;
            }
        }
        let mut children = self.shared_children().values();
        children.try_fold(total, |total, (_, child)| child.vertices(total))
    }

    /// The documents this evaluation read, the derived record's `dependencies`
    /// (`spec/hashes-records.md`, dependencies): `definition`, the root's document digest, and
    /// `uses`, each use site of `sourceHash` `uses` to the document digest pinned there. Lookup packages are keyed by their table paths. Placed mesh digests are listed once in code unit order.
    pub(crate) fn dependencies(&self) -> Value {
        let string = |s: &str| Value::String(s.to_string());
        let mut dependencies = BTreeMap::from([
            ("definition".to_string(), string(&self.document_digest)),
            (
                "uses".into(),
                Value::Object(
                    self.uses
                        .iter()
                        .map(|(site, d)| (site.clone(), string(d)))
                        .collect(),
                ),
            ),
            (
                "packages".into(),
                Value::Object(
                    self.packages
                        .iter()
                        .map(|(k, d)| (k.clone(), string(d)))
                        .collect(),
                ),
            ),
        ]);
        // Digests are ASCII, so their order is the code unit order.
        if !self.meshes.is_empty() {
            let digests = self.meshes.keys().map(|d| string(d)).collect();
            dependencies.insert("meshes".into(), Value::Array(digests));
        }
        Value::Object(dependencies)
    }

    /// The derived record, `ifcxparam::derived`, of an occurrence baked as `bake`
    /// (`spec/hashes-records.md`, Derived record). `bake` must come from this evaluation. v1.0
    /// records have no `tolerance` (Annex C item 20).
    pub fn derived(&self, bake: &Bake, stamp: Stamp<'_>) -> Value {
        let string = |s: &str| Value::String(s.to_string());
        let output = bake
            .children
            .iter()
            .map(|(k, c)| (k.clone(), string(&c.output_digest)))
            .collect();
        let mut record = BTreeMap::from([
            ("inputsHash".to_string(), string(stamp.inputs_hash)),
            ("sourceHash".into(), string(self.source_hash())),
            ("dependencies".into(), self.dependencies()),
            ("outputDigest".into(), Value::Object(output)),
            ("evaluator".into(), string(stamp.evaluator)),
            ("language".into(), string(&self.language)),
        ]);
        if let Some(ports) = &self.ports {
            record.insert("ports".into(), ports.clone());
        }
        if let Some(context) = self.source_preimage().get_member("context") {
            if members(Some(context)).next().is_some() {
                record.insert("context".into(), context.clone());
            }
        }
        Value::Object(record)
    }
}

/// What one instance has baked so far, against `limitOutput`, and the file it belongs to.
#[derive(Clone, Copy, Default)]
struct Budget<'f> {
    file: Option<&'f FileMeter>,
    bytes: u64,
    vertices: usize,
}

impl Budget<'_> {
    /// Counts the points of the mesh of the record at `path`: against the per-file vertices,
    /// which come first where both are exceeded, then against `limitOutput`.
    fn vertices(&mut self, points: usize, path: &str) -> Result<(), BakeError> {
        if !file::charge(self.file, FileLimit::Vertices, points as u64) {
            return Err(BakeError::Pending { path: path.into() });
        }
        self.vertices = self.vertices.saturating_add(points);
        within(self.vertices <= LIMIT_VERTICES)
    }

    /// Counts the bytes a mesh adds to its baked node.
    fn bytes(&mut self, bytes: u64) -> Result<(), BakeError> {
        self.bytes = self.bytes.saturating_add(bytes);
        within(self.bytes <= LIMIT_BYTES)
    }

    /// Whether a kernel's mesh would still fit: its points, and a lower bound on its bytes, 8
    /// per point (`[0,0,0],`) and 2 per index (`0,`), since its points need not be finite.
    fn fits(&self, mesh: &Mesh) -> Result<(), BakeError> {
        let (points, triangles) = (mesh.points.len(), mesh.triangles.len());
        let bytes = points as u64 * 8 + triangles as u64 * 6;
        within(points <= LIMIT_VERTICES - self.vertices && bytes <= LIMIT_BYTES - self.bytes)
    }
}

/// `limitOutput` unless `fits`.
fn within(fits: bool) -> Result<(), BakeError> {
    fits.then_some(()).ok_or(BakeError::LimitOutput)
}

/// Appends one record's solid to `mesh`: a supplied mesh from `supplied` by its digest, or its
/// outline through the kernel; then each point placed and rounded, the indices offset by the
/// points before them.
fn solid(
    record: &Value,
    kernel: &mut dyn Kernel,
    supplied: &BTreeMap<String, Arc<Mesh>>,
    mesh: &mut Mesh,
    budget: &mut Budget<'_>,
) -> Result<(), BakeError> {
    let path = text(record.get_member("path")).to_string();
    match text(record.get_member("record")) {
        "mesh" => {
            let digest = text(record.get_member("digest"));
            let local = supplied
                .get(digest)
                .ok_or_else(|| BakeError::Internal(format!("{path}: a mesh not placed")))?;
            place(local, record, &path, mesh, budget)
        }
        "boolean" => Err(BakeError::Unsupported {
            path,
            what: "baking a boolean",
        }),
        _ => kernel_solid(record, kernel, &path, mesh, budget),
    }
}

/// Appends a block, extrude or revolve record's solid to `mesh`: the rules' mesh, placed and
/// counted, which the kernel's must equal. A rules' mesh over a limit or with a placed point that
/// is not finite fails before the kernel runs, so neither that failure nor any count depends on
/// the kernel.
fn kernel_solid(
    record: &Value,
    kernel: &mut dyn Kernel,
    path: &str,
    mesh: &mut Mesh,
    budget: &mut Budget<'_>,
) -> Result<(), BakeError> {
    let rejected = |reason: &str| BakeError::Rejected {
        path: path.to_string(),
        reason: reason.to_string(),
    };
    let (outline, sweep) = outline(record).ok_or_else(|| {
        BakeError::Internal(format!("{path}: not a block, extrude or revolve record"))
    })?;
    let failed = |f| match f {
        KernelFailure::Rejected(reason) => rejected(&reason),
        KernelFailure::Pending => BakeError::Pending {
            path: path.to_string(),
        },
    };
    // A cap with no ear fails the record whatever the kernel would do.
    let want = match sweep {
        Sweep::Levels(levels) => spec_mesh(&outline, levels),
        Sweep::Angle(angle) => spec_revolve(&outline, angle),
    }
    .map_err(failed)?;
    let before = *budget;
    place(&want, record, path, mesh, budget)?;
    let local = match sweep {
        Sweep::Levels(levels) => kernel.extrude(&outline, levels),
        Sweep::Angle(angle) => kernel.revolve(&outline, angle),
    }
    .map_err(failed)?;
    // The outputDigest hashes the points and triangles in order, so a kernel that permutes
    // either would bake another child (`spec/ops.md`, Solids).
    if local != want {
        before.fits(&local)?;
        return Err(rejected(
            "not the mesh of spec/ops.md, Solids, in its order",
        ));
    }
    Ok(())
}

/// Appends `local`, a record's mesh in its local frame, to `mesh`: each point placed through the
/// record's frames and rounded, `nonFinite` at `path` when it is not finite, the triangles in
/// order with their indices offset by the points before them. Counts it in `budget` in the order
/// `spec/limits.md` gives: the points before any is placed, the bytes once all are and before the
/// triangles are appended.
fn place(
    local: &Mesh,
    record: &Value,
    path: &str,
    mesh: &mut Mesh,
    budget: &mut Budget<'_>,
) -> Result<(), BakeError> {
    budget.vertices(local.points.len(), path)?;
    let frames: Vec<Placement> = items(record.get_member("frames"))
        .iter()
        .map(Placement::of)
        .collect();
    // limitOutput bounds the points far below u32::MAX.
    let start = mesh.points.len();
    let offset = u32::try_from(start)
        .map_err(|_| BakeError::Internal(format!("{path}: too many points")))?;
    for p in &local.points {
        let placed = frames.iter().fold(*p, |p, f| f.apply(p));
        let mut point = [0.0; 3];
        for (out, v) in point.iter_mut().zip(placed) {
            *out = round(v).ok_or_else(|| BakeError::Evaluation {
                code: "nonFinite",
                path: path.to_string(),
            })?;
        }
        mesh.points.push(point);
    }
    let triangles = local.triangles.iter().map(|t| t.map(|i| i + offset));
    let bytes = added_bytes(mesh, start, triangles.clone())
        .map_err(|e| BakeError::Internal(format!("{path}: {e}")))?;
    budget.bytes(bytes)?;
    mesh.triangles.extend(triangles);
    Ok(())
}

/// The baked child of a finished mesh: its attributes, digest and path.
fn baked(
    mesh: Mesh,
    envelope: bool,
    inherits: BTreeMap<String, String>,
    name: &str,
) -> Result<BakedChild, BakeError> {
    let mut attributes = BTreeMap::from([("usd::usdgeom::mesh".to_string(), geometry(&mesh))]);
    // The tree holds it now; hashing needs the memory.
    drop(mesh);
    if envelope {
        let invisible =
            BTreeMap::from([("visibility".to_string(), Value::String("invisible".into()))]);
        attributes.insert("usd::usdgeom::visibility".into(), Value::Object(invisible));
    }
    let digest = output_digest_in_place(&mut attributes, &inherits)
        .map_err(|e| BakeError::Internal(format!("{name}: {e}")))?;
    let marker = BTreeMap::from([("outputDigest".to_string(), Value::String(digest.clone()))]);
    attributes.insert("ifcxparam::baked".into(), Value::Object(marker));
    Ok(BakedChild {
        attributes,
        inherits,
        path: baked_node_path(&digest),
        output_digest: digest,
    })
}

/// A mesh as `usd::usdgeom::mesh` stores it.
fn geometry(mesh: &Mesh) -> Value {
    let number = |v: f64| Value::Number(v);
    Value::Object(BTreeMap::from([
        (
            "faceVertexIndices".to_string(),
            Value::Array(
                mesh.triangles
                    .iter()
                    .flatten()
                    .map(|&i| number(f64::from(i)))
                    .collect(),
            ),
        ),
        (
            "points".to_string(),
            Value::Array(
                mesh.points
                    .iter()
                    .map(|p| Value::Array(p.iter().map(|&v| number(v)).collect()))
                    .collect(),
            ),
        ),
    ]))
}

/// The RFC 8785 bytes a solid adds to [`geometry`],
/// `{"faceVertexIndices":[..],"points":[[x,y,z],..]}`: its points, `mesh`'s from `start` on,
/// and its `triangles`, not in `mesh` yet. The first solid adds the object too. Every point is
/// finite and rounded, so only a bug makes it fail.
fn added_bytes(
    mesh: &Mesh,
    start: usize,
    triangles: impl Iterator<Item = [u32; 3]>,
) -> Result<u64, JcsError> {
    // A comma before each item but a list's first.
    let commas = |before: usize, n: u64| if before == 0 { n.saturating_sub(1) } else { n };
    let (mut digits, mut indices) = (0u64, 0u64);
    for i in triangles.flatten() {
        indices += 1;
        digits += i.checked_ilog10().map_or(1, |d| u64::from(d) + 1);
    }
    let points = &mesh.points[start..];
    let mut bytes = digits + commas(mesh.triangles.len(), indices);
    bytes += commas(start, points.len() as u64);
    if start == 0 {
        bytes += r#"{"faceVertexIndices":[],"points":[]}"#.len() as u64;
    }
    let mut number = String::new();
    for p in points {
        // `[x,y,z]`
        bytes += 4;
        for &v in p {
            number.clear();
            write_number(&mut number, v)?;
            bytes += number.len() as u64;
        }
    }
    Ok(bytes)
}

/// How a record sweeps its outline: along local z between two levels, or about local y by an
/// angle in radians.
enum Sweep {
    Levels([f64; 2]),
    Angle(f64),
}

/// A record's outline and sweep (`spec/ops.md`, Outlines and Solids): a block's corners from
/// z0 to z1, an extrude's profile from 0 to `depth`, or a revolve's profile by its `angle`, as the
/// profile's own frame places it. None for any other record.
fn outline(record: &Value) -> Option<(Outline, Sweep)> {
    let (mut outline, sweep) = unplaced_outline(record)?;
    let profile = record.get_member("profile");
    if let Some(frame) = profile.and_then(|p| p.get_member("frame")) {
        let capped = !matches!(sweep, Sweep::Angle(a) if a == std::f64::consts::TAU);
        let cap = if capped { outline.ears() } else { Vec::new() };
        outline = Placement::of(frame).outline(outline, cap);
    }
    Some((outline, sweep))
}

/// [`outline`] before the profile's own frame places it, with as many points.
fn unplaced_outline(record: &Value) -> Option<(Outline, Sweep)> {
    if let Some(block) = record.get_member("block") {
        let [x0, x1] = pair(block.get_member("x"))?;
        let [y0, y1] = pair(block.get_member("y"))?;
        let z = pair(block.get_member("z"))?;
        return Some((
            Outline::Polygon(vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]]),
            Sweep::Levels(z),
        ));
    }
    let profile = record.get_member("profile")?;
    let sweep = match text(record.get_member("record")) {
        "revolve" => Sweep::Angle(num(record.get_member("angle"))?),
        _ => Sweep::Levels([0.0, num(record.get_member("depth"))?]),
    };
    Some((profile_outline(profile)?, sweep))
}

/// The outlines of a profile record (`spec/ops.md`, Outlines) before its own frame places them,
/// or None when it is malformed.
pub(super) fn profile_outline(profile: &Value) -> Option<Outline> {
    if text(profile.get_member("profile")) == "polygon" {
        // The record holds the outline itself (`spec/hashes-records.md`).
        let points = items(profile.get_member("points"));
        let outline = points
            .iter()
            .map(|p| pair(Some(p)))
            .collect::<Option<_>>()?;
        return Some(Outline::Polygon(outline));
    }
    let [ou, ov] = pair(profile.get_member("origin"))?;
    let get = |k: &str| num(profile.get_member(k));
    let inset = |x: f64, y: f64, w: f64| {
        vec![
            [ou + w, ov + w],
            [ou + x - w, ov + w],
            [ou + x - w, ov + y - w],
            [ou + w, ov + y - w],
        ]
    };
    let ring = |r: f64| {
        (0..16)
            .map(|k| {
                let phi = ((2.0 * std::f64::consts::PI) * f64::from(k)) / 16.0;
                [ou + r * math::cos(phi), ov + r * math::sin(phi)]
            })
            .collect::<Vec<_>>()
    };
    Some(match text(profile.get_member("profile")) {
        "rectangle" => Outline::Polygon(rect(ou, ov, get("x")?, get("y")?)),
        "rectangleHollow" => {
            let (x, y) = (get("x")?, get("y")?);
            Outline::Hollow {
                outer: rect(ou, ov, x, y),
                inner: inset(x, y, get("wall")?),
            }
        }
        "circle" => Outline::Circle {
            ring: ring(get("radius")?),
            centre: [ou, ov],
        },
        "circleHollow" => {
            let r = get("radius")?;
            Outline::Hollow {
                outer: ring(r),
                inner: ring(r - get("wall")?),
            }
        }
        _ => return None,
    })
}

/// A `rectangle`'s outline: (ou, ov), (ou + x, ov), (ou + x, ov + y), (ou, ov + y).
fn rect(ou: f64, ov: f64, x: f64, y: f64) -> Vec<[f64; 2]> {
    vec![[ou, ov], [ou + x, ov], [ou + x, ov + y], [ou, ov + y]]
}

/// One frame of a record as a placement (`spec/transforms-identity.md`, Frames): the origin
/// and the unit axes x̂ = r̂, ŷ = ẑ × x̂ and ẑ = â; an `at` with only `origin` keeps the object
/// axes.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Placement {
    pub(crate) origin: [f64; 3],
    pub(crate) axes: [[f64; 3]; 3],
}

impl Placement {
    const OBJECT: Self = Self {
        origin: [0.0; 3],
        axes: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
    };

    pub(crate) fn of(frame: &Value) -> Self {
        let origin = triple(frame.get_member("origin")).unwrap_or([0.0; 3]);
        let unit = |v: [f64; 3]| {
            let n = ((v[0] * v[0] + v[1] * v[1]) + v[2] * v[2]).sqrt();
            [v[0] / n, v[1] / n, v[2] / n]
        };
        let axes = match (
            triple(frame.get_member("axis")),
            triple(frame.get_member("refDirection")),
        ) {
            (Some(a), Some(r)) => {
                let (z, x) = (unit(a), unit(r));
                let y = [
                    z[1] * x[2] - z[2] * x[1],
                    z[2] * x[0] - z[0] * x[2],
                    z[0] * x[1] - z[1] * x[0],
                ];
                [x, y, z]
            }
            _ => Self::OBJECT.axes,
        };
        Placement { origin, axes }
    }

    /// p′i = ((oi + p0 × x̂i) + p1 × ŷi) + p2 × ẑi, coordinate by coordinate.
    pub(crate) fn apply(&self, p: [f64; 3]) -> [f64; 3] {
        let (o, [x, y, z]) = (self.origin, &self.axes);
        [0, 1, 2].map(|i| ((o[i] + p[0] * x[i]) + p[1] * y[i]) + p[2] * z[i])
    }

    /// Whether this frame, a profile's own, turns the profile over.
    pub(super) fn turns_over(&self) -> bool {
        self.axes[2][2] < 0.0
    }

    /// The outlines of a profile whose own frame this is, in the plane it keeps (`spec/ops.md`,
    /// Placed outlines). Local z along the plane's −z turns the profile over, so each outline
    /// is then taken as p0, pn−1, …, p1, which keeps it counter-clockwise. `cap` is the
    /// polygonal outline's [`Outline::ears`] as given, or empty for a full turn.
    pub(super) fn outline(&self, outline: Outline, mut cap: Cap) -> Outline {
        let over = self.turns_over();
        let point = |[u, v]: [f64; 2]| {
            let [u, v, _] = self.apply([u, v, 0.0]);
            [u, v]
        };
        let place = |points: Vec<[f64; 2]>| {
            let mut points: Vec<_> = points.into_iter().map(point).collect();
            if over {
                points[1..].reverse();
            }
            points
        };
        match outline {
            Outline::Polygon(points) | Outline::PlacedPolygon { points, .. } => {
                if over {
                    // Point k is now point (n − k) mod n, and the swap keeps each triangle
                    // counter-clockwise. Point counts are bounded far below u32::MAX.
                    let n = points.len() as u32;
                    for t in &mut cap {
                        *t = [t[0], t[2], t[1]].map(|k| (n - k) % n);
                    }
                }
                Outline::PlacedPolygon {
                    points: place(points),
                    cap,
                }
            }
            Outline::Circle { ring, centre } => Outline::Circle {
                ring: place(ring),
                centre: point(centre),
            },
            Outline::Hollow { outer, inner } => Outline::Hollow {
                outer: place(outer),
                inner: place(inner),
            },
        }
    }

    /// R(v)i = (v0 × x̂i + v1 × ŷi) + v2 × ẑi: a direction, without the origin.
    fn turn(&self, v: [f64; 3]) -> [f64; 3] {
        let [x, y, z] = &self.axes;
        [0, 1, 2].map(|i| (v[0] * x[i] + v[1] * y[i]) + v[2] * z[i])
    }

    /// The composed frame of `frames`, innermost first: the first taken through each other in
    /// turn, its origin as a point and its axes as directions, with no renormalisation.
    pub(crate) fn composed(frames: &[Value]) -> Self {
        let mut frames = frames.iter().map(Self::of);
        let inner = frames.next().unwrap_or(Self::OBJECT);
        frames.fold(inner, |f, outer| Self {
            origin: outer.apply(f.origin),
            axes: f.axes.map(|v| outer.turn(v)),
        })
    }

    /// The `usd::xformop` value of this frame (`spec/transforms-identity.md`, Stored placement):
    /// rows x̂, ŷ, ẑ and the origin, `-0` as `0`. None when a number is not finite.
    pub(crate) fn transform(&self) -> Option<Value> {
        let [x, y, z] = self.axes;
        let rows = [(x, 0.0), (y, 0.0), (z, 0.0), (self.origin, 1.0)];
        let finite = rows.iter().all(|(v, _)| v.iter().all(|c| c.is_finite()));
        finite.then(|| {
            let row = |([a, b, c], w): ([f64; 3], f64)| {
                // `+ 0.0` turns `-0` into `0`.
                Value::Array([a, b, c, w].map(|n| Value::Number(n + 0.0)).to_vec())
            };
            let transform = Value::Array(rows.map(row).to_vec());
            Value::Object(BTreeMap::from([("transform".to_string(), transform)]))
        })
    }
}

/// Whether |v|², summed left to right, is a normal binary64, as a frame's `axis` and
/// `refDirection` need (`spec/transforms-identity.md`, Validity).
pub(crate) fn normal_length(v: &[f64]) -> bool {
    ((v[0] * v[0] + v[1] * v[1]) + v[2] * v[2]).is_normal()
}

/// Whether a · r is 0 in binary64, the exact test until Annex C item 35 sets a bound.
pub(crate) fn orthogonal(a: &[f64], r: &[f64]) -> bool {
    (a[0] * r[0] + a[1] * r[1]) + a[2] * r[2] == 0.0
}

/// The member of a profile op's own frame that leaves the profile plane, the first in name
/// order: the z of its `origin`, the x and y of its `axis` and the z of its `refDirection` are
/// each 0 (`spec/transforms-identity.md`, Profile frames).
pub(super) fn leaves_plane(frame: &Value) -> Option<&'static str> {
    let off = |m: &str, out: &[usize]| {
        triple(frame.get_member(m)).is_some_and(|v| out.iter().any(|&i| v[i] != 0.0))
    };
    [
        ("axis", &[0, 1][..]),
        ("origin", &[2]),
        ("refDirection", &[2]),
    ]
    .into_iter()
    .find_map(|(m, out)| off(m, out).then_some(m))
}

/// `round(v × 10^6) / 10^6`, halves towards +∞, `-0` as `0`; None when v is not finite before
/// or after the scaling.
pub(crate) fn round(v: f64) -> Option<f64> {
    let scaled = v * 1e6;
    if !v.is_finite() || !scaled.is_finite() {
        return None;
    }
    let floor = scaled.floor();
    // The difference is exact except for a negative `scaled` above -1, and even there a true
    // difference below 0.5 is exact, so the comparison picks the nearest integer, halves up.
    let whole = if scaled - floor >= 0.5 {
        floor + 1.0
    } else {
        floor
    };
    let out = whole / 1e6;
    Some(if out == 0.0 { 0.0 } else { out })
}

fn members(v: Option<&Value>) -> impl Iterator<Item = (&String, &Value)> {
    let map = match v {
        Some(Value::Object(m)) => Some(m),
        _ => None,
    };
    map.into_iter().flatten()
}

fn items(v: Option<&Value>) -> &[Value] {
    match v {
        Some(Value::Array(a)) => a,
        _ => &[],
    }
}

fn text(v: Option<&Value>) -> &str {
    match v {
        Some(Value::String(s)) => s,
        _ => "",
    }
}

fn num(v: Option<&Value>) -> Option<f64> {
    match v {
        Some(Value::Number(x)) => Some(*x),
        _ => None,
    }
}

fn pair(v: Option<&Value>) -> Option<[f64; 2]> {
    match items(v) {
        [a, b] => Some([num(Some(a))?, num(Some(b))?]),
        _ => None,
    }
}

pub(crate) fn triple(v: Option<&Value>) -> Option<[f64; 3]> {
    match items(v) {
        [a, b, c] => Some([num(Some(a))?, num(Some(b))?, num(Some(c))?]),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jcs::canonical_string;
    use crate::kernel::{polygon, Steps};

    /// A limit of N allows N, over every mesh of the instance.
    #[test]
    fn the_byte_limit_allows_its_number() {
        let mut budget = Budget::default();
        assert_eq!(budget.bytes(LIMIT_BYTES - 1), Ok(()));
        assert_eq!(budget.bytes(1), Ok(()));
        assert_eq!(budget.bytes(1), Err(BakeError::LimitOutput));
    }

    /// The bytes counted solid by solid sum to the bytes the baked node stores.
    #[test]
    fn added_bytes_sum_to_the_canonical_mesh() {
        let mut mesh = Mesh::default();
        let mut sum = 0;
        for (points, triangles) in [
            (vec![[0.0, -0.000001, 1.234567]; 2], vec![[0, 9, 10]]),
            // A supplied mesh has a triangle, but the count does not rest on it.
            (vec![[0.5; 3]], vec![]),
            (
                vec![[1e21, 123456.5, -7.0]],
                vec![[99, 100, 4_294_967_295], [1, 2, 3]],
            ),
        ] {
            let start = mesh.points.len();
            mesh.points.extend(points);
            sum += added_bytes(&mesh, start, triangles.iter().copied()).expect("finite");
            mesh.triangles.extend(triangles);
            let want = canonical_string(&geometry(&mesh)).expect("canonical");
            assert_eq!(sum, want.len() as u64);
        }
    }

    /// A flip or quarter turn about the origin rounds nothing, so every outline that is valid as
    /// given is valid placed by one (`spec/ops.md`, Cap triangulation). The outlines here have a
    /// point that nearly touches an edge; some, tested in their reversed order, touch themselves.
    #[test]
    fn an_exact_frame_keeps_every_valid_cap() {
        let steps = &mut Steps::unmetered();
        // A Lehmer generator, so every target tests the same outlines.
        let mut state = 1_u64;
        let mut random = |n: u64| {
            state = state * 48_271 % 2_147_483_647;
            state % n
        };
        let unit = [[1.0, 0.0], [0.0, 1.0], [-1.0, 0.0], [0.0, -1.0]];
        let frames = [1.0, -1.0].map(|z| {
            unit.map(|[x, y]| {
                let vector = |v: [f64; 3]| Value::Array(v.map(Value::Number).to_vec());
                let frame = [
                    ("origin".into(), vector([0.0; 3])),
                    ("axis".into(), vector([0.0, 0.0, z])),
                    ("refDirection".into(), vector([x, y, 0.0])),
                ];
                Placement::of(&Value::Object(frame.into()))
            })
        });
        let (mut valid, mut reversed) = (0, 0);
        for _ in 0..20_000 {
            let mut point = || [0; 2].map(|_| random(31) as f64 / 10.0);
            let (a, b, c, e) = (point(), point(), point(), point());
            let t = random(101) as f64 / 100.0;
            let near = [0, 1].map(|k| ((a[k] + (b[k] - a[k]) * t) * 100.0).round() / 100.0);
            let Ok((given, ears)) = polygon::outline(vec![a, b, c, near, e], steps) else {
                continue;
            };
            valid += 1;
            for frame in frames.iter().flatten() {
                let placed = frame.outline(Outline::Polygon(given.clone()), ears.clone());
                let Outline::PlacedPolygon { points, cap } = placed else {
                    panic!("a polygon stays one");
                };
                let over = frame.turns_over();
                let tested = polygon::placed_cap(&points, &cap, over, steps);
                assert_eq!(tested, Ok(()), "{given:?} in {frame:?}");
                let touches = polygon::self_intersects(&points, steps);
                reversed += usize::from(over && touches == Ok(true));
            }
        }
        assert!(valid > 1_000 && reversed > 50, "{valid}, {reversed}");
    }
}
