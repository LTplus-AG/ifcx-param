// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Baking an evaluation by the mesh rules of `spec/ops.md` and writing its derived record.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::Arc;

use super::eval::Evaluation;
use super::file::{self, FileLimit, FileMeter};
use super::record::Record;
use super::{utf16_order, Member};
use crate::cut::CutHost;
use crate::hash::{bake_profile_digest, baked_node_path, output_digest_of, ports_digest};
use crate::jcs::{write_number, JcsError, Value};
use crate::kernel::polygon::Cap;
use crate::kernel::{
    spec_mesh, spec_mesh_points, spec_revolve, spec_revolve_points, Kernel, KernelFailure, Mesh,
    Outline,
};
use crate::math;

/// `limitOutput` (`spec/limits.md`): the points of every mesh of one instance.
pub(super) const LIMIT_VERTICES: usize = 1_000_000;
/// `limitOutput`: the RFC 8785 bytes of every mesh of one instance, as the baked nodes store
/// them.
const LIMIT_BYTES: u64 = 64 << 20;

/// The points of a circle's ring (`spec/ops.md`, Tessellation), as many as a full `revolve` has
/// segments, so that two round parts of one radius have the same corners.
const RING: u32 = 32;
/// The least RFC 8785 bytes of a triangle, `0,0,0,`, at which the triangles of every mesh the
/// kernel returns count against [`LIMIT_BYTES`] (`spec/limits.md`, Counting a mesh).
const TRIANGLE_BYTES: u64 = 6;

/// Why an evaluation did not bake.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum BakeError {
    /// An evaluation error of the instance: `nonFinite` for a placed point that is not finite, or
    /// a baked one that is not after the scaling for rounding; `meshDifference` for a supplied mesh
    /// in an operand of a `difference`.
    Evaluation {
        /// The registry code.
        code: &'static str,
        /// The field path of the record whose solid raised it, or of the `of` of the `difference`.
        path: String,
    },
    /// `limitOutput`: the instance's meshes exceed 1,000,000 points or 64 MiB. A limit metered
    /// per instance carries no field path (`spec/evaluation.md`, Diagnostics). Each mesh is
    /// counted before the next is made, the operands of a boolean and its result included.
    LimitOutput,
    /// The kernel rejected a boolean, or returned a mesh with an index past its points or a point
    /// that is not finite: `kernelBoolean`, an evaluation error of the instance.
    Rejected {
        /// The field path of the boolean's `of`.
        path: String,
        /// The kernel's reason, or what is wrong with its mesh.
        reason: String,
    },
    /// A per-file limit ([`FileLimits`](super::FileLimits)) or the kernel's work budget stopped
    /// the bake: the instance stays pending and nothing is baked.
    Pending {
        /// The field path of the record.
        path: String,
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
            Self::Rejected { path, reason } => write!(f, "kernelBoolean at {path}: {reason}"),
            Self::Pending { path } => write!(f, "pending at {path}"),
            Self::Internal(what) => write!(f, "internal error: {what}"),
        }
    }
}

impl std::error::Error for BakeError {}

/// One baked child of an occurrence (spec sketch, Baked children). It keeps the mesh packed and no
/// JSON of it: [`BakedChild::to_attributes`] builds the attributes, and
/// [`BakedChild::write_attributes`] writes them without building them.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct BakedChild {
    /// Counts of the consecutive runs in points. Empty for a triangle mesh.
    pub(crate) curve_counts: Vec<usize>,
    /// Placed and rounded points. A curve child has no triangles. Read its runs with
    /// [`Self::to_attributes`] under `usd::usdgeom::basiscurves`.
    pub mesh: Mesh,
    /// Whether it is an envelope, or a void or the uncut base of a host (1.1), all stored invisible.
    pub envelope: bool,
    /// Its `inherits`: `material` to the material node, empty for an envelope or a void.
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

    /// The voids among the children.
    #[cfg(feature = "layer")]
    pub(crate) fn voids(&self) -> impl Iterator<Item = (&String, &BakedChild)> {
        self.children.iter().filter(|(name, _)| is_void(name))
    }

    /// The voids among the children, without the rest.
    #[cfg(feature = "layer")]
    pub(crate) fn into_voids(mut self) -> BTreeMap<String, BakedChild> {
        self.children.retain(|name, _| is_void(name));
        self.children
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
    /// `failed` with the registry code. `None` for a pending bake, which writes nothing, and for a
    /// bug in the crate.
    pub fn marker(&self) -> Option<Value> {
        match self {
            Self::Evaluation { code, .. } => Some(marker("failed", code)),
            Self::LimitOutput => Some(marker("failed", "limitOutput")),
            Self::Rejected { .. } => Some(marker("failed", "kernelBoolean")),
            _ => None,
        }
    }
}

impl Evaluation {
    /// Bakes the records: one child per entry of the material partition, its solids concatenated
    /// in record order (`spec/ops.md`, Assembly). A `block`, `extrude` or `revolve` takes the mesh
    /// `spec/ops.md` (Solids) fixes and a `mesh` op its supplied one; each point is placed through
    /// the record's frames and rounded to 10^-6 (Numbers). The order is the canonical one
    /// (`spec/evaluation.md`, step 7): the representation entries in the definition's order, each
    /// record in op order, then the envelopes in id order (UTF-16). Shared children follow in
    /// use-site order, all under the same output limits.
    ///
    /// `kernel` is called once for each boolean record, an inner boolean before the one that holds
    /// it, with the operands that are not empty as [`Kernel`] describes them. It is not called for a
    /// `difference` whose first operand is empty, nor for another boolean with at most one operand
    /// left: that operand is the result, as if drawn in the boolean's place (Annex C item 132). A supplied
    /// mesh in a `union`, at any depth, is not passed to it: its triangles follow the result. What it
    /// returns is checked, counted against the output limits and, once, rounded. Each record is meshed
    /// once and its mesh passed to at most one call, so the operands of all the calls hold no more
    /// points than `limitOutput` allows.
    ///
    /// The meshes alive at once can take about three times what the limit counts: the kernel's result,
    /// the baked mesh it is copied to and, while that grows, its old buffer. The kernel's own memory
    /// comes on top.
    pub fn bake(&self, kernel: &mut dyn Kernel) -> Result<Bake, BakeError> {
        self.bake_in(kernel, None)
    }

