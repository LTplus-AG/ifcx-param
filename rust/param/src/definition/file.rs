// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Evaluating and baking the top-level instances of a file under the per-file limits
//! (`spec/limits.md`, Watchdogs and per-file limits), and checking the schema descriptors a file
//! carries for its `ifcxparam::` keys (`spec/wire-schemas.md`, Schema versions).

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use super::eval::Trace;
use super::slot::Form;
use super::{Bake, BakeError, Catalogs, Context, Definition, Evaluation, Failure, Host, Resolve};
use crate::carrier::{Composition, NodeFailure};
use crate::document::{Document, Flex};
use crate::jcs::Value;
use crate::kernel::Kernel;
use crate::schema::descriptor::{published, Match};

/// The per-file limits. The default is the spec's; a limit of N allows N. A caller that opens larger files may
/// raise any of them, starting from the default:
///
/// ```
/// let mut limits = ifcx_param::definition::FileLimits::default();
/// limits.cut_work *= 4;
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct FileLimits {
    /// Instances evaluated: each top-level instance, and each placement of a generated child.
    pub instances: u64,
    /// Vertices baked, as `limitOutput` counts them.
    pub vertices: u64,
    /// Weighted cost, as `limitCost` counts it, over all instances and flex cases.
    pub cost: u64,
    /// `lookup` units, as `limitLookup` counts them, over all instances and flex cases.
    pub lookup: u64,
    /// Bytes of the values of shared children and of the keys of `uses` and `packages`, as
    /// `limitValueBytes` counts them, over all instances and flex cases.
    pub value_bytes: u64,
    /// The work of cuts, as `limitCutWork` counts it, over all hosts that are within that limit.
    pub cut_work: u64,
}

impl Default for FileLimits {
    fn default() -> Self {
        Self {
            instances: 100_000,
            vertices: 50_000_000,
            cost: 1_000_000_000,
            lookup: 1_000_000_000,
            value_bytes: 1_677_721_600,
            cut_work: 80_000_000,
        }
    }
}

/// One of [`FileLimits`]. It has no registry code: exceeding it is no error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum FileLimit {
    /// [`FileLimits::instances`].
    Instances,
    /// [`FileLimits::vertices`].
    Vertices,
    /// [`FileLimits::cost`].
    Cost,
    /// [`FileLimits::lookup`].
    Lookup,
    /// [`FileLimits::value_bytes`].
    ValueBytes,
    /// [`FileLimits::cut_work`].
    CutWork,
}

/// The diagnostic of a file whose evaluation stopped.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct FileStop {
    /// The limit exceeded.
    pub limit: FileLimit,
    /// The path of the top-level instance being evaluated; `None` for a flex case.
    pub path: Option<String>,
}

impl fmt::Display for FileStop {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let what = match self.limit {
            FileLimit::Instances => "instances evaluated",
            FileLimit::Vertices => "vertices baked",
            FileLimit::Cost => "weighted cost",
            FileLimit::Lookup => "lookup units",
            FileLimit::ValueBytes => "bytes of values and use sites",
            FileLimit::CutWork => "work of cuts",
        };
        write!(f, "evaluation stopped at the per-file limit on {what}, at ")?;
        match &self.path {
            Some(path) => write!(f, "instance {path}"),
            None => f.write_str("a flex case"),
        }
    }
}

/// What is left of each per-file limit, and the first one exceeded. A charge takes `&self`, so
/// every definition an instance expands draws from the one meter.
#[derive(Debug)]
pub(crate) struct FileMeter {
    /// By `FileLimit as usize`.
    left: [Cell<u64>; 6],
    exceeded: Cell<Option<FileLimit>>,
}

impl FileMeter {
    pub(super) fn exceeded(&self) -> Option<FileLimit> {
        self.exceeded.get()
    }
}

/// Charges `units` to the file, if there is one; `false` once any per-file limit is exceeded.
#[must_use]
pub(super) fn charge(file: Option<&FileMeter>, limit: FileLimit, units: u64) -> bool {
    let Some(meter) = file else { return true };
    if meter.exceeded().is_some() {
        return false;
    }
    let left = &meter.left[limit as usize];
    match left.get().checked_sub(units) {
        Some(rest) => left.set(rest),
        None => meter.exceeded.set(Some(limit)),
    }
    meter.exceeded().is_none()
}