    /// As [`Evaluation::bake`], each mesh also charged to `file`.
    pub(super) fn bake_in(
        &self,
        kernel: &mut dyn Kernel,
        file: Option<&FileMeter>,
    ) -> Result<Bake, BakeError> {
        self.bake_with(kernel, &mut Budget::of(file))
    }

    fn bake_with(
        &self,
        kernel: &mut dyn Kernel,
        budget: &mut Budget<'_>,
    ) -> Result<Bake, BakeError> {
        if let Some(path) = self.own_mesh_difference() {
            let code = "meshDifference";
            return Err(BakeError::Evaluation { code, path });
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
        let mut solids = Solids {
            supplied: &self.meshes,
            composed: &self.composed,
            kernel: &mut *kernel,
            budget: &mut *budget,
        };
        let mut meshes: BTreeMap<&str, Mesh> = BTreeMap::new();
        let mut curves: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
        for (key, range) in &self.entries {
            let list = self.records.representations.get(key);
            if is_void(key) {
                let records = list.and_then(|list| list.get(range.clone()));
                let records = records.ok_or_else(|| missing(key))?;
                solids.void(records, meshes.entry(key).or_default())?;
                continue;
            }
            for i in range.clone() {
                let record = list.and_then(|list| list.get(i));
                let record = record.ok_or_else(|| missing(key))?;
                let name = placed.get(&(key.as_str(), i)).ok_or_else(|| missing(key))?;
                let mesh = meshes.entry(name).or_default();
                if let Some(count) = curve_count(record) {
                    add_curve(
                        record,
                        count,
                        mesh,
                        curves.entry(name).or_default(),
                        solids.budget,
                    )?;
                } else {
                    solids.add(record, mesh)?;
                }
            }
        }
        for (id, record) in utf16_order(&self.records.envelopes) {
            let name = envelope_of.get(id.as_str()).ok_or_else(|| missing(id))?;
            solids.add(record, meshes.entry(name).or_default())?;
        }
        // Every mesh is counted by now, so a definition over `limitOutput` stops before it hashes
        // one.
        let mut children = BTreeMap::new();
        for (name, part) in members(Some(self.partition())) {
            // Booleans can leave a part without triangles.
            let mesh = meshes.remove(name.as_str());
            let counts = curves.remove(name.as_str()).unwrap_or_default();
            let Some(mesh) = mesh.filter(|mesh| !counts.is_empty() || !mesh.triangles.is_empty())
            else {
                continue;
            };
            let inherits: BTreeMap<String, String> = members(part.get_member("inherits"))
                .map(|(k, v)| (k.clone(), text(Some(v)).to_string()))
                .collect();
            let void = is_void(text(part.get_member("representation")));
            let envelope = void || part.get_member("envelope").is_some();
            let child = baked_geometry(mesh, counts, envelope, inherits, name)?;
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
                    | BakeError::Evaluation { path, .. } => *path = self.path_below(site, path),
                    _ => {}
                }
                e
            })?;
            shared.insert(site.clone(), bake);
        }
        Ok(Bake { children, shared })
    }

    /// The records step 7 meshes, in canonical order: the representation entries' in op order, then
    /// the envelopes' in id order.
    fn drawn(&self) -> impl Iterator<Item = &Record> {
        let entries = self.entries.iter().flat_map(move |(key, range)| {
            let list = self.records.representations.get(key);
            let list = list.and_then(|list| list.get(range.clone()));
            list.unwrap_or_default()
        });
        let envelopes = utf16_order(&self.records.envelopes);
        entries.chain(envelopes.into_iter().map(|(_, record)| record))
    }

    /// The field path of the `of` of the first `difference` of this instance with a supplied mesh in
    /// an operand (`docs/spec-sketch.md`, Supplied meshes), which only a slot value can bring there.
    fn own_mesh_difference(&self) -> Option<String> {
        if self.meshes.is_empty() {
            return None;
        }
        self.drawn().find_map(|record| holds_mesh(record).err())
    }

    /// The field path of the `meshDifference` that [`Evaluation::bake`] gives when no kernel failure,
    /// `nonFinite` or byte count comes before it: the first of this instance or of a shared child,
    /// unless the meshes before it pass the vertices of `limitOutput`. It needs no kernel to find.
    pub(crate) fn mesh_difference(&self) -> Option<String> {
        match self.resolved_a_mesh() {
            true => self.up_to_mesh_difference(0).err().flatten(),
            false => None,
        }
    }

    fn resolved_a_mesh(&self) -> bool {
        let mut children = self.shared_children().values();
        !self.meshes.is_empty() || children.any(|(_, child)| child.resolved_a_mesh())
    }

    /// `total` and the points of this instance's meshes, or what stops the count: the path of a
    /// `meshDifference`, or None past the limit.
    fn up_to_mesh_difference(&self, total: usize) -> Result<usize, Option<String>> {
        if let Some(path) = self.own_mesh_difference() {
            return Err(Some(path));
        }
        let mut total = self.own_vertices(total).ok_or(None)?;
        for site in &self.child_order {
            let child = &self.shared_children()[site].1;
            total = child
                .up_to_mesh_difference(total)
                .map_err(|path| path.map(|path| self.path_below(site, &path)))?;
        }
        Ok(total)
    }

    /// Whether [`Evaluation::bake`] would make more points than `limitOutput` allows, placed
    /// supplied meshes, the operands of booleans and shared children included, counted from the
    /// records without meshing them and only until the limit is passed. The byte half of the limit
    /// needs the meshes, and the points a boolean results in need the kernel, so a bake can exceed
    /// the limit where this gives `false`.
    pub fn exceeds_output_vertices(&self) -> bool {
        self.vertices(0).is_none()
    }

    /// `total` and the points of this instance's meshes and its shared children's, or None past the
    /// limit.
    pub(crate) fn vertices(&self, total: usize) -> Option<usize> {
        let total = self.own_vertices(total)?;
        let mut children = self.shared_children().values();
        children.try_fold(total, |total, (_, child)| child.vertices(total))
    }

    /// `total` and the points of this instance's meshes, or None past the limit.
    fn own_vertices(&self, mut total: usize) -> Option<usize> {
        for record in self.drawn().flat_map(Record::nested) {
            total += match text(record.get_member("record")) {
                "mesh" => self
                    .meshes
                    .get(text(record.get_member("digest")))
                    .map_or(0, |mesh| mesh.points.len()),
                "boolean" => 0,
                "line" | "polyline" | "arc" => curve_count(record).expect("a curve"),
                // Placed by the profile's own frame, which can move a point onto the axis or off it.
                _ => placed_outline(record, false)
                    .map_or(0, |(outline, sweep)| rule_points(&outline, &sweep)),
            };
            if total > LIMIT_VERTICES {
                return None;
            }
        }
        Some(total)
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

    /// Adds to `out` the digest of each baked node of this instance, and of those of the elements in it
    /// under the name of each, `flight/Body`. A shared child has a record of its own.
    fn output_digests(&self, bake: &Bake, within: &str, out: &mut BTreeMap<String, Value>) {
        let own = bake.children.iter();
        out.extend(own.map(|(name, child)| {
            let digest = Value::String(child.output_digest.clone());
            (format!("{within}{name}"), digest)
        }));
        for (site, (_, child)) in self.shared_children() {
            if child.element().is_some() {
                let within = format!("{within}{}/", crate::identity::child_name(site));
                child.output_digests(&bake.shared[site], &within, out);
            }
        }
    }

    /// The derived record, `ifcxparam::derived`, of an occurrence baked as `bake`
    /// (`spec/hashes-records.md`, Derived record). `bake` must come from this evaluation. v1.0
    /// records have no `tolerance` (Annex C item 20).
    pub fn derived(&self, bake: &Bake, stamp: Stamp<'_>) -> Value {
        let string = |s: &str| Value::String(s.to_string());
        let mut output = BTreeMap::new();
        self.output_digests(bake, "", &mut output);
        let profile = (self.source_preimage().get_member("bakeProfile"))
            .and_then(|profile| bake_profile_digest(profile).ok())
            .expect("a source preimage has a bake profile, without a number");
        let mut record = BTreeMap::from([
            ("bakeProfileDigest".to_string(), string(&profile)),
            ("inputsHash".into(), string(stamp.inputs_hash)),
            ("sourceHash".into(), string(self.source_hash())),
            ("dependencies".into(), self.dependencies()),
            ("outputDigest".into(), Value::Object(output)),
            ("evaluator".into(), string(stamp.evaluator)),
            ("language".into(), string(&self.language)),
        ]);
        if let Some(ports) = &self.ports {
            // Every number of an evaluated port is finite.
            let digest = ports_digest(ports).expect("evaluated ports have a digest");
            record.insert("ports".into(), ports.clone());
            record.insert("portsDigest".into(), string(&digest));
        }
        if let Some(outputs) = &self.published {
            record.insert("outputs".into(), outputs.clone());
        }
        if let Some(context) = self.source_preimage().get_member("context") {
            if members(Some(context)).next().is_some() {
                record.insert("context".into(), context.clone());
            }
        }
        Value::Object(record)
    }
}

impl Evaluation {
    /// The derived record of a host baked as `bake` and then cut as `host` ([`crate::cut::cut_host`]): that of
    /// [`Evaluation::derived`] with the digests of the cut children, `cuts`, `baseKnown: true`, and the `sourceHash` over
    /// `base` and `cuts` (`spec/cuts.md`, The stamp).
    pub fn derived_cut(&self, bake: &Bake, host: &CutHost, stamp: Stamp<'_>) -> Value {
        let cuts = super::cuts_value(&host.cuts).expect("the placements of a cut are finite");
        let base = crate::cut::base_value(&host.base);
        let mut preimage = self.source_preimage().clone();
        let mut record = self.derived(bake, stamp);
        if let (Value::Object(preimage), Value::Object(record)) = (&mut preimage, &mut record) {
            preimage.insert("base".into(), base);
            preimage.insert("cuts".into(), cuts.clone());
            if let Some(Value::Object(output)) = record.get_mut("outputDigest") {
                output.retain(|name, _| !bake.children.contains_key(name));
                let children = host.children.iter();
                output.extend(children.map(|(name, child)| {
                    (name.clone(), Value::String(child.output_digest.clone()))
                }));
            }
            record.insert("cuts".into(), cuts);
            record.insert("baseKnown".into(), Value::Bool(true));
        }
        let hash = crate::hash::value_digest(&preimage).expect("a source preimage is finite");
        if let Value::Object(record) = &mut record {
            record.insert("sourceHash".into(), Value::String(hash));
        }
        record
    }
}

/// What one instance has baked so far, against `limitOutput`, and the file it belongs to.
#[derive(Default)]
pub(crate) struct Budget<'f> {
    file: Option<&'f FileMeter>,
    bytes: u64,
    vertices: usize,
    /// The triangles the kernel returned.
    triangles: usize,
}

impl<'f> Budget<'f> {
    /// A budget with nothing counted yet that charges `file` too.
    pub(super) fn of(file: Option<&'f FileMeter>) -> Self {
        Self {
            file,
            ..Self::default()
        }
    }

    /// Counts the points of the mesh of the record at `path`: against the per-file vertices,
    /// which come first where both are exceeded, then against `limitOutput`.
    pub(crate) fn vertices(&mut self, points: usize, path: &str) -> Result<(), BakeError> {
        if !file::charge(self.file, FileLimit::Vertices, points as u64) {
            return Err(BakeError::Pending { path: path.into() });
        }
        self.vertices = self.vertices.saturating_add(points);
        within(self.vertices <= LIMIT_VERTICES)
    }

    /// Counts the work of a cut that is within `limitCutWork`, against the file alone.
    pub(crate) fn cut_work(&mut self, units: u64) -> Result<(), BakeError> {
        match file::charge(self.file, FileLimit::CutWork, units) {
            true => Ok(()),
            false => Err(BakeError::Pending { path: "#".into() }),
        }
    }

    /// Counts the bytes a mesh adds to its baked node.
    pub(crate) fn bytes(&mut self, bytes: u64) -> Result<(), BakeError> {
        self.bytes = self.bytes.saturating_add(bytes);
        within(self.bytes <= LIMIT_BYTES)
    }

    /// Counts a mesh the kernel returned for the boolean at `path`: its points, then its triangles.
    pub(crate) fn returned(&mut self, mesh: &Mesh, path: &str) -> Result<(), BakeError> {
        self.vertices(mesh.points.len(), path)?;
        self.triangles = self.triangles.saturating_add(mesh.triangles.len());
        within((self.triangles as u64).saturating_mul(TRIANGLE_BYTES) <= LIMIT_BYTES)
    }
}

/// `limitOutput` unless `fits`.
fn within(fits: bool) -> Result<(), BakeError> {
    fits.then_some(()).ok_or(BakeError::LimitOutput)
}