/// Charges an instance's weighted cost, in step 4.
pub(super) fn charge_cost(file: Option<&FileMeter>, cost: u64) -> Result<(), Failure> {
    if charge(file, FileLimit::Cost, cost) {
        Ok(())
    } else {
        Err(Failure::Pending { path: "#".into() })
    }
}

/// A top-level instance of a file.
#[derive(Debug, Clone)]
pub struct Instance<'a> {
    /// Its node path, as the file writes it.
    pub path: &'a str,
    /// The definition it pins.
    pub definition: &'a Definition,
    /// Its values.
    pub given: Given<'a>,
}

/// Where an [`Instance`]'s values come from.
#[derive(Debug, Clone)]
pub enum Given<'a> {
    /// The composed occurrence, as [`Definition::evaluate_node_with`] takes it.
    Node(&'a Composition<'a>),
    /// The composed occurrence and its context, as [`Definition::evaluate_node_within`] takes them. A caller
    /// evaluates the host first ([`Definition::reads_host`]).
    NodeWithin(&'a Composition<'a>, &'a Context),
    /// Resolved values and their context, as [`Definition::evaluate_in`] takes them.
    Values(&'a BTreeMap<String, Value>, &'a Context),
}

/// Why a top-level instance has no result.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum InstanceFailure {
    /// It did not evaluate.
    Evaluation(NodeFailure),
    /// It did not bake.
    Bake(BakeError),
    /// A per-file limit stopped the evaluation at it or before it: it is pending
    /// ([`FileRun::stopped`] gives the diagnostic).
    Stopped,
}

impl fmt::Display for InstanceFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Evaluation(e) => e.fmt(f),
            Self::Bake(e) => e.fmt(f),
            Self::Stopped => f.write_str("pending: a per-file limit stopped the evaluation"),
        }
    }
}

impl std::error::Error for InstanceFailure {}

/// The evaluation of one file: the budget its flex cases and top-level instances share, and the
/// catalog packages its type nodes pin, each read once.
///
/// The per-file wall time is the host's, since this crate reads no clock. A host that runs out
/// of time drops the iterator [`FileRun::evaluate`] returns, which leaves the instances it has not
/// given pending. To stop within an instance, [`Resolve::exhausted`] returns true, which leaves
/// that instance pending as it evaluates; `limitOutput` bounds its bake, and the kernel its own calls.
#[derive(Debug)]
pub struct FileRun {
    meter: FileMeter,
    stopped: Option<FileStop>,
    /// The catalog packages the type nodes pin and the rows they name, each read once.
    catalogs: Catalogs,
}