/// Whether `record` holds a supplied mesh, or the field path of the `of` of the first `difference`
/// that has one in an operand, an inner one before the one that holds it.
fn holds_mesh(record: &Record) -> Result<bool, String> {
    match text(record.get_member("record")) {
        "mesh" => Ok(true),
        "boolean" => {
            let mut holds = false;
            for operand in record.operands() {
                holds |= holds_mesh(operand)?;
            }
            if holds && is_difference(record) {
                return Err(of(record));
            }
            Ok(holds)
        }
        _ => Ok(false),
    }
}

/// Whether the record-set key `key` is that of a void, `Void` or `Void.<id>`.
fn is_void(key: &str) -> bool {
    key.split('.').next() == Some(super::VOID)
}

fn is_difference(boolean: &Record) -> bool {
    text(boolean.get_member("operation")) == "difference"
}

/// The field path of the `of` of the op that gave a boolean record.
fn of(boolean: &Record) -> String {
    format!("{}/of", text(boolean.get_member("path")))
}

/// What the solids of one instance are made with. Booleans nest at most 256 deep
/// (`limitBooleanDepth`), which bounds the recursion.
struct Solids<'a, 'k, 'f> {
    /// The supplied meshes by digest.
    supplied: &'a BTreeMap<String, Arc<Mesh>>,
    /// The paths of the ops whose union an `of` names, which have no `of` of their own.
    composed: &'a BTreeSet<String>,
    kernel: &'a mut (dyn Kernel + 'k),
    budget: &'a mut Budget<'f>,
}

impl<'a> Solids<'a, '_, '_> {
    /// Appends one record's solid to `mesh`: the mesh `spec/ops.md` (Solids) fixes, a supplied mesh,
    /// or the result of a boolean and then the supplied meshes in it.
    fn add(&mut self, record: &Record, mesh: &mut Mesh) -> Result<(), BakeError> {
        let path = text(record.get_member("path"));
        match text(record.get_member("record")) {
            "mesh" => {
                let local = self.supplied(record)?;
                self.budget.vertices(local.points.len(), path)?;
                place(local, record, path, mesh, self.budget)
            }
            "boolean" => {
                let mut apart = Vec::new();
                let (result, from) = self.boolean(record, &mut apart)?;
                if !result.triangles.is_empty() {
                    // It is in the object's frame, and its points are counted.
                    let path = text(from.get_member("path"));
                    append(&result, (&[], false), path, mesh, self.budget)?;
                }
                // Its memory is free before the supplied meshes grow `mesh`.
                drop(result);
                apart
                    .into_iter()
                    .try_for_each(|record| self.add(record, mesh))
            }
            _ => {
                let local = rule_mesh(record, path, self.budget)?;
                place(&local, record, path, mesh, self.budget)
            }
        }
    }

    /// Appends the solid of a void to `mesh`: that of its one record, or the union of several in record order, so
    /// that what cuts a host is one operand (`spec/cuts.md`, Voids). A record that is empty is left out.
    fn void(&mut self, records: &[Record], mesh: &mut Mesh) -> Result<(), BakeError> {
        let mut meshes = Vec::new();
        let mut from = "";
        for record in records {
            // Load refuses a supplied mesh in a void.
            let (solid, by) = match text(record.get_member("record")) {
                "boolean" => self.boolean(record, &mut Vec::new())?,
                _ => (self.operand(record)?, record),
            };
            if !solid.triangles.is_empty() {
                meshes.push(solid);
                from = text(by.get_member("path"));
            }
        }
        if meshes.len() > 1 {
            // `#/interface/voids/<id>`: an id in a path has no `/`.
            from = from
                .match_indices('/')
                .nth(3)
                .map_or(from, |(at, _)| &from[..at]);
            let union = self.kernel.union(&meshes).and_then(checked);
            let union = union.map_err(|e| match e {
                KernelFailure::Rejected(reason) => BakeError::Rejected {
                    path: from.into(),
                    reason,
                },
                KernelFailure::Pending => BakeError::Pending { path: from.into() },
            })?;
            self.budget.returned(&union, from)?;
            meshes = vec![union];
        }
        match meshes.first() {
            Some(solid) if !solid.triangles.is_empty() => {
                append(solid, (&[], false), from, mesh, self.budget)
            }
            _ => Ok(()),
        }
    }

    fn supplied(&self, record: &Record) -> Result<&'a Mesh, BakeError> {
        let mesh = self.supplied.get(text(record.get_member("digest")));
        mesh.map(|mesh| &**mesh)
            .ok_or_else(|| bug(record, "a mesh not placed"))
    }

    /// The result of a boolean record, not rounded but checked and counted, and the record that made
    /// it: the boolean's own by a kernel call, or the one operand left, for which there is no call.
    /// Every operand is meshed in `of` order first, whatever becomes of the ones before it, and the
    /// empty ones are left out. The record of a supplied mesh goes to `apart` instead, which keeps
    /// the kernel from it. This is the one function that recurses, so the rest is out of its frame.
    fn boolean<'r>(
        &mut self,
        record: &'r Record,
        apart: &mut Vec<&'r Record>,
    ) -> Result<(Mesh, &'r Record), BakeError> {
        let mut meshes = Vec::new();
        let mut last = record;
        let mut first_empty = false;
        for (i, operand) in record.operands().iter().enumerate() {
            let (mesh, from) = match text(operand.get_member("record")) {
                "boolean" => self.boolean(operand, apart)?,
                "mesh" => {
                    apart.push(operand);
                    continue;
                }
                _ => (self.operand(operand)?, operand),
            };
            if !mesh.triangles.is_empty() {
                meshes.push(mesh);
                last = from;
            } else if i == 0 {
                first_empty = true;
            }
        }
        if meshes.is_empty() || first_empty && is_difference(record) {
            return Ok((Mesh::default(), record));
        }
        if meshes.len() == 1 {
            return Ok((meshes.remove(0), last));
        }
        Ok((self.call(record, &meshes)?, record))
    }

    /// The mesh of an operand that is a `block`, `extrude` or `revolve`, in the object's frame, its
    /// points not rounded.
    #[inline(never)]
    fn operand(&mut self, record: &Record) -> Result<Mesh, BakeError> {
        let path = text(record.get_member("path"));
        let mut mesh = rule_mesh(record, path, self.budget)?;
        let frames: Vec<_> = record.frames.placements().collect();
        for p in &mut mesh.points {
            *p = placed(*p, &frames);
            if !p.iter().all(|v| v.is_finite()) {
                return Err(non_finite(path));
            }
        }
        if record.frames.mirrored() {
            mesh.triangles.iter_mut().for_each(|t| t.swap(1, 2));
        }
        Ok(mesh)
    }

    /// The kernel call of a boolean record on `meshes`, at least two, none of them empty.
    #[inline(never)]
    fn call(&mut self, record: &Record, meshes: &[Mesh]) -> Result<Mesh, BakeError> {
        let result = match meshes {
            [first, others @ ..] if is_difference(record) => self.kernel.difference(first, others),
            operands => self.kernel.union(operands),
        };
        let path = text(record.get_member("path"));
        let mesh = result.and_then(checked).map_err(|e| match e {
            KernelFailure::Rejected(reason) => BakeError::Rejected {
                path: match self.composed.contains(path) {
                    true => path.into(),
                    false => of(record),
                },
                reason,
            },
            KernelFailure::Pending => BakeError::Pending { path: path.into() },
        })?;
        self.budget.returned(&mesh, path)?;
        Ok(mesh)
    }
}

/// A mesh from the kernel, which is untrusted: rejected when an index is past its points or a point
/// is not finite. Without triangles it is empty, and its points are dropped.
pub(crate) fn checked(mesh: Mesh) -> Result<Mesh, KernelFailure> {
    if mesh.triangles.is_empty() {
        return Ok(Mesh::default());
    }
    let rejected = |what: &str| {
        Err(KernelFailure::Rejected(format!(
            "the kernel's mesh has {what}"
        )))
    };
    let points = mesh.points.len();
    if mesh
        .triangles
        .iter()
        .flatten()
        .any(|&i| i as usize >= points)
    {
        return rejected("an index past its points");
    }
    if !mesh.points.iter().flatten().all(|v| v.is_finite()) {
        return rejected("a point that is not finite");
    }
    Ok(mesh)
}

fn bug(record: &Record, what: &str) -> BakeError {
    let path = text(record.get_member("path"));
    BakeError::Internal(format!("{path}: {what}"))
}

fn non_finite(path: &str) -> BakeError {
    BakeError::Evaluation {
        code: "nonFinite",
        path: path.to_string(),
    }
}

/// The mesh `spec/ops.md` (Solids) fixes for the outline of a `block`, `extrude` or `revolve`
/// record, in its local frame. Its points are counted at `path` before it is made.
fn rule_mesh(record: &Record, path: &str, budget: &mut Budget<'_>) -> Result<Mesh, BakeError> {
    let (outline, sweep) = placed_outline(record, true)
        .ok_or_else(|| bug(record, "not a block, extrude or revolve record"))?;
    budget.vertices(rule_points(&outline, &sweep), path)?;
    match sweep {
        Sweep::Levels(levels) => spec_mesh(&outline, levels),
        Sweep::Angle(angle) => spec_revolve(&outline, angle),
    }
    .ok_or_else(|| bug(record, "an angle or a cap that evaluation rejects"))
}

/// The points of the mesh [`rule_mesh`] makes of a placed outline, the one count of them, whether or
/// not the mesh is made.
fn rule_points(outline: &Outline, sweep: &Sweep) -> usize {
    match *sweep {
        Sweep::Levels(_) => spec_mesh_points(outline),
        Sweep::Angle(angle) => spec_revolve_points(outline, angle),
    }
}

const ARC_TOLERANCE: f64 = 1e-12;

/// Degrees converted separately can subtract to just over an exact quarter or full turn.
/// Leave the 1.0 revolve rule unchanged.
pub(super) fn arc_segments(sweep: f64) -> Option<usize> {
    use std::f64::consts::{FRAC_PI_2, TAU};
    (sweep > 0.0 && sweep <= TAU + ARC_TOLERANCE)
        .then(|| 8 * (((sweep - ARC_TOLERANCE) / FRAC_PI_2).ceil() as usize).max(1))
}

/// Includes the repeated closing point. No samples or frame list before the charge.
pub(super) fn curve_count(record: &Record) -> Option<usize> {
    let get = |k| record.get_member(k);
    match text(get("record")) {
        "line" => Some(2),
        "polyline" => Some(
            items(get("points")).len() + usize::from(get("closed") == Some(&Value::Bool(true))),
        ),
        "arc" => Some(1 + arc_segments(num(get("end"))? - num(get("start"))?)?),
        _ => None,
    }
}