impl FileRun {
    /// Preflight the context against both limits before copying fields from the host.
    /// The evaluation charges the chosen binding. Each additional binding
    /// compared for a shared opening stays charged to the file here.
    #[cfg(feature = "layer")]
    pub(crate) fn bind_host<'a>(
        &mut self,
        path: &str,
        def: &Definition,
        around: &super::Surroundings<'_>,
        comparison: bool,
        lookup: impl Fn(&str) -> Option<&'a Value>,
    ) -> Result<Context, InstanceFailure> {
        let left = &self.meter.left[FileLimit::ValueBytes as usize];
        let before = left.get();
        let mut meter = super::eval::Meter::new(Some(&self.meter), None);
        let result = def.bind_host(around, &mut meter, lookup);
        if result.is_ok() && !comparison {
            left.set(before);
        }
        if !self.settle(Some(path)) {
            return Err(InstanceFailure::Stopped);
        }
        result.map_err(|e| InstanceFailure::Evaluation(NodeFailure::Evaluation(e)))
    }

    /// Cuts the host at `path` ([`crate::cut::cut_host`]), what it reads and makes charged to the file as a bake is.
    /// Once a per-file limit is exceeded, here or before, the host is pending.
    #[cfg(feature = "layer")]
    pub(crate) fn cut(
        &mut self,
        path: &str,
        bake: &Bake,
        voids: &[crate::cut::HostVoid<'_>],
        kernel: &mut dyn Kernel,
    ) -> Result<crate::cut::CutHost, crate::cut::CutError> {
        let pending = || crate::cut::CutError::Pending { part: "#".into() };
        if self.stopped.is_some() {
            return Err(pending());
        }
        let mut budget = super::Budget::of(Some(&self.meter));
        let result = crate::cut::cut_host_in(bake, voids, kernel, &mut budget);
        match self.settle(Some(path)) {
            true => result,
            false => Err(pending()),
        }
    }

    /// A run with nothing charged yet.
    pub fn new(limits: FileLimits) -> Self {
        let FileLimits {
            instances,
            vertices,
            cost,
            lookup,
            value_bytes,
            cut_work,
        } = limits;
        Self {
            meter: FileMeter {
                left: [instances, vertices, cost, lookup, value_bytes, cut_work].map(Cell::new),
                exceeded: Cell::new(None),
            },
            stopped: None,
            catalogs: Catalogs::default(),
        }
    }

    /// Evaluates and bakes `instances` one by one, in the order of their paths by UTF-16 code
    /// units, whatever order they are given in. Each item is an instance's path and its result,
    /// computed when the iterator reaches it. Once a per-file limit is exceeded, the instance
    /// being evaluated and every later one give [`InstanceFailure::Stopped`]. A file's paths are
    /// distinct, and this does not check it: instances with equal paths each evaluate and charge
    /// the file, in the order given.
    ///
    /// `kernel` is for boolean records, as [`Evaluation::bake`] takes it.
    ///
    /// The iterator borrows the run, but its items only the instances, so a host may keep them
    /// and use the run again.
    pub fn evaluate<'a, 'i: 'a>(
        &'a mut self,
        mut instances: Vec<Instance<'i>>,
        profile: &'a [String],
        resolver: &'a dyn Resolve,
        kernel: &'a mut dyn Kernel,
    ) -> impl Iterator<Item = (&'i str, Result<(Evaluation, Bake), InstanceFailure>)> + 'a {
        instances.sort_by(|a, b| a.path.encode_utf16().cmp(b.path.encode_utf16()));
        instances.into_iter().map(move |instance| {
            let result = self.instance(&instance, profile, resolver, kernel);
            (instance.path, result)
        })
    }

    /// As [`Document::flex_with`], the case's weighted cost, `lookup` units and value bytes charged
    /// to the file. `None` when a per-file limit interrupts the case or stopped the run before it.
    pub fn flex(
        &mut self,
        document: &Document,
        values: &BTreeMap<String, Value>,
        representations: &[String],
        resolver: &dyn Resolve,
    ) -> Option<Flex> {
        if self.stopped.is_some() {
            return None;
        }
        // A flex case is no instance of the file, so neither are the children it generates.
        let instances = &self.meter.left[FileLimit::Instances as usize];
        let left = instances.replace(u64::MAX);
        let definition = document.definition();
        let context = super::Context::default();
        let flex = definition.flex_in(
            values,
            Form::Stored,
            representations,
            &context,
            resolver,
            Some(&self.meter),
        );
        instances.set(left);
        self.settle(None).then_some(flex)
    }

    /// The limit that stopped the evaluation and where, once one has.
    pub fn stopped(&self) -> Option<&FileStop> {
        self.stopped.as_ref()
    }

    /// Records a limit exceeded at the instance at `path`, or in a flex case; whether none was.
    fn settle(&mut self, path: Option<&str>) -> bool {
        self.stopped = self.meter.exceeded().map(|limit| FileStop {
            limit,
            path: path.map(str::to_string),
        });
        self.stopped.is_none()
    }

    fn instance(
        &mut self,
        instance: &Instance<'_>,
        profile: &[String],
        resolver: &dyn Resolve,
        kernel: &mut dyn Kernel,
    ) -> Result<(Evaluation, Bake), InstanceFailure> {
        if self.stopped.is_some() {
            return Err(InstanceFailure::Stopped);
        }
        let result = self.evaluate_and_bake(instance, profile, resolver, kernel);
        match self.settle(Some(instance.path)) {
            true => result,
            false => Err(InstanceFailure::Stopped),
        }
    }

    fn evaluate_and_bake(
        &self,
        instance: &Instance<'_>,
        profile: &[String],
        resolver: &dyn Resolve,
        kernel: &mut dyn Kernel,
    ) -> Result<(Evaluation, Bake), InstanceFailure> {
        let file = Some(&self.meter);
        if !charge(file, FileLimit::Instances, 1) {
            return Err(InstanceFailure::Stopped);
        }
        let mut trace = Trace {
            file,
            catalogs: Some(&self.catalogs),
            ..Trace::default()
        };
        let host = Host::new(resolver);
        let definition = instance.definition;
        let evaluation = match instance.given {
            Given::Node(node) => {
                let context = Context::default();
                definition.evaluate_node_traced(node, profile, &context, &host, &mut trace)
            }
            Given::NodeWithin(node, context) => {
                definition.evaluate_node_traced(node, profile, context, &host, &mut trace)
            }
            Given::Values(values, context) => definition
                .run(values, None, profile, context, &host, &mut trace)
                .map_err(NodeFailure::Evaluation),
        }
        .map_err(InstanceFailure::Evaluation)?;
        let bake = evaluation
            .bake_in(kernel, file)
            .map_err(InstanceFailure::Bake)?;
        Ok((evaluation, bake))
    }
}