fn add_curve(
    record: &Record,
    count: usize,
    mesh: &mut Mesh,
    counts: &mut Vec<usize>,
    budget: &mut Budget<'_>,
) -> Result<(), BakeError> {
    use std::f64::consts::TAU;
    let get = |k| record.get_member(k);
    let path = text(get("path"));
    budget.vertices(count, path)?;
    let frames: Vec<_> = record.frames.placements().collect();
    let first = mesh.points.len();
    let kind = text(get("record"));
    let points = items(get("points"));
    let scalar = |k| num(get(k)).expect("a typed curve member");
    for i in 0..count {
        let [x, y] = match kind {
            "line" => pair(get(if i == 0 { "from" } else { "to" })),
            "polyline" => pair(points.get(i % points.len())),
            _ => {
                let n = count - 1;
                let j = if record.frames.mirrored() { n - i } else { i };
                let start = scalar("start");
                let sweep = scalar("end") - start;
                let a = if j == n && (sweep - TAU).abs() <= ARC_TOLERANCE {
                    start
                } else if j == n {
                    scalar("end")
                } else {
                    start + sweep * (j as f64) / (n as f64)
                };
                let t = a.rem_euclid(TAU);
                let [cx, cy] = pair(get("center")).expect("a typed center");
                let radius = scalar("radius");
                Some([cx + radius * math::cos(t), cy + radius * math::sin(t)])
            }
        }
        .ok_or_else(|| bug(record, "curve point"))?;
        let [Some(x), Some(y), Some(z)] = placed([x, y, 0.0], &frames).map(round) else {
            return Err(non_finite(path));
        };
        mesh.points.push([x, y, z]);
    }
    let mut bytes = added_bytes(mesh, first, std::iter::empty()).map_err(|_| non_finite(path))?;
    if first == 0 {
        bytes += (r#"{"curveVertexCounts":[],"points":[],"type":"linear","wrap":"nonperiodic"}"#
            .len()
            - r#"{"faceVertexIndices":[],"points":[]}"#.len()) as u64;
    } else {
        bytes += 1;
    }
    budget.bytes(bytes + u64::from(count.ilog10()) + 1)?;
    counts.push(count);
    Ok(())
}

/// A point of a record's mesh in the object's frame, through the record's frames, innermost first.
fn placed(p: [f64; 3], frames: &[&Placement]) -> [f64; 3] {
    frames.iter().fold(p, |p, f| f.apply(p))
}

/// [`append`]s `local`, the mesh of the record at `path` in its local frame, whose points are
/// counted, through the record's frames.
fn place(
    local: &Mesh,
    record: &Record,
    path: &str,
    mesh: &mut Mesh,
    budget: &mut Budget<'_>,
) -> Result<(), BakeError> {
    let frames: Vec<_> = record.frames.placements().collect();
    let mirrored = record.frames.mirrored();
    append(local, (&frames, mirrored), path, mesh, budget)
}

/// Appends `local`, whose points are counted, to `mesh`: each point placed through `frames` and
/// rounded, `nonFinite` at `path` when it is not finite, the triangles in order with their indices
/// offset by the points before them, and where the frames are mirrored each (a, b, c) as (a, c, b). The bytes are counted once every point is placed and before
/// the triangles are appended, as `spec/limits.md` orders them.
pub(crate) fn append(
    local: &Mesh,
    (frames, mirrored): (&[&Placement], bool),
    path: &str,
    mesh: &mut Mesh,
    budget: &mut Budget<'_>,
) -> Result<(), BakeError> {
    // limitOutput bounds the points far below u32::MAX.
    let start = mesh.points.len();
    let offset = u32::try_from(start)
        .map_err(|_| BakeError::Internal(format!("{path}: too many points")))?;
    for p in &local.points {
        let mut point = [0.0; 3];
        for (out, v) in point.iter_mut().zip(placed(*p, frames)) {
            *out = round(v).ok_or_else(|| non_finite(path))?;
        }
        mesh.points.push(point);
    }
    let triangles = local.triangles.iter().map(|&[a, b, c]| {
        let t = if mirrored { [a, c, b] } else { [a, b, c] };
        t.map(|i| i + offset)
    });
    let bytes = added_bytes(mesh, start, triangles.clone())
        .map_err(|e| BakeError::Internal(format!("{path}: {e}")))?;
    budget.bytes(bytes)?;
    mesh.triangles.extend(triangles);
    Ok(())
}

/// The baked child of a finished mesh: its digest and path.
pub(crate) fn baked(
    mesh: Mesh,
    envelope: bool,
    inherits: BTreeMap<String, String>,
    name: &str,
) -> Result<BakedChild, BakeError> {
    baked_geometry(mesh, Vec::new(), envelope, inherits, name)
}

fn baked_geometry(
    mesh: Mesh,
    curve_counts: Vec<usize>,
    envelope: bool,
    inherits: BTreeMap<String, String>,
    name: &str,
) -> Result<BakedChild, BakeError> {
    let digest = output_digest_of(
        |out| write_own(out, None, &mesh, &curve_counts, envelope),
        &inherits,
    )
    .map_err(|_| BakeError::Internal(format!("{name}: a point that is not finite")))?;
    Ok(BakedChild {
        curve_counts,
        mesh,
        envelope,
        inherits,
        path: baked_node_path(&digest),
        output_digest: digest,
    })
}

/// The stored output digest, also checked when a caller supplies a void to cut a host.
pub(crate) fn mesh_digest(
    mesh: &Mesh,
    envelope: bool,
    inherits: &BTreeMap<String, String>,
    name: &str,
) -> Result<String, BakeError> {
    output_digest_of(|out| write_own(out, None, mesh, &[], envelope), inherits)
        .map_err(|_| BakeError::Internal(format!("{name}: a point that is not finite")))
}

impl BakedChild {
    /// Its own attributes as JSON values: `usd::usdgeom::mesh`, `usd::usdgeom::visibility` on an
    /// envelope, and the `ifcxparam::baked` marker. The values take several times the memory of
    /// [`BakedChild::mesh`], hundreds of MiB for a mesh near `limitOutput`. Where memory is capped,
    /// read `mesh` or call [`BakedChild::write_attributes`].
    pub fn to_attributes(&self) -> BTreeMap<String, Value> {
        let object = |k: &str, v: &str| {
            Value::Object(BTreeMap::from([(k.to_string(), Value::String(v.into()))]))
        };
        let marker = object("outputDigest", &self.output_digest);
        if !self.curve_counts.is_empty() {
            let counts = self
                .curve_counts
                .iter()
                .map(|&n| Value::Number(n as f64))
                .collect();
            let curves = Value::Object(BTreeMap::from([
                ("curveVertexCounts".into(), Value::Array(counts)),
                ("points".into(), point_values(&self.mesh)),
                ("type".into(), Value::String("linear".into())),
                ("wrap".into(), Value::String("nonperiodic".into())),
            ]));
            return BTreeMap::from([
                ("ifcxparam::baked".into(), marker),
                ("usd::usdgeom::basiscurves".into(), curves),
            ]);
        }
        let mut attributes = BTreeMap::from([
            ("ifcxparam::baked".to_string(), marker),
            ("usd::usdgeom::mesh".into(), geometry(&self.mesh)),
        ]);
        if self.envelope {
            let invisible = object("visibility", "invisible");
            attributes.insert("usd::usdgeom::visibility".into(), invisible);
        }
        attributes
    }

    /// Writes [`BakedChild::to_attributes`] to `out` as RFC 8785 text, straight from the packed
    /// mesh, in pieces no longer than a digest. Stops at the first error `out` gives. A caller that
    /// put a point that is not finite in `mesh` gets an error too, since JSON has no such number.
    pub fn write_attributes(&self, out: &mut impl fmt::Write) -> fmt::Result {
        write_own(
            out,
            Some(&self.output_digest),
            &self.mesh,
            &self.curve_counts,
            self.envelope,
        )
    }
}

/// The RFC 8785 text of a baked child's own attributes, with the `ifcxparam::baked` marker of
/// `digest` when given. The members are in RFC 8785 order.
fn write_own(
    out: &mut (impl fmt::Write + ?Sized),
    digest: Option<&str>,
    mesh: &Mesh,
    counts: &[usize],
    envelope: bool,
) -> fmt::Result {
    out.write_char('{')?;
    if let Some(digest) = digest {
        out.write_str(r#""ifcxparam::baked":{"outputDigest":""#)?;
        out.write_str(digest)?;
        out.write_str(r#""},"#)?;
    }
    if !counts.is_empty() {
        out.write_str(r#""usd::usdgeom::basiscurves":{"curveVertexCounts":["#)?;
        for (i, n) in counts.iter().enumerate() {
            if i > 0 {
                out.write_char(',')?;
            }
            write!(out, "{n}")?;
        }
        out.write_str(r#"],"points":["#)?;
        write_points(out, mesh)?;
        return out.write_str(r#"],"type":"linear","wrap":"nonperiodic"}}"#);
    }
    out.write_str(r#""usd::usdgeom::mesh":"#)?;
    write_geometry(out, mesh)?;
    if envelope {
        out.write_str(r#","usd::usdgeom::visibility":{"visibility":"invisible"}"#)?;
    }
    out.write_char('}')
}

/// The RFC 8785 text of [`geometry`].
pub(crate) fn write_geometry(out: &mut (impl fmt::Write + ?Sized), mesh: &Mesh) -> fmt::Result {
    out.write_str(r#"{"faceVertexIndices":["#)?;
    for (k, i) in mesh.triangles.iter().flatten().enumerate() {
        if k > 0 {
            out.write_char(',')?;
        }
        write!(out, "{i}")?;
    }
    out.write_str(r#"],"points":["#)?;
    write_points(out, mesh)?;
    out.write_str("]}")
}

fn write_points(out: &mut (impl fmt::Write + ?Sized), mesh: &Mesh) -> fmt::Result {
    let mut number = String::new();
    for (k, p) in mesh.points.iter().enumerate() {
        out.write_str(if k > 0 { ",[" } else { "[" })?;
        for (axis, &v) in p.iter().enumerate() {
            if axis > 0 {
                out.write_char(',')?;
            }
            number.clear();
            write_number(&mut number, v).map_err(|_| fmt::Error)?;
            out.write_str(&number)?;
        }
        out.write_char(']')?;
    }
    Ok(())
}

fn point_values(mesh: &Mesh) -> Value {
    Value::Array(
        mesh.points
            .iter()
            .map(|p| Value::Array(p.iter().copied().map(Value::Number).collect()))
            .collect(),
    )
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
        ("points".to_string(), point_values(mesh)),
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

/// The RFC 8785 bytes of a mesh as its baked node stores it.
pub(crate) fn stored_bytes(mesh: &Mesh) -> Result<u64, BakeError> {
    let points = Mesh {
        points: mesh.points.clone(),
        triangles: Vec::new(),
    };
    added_bytes(&points, 0, mesh.triangles.iter().copied())
        .map_err(|e| BakeError::Internal(e.to_string()))
}

/// How a record sweeps its outline: along local z between two levels, or about local y by an
/// angle in radians.
enum Sweep {
    Levels([f64; 2]),
    Angle(f64),
}

/// A record's outline and sweep (`spec/ops.md`, Outlines and Solids): a block's corners from
/// z0 to z1, an extrude's profile from 0 to `depth`, or a revolve's profile by its `angle`, as the
/// profile's own frame places it. None for any other record. Without `caps` a placed polygonal
/// outline has no ears: its points can be counted, but not meshed. The ears of a `polygon` are
/// [`Record::ears`]; those of a rectangle are searched here.
fn placed_outline(record: &Record, caps: bool) -> Option<(Outline, Sweep)> {
    let (mut outline, sweep) = unplaced_outline(record)?;
    let capped = caps && !matches!(sweep, Sweep::Angle(a) if a == std::f64::consts::TAU);
    let ears = record.ears.as_ref().filter(|_| capped);
    let profile = record.get_member("profile");
    if let Some(frame) = profile.and_then(|p| p.get_member("frame")) {
        let cap = match ears {
            Some(ears) => ears.to_vec(),
            None if capped => outline.ears(),
            None => Vec::new(),
        };
        outline = Placement::of(frame).outline(outline, cap);
    } else if let (Some(ears), Outline::Polygon(points)) = (ears, &mut outline) {
        outline = Outline::PlacedPolygon {
            points: std::mem::take(points),
            cap: ears.to_vec(),
        };
    }
    Some((outline, sweep))
}

/// [`placed_outline`] before the profile's own frame places it.
fn unplaced_outline(record: &Record) -> Option<(Outline, Sweep)> {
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
        (0..RING)
            .map(|k| {
                let phi = ((2.0 * std::f64::consts::PI) * f64::from(k)) / f64::from(RING);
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
        // The plane of a `mirror`, as a record holds it.
        let plane = |axis: usize, name: &str| {
            let plane = frame.get_member("mirror")?;
            match plane.get_member(name)? {
                Value::Number(at) => Some(Self::mirror(axis, *at)),
                _ => None,
            }
        };
        let mut planes = ["x", "y", "z"].iter().enumerate();
        if let Some(plane) = planes.find_map(|(axis, name)| plane(axis, name)) {
            return plane;
        }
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

    /// The reflection through the plane normal to `axis` at `at`, as a frame with a left-handed
    /// triad: that axis negated and the origin at 2 × `at` on it, so that [`Self::apply`] gives
    /// 2 × `at` − p there and keeps the other two coordinates (`spec/transforms-identity.md`,
    /// Mirror planes).
    pub(super) fn mirror(axis: usize, at: f64) -> Self {
        let mut frame = Self::OBJECT;
        frame.origin[axis] = 2.0 * at;
        frame.axes[axis][axis] = -1.0;
        frame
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
    pub(crate) fn composed<'a>(frames: impl IntoIterator<Item = &'a Self>) -> Self {
        let mut frames = frames.into_iter();
        let inner = frames.next().unwrap_or(&Self::OBJECT).clone();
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

/// How far from orthogonal a frame's `axis` and `refDirection` may be: 2^-44, 256 ulps of 1
/// (Annex C item 35). A power of two, so scaling by it rounds only below the normal range.
const AXIS_BOUND: f64 = 256.0 * f64::EPSILON;

/// Whether |a · r| ≤ 2^-44 × (|a| × |r|), each operation in that order
/// (`spec/transforms-identity.md`, Validity). Both sums of squares are normal, so |a| × |r| lies
/// between 2^-1022 and the largest number and neither overflows nor underflows. The bound may be
/// subnormal, which a target must not flush to 0.
pub(crate) fn orthogonal(a: &[f64], r: &[f64]) -> bool {
    let length = |v: &[f64]| ((v[0] * v[0] + v[1] * v[1]) + v[2] * v[2]).sqrt();
    let dot = (a[0] * r[0] + a[1] * r[1]) + a[2] * r[2];
    dot.abs() <= AXIS_BOUND * (length(a) * length(r))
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
    use crate::definition::record::Frames;
    use crate::jcs::canonical_string;
    use crate::kernel::{polygon, Steps};

    #[test]
    fn closing_a_run_charges_the_last_point_before_placing_any() {
        let mut line = Record {
            members: BTreeMap::from([
                ("record".into(), Value::String("polyline".into())),
                (
                    "points".into(),
                    crate::jcs::parse("[[0,0],[1,0],[1,1]]").unwrap(),
                ),
                ("closed".into(), Value::Bool(true)),
            ]),
            frames: Frames::default(),
            operands: None,
            ears: None,
        };
        let mut mesh = Mesh::default();
        let mut counts = Vec::new();
        let mut budget = Budget {
            vertices: LIMIT_VERTICES - 7,
            ..Budget::default()
        };
        for closed in [true, false] {
            line.members.insert("closed".into(), Value::Bool(closed));
            add_curve(
                &line,
                curve_count(&line).unwrap(),
                &mut mesh,
                &mut counts,
                &mut budget,
            )
            .unwrap();
        }
        assert_eq!(counts, [4, 3]);
        assert_eq!(mesh.points.len(), 7);
        let child = baked_geometry(mesh, counts, false, BTreeMap::new(), "test").unwrap();
        let value = &child.to_attributes()["usd::usdgeom::basiscurves"];
        assert_eq!(budget.bytes, canonical_string(value).unwrap().len() as u64);
        let mut budget = Budget {
            vertices: LIMIT_VERTICES - 2,
            ..Budget::default()
        };
        let mut mesh = Mesh::default();
        let mut counts = Vec::new();
        assert_eq!(
            add_curve(
                &line,
                curve_count(&line).unwrap(),
                &mut mesh,
                &mut counts,
                &mut budget
            ),
            Err(BakeError::LimitOutput)
        );
        assert!(mesh.points.is_empty() && counts.is_empty());
    }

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

    fn child(points: Vec<[f64; 3]>, envelope: bool) -> Result<BakedChild, BakeError> {
        let mesh = Mesh {
            points,
            triangles: vec![[0, 1, 4_294_967_295], [2, 1, 0]],
        };
        let inherits = BTreeMap::from([("material".to_string(), "m \"1\"\u{e9}".to_string())]);
        baked(mesh, envelope, inherits, "Body")
    }

    /// The text written and hashed from the packed mesh is that of its JSON values.
    #[test]
    fn a_packed_child_writes_and_hashes_as_its_values() {
        let points = vec![[0.0, -0.0, -0.000001], [1e21, 123456.5, 1e-7], [0.1; 3]];
        for (points, envelope) in [(points.clone(), false), (points, true), (vec![], false)] {
            let child = child(points, envelope).expect("finite");
            let values = child.to_attributes();
            assert_eq!(values.contains_key("usd::usdgeom::visibility"), envelope);
            let mut text = String::new();
            child.write_attributes(&mut text).expect("a string");
            assert_eq!(Ok(text), canonical_string(&Value::Object(values.clone())));
            let digest = crate::hash::output_digest(&values, &child.inherits);
            assert_eq!(Ok(child.output_digest), digest);
        }
        let infinite = child(vec![[f64::INFINITY, 0.0, 0.0]], false);
        assert!(matches!(infinite, Err(BakeError::Internal(_))));
    }

    /// The writer's own error comes back and ends the writing.
    #[test]
    fn a_failed_write_stops() {
        struct Full(usize);
        impl fmt::Write for Full {
            fn write_str(&mut self, s: &str) -> fmt::Result {
                assert!(self.0 > 0, "written to after it failed");
                self.0 = self.0.saturating_sub(s.len());
                if self.0 > 0 {
                    Ok(())
                } else {
                    Err(fmt::Error)
                }
            }
        }
        let child = child(vec![[0.5; 3]; 9], true).expect("finite");
        let mut text = String::new();
        child.write_attributes(&mut text).expect("a string");
        for room in 1..=text.len() {
            assert_eq!(
                child.write_attributes(&mut Full(room)),
                Err(fmt::Error),
                "{room}"
            );
        }
        assert_eq!(child.write_attributes(&mut Full(text.len() + 1)), Ok(()));
    }

    /// The record of a `polygon` profile and its copies share the ears that evaluation found, and
    /// bake makes the caps of them. The ears here are not those a search finds, which tells them
    /// apart.
    #[test]
    fn a_polygon_is_meshed_with_the_ears_of_its_record() {
        let point = |p: [f64; 2]| Value::Array(p.map(Value::Number).to_vec());
        let square = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        let searched = Outline::Polygon(square.to_vec()).ears();
        let ears = vec![[0, 1, 3], [1, 2, 3]];
        assert_ne!(searched, ears);
        let frame = Value::Object(BTreeMap::from([(
            "origin".into(),
            Value::Array([0.0; 3].map(Value::Number).to_vec()),
        )]));
        for frame in [None, Some(frame)] {
            let mut profile = BTreeMap::from([
                ("profile".to_string(), Value::String("polygon".into())),
                (
                    "points".to_string(),
                    Value::Array(square.map(point).to_vec()),
                ),
            ]);
            profile.extend(frame.map(|frame| ("frame".to_string(), frame)));
            let mut record = Record {
                members: BTreeMap::from([
                    ("record".into(), Value::String("extrude".into())),
                    ("depth".into(), Value::Number(1.0)),
                    ("profile".into(), Value::Object(profile)),
                ]),
                frames: Frames::default(),
                operands: None,
                ears: Some(Arc::new(ears.clone())),
            };
            let copy = record.clone();
            let of = |r: &Record| Arc::clone(r.ears.as_ref().expect("given"));
            assert!(Arc::ptr_eq(&of(&record), &of(&copy)));
            let cap = |record: &Record| {
                let (outline, _) = placed_outline(record, true).expect("an extrude");
                outline.ears()
            };
            assert_eq!(cap(&copy), ears);
            record.ears = None;
            assert_eq!(cap(&record), searched);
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