/// What [`check_schemas`] finds on a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum SchemaIssue {
    /// The descriptor equals no published version: a validation error of the file.
    Differs,
    /// The descriptor is version 1 of a type IFCX had no quantity kind for, plus a `quantityKind`:
    /// valid, with a lint warning. The kind is one version 1 gives no type, and is not checked
    /// further: it says nothing about the input.
    AddedKind,
}

impl SchemaIssue {
    /// The registry code; `None` for the lint warning, which has none.
    pub fn registry_code(self) -> Option<&'static str> {
        match self {
            Self::Differs => Some("schemaDiffers"),
            Self::AddedKind => None,
        }
    }
}

impl fmt::Display for SchemaIssue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Differs => "the schema descriptor equals no published version",
            Self::AddedKind => "the schema descriptor adds a quantity kind to version 1",
        })
    }
}

/// Compares the descriptors in `schemas`, the `schemas` of an IFCX file, with every published
/// version of the core schema and of the generated-schema projection (`spec/wire-schemas.md`,
/// Schema versions). Gives each key with an issue, in key order: the `attribute` of the diagnostic.
/// Each key is compared by itself, so a file may mix versions.
///
/// `definitions` are the loaded definitions the file pins. They give each input's type; the
/// descriptor never does. A value or slot key is compared with its input in every definition of its
/// `definitionKey` that declares it. Two versions that wrongly declare one id with two types are
/// both compared, and an error in either counts.
///
/// An `ifcxparam::` key of no family that no core schema holds, such as one of a later version,
/// gives [`SchemaIssue::Differs`]. Nothing is given for a stock or publisher key, a value or slot key
/// of a definition not given or that names no input of its family, or a `bind` key, which has no
/// descriptor yet. An object whose definition is unresolved is baked only, and its descriptors are
/// not to be trusted.
pub fn check_schemas<'f, 'd>(
    schemas: &'f BTreeMap<String, Value>,
    definitions: impl IntoIterator<Item = &'d Definition>,
) -> Vec<(&'f str, SchemaIssue)> {
    // Each input's rows of the projection, by definitionKey and id: one, unless versions disagree.
    let mut inputs: BTreeMap<(&str, &str), BTreeSet<&str>> = BTreeMap::new();
    for definition in definitions {
        for (id, input) in &definition.inputs {
            let rows = inputs.entry((definition.key.as_str(), id.as_str()));
            rows.or_default().extend(input.ty.projected());
        }
    }
    let compare = |key: &str, descriptor: &Value| {
        if let Some(found) = published().core(key, descriptor) {
            return issue(found);
        }
        let (family, rest) = match key.strip_prefix("ifcxparam::")?.split_once("::") {
            Some((family @ ("value" | "slot"), rest)) => (family, rest),
            Some(("bind", _)) => return None,
            _ => return Some(SchemaIssue::Differs),
        };
        let mut worst = None;
        for row in inputs.get(&rest.rsplit_once("::")?)? {
            if (*row == "slot") == (family == "slot") && worst != Some(SchemaIssue::Differs) {
                worst = issue(published().generated(row, descriptor)).or(worst);
            }
        }
        worst
    };
    schemas
        .iter()
        .filter_map(|(key, descriptor)| Some((key.as_str(), compare(key, descriptor)?)))
        .collect()
}

fn issue(found: Match) -> Option<SchemaIssue> {
    match found {
        Match::Equal => None,
        Match::AddedKind => Some(SchemaIssue::AddedKind),
        Match::Differs => Some(SchemaIssue::Differs),
    }
}
