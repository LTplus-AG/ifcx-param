// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! One evaluation of a [`Definition`]: resolved values, checks, procedural records, the material
//! partition and `sourceHash`, in the canonical order of `spec/evaluation.md`.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::ops::Range;
use std::sync::Arc;

use super::bake::{leaves_plane, marker, normal_length, orthogonal, profile_outline, Placement};
use super::element::{root_record, ElementChild};
use super::file::{self, FileLimit, FileMeter};
use super::nest::{Host, Resolve};
use super::record::{Frames, Prefix, Record, RecordSet, Size};
use super::slot::{Form, SlotValue};
use super::step4;
use super::{
    item, port_fault, token, utf16_order, Catalogs, Definition, Fate, Frame, Input, Member, Op,
    Port, PortMember, Profile, Solid, SourceSpan, UNTYPED,
};
use crate::document::Flex;
use crate::expr::{
    evaluate_tracking, input_literal, is_nfc, lower, past_string_cap, typecheck, Charge, EvalError,
    EvalErrorCode, LookupMeter, Node, NodeKind, Scope, Type, Val, Values,
};
use crate::hash::value_digest;
use crate::identity::GeneratedChild;
use crate::jcs::{write_string, write_value, Length, Sink, Value};
use crate::kernel::polygon::{self, Invalid};
use crate::kernel::{segments, Mesh, Outline, Steps, STEPS};
use crate::schema::pattern;

/// A validation error of a given value (`spec/value-resolution.md`, Stored values).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidationError {
    /// The registry code (`undeclaredKey`, `nullValue`, `valueType`, `enumMember`, `notNfc`,
    /// `missingMaterial`).
    pub code: &'static str,
    /// The input id or the undeclared key the value names.
    pub input: String,
    /// For a member of a slot value's `values`, at any depth, the JSON Pointer to it within the
    /// input's value: `/values/projection` (`spec/evaluation.md`, Diagnostics).
    pub pointer: Option<String>,
}

/// Why an instance did not evaluate.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Failure {
    /// The validation errors of the given values, all of them, which leave the instance not
    /// evaluable: the undeclared keys first, then the inputs in input id order.
    Validation(Vec<ValidationError>),
    /// The first root check in id order that failed with severity `error`.
    Check(String),
    /// The first check in id order, of a definition a non-shared `use` expands, that failed
    /// with severity `error`.
    NestedCheck {
        /// The use site, `handle:sash1` (`spec/evaluation.md`, Field paths).
        site: String,
        /// The check id.
        id: String,
    },
    /// The first failing check, as [`Failure::Check`] and [`Failure::NestedCheck`], when it is not
    /// false but an evaluation error reached it, such as `divisionByZero`. The check has failed
    /// just the same (Annex C item 185).
    CheckError {
        /// The use site, empty for a check of the root definition.
        site: String,
        /// The check id.
        id: String,
        /// The [`Failure::Evaluation`] that reached the check, its field paths from the root.
        error: Box<Failure>,
    },
    /// An evaluation error: its registry code, the field path where it arose and, for an
    /// error in a derived value, the field path where it took effect.
    Evaluation {
        /// The registry code: `interval`, `nonPositiveSize`, `hollowWall`, `polygon`,
        /// `nonFinite` (an outline point or a cap's width or height, at the profile or the
        /// `block`, a polygon's point, signed area or
        /// extent, at its `points`, or a value the `sourceHash` preimage cannot hold, at `#/inputs`),
        /// `frameAxis`, `profileFrame`, `portPhases`, `portSize`, `portVoltageType`, `ifcBound`, `ifcEnumeration`, or the registry
        /// code an expression raises.
        code: &'static str,
        /// The field path, `#/representations/0/ops/1/depth`.
        path: String,
        /// The field path of the vertex that read the derived value, when one did.
        at: Option<String>,
        /// Where the error arose in the expression text, for a definition loaded from source
        /// form; `None` otherwise.
        source: Option<SourceSpan>,
    },
    /// A value test of a member of a slot value the instance gives, which fails when step 6
    /// expands a use of the slot (`spec/value-resolution.md`, Range, step and allowed): at the
    /// nested input under the use site, on the instance's slot key that holds the value.
    SlotMember {
        /// The registry code: `range`, `step` or `allowed`.
        code: &'static str,
        /// The field path of the nested input, `latch#/inputs/projection`.
        path: String,
        /// The instance's slot input whose value holds the member.
        key: String,
        /// The member's JSON Pointer within that input's value, `/values/projection`.
        pointer: String,
    },
    /// A load error that step 6 finds, which leaves the instance not evaluable:
    /// `meshUnresolved`, a supplied mesh the instance places that is unresolved or whose digest,
    /// chosen by value, is not on the pin list (`spec/error-codes.md`, Resolution).
    Load {
        /// The registry code.
        code: &'static str,
        /// The field path of the member that names the mesh, the `mesh` op's `digest`.
        path: String,
    },
    /// An instance exceeded a record, list or lookup limit. Its diagnostic carries no path
    /// (`spec/evaluation.md`, Diagnostics).
    Limit {
        /// The registry code.
        code: &'static str,
    },
    /// A watchdog stopped the instance (`spec/limits.md`, Watchdogs): it is pending, nothing is
    /// baked and no error is reported. Watchdogs bound polygon work, actual lookup scans and the text
    /// that `concat` joins.
    Pending {
        /// The field path of the member whose work tripped it.
        path: String,
    },
    /// A per-instance charge of step 4 (`limitUseDepth`, `limitUseCount`, `limitSlotBytes`,
    /// `limitCost`, `limitBooleanDepth`) that the slot values in effect fail (`spec/limits.md`, The
    /// static recurrence), or `limitNodeOps`.
    Charge {
        /// The registry code.
        code: &'static str,
        /// The instance's slot input such that, with that slot's uses counted as at load, a
        /// charge with `code` would pass, when exactly one is. A later charge may still fail
        /// then, and names its own key where exactly one slot input qualifies for it. None where
        /// the slot values in effect give more nodes than `limitUseCount`, or `limitNodeOps` fails, or
        /// the slot values the instance gives, those nested in them included, times the ops that
        /// `limitNodeOps` counts are more than 1,000,000.
        key: Option<String>,
    },
    /// A slot candidate in effect that does not resolve (`unresolved`), resolves to another
    /// definition (`pinMismatch`) or fails to load (its first load error's code); or a failed
    /// load check (`slotClass`, `slotRequires`, ...) of a slot `default`, or of a slot value
    /// inside one, that loading did not check. Kind `load`: the instance is not evaluable.
    Slot {
        /// The registry code.
        code: &'static str,
        /// The slot path of the slot input whose value names the candidate: `frame`, or
        /// `frame.bracket` for a slot of a candidate, or `leaf/frame` for a slot of a
        /// definition the `use` `leaf` reaches (`spec/hashes-records.md`, H6).
        slot: String,
        /// The instance's slot input whose value holds the candidate's pin, when the instance
        /// gives it.
        key: Option<String>,
        /// For a member of that input's value, its JSON Pointer: `/values/projection`.
        pointer: Option<String>,
        /// For a `default` of the definition evaluated, or a member of one, its field path:
        /// `/inputs/frame/default/values/bracket`.
        path: Option<String>,
    },
    /// A chain of uses that returns to a definition already on it through a slot value
    /// (`spec/evaluation.md`, The graph). It carries the slot path of the slot or use that
    /// reaches that definition again.
    SlotCycle {
        /// The slot path, as in [`Failure::Slot`].
        slot: String,
        /// The instance's slot input whose value selects the chain, when one does.
        key: Option<String>,
    },
    /// An expression reached a construct the crate does not implement yet (registry code
    /// `unsupported`). Not a failure of the document: it is valid as far as the crate checked it.
    Unsupported {
        /// The field path where the expression stopped.
        path: String,
        /// What it reached.
        what: String,
        /// The field path of the vertex that read the derived value, when one did.
        at: Option<String>,
        /// Where the expression stopped in its text, for a definition loaded from source form;
        /// `None` otherwise.
        source: Option<SourceSpan>,
    },
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Validation(errors) => {
                let all: Vec<String> = errors
                    .iter()
                    .map(|e| format!("{} on {}", e.code, e.input))
                    .collect();
                write!(f, "not evaluable: {}", all.join(", "))
            }
            Self::Check(id) => write!(f, "check {id} failed"),
            Self::NestedCheck { site, id } => write!(f, "check {id} failed at {site}"),
            Self::CheckError { site, id, error } if site.is_empty() => {
                write!(f, "check {id} cannot be computed: {error}")
            }
            Self::CheckError { site, id, error } => {
                write!(f, "check {id} at {site} cannot be computed: {error}")
            }
            Self::Limit { code } => write!(f, "{code}: a limit metered per instance"),
            Self::Charge { code, key } => {
                write!(f, "{code}: a per-instance charge")?;
                if let Some(k) = key {
                    write!(f, " through slot {k}")?;
                }
                Ok(())
            }
            Self::Load { code, path } => write!(f, "not evaluable: {code} at {path}"),
            Self::Pending { path } => write!(f, "pending at {path}: a watchdog tripped"),
            Self::Slot {
                code,
                slot,
                pointer,
                ..
            } => {
                write!(f, "{code} at slot {slot}")?;
                pointer.iter().try_for_each(|p| write!(f, ", {p}"))
            }
            Self::SlotCycle { slot, .. } => write!(f, "slotCycle at slot {slot}"),
            Self::SlotMember {
                code,
                path,
                key,
                pointer,
            } => write!(f, "{code} at {path}, from {key} {pointer}"),
            Self::Evaluation { code, path, at, .. } => {
                write!(f, "{code} at {path}")?;
                at.iter().try_for_each(|at| write!(f, ", read at {at}"))
            }
            Self::Unsupported { path, what, at, .. } => {
                write!(f, "unsupported at {path}: {what}")?;
                at.iter().try_for_each(|at| write!(f, ", read at {at}"))
            }
        }
    }
}

impl std::error::Error for Failure {}

impl Failure {
    /// The `ifcxparam::stale` marker a writer sets after this failure: `{"status": "failed",
    /// "reason"}`, the reason being the error's registry code, or the marker reason `checkFailed`
    /// for a failed check, which raises no code (Annex C item 41). `None` for validation
    /// and load errors, which leave the instance not evaluable rather than failed, for a pending
    /// instance, which writes nothing, and for [`Failure::Unsupported`], which is no failure of
    /// the document.
    pub fn marker(&self) -> Option<Value> {
        match self {
            Self::Check(_) | Self::NestedCheck { .. } | Self::CheckError { .. } => {
                Some(marker("failed", "checkFailed"))
            }
            Self::Evaluation { code, .. }
            | Self::SlotMember { code, .. }
            | Self::Limit { code }
            | Self::Charge { code, .. } => Some(marker("failed", code)),
            Self::SlotCycle { .. } => Some(marker("failed", "slotCycle")),
            // Kind `load`: the instance is not evaluable, as for a validation error.
            Self::Slot { .. } | Self::Load { .. } => None,
            Self::Validation(_) | Self::Pending { .. } | Self::Unsupported { .. } => None,
        }
    }
}

impl Failure {
    /// This failure of a definition a `use` expands at `site`, its field paths under the site.
    pub(super) fn under(self, site: &str) -> Self {
        let at = |p: Option<String>| p.map(|p| under(site, &p));
        match self {
            Self::Check(id) => Self::NestedCheck {
                site: site.to_string(),
                id,
            },
            Self::NestedCheck { site: s, id } => Self::NestedCheck {
                site: format!("{site}/{s}"),
                id,
            },
            Self::CheckError { site: s, id, error } => Self::CheckError {
                site: match s.is_empty() {
                    true => site.to_string(),
                    false => format!("{site}/{s}"),
                },
                id,
                error: Box::new(error.under(site)),
            },
            Self::Evaluation {
                code,
                path,
                at: read,
                source,
            } => Self::Evaluation {
                code,
                path: under(site, &path),
                at: at(read),
                source,
            },
            Self::Unsupported {
                path,
                what,
                at: read,
                source,
            } => Self::Unsupported {
                path: under(site, &path),
                what,
                at: at(read),
                source,
            },
            Self::Pending { path } => Self::Pending {
                path: under(site, &path),
            },
            Self::SlotMember {
                code,
                path,
                key,
                pointer,
            } => Self::SlotMember {
                code,
                path: under(site, &path),
                key,
                pointer,
            },
            Self::Load { code, path } => Self::Load {
                code,
                path: under(site, &path),
            },
            other => other,
        }
    }
}

/// A field path of a definition a `use` expands at `site`, written from the parent: `#/x` at
/// `u` is `u#/x`, and `v#/x` is `u/v#/x`.
pub(super) fn under(site: &str, path: &str) -> String {
    match path.starts_with('#') {
        true => format!("{site}{path}"),
        false => format!("{site}/{path}"),
    }
}

/// A successful evaluation.
#[derive(Debug, Clone, PartialEq)]
pub struct Evaluation {
    pub(super) child_order: Vec<String>,
    pub(super) children: BTreeMap<String, (Frames, Evaluation)>,
    pub(super) records: RecordSet,
    partition: Value,
    source_preimage: Value,
    source_hash: String,
    body_keys: BTreeMap<String, (Value, String)>,
    /// Each port whose `when` holds to its evaluated form, when the definition declares ports.
    pub(super) ports: Option<Value>,
    /// The evaluated `interface.outputs` by id, when the definition declares them.
    pub(super) published: Option<Value>,
    properties: BTreeMap<String, Value>,
    /// The attributes evaluated of each member of `ifc` that belongs on the instance, by name.
    ifc: BTreeMap<&'static str, BTreeMap<String, Value>>,
    pub(super) language: String,
    pub(super) document_digest: String,
    /// Each table read to its package document digest.
    pub(super) packages: BTreeMap<String, String>,
    /// Each use site expanded to the document digest pinned there.
    pub(super) uses: BTreeMap<String, String>,
    /// Each representation entry that wrote records, in the definition's order: its key and
    /// the range of its records in that key's list. Entries may share a key.
    pub(super) entries: Vec<(String, Range<usize>)>,
    /// Each supplied mesh step 6 resolved, by its digest, whether or not a record places it.
    pub(super) meshes: BTreeMap<String, Arc<Mesh>>,
    /// The field path of each op whose records an `of` takes as their union, a boolean record at
    /// that path.
    pub(super) composed: BTreeSet<String>,
    pub(super) other_row: Option<OtherRow>,
    /// Its definition's `<id>@<version>` and `definitionKey`, by which a node stores a generated child.
    pub(super) pin: String,
    pub(super) key: String,
    /// The materials and slot values of a generated child, as a node stores them, by input id.
    pub(super) carried: BTreeMap<String, Value>,
    /// Set on a child that an `element` op makes.
    pub(super) element: Option<ElementChild>,
}

/// The row of a table that an occurrence's values match, when its type node names another
/// ([`Evaluation::other_row`]).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct OtherRow {
    /// The table's name.
    pub table: String,
    /// The first of the rows matched, in id order.
    pub row: String,
}

impl Evaluation {
    /// A warning, which has no registry code: the occurrence's values match other rows than the
    /// one its type node names, by inputs the type node leaves open to it, so the article number of the
    /// type node may be another product's (`spec/value-resolution.md`, Tables that check themselves). A
    /// value that is not open makes it a `rowMismatch`. `None` for values given without nodes.
    pub fn other_row(&self) -> Option<&OtherRow> {
        self.other_row.as_ref()
    }

    /// The class and the material of a child that an `element` op makes (1.1). `None` for an instance and
    /// for a shared child, which have a definition. Such a child has no source hash, no body key and no
    /// document of its own: those are empty, and the derived record of the instance lists what it bakes.
    pub fn element(&self) -> Option<&ElementChild> {
        self.element.as_ref()
    }

    /// The child of an `element`, with the records of its entries and nothing else yet.
    pub(super) fn of_element(
        element: ElementChild,
        records: RecordSet,
        entries: Vec<(String, Range<usize>)>,
        properties: BTreeMap<String, Value>,
        ifc: BTreeMap<String, Value>,
    ) -> Self {
        let mut members = BTreeMap::new();
        if !ifc.is_empty() {
            members.insert("occurrence", ifc);
        }
        Self {
            child_order: Vec::new(),
            children: BTreeMap::new(),
            partition: partition(&records),
            records,
            source_preimage: obj([]),
            source_hash: String::new(),
            body_keys: BTreeMap::new(),
            ports: None,
            published: None,
            properties,
            ifc: members,
            language: String::new(),
            document_digest: String::new(),
            packages: BTreeMap::new(),
            uses: BTreeMap::new(),
            entries,
            meshes: BTreeMap::new(),
            composed: BTreeSet::new(),
            other_row: None,
            pin: String::new(),
            key: String::new(),
            carried: BTreeMap::new(),
            element: Some(element),
        }
    }

    /// Puts the use site `site`, where a non-shared `use` expands what placed this child, before the
    /// field paths of an `element`, which start at the instance. Those of a shared child start at its own.
    pub(super) fn root(
        &mut self,
        site: &str,
        asked: &impl Fn() -> Result<(), Failure>,
    ) -> Result<(), Failure> {
        let Some(element) = &mut self.element else {
            return Ok(());
        };
        asked()?;
        element.site = format!("{site}/{}", element.site);
        for record in self.records.representations.values_mut().flatten() {
            root_record(record, site, asked)?;
        }
        let composed = std::mem::take(&mut self.composed);
        self.composed = composed.iter().map(|path| under(site, path)).collect();
        let mut children = self.children.values_mut();
        children.try_for_each(|(_, child)| child.root(site, asked))
    }

    /// The field path of an error at `path` of the child at use site `site`, from where the paths of
    /// this one start.
    pub(super) fn path_below(&self, site: &str, path: &str) -> String {
        if self.children[site].1.element.is_some() {
            return path.to_string();
        }
        match &self.element {
            Some(element) => under(&format!("{}/{site}", element.site), path),
            None => under(site, path),
        }
    }

    /// Generated instances by use site, each with its placement frames (innermost first)
    /// and its own evaluation. Each child owns its nested shared instances. Under an odd number of mirror
    /// planes the child is a mirrored one, and [`Evaluation::shared_transform`] gives its rigid placement.
    pub fn shared_children(&self) -> &BTreeMap<String, (Frames, Evaluation)> {
        &self.children
    }

    /// The identity of each of [`Evaluation::shared_children`], by use site, under the node at
    /// `parent_path`: this instance's own path, as the file writes it. A child's own children
    /// take its [`GeneratedChild::path`], so two sites of one definition share no identity
    /// below them (`spec/limits.md`, Watchdogs and per-file limits).
    pub fn generated_children(&self, parent_path: &str) -> BTreeMap<String, GeneratedChild> {
        self.children
            .keys()
            .map(|site| (site.clone(), GeneratedChild::at(parent_path, site)))
            .collect()
    }

    /// The stored placement of the generated child at use site `site`, relative to this
    /// instance's node (`spec/transforms-identity.md`, Stored placement): the `usd::xformop`
    /// value `{"transform": T}` of its composed frame. None when no shared child is there, or
    /// when the composed frame is not finite, a case the spec gives no code yet.
    pub fn shared_transform(&self, site: &str) -> Option<Value> {
        let (frames, _) = self.children.get(site)?;
        frames.composed().transform()
    }

    /// The record set, `{"representations": {...}, "envelopes"?: {...}}`, built anew at each call.
    /// Each record lists all its frames, which the evaluation itself holds once for all the
    /// records in them, so the value can take many times the memory of the evaluation.
    pub fn records(&self) -> Value {
        self.records.to_value()
    }

    /// The frames that the records list in all, those in operands included, and those of the shared
    /// children and their records. The JSON of an evaluation grows with it.
    pub fn frame_count(&self) -> usize {
        let children = self.children.values();
        let theirs = children.map(|(frames, child)| frames.len() + child.frame_count());
        self.records.frame_count() + theirs.sum::<usize>()
    }

    /// The material partition: each baked child name to its `representation`, `part` (absent
    /// when its records take the object's material), `records` (indices into that
    /// representation's list) and `inherits`, or for an envelope
    /// its `envelope` and empty `inherits`.
    pub fn partition(&self) -> &Value {
        &self.partition
    }

    /// Each port whose `when` holds to its evaluated form, as the derived record stores them;
    /// `None` when the definition declares no ports.
    pub fn ports(&self) -> Option<&Value> {
        self.ports.as_ref()
    }

    /// The value of each of `interface.outputs` (1.1) in its stored form, by its id, as the derived record
    /// holds them for the objects that read this one as their host. `None` when the definition declares none.
    pub fn outputs(&self) -> Option<&Value> {
        self.published.as_ref()
    }

    /// Each declared property's value in its stored form, by its key: a quantity in SI. One whose
    /// `when` is false is left out.
    pub fn properties(&self) -> &BTreeMap<String, Value> {
        &self.properties
    }

    /// The IFC attributes of the instance as a writer stores them in `ifcxparam::ifc`
    /// (`docs/spec-sketch.md`, Properties and IFC attributes): `{"occurrence": {<attribute>: <value>}}`,
    /// and on a generated child, which has no type node, also `type`. `None` when the definition
    /// declares none of them.
    pub fn ifc(&self) -> Option<Value> {
        let members = self.ifc.iter();
        let members: BTreeMap<String, Value> = members
            .map(|(member, attributes)| (member.to_string(), Value::Object(attributes.clone())))
            .collect();
        (!members.is_empty()).then_some(Value::Object(members))
    }

    /// The `sourceHash` preimage.
    pub fn source_preimage(&self) -> &Value {
        &self.source_preimage
    }

    /// `sourceHash`.
    pub fn source_hash(&self) -> &str {
        &self.source_hash
    }

    /// The `bodyKey` preimage for representation identifier `representation` (`Body`,
    /// `Clearance`, ...), when present in the evaluated profile.
    pub fn body_key_preimage(&self, representation: &str) -> Option<&Value> {
        self.body_keys.get(representation).map(|(pre, _)| pre)
    }

    /// `bodyKey` for representation identifier `representation`, when present in the evaluated
    /// profile.
    pub fn body_key(&self, representation: &str) -> Option<&str> {
        self.body_keys
            .get(representation)
            .map(|(_, digest)| digest.as_str())
    }
}

/// Whether each record-set key holds split records, with a `part`, and unsplit ones, without.
/// Load rejects a mix among a definition's own solids, so a mix comes from the records a
/// non-shared `use` merges in: `mixedPartition` (`spec/hashes-records.md`, Material partition).
#[derive(Default)]
struct Mixes(BTreeMap<String, Mix>);

#[derive(Default)]
struct Mix {
    split: bool,
    unsplit: bool,
    /// The `ops` of the first entry whose records made the key mixed.
    at: Option<String>,
}

impl Mixes {
    /// Notes the records an entry at field path `entry` gave its key.
    fn note(&mut self, key: &str, entry: &str, records: &[Record]) {
        if records.is_empty() {
            return;
        }
        if !self.0.contains_key(key) {
            self.0.insert(key.to_string(), Mix::default());
        }
        let mix = self.0.get_mut(key).expect("inserted");
        for r in records {
            match r.get_member("part") {
                Some(_) => mix.split = true,
                None => mix.unsplit = true,
            }
        }
        if mix.split && mix.unsplit && mix.at.is_none() {
            mix.at = Some(format!("{entry}/ops"));
        }
    }

    /// The `ops` of the first entry whose records made `key` mixed, if any did.
    fn mixed(&mut self, key: &str) -> Option<String> {
        self.0.remove(key).and_then(|m| m.at)
    }
}

/// What an evaluation keeps beside its result: each derived value that evaluated and each root
/// check's outcome, which a later failure does not discard; and, when asked for with `Some`, the
/// root's `sourceHash` values and each expanded use site's values in that form. `file` is the
/// budget of the file the instance belongs to, if any, which the evaluation charges, and `catalogs`
/// the catalog packages read for it.
#[derive(Debug, Default)]
pub(crate) struct Trace<'f> {
    pub(crate) file: Option<&'f FileMeter>,
    pub(crate) catalogs: Option<&'f Catalogs>,
    /// Flex exposes all derived values and datums, including unreferenced literals.
    pub(crate) keep_derived: bool,
    pub(crate) derived: BTreeMap<String, Value>,
    pub(crate) datums: BTreeMap<String, Value>,
    pub(crate) checks: BTreeMap<String, bool>,
    /// The outcomes of [`Run::ui`], once the values were taken.
    pub(crate) ui: Option<BTreeMap<String, Value>>,
    pub(crate) values: Option<BTreeMap<String, Value>>,
    pub(crate) uses: Option<BTreeMap<String, BTreeMap<String, Value>>>,
}

/// A material's stored value, `{ref}`.
pub(super) fn reference(r: &str) -> Value {
    obj([("ref", Value::String(r.to_string()))])
}

fn obj<const N: usize>(members: [(&str, Value); N]) -> Value {
    Value::Object(members.map(|(k, v)| (k.to_string(), v)).into())
}

pub(super) fn json(v: &Val) -> Value {
    match v {
        Val::Number(x) => Value::Number(*x),
        Val::Integer(i) => Value::Number(*i as f64),
        Val::Boolean(b) => Value::Bool(*b),
        Val::String(s) | Val::Enum(s) => Value::String(s.clone()),
        Val::List(items) => Value::Array(items.iter().map(json).collect()),
    }
}

fn numbers(v: &Val) -> Vec<f64> {
    match v {
        Val::List(items) => items
            .iter()
            .map(|i| match i {
                Val::Number(x) => *x,
                Val::Integer(n) => *n as f64,
                _ => f64::NAN,
            })
            .collect(),
        _ => Vec::new(),
    }
}

impl Definition {
    /// Evaluates an instance. `values` maps input ids to their resolved stored values, as a
    /// composed node holds them (a quantity in SI, a material as `{ref}`); an input it leaves
    /// out takes its default or is unset. `profile` is the requested bake profile's
    /// representations.
    ///
    /// Each value given is tested against its input's `range` and `step`, `allowed` or `steps`,
    /// in input id order, as an occurrence's own key is: a failure is the evaluation error
    /// `range`, `step` or `allowed` at `#/inputs/<id>` (`spec/value-resolution.md`, Range, step
    /// and allowed). A value a type node supplies is tested on the type node instead, so a
    /// caller that resolves values itself passes it only once that test has passed.
    ///
    /// A slot candidate resolves nowhere, so an instance with a slot value in effect is not
    /// evaluable (`unresolved`): [`Definition::evaluate_with`] resolves it.
    pub fn evaluate(
        &self,
        values: &BTreeMap<String, Value>,
        profile: &[String],
    ) -> Result<Evaluation, Failure> {
        self.evaluate_with(values, profile, &|_: &str, _: &str| None)
    }

    /// As [`Definition::evaluate`], with the candidate of each slot value in effect found
    /// through `resolver` and loaded, once per pin, in step 4 (`spec/value-resolution.md`, Slots
    /// and nested values): the instance's own slot values, the slot values inside their
    /// `values`, and the slot `default`s of every definition the expansion can reach. A slot
    /// value given in `values` is in its stored form, `{definition, digest, values?}`.
    pub fn evaluate_with(
        &self,
        values: &BTreeMap<String, Value>,
        profile: &[String],
        resolver: &dyn Resolve,
    ) -> Result<Evaluation, Failure> {
        self.evaluate_in(values, profile, &super::Context::default(), resolver)
    }

    /// As [`Definition::evaluate_with`], supplying external evaluation context (`handedness`,
    /// `generated`, cut-host `base` and `cuts`).
    pub fn evaluate_in(
        &self,
        values: &BTreeMap<String, Value>,
        profile: &[String],
        context: &super::Context,
        resolver: &dyn Resolve,
    ) -> Result<Evaluation, Failure> {
        let mut trace = Trace::default();
        let host = Host::new(resolver);
        self.run(values, None, profile, context, &host, &mut trace)
    }

    /// As [`Definition::evaluate`], with the values a flex case writes, over the defaults:
    /// typed literals or stored values, a material as its URI, and a material left out at its
    /// `default` URI (`spec/value-resolution.md`, V5), or unset without a default. Keeps what a flex panel shows beside
    /// the result: each derived value and the outcome of every root check, which a failed check
    /// or a later evaluation error does not discard. Both are empty when a value is rejected.
    pub(crate) fn flex(
        &self,
        given: &BTreeMap<String, Value>,
        profile: &[String],
        context: &super::Context,
        resolver: &dyn Resolve,
    ) -> Flex {
        self.flex_in(given, Form::Stored, profile, context, resolver, None)
    }

    /// As [`Definition::flex`], with `given` the `values` of a flex case: typed literals only
    /// (`docs/spec-sketch.md`, Flex cases).
    pub(crate) fn flex_case(
        &self,
        given: &BTreeMap<String, Value>,
        profile: &[String],
        context: &super::Context,
        resolver: &dyn Resolve,
    ) -> Flex {
        self.flex_in(given, Form::Literal, profile, context, resolver, None)
    }

    /// As [`Definition::flex`], charging `file`. `form` is [`Form::Literal`] for a flex case,
    /// whose values are typed literals only.
    pub(super) fn flex_in(
        &self,
        given: &BTreeMap<String, Value>,
        form: Form,
        profile: &[String],
        context: &super::Context,
        resolver: &dyn Resolve,
        file: Option<&FileMeter>,
    ) -> Flex {
        let mut trace = Trace {
            file,
            ..Trace::default()
        };
        let result = self.flex_into(given, form, profile, context, resolver, &mut trace);
        Flex {
            derived: trace.derived,
            datums: (!self.datums.is_empty()).then_some(trace.datums),
            checks: trace.checks,
            ui: trace.ui,
            result,
        }
    }

    /// The enums, the only names a typed literal reads.
    pub(super) fn enum_scope(&self) -> Scope {
        self.enum_scope
            .get_or_init(|| {
                let mut scope = Scope::new();
                for (name, members) in &self.enums {
                    #[cfg(test)]
                    meter_tests::ENUM_MEMBERS.with(|n| n.set(n.get() + members.len()));
                    // Declared at load, so they fit the grammar.
                    let _ = scope.declare_enum(name, members.iter().cloned());
                }
                scope
            })
            .clone()
    }

    /// The stored form of `v`, a typed literal a flex case expects of a value of type `ty`, or
    /// `None` when it is no such literal. A quantity may have a compound unit, and a bare number is
    /// an integer, never a quantity (`spec/types-numerics.md`, Units of an input's literals).
    pub(crate) fn expected_literal(&self, v: &Value, ty: &Type) -> Option<Value> {
        let scope = self.enum_scope();
        let lit = match (ty, v) {
            (Type::Quantity(_), Value::Object(_)) => {
                let node = lower(v, &scope).ok()?;
                let fits = typecheck(&node, &self.env).ok()??.ty.fits(ty);
                match node.kind {
                    NodeKind::Lit(lit) if fits => lit,
                    _ => return None,
                }
            }
            _ => input_literal(v, ty, &scope).ok()?,
        };
        Some(json(&Val::from_lit(&lit)))
    }

    /// The type of the expression of property `key`, when the definition declares it.
    pub(crate) fn property_type(&self, key: &str) -> Option<Type> {
        let mut outputs = self.outputs.iter();
        let out = outputs.find(|out| out.property.as_deref() == Some(key))?;
        self.type_of(out)
    }

    /// Each property's key and the type of its expression.
    pub(crate) fn property_types(&self) -> impl Iterator<Item = (&str, Type)> {
        let outputs = self.outputs.iter();
        outputs.filter_map(|out| Some((out.property.as_deref()?, self.type_of(out)?)))
    }

    fn type_of(&self, out: &super::Output) -> Option<Type> {
        Some(typecheck(&out.node, &self.env).ok()??.ty)
    }

    /// As [`Definition::flex_case`], filling `trace`.
    #[cfg(feature = "conformance")]
    pub(crate) fn flex_traced(
        &self,
        given: &BTreeMap<String, Value>,
        profile: &[String],
        context: &super::Context,
        resolver: &dyn Resolve,
        trace: &mut Trace<'_>,
    ) -> Result<Evaluation, Failure> {
        self.flex_into(given, Form::Literal, profile, context, resolver, trace)
    }

    /// As [`Definition::flex_in`], filling `trace`.
    fn flex_into(
        &self,
        given: &BTreeMap<String, Value>,
        form: Form,
        profile: &[String],
        context: &super::Context,
        resolver: &dyn Resolve,
        trace: &mut Trace<'_>,
    ) -> Result<Evaluation, Failure> {
        let scope = self.enum_scope();
        let mut flex = FlexGiven {
            form,
            uris: BTreeSet::new(),
            refused: BTreeSet::new(),
            slots: true,
        };
        let mut values = BTreeMap::new();
        for (id, v) in given {
            let stored = self.stored_flex_value(&scope, id, v);
            let ty = self.inputs.get(id).map(|i| &i.ty);
            // A material given as a URI is one, as one left at its default is.
            if stored.is_some() && ty == Some(&Type::Material) {
                flex.uris.insert(id);
            }
            // A slot value has no stored form before its candidate is known: its shape, pin and
            // digest are checked here, its own `values` with the candidate.
            let literal = match ty {
                Some(Type::Slot) => SlotValue::parse(v, Form::Stored).is_some(),
                Some(_) => stored.is_some(),
                // Reported as `undeclaredKey`.
                None => true,
            };
            if form == Form::Literal && !literal {
                flex.refused.insert(id);
            }
            values.insert(id.clone(), stored.unwrap_or_else(|| v.clone()));
        }
        for (id, input) in &self.inputs {
            if let (false, Some(uri)) = (values.contains_key(id), &input.default_uri) {
                values.insert(id.clone(), reference(uri));
                flex.uris.insert(id.as_str());
            }
        }
        let host = Host::new(resolver);
        let given = Some(&flex);
        trace.keep_derived = true;
        let evaluation = self.with_run(
            &values,
            given,
            profile,
            context,
            &host,
            trace,
            |run, trace| {
                let result = self.finish(run, trace, context);
                trace.ui = run.ui(&host);
                result
            },
        )?;
        // The one error of step 7 that is found without a kernel or a mesh, apart from
        // `limitOutput`.
        match evaluation.mesh_difference() {
            Some(path) => Err(Run::fail(path, "meshDifference")),
            None => Ok(evaluation),
        }
    }

    /// Evaluates, filling `trace`. `flex` is `Some` for flex values only, where a material left
    /// out with no default is unset. `None` is a node's values, where it is `missingMaterial`.
    pub(super) fn run(
        &self,
        values: &BTreeMap<String, Value>,
        flex: Option<&FlexGiven>,
        profile: &[String],
        context: &super::Context,
        host: &Host<'_>,
        trace: &mut Trace<'_>,
    ) -> Result<Evaluation, Failure> {
        self.with_run(values, flex, profile, context, host, trace, |run, trace| {
            self.finish(run, trace, context)
        })
    }

    /// Resolves the values and runs the checks of step 4, as [`Self::run`] does, then `then` on the run.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn with_run<T>(
        &self,
        values: &BTreeMap<String, Value>,
        flex: Option<&FlexGiven>,
        profile: &[String],
        context: &super::Context,
        host: &Host<'_>,
        trace: &mut Trace<'_>,
        then: impl FnOnce(&mut Run<'_>, &mut Trace<'_>) -> Result<T, Failure>,
    ) -> Result<T, Failure> {
        let (mut resolved, mut source_values, slots, mut errors) = self.resolve(values, flex);
        resolved.value(
            "handedness",
            Val::String(context.handedness.as_str().into()),
        );
        let mut meter = Meter::new(trace.file, Some(host));
        let bound = self.bindings(context, &mut meter)?;
        self.read_contexts(&mut resolved, &bound);
        // Step 4 (`spec/evaluation.md`, Canonical order): a candidate that is not evaluable
        // first, then every validation error, then the value tests of the values given, then
        // `slotCycle` and the per-instance charges.
        let nodes = match self.reaches_slots && flex.is_none_or(|f| f.slots) {
            true => {
                let (nodes, found) = step4::walk(self, slots, host)?;
                errors.extend(found);
                Some(nodes)
            }
            false => None,
        };
        // A slot value in effect, its `values` stored as its candidate declares them.
        if let Some(nodes) = &nodes {
            if !nodes.read_defaults(0, Some(host)) {
                return Err(Failure::Pending { path: "#".into() });
            }
            source_values.extend(nodes.source_forms(0).map(|(id, f)| (id.to_string(), f)));
        }
        if !errors.is_empty() {
            // The undeclared keys first, as given, then the inputs in input id order.
            errors.sort_by_key(|e| self.inputs.get_key_value(&e.input).map(|(id, _)| id));
            return Err(Failure::Validation(errors));
        }
        if let Some(values) = &mut trace.values {
            values.clone_from(&source_values);
        }
        // The value tests of the values given, in input id order; a default passed its test at
        // load (`spec/value-resolution.md`, Range, step and allowed).
        for (id, v) in &source_values {
            if let (true, Some(code)) = (values.contains_key(id), self.value_test(id, v)) {
                return Err(Run::fail(format!("#/inputs/{}", token(id)), code));
            }
        }
        match &nodes {
            Some(nodes) => nodes.charge(trace.file, host)?,
            // Its own bounds passed the instance limits at load.
            None => file::charge_cost(trace.file, self.cost)?,
        }
        // A root material holds a node path, `{ref}`, or in a flex case a URI, `{uri}`.
        let materials = source_values
            .iter()
            .filter(|(id, v)| self.inputs[id.as_str()].ty == Type::Material && **v != Value::Null)
            .map(|(id, v)| {
                let form = match flex.is_some_and(|f| f.uris.contains(id.as_str())) {
                    true => "uri",
                    false => "ref",
                };
                (id.clone(), Arc::new(obj([(form, v.clone())])))
            })
            .collect();
        // A generated child that is mirrored is one on its own too, and no other instance is: what a
        // flex case binds is a value to read.
        let mirrored = context.generated && context.mirror_x;
        let mut run = Run {
            def: self,
            requested: profile.to_vec(),
            profile: Vec::new(),
            within: String::new(),
            handedness: context.handedness,
            bound,
            mirrored,
            placing: 0,
            child_order: Vec::new(),
            children: BTreeMap::new(),
            values: resolved,
            stored: source_values,
            frames: match mirrored {
                true => Frames::mirrored_child(),
                false => Frames::default(),
            },
            made: Size::default(),
            steps: Steps::new(STEPS),
            meter,
            deferred: BTreeMap::new(),
            keys: super::expand::Keys::default(),
            key: String::new(),
            reads: Reads::new(self, Prefix::default()),
            prefix: Prefix::default(),
            packages: BTreeMap::new(),
            uses: BTreeMap::new(),
            materials,
            parts: BTreeMap::new(),
            sites: trace.uses.take(),
            node: nodes.as_ref().map(|nodes| (nodes, 0)),
            passed: BTreeMap::new(),
            lifted: None,
            fate: Fate::Drawn,
            unplaced: false,
            meshes: BTreeMap::new(),
            composed: BTreeSet::new(),
        };
        then(&mut run, trace)
    }

    /// Both roots and shared children run every requested entry and then the outputs.
    pub(super) fn finish(
        &self,
        run: &mut Run<'_>,
        trace: &mut Trace<'_>,
        context: &super::Context,
    ) -> Result<Evaluation, Failure> {
        run.derive(trace)?;
        run.required_contexts()?;
        run.checks(&mut trace.checks)?;
        let profile = self.effective_profile(&run.requested);
        run.profile.clone_from(&profile);
        let (mut representations, mut entries) = run.drawn(&self.entries)?;
        if !self.voids.is_empty() {
            // Whatever the bake profile, which does not name them: a host is cut by what the record states.
            run.profile.push(super::VOID.into());
            let (voids, ranges) = run.drawn(&self.voids)?;
            run.profile.pop();
            representations.extend(voids);
            entries.extend(ranges);
        }
        let mut envelopes = BTreeMap::new();
        if profile.iter().any(|p| p == "Clearance") {
            for (id, op) in &self.envelopes {
                let mut one = Vec::new();
                run.ops(&[*op], &mut one)?;
                if let Some(r) = one.pop() {
                    envelopes.insert(id.clone(), r);
                }
            }
        }
        // Outputs, after geometry (`spec/evaluation.md`, step 4, E1): the ports, then the
        // properties and `ifc.occurrence`. The ports are kept for the derived record, the
        // properties for a tool and the attributes for the layer writer. A failure fails the
        // instance.
        let mut published = BTreeMap::new();
        for out in self.interface_outputs.iter().flat_map(|o| &o.ordered) {
            if let (Some(v), Some(id)) = (run.output(out)?, &out.property) {
                published.insert(id.clone(), v);
            }
        }
        let mut ports = BTreeMap::new();
        for port in &self.ports {
            if let Some(p) = run.port(port)? {
                ports.insert(port.id.clone(), p);
            }
        }
        let mut properties = BTreeMap::new();
        let carried = match context.generated {
            true => super::child::carried(run),
            false => BTreeMap::new(),
        };
        let members = self.ifc.iter();
        let mut ifc: BTreeMap<&'static str, BTreeMap<String, Value>> = members
            .filter(|member| context.generated || **member == "occurrence")
            .map(|member| (*member, BTreeMap::new()))
            .collect();
        for out in &self.outputs {
            if context.generated || !out.pointer.starts_with("/ifc/type/") {
                let Some(v) = run.output(out)? else { continue };
                if let Some(key) = &out.property {
                    properties.insert(key.clone(), v);
                } else if let Some((member, name)) = out.ifc_attribute() {
                    ifc.entry(member).or_default().insert(name.to_string(), v);
                }
            }
        }
        let records = RecordSet {
            representations,
            envelopes,
        };
        let partition = partition(&records);
        let context_val = self.context_value(context, &run.bound);
        let cuts_val = super::context::cuts_value(&context.cuts)?;
        run.finish_packages();
        let mut source_map = BTreeMap::from([
            ("v".to_string(), Value::String("ifcx-param-source/1".into())),
            ("language".to_string(), Value::String(self.language.clone())),
            (
                "definition".to_string(),
                Value::String(self.evaluation_digest.clone()),
            ),
            (
                "uses".to_string(),
                Value::Object(
                    run.uses
                        .iter()
                        .map(|(site, d)| (site.clone(), Value::String(d.evaluation_digest.clone())))
                        .collect(),
                ),
            ),
            (
                "packages".to_string(),
                Value::Object(
                    run.packages
                        .iter()
                        .map(|(k, (e, _))| (k.clone(), Value::String(e.clone())))
                        .collect(),
                ),
            ),
            (
                "bakeProfile".to_string(),
                self.profile_value(&profile, context.cut_height),
            ),
            (
                "values".to_string(),
                Value::Object(std::mem::take(&mut run.stored)),
            ),
            ("context".to_string(), context_val),
            ("cuts".to_string(), cuts_val),
        ]);
        if let Some(base) = &context.base {
            source_map.insert("base".to_string(), crate::cut::base_value(base));
        }
        let source_preimage = Value::Object(source_map);
        // Hashing writes the preimage out, and each body key copies what it reads of it.
        run.meter.exhausted(|| "#".into())?;
        let source_hash =
            value_digest(&source_preimage).map_err(|_| Run::fail("#/inputs", "nonFinite"))?;
        let body_keys = super::body_key::compute(
            self,
            &source_preimage,
            &profile,
            (run.node, run.mirrored),
            &run.meter,
        )?;
        trace.uses = run.sites.take();
        Ok(Evaluation {
            child_order: std::mem::take(&mut run.child_order),
            children: std::mem::take(&mut run.children),
            records,
            partition,
            source_preimage,
            source_hash,
            body_keys,
            ports: self.declares_ports.then_some(Value::Object(ports)),
            published: (self.interface_outputs.is_some()).then_some(Value::Object(published)),
            properties,
            ifc,
            language: self.language.clone(),
            document_digest: self.document_digest.clone(),
            packages: std::mem::take(&mut run.packages)
                .into_iter()
                .map(|(k, (_, d))| (k, d))
                .collect(),
            uses: std::mem::take(&mut run.uses)
                .into_iter()
                .map(|(site, d)| (site, d.document_digest.clone()))
                .collect(),
            entries,
            meshes: std::mem::take(&mut run.meshes),
            composed: std::mem::take(&mut run.composed),
            other_row: None,
            pin: self.pin.clone(),
            key: self.key.clone(),
            carried,
            element: None,
        })
    }

    /// The values of this definition at a use site, in the `sourceHash` form: each input's
    /// value as `bound`, a material as the node path or URI its form `{ref}` or `{uri}` in
    /// `materials` holds, an unbound input its default (a material its default URI, V5, a slot
    /// input its slot value's `sourceHash` form), and an unset one `null`.
    pub(super) fn site_values(
        &self,
        mut bound: BTreeMap<&str, Value>,
        materials: &BTreeMap<String, Arc<Value>>,
    ) -> BTreeMap<String, Value> {
        self.inputs
            .iter()
            .map(|(id, input)| {
                let v = match material_text(materials, id) {
                    Some(material) => material.clone(),
                    None => match bound.remove(id.as_str()) {
                        Some(v) => v,
                        None => input.stored_default(),
                    },
                };
                (id.clone(), v)
            })
            .collect()
    }

    /// The RFC 8785 bytes of the object [`Self::site_values`] gives. `slot` counts the slot
    /// value in effect on a slot input, and is false where there is none. Copies no value given, and stops after the member with
    /// which they are more than `most`.
    pub(super) fn site_bytes(
        &self,
        bound: &BTreeMap<&str, Value>,
        materials: &BTreeMap<String, Arc<Value>>,
        slot: impl Fn(&str, &mut Length) -> bool,
        most: u64,
    ) -> u64 {
        let mut out = Length::default();
        out.push('{');
        for (i, (id, input)) in self.inputs.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            write_string(&mut out, id);
            out.push(':');
            // A value that has no canonical form fails where the preimage is hashed.
            let _ = match material_text(materials, id) {
                Some(material) => write_value(&mut out, material),
                None if slot(id, &mut out) => Ok(()),
                None => match bound.get(id.as_str()) {
                    Some(v) => write_value(&mut out, v),
                    None => write_value(&mut out, &input.stored_default()),
                },
            };
            if out.0 > most {
                return out.0;
            }
        }
        out.push('}');
        out.0
    }

    /// A flex value of input `id` in its stored form: a typed literal of the input's type, its
    /// enums in `scope`, and for a material input its URI, as `{uri}` or a bare string. `None`
    /// when `id` names no input or `v` is no such value: it is then given as written, and
    /// evaluation takes it as stored or, in a flex case, rejects it.
    pub(super) fn stored_flex_value(&self, scope: &Scope, id: &str, v: &Value) -> Option<Value> {
        match (&self.inputs.get(id)?.ty, v) {
            (Type::Material, v) => material_uri(v).map(reference),
            // A member of the input's enum that it does not declare: stored as its id, so that
            // evaluation rejects it as `enumMember`, as it does the stored form.
            (Type::Enum(e), Value::Object(m))
                if m.len() == 2 && m.get("enum") == Some(&Value::String(e.clone())) =>
            {
                match m.get("member") {
                    Some(Value::String(member)) => Some(Value::String(member.clone())),
                    _ => None,
                }
            }
            (ty, v) => {
                let lit = input_literal(v, ty, scope).ok()?;
                Some(json(&Val::from_lit(&lit)))
            }
        }
    }

    /// Each input's expression value, its `sourceHash` form, and the validation errors of the
    /// given values.
    #[allow(clippy::type_complexity)]
    fn resolve(
        &self,
        given: &BTreeMap<String, Value>,
        flex: Option<&FlexGiven>,
    ) -> (
        Values,
        BTreeMap<String, Value>,
        BTreeMap<String, Option<SlotValue>>,
        Vec<ValidationError>,
    ) {
        let error = |code, input: &str| ValidationError {
            code,
            input: input.to_string(),
            pointer: None,
        };
        // Given keys are free text, so they take UTF-16 order; input ids are ASCII.
        let mut errors: Vec<ValidationError> = utf16_order(given)
            .into_iter()
            .filter(|(k, _)| !self.inputs.contains_key(*k))
            .map(|(k, _)| error("undeclaredKey", k))
            .collect();
        // Every input is set below. Defaults also supply tables and derived literals.
        let mut values = Values::over(&self.defaults);
        let mut source = BTreeMap::new();
        let mut slots = BTreeMap::new();
        let form = flex.map_or(Form::Stored, |f| f.form);
        for (id, input) in &self.inputs {
            let refused = flex.is_some_and(|f| f.refused.contains(id.as_str()));
            // A slot input holds only a presence marker, which `isSet` reads; its `sourceHash`
            // form is its slot value's.
            if input.ty == Type::Slot {
                let value = match given.get(id) {
                    _ if refused => Err("valueType"),
                    Some(Value::Null) => Err("nullValue"),
                    Some(v) => match SlotValue::parse(v, form) {
                        Some(v) => Ok(slots.entry(id.clone()).or_insert(Some(v)).as_ref()),
                        None => Err("valueType"),
                    },
                    None => Ok(input.slot_default.as_ref()),
                };
                match value {
                    Ok(v) => {
                        let form = v.map_or(Value::Null, SlotValue::source_form);
                        source.insert(id.clone(), form);
                        values.input(id, v.map(|v| Val::String(v.pin.0.clone())));
                    }
                    // A value set that is not a slot value leaves the slot unset in step 4.
                    Err(code) => {
                        slots.insert(id.clone(), None);
                        errors.push(error(code, id));
                    }
                }
                continue;
            }
            let v = match (given.get(id), &input.ty) {
                _ if refused => Err("valueType"),
                (Some(v), _) => self.stored_value(input, v).map(Some),
                (None, Type::Material) if flex.is_none() => Err("missingMaterial"),
                (None, _) => Ok(input.default.as_ref().map(Val::from_lit)),
            };
            match v {
                Ok(v) => {
                    source.insert(id.clone(), v.as_ref().map_or(Value::Null, json));
                    values.input(id, v);
                }
                Err(code) => errors.push(error(code, id)),
            }
        }
        (values, source, slots, errors)
    }
}

impl Definition {
    /// `v` read as `input`'s stored form (`spec/value-resolution.md`, Stored values): a
    /// material's `{ref}` as its node path, or the code of the rule it breaks.
    pub(super) fn stored_value(&self, input: &Input, v: &Value) -> Result<Val, &'static str> {
        match (v, &input.ty) {
            (Value::Null, _) => Err("nullValue"),
            (Value::String(s), Type::String) if !is_nfc(s) => Err("notNfc"),
            (Value::Object(m), Type::Material) => match m.get("ref") {
                Some(Value::String(r)) if m.len() == 1 => Ok(Val::String(r.clone())),
                _ => Err("valueType"),
            },
            (v, ty) => match stored(v, ty) {
                Some(Val::Enum(m))
                    if !matches!(ty, Type::Enum(e)
                        if self.enums.get(e).is_some_and(|ids| ids.contains(&m))) =>
                {
                    Err("enumMember")
                }
                Some(v) => Ok(v),
                None => Err("valueType"),
            },
        }
    }

    /// The value test `input` `id` fails with its stored value `v`, if any.
    pub(super) fn value_test(&self, id: &str, v: &Value) -> Option<&'static str> {
        match (&self.inputs[id].test, v) {
            (Some(test), Value::Number(x)) => test.test(*x),
            _ => None,
        }
    }
}

/// What a flex evaluation knows of the values given beside their stored form.
pub(super) struct FlexGiven<'a> {
    /// The form the `values` of a slot value given are in.
    form: Form,
    /// The material inputs that hold a URI, not a node path.
    uris: BTreeSet<&'a str>,
    /// The inputs whose value in a flex case is no typed literal of their type.
    refused: BTreeSet<&'a str>,
    /// Whether step 4 checks the slot values with their candidates.
    slots: bool,
}

impl FlexGiven<'_> {
    /// Stored values, no material a URI.
    pub(super) fn stored(slots: bool) -> Self {
        Self {
            form: Form::Stored,
            uris: BTreeSet::new(),
            refused: BTreeSet::new(),
            slots,
        }
    }
}

/// The URI of a material given as `{uri}` or as a bare string.
impl super::Input {
    /// What a `use` site that leaves the input unset stores: its default, or null.
    fn stored_default(&self) -> Value {
        match (&self.default, &self.default_uri, &self.slot_default) {
            (Some(lit), ..) => json(&Val::from_lit(lit)),
            (None, Some(uri), _) => Value::String(uri.clone()),
            (None, None, Some(slot)) => slot.source_form(),
            (None, None, None) => Value::Null,
        }
    }
}

/// The path or URI a `use` site stores for material input `id`, of its form in `materials`.
fn material_text<'m>(materials: &'m BTreeMap<String, Arc<Value>>, id: &str) -> Option<&'m Value> {
    match &**materials.get(id)? {
        Value::Object(form) => form.values().next(),
        _ => None,
    }
}

pub(super) fn material_uri(v: &Value) -> Option<&str> {
    match v {
        Value::String(uri) => Some(uri),
        Value::Object(m) if m.len() == 1 => match m.get("uri") {
            Some(Value::String(uri)) => Some(uri),
            _ => None,
        },
        _ => None,
    }
}

/// A stored value of an input type, in the form expressions read.
pub(super) fn stored(v: &Value, ty: &Type) -> Option<Val> {
    const MAX_SAFE: f64 = 9_007_199_254_740_991.0;
    Some(match (v, ty) {
        // A stored `-0` reads as `+0` (`spec/types-numerics.md`, T3).
        (Value::Number(x), Type::Quantity(_)) if x.is_finite() => Val::Number(*x + 0.0),
        (Value::Number(x), Type::Integer) if x.fract() == 0.0 && x.abs() <= MAX_SAFE => {
            Val::Integer(*x as i64)
        }
        (Value::Bool(b), Type::Boolean) => Val::Boolean(*b),
        (Value::String(s), Type::String) => Val::String(s.clone()),
        (Value::String(s), Type::Enum(_)) => Val::Enum(s.clone()),
        _ => return None,
    })
}

/// The units of the scan watchdog that a code point of a joined text counts. Putting one in NFC took
/// 25 to 76 ns in the wasm module of 0.5.0, so an instance spends at most about 5 s on it.
const TEXT_UNITS: u64 = 16;

/// A single budget moves through all uses, including generated children.
pub(super) struct Meter<'f> {
    /// The caller, asked whether a watchdog stops the evaluation.
    host: Option<&'f Host<'f>>,
    file: Option<&'f FileMeter>,
    /// The scan watchdog: the rows that lookups read and the texts that `concat` joins.
    scans: LookupMeter,
    lookups: LookupMeter,
    list_bytes: usize,
    /// What `limitValueBytes` leaves for the uses expanded and the data packages read next.
    value_bytes: u64,
}

impl<'f> Meter<'f> {
    pub(super) fn new(file: Option<&'f FileMeter>, host: Option<&'f Host<'f>>) -> Self {
        Self {
            host,
            file,
            scans: LookupMeter::new(1_000_000_000),
            lookups: LookupMeter::new(10_000_000),
            list_bytes: 16_777_216,
            value_bytes: 16_777_216,
        }
    }

    /// Pending at field path `path` when the caller's watchdog stops the evaluation.
    pub(super) fn exhausted(&self, path: impl FnOnce() -> String) -> Result<(), Failure> {
        match self.host.is_some_and(Host::exhausted) {
            true => Err(Failure::Pending { path: path() }),
            false => Ok(()),
        }
    }

    /// The caller, for what asks it on its own.
    pub(super) fn host(&self) -> Option<&'f Host<'f>> {
        self.host
    }

    /// Counts the placement of a generated child towards the per-file limit, which a `false`
    /// says it exceeds.
    pub(super) fn child(&self) -> bool {
        file::charge(self.file, FileLimit::Instances, 1)
    }

    /// Charges `limitValueBytes` and the per-file limit, which comes first where both are exceeded,
    /// before what it counts is written: the values of a shared child about to be placed by the `use`
    /// at `path`, or a key of `uses` or `packages`. `count` counts the bytes, stopping once they are
    /// more than those it is given. So a charge past `limitValueBytes` charges the file one byte more
    /// than was left (`spec/limits.md`).
    pub(super) fn values(
        &mut self,
        path: &str,
        count: impl FnOnce(u64) -> u64,
    ) -> Result<(), Failure> {
        let left = self.value_bytes;
        let bytes = count(left).min(left + 1);
        if !file::charge(self.file, FileLimit::ValueBytes, bytes) {
            return Err(Failure::Pending { path: path.into() });
        }
        self.value_bytes = left.checked_sub(bytes).ok_or(Failure::Limit {
            code: "limitValueBytes",
        })?;
        Ok(())
    }

    /// Charges `limitValueBytes` for the key of `table` in `packages` when this is the first read
    /// of a data package's. The caller tells the per-file limit by [`Meter::stopped`].
    fn read(&mut self, table: String, reads: &mut Reads<'_>) -> Result<(), EvalError> {
        let Some(bytes) = reads.first(table) else {
            return Ok(());
        };
        self.values("", |_| bytes).map_err(|_| {
            EvalError::new(
                EvalErrorCode::LimitValueBytes,
                "instance limit on the bytes of values and keys exceeded",
            )
        })
    }

    /// Whether the scan watchdog or a per-file limit tripped: either leaves the instance pending.
    fn stopped(&self) -> bool {
        self.scans.tripped() || self.file.is_some_and(|f| f.exceeded().is_some())
    }

    /// Charges `limitLookup` and the per-file limit, which comes first where both are exceeded
    /// (`spec/limits.md`).
    fn lookup(&mut self, units: u64) -> Result<(), EvalError> {
        if !file::charge(self.file, FileLimit::Lookup, units) {
            return Err(EvalError::new(
                EvalErrorCode::LimitLookup,
                "the per-file lookup units are exceeded",
            ));
        }
        self.lookups.charge(units)
    }

    // Called just before a real scan, including eager trace work and diagnostic
    // re-evaluation. Deferred semantic charges never pass through here.
    fn scan(&mut self, event: &Charge) -> Result<(), EvalError> {
        match event {
            Charge::Lookup(units, _) => self.scans.charge(*units),
            Charge::Text(points) => self.scans.charge(points.saturating_mul(TEXT_UNITS)),
            Charge::List(_) | Charge::Read(_) => Ok(()),
        }
    }

    // Derived values are computed eagerly for the trace. Replay their charges only on
    // first read, removing each dependency before descending so diamonds pay once.
    fn apply(
        &mut self,
        charge: Charge,
        deferred: &mut BTreeMap<String, Vec<Charge>>,
        reads: &mut Reads<'_>,
    ) -> Result<(), EvalError> {
        // A direct lookup must pass its semantic limit before attempting a scan.
        if let Charge::Lookup(units, table) = charge {
            self.lookup(units)?;
            self.scans.charge(units)?;
            return self.read(table, reads);
        }
        if let Charge::Text(_) = charge {
            return self.scan(&charge);
        }
        let mut pending = Vec::new();
        let mut next = Some(charge);
        while let Some(event) = next {
            match event {
                Charge::Read(name) => {
                    if let Some(events) = deferred.remove(&name) {
                        pending.extend(events.into_iter().rev());
                    }
                }
                Charge::Lookup(units, table) => {
                    self.lookup(units)?;
                    self.read(table, reads)?;
                }
                Charge::List(bytes) => {
                    self.list_bytes = self.list_bytes.checked_sub(bytes).ok_or_else(|| {
                        EvalError::new(
                            EvalErrorCode::LimitListBytes,
                            "instance list byte limit exceeded",
                        )
                    })?;
                }
                // Charged when the derived value was computed, and no limit counts it.
                Charge::Text(_) => {}
            }
            next = pending.pop();
        }
        Ok(())
    }
}

/// The tables of a run read so far that a data package holds, each a key of `packages`.
pub(super) struct Reads<'d> {
    packages: &'d BTreeMap<String, (String, String)>,
    prefix: Prefix,
    tables: BTreeSet<String>,
}

impl<'d> Reads<'d> {
    /// None yet of `def`, in a run with this prefix.
    pub(super) fn new(def: &'d Definition, prefix: Prefix) -> Self {
        Self {
            packages: &def.packages,
            prefix,
            tables: BTreeSet::new(),
        }
    }

    /// Notes a read of `table`: the RFC 8785 bytes of its key when it is the first of a data
    /// package's.
    fn first(&mut self, table: String) -> Option<u64> {
        if !self.packages.contains_key(&table) || self.tables.contains(&table) {
            return None;
        }
        let bytes = self.prefix.quoted(&table);
        self.tables.insert(table);
        Some(bytes)
    }
}

/// The field path of a member, written out only where something names it: most evaluations fail
/// nowhere, and the path of an op can be long.
#[derive(Clone, Copy)]
pub(super) struct At<'a>(pub(super) &'a dyn fmt::Display, pub(super) &'a str);

impl fmt::Display for At<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.0, self.1)
    }
}

pub(super) struct Run<'d> {
    pub(super) requested: Vec<String>,
    /// The effective bake profile of the instance, which the entries of an `element` go by, also in a
    /// non-shared `use`.
    pub(super) profile: Vec<String>,
    /// The use site of the `element` around what evaluates and a `/`, empty outside one.
    pub(super) within: String,
    /// What `handedness` reads in this run. A `use` in an odd number of mirror planes of it passes
    /// the other side.
    pub(super) handedness: super::context::Handedness,
    /// What the declared contexts are bound to in this run.
    pub(super) bound: super::context::Bindings,
    /// Whether the frames around this run are mirrored: those of a mirrored generated child, whose
    /// geometry and ports are reflected through x = 0, or of a non-shared `use` under a `mirror`.
    pub(super) mirrored: bool,
    /// Number of placements currently drawing an op in this definition.
    pub(super) placing: usize,
    pub(super) child_order: Vec<String>,
    pub(super) children: BTreeMap<String, (Frames, Evaluation)>,
    pub(super) def: &'d Definition,
    /// The inputs, then every derived value or the error it raised, and the index of each
    /// enclosing `repeat` while its body evaluates.
    pub(super) values: Values,
    /// The root inputs' `sourceHash` forms, a material's its node path; empty in a nested run.
    pub(super) stored: BTreeMap<String, Value>,
    /// The evaluated `at` of each op enclosing the one being evaluated, and each mirror plane.
    pub(super) frames: Frames,
    /// The records made so far, for `limitRecords`, the frames that they and the shared children
    /// placed list, for `limitFrames`, and the text of the records, for `limitRecordText`, over every
    /// use the instance expands.
    pub(super) made: Size,
    /// The kernel-steps watchdog, over every use the instance expands.
    pub(super) steps: Steps,
    pub(super) meter: Meter<'d>,
    pub(super) deferred: BTreeMap<String, Vec<Charge>>,
    /// The key of the current iteration of each enclosing keyed `repeat`, outermost first.
    pub(super) keys: super::expand::Keys,
    /// The record-set key of the representation entry being expanded.
    pub(super) key: String,
    /// Each use site expanded so far, nested ones under their site, to its definition.
    pub(super) uses: BTreeMap<String, &'d Definition>,
    pub(super) reads: Reads<'d>,
    /// What stands before the paths of this run in the record set they end up in.
    pub(super) prefix: Prefix,
    pub(super) packages: BTreeMap<String, (String, String)>,
    /// The record form of each material input that holds a value: `{ref}` at the root, or the
    /// form of the input a `use` binds it to.
    pub(super) materials: BTreeMap<String, Arc<Value>>,
    /// The material of each part emitted so far, by record-set key and part, over every use
    /// the instance expands.
    pub(super) parts: BTreeMap<(String, String), Value>,
    /// When traced, the values of each use site this run expanded, by its site here.
    pub(super) sites: Option<BTreeMap<String, BTreeMap<String, Value>>>,
    /// The step 4 nodes and this run's node among them, when the instance reaches a slot: the
    /// slot values in effect and the node each `use` reaches.
    pub(super) node: Option<(&'d step4::Nodes<'d>, usize)>,
    /// The slot inputs of this run's definition that a binding passed a slot `default` held
    /// further up: how many runs up its holder is, and the slot input there whose `default` it
    /// is.
    pub(super) passed: BTreeMap<&'d str, (usize, &'d str)>,
    /// The `at` of the failure being returned, when it is a field path of the run that many
    /// runs up, which sets it once the failure has been re-rooted that far.
    pub(super) lifted: Option<(usize, String)>,
    /// Where the records of this run go: a non-shared `use` that a boolean names, or that is
    /// hidden, passes that on to the definition it expands.
    pub(super) fate: Fate,
    /// Whether the failure being returned is a `sharedOperand` or `sharedHidden` of an op that a run
    /// further up holds, which gives it its path.
    pub(super) unplaced: bool,
    /// Each supplied mesh resolved so far, by its digest, over every non-shared use the instance
    /// expands, whether or not a record in the record set places it.
    pub(super) meshes: BTreeMap<String, Arc<Mesh>>,
    /// As [`Evaluation`]'s, so far.
    pub(super) composed: BTreeSet<String>,
}

impl Run<'_> {
    pub(super) fn finish_packages(&mut self) {
        for name in &self.reads.tables {
            if let Some(pair) = self.def.packages.get(name) {
                self.packages.insert(name.clone(), pair.clone());
            }
        }
    }

    /// Flex needs the complete trace, even on a later failure. Ordinary
    /// evaluation already has every literal in the definition's shared scope.
    pub(super) fn derive(&mut self, trace: &mut Trace<'_>) -> Result<(), Failure> {
        let def = self.def;
        let order = &def.derived_order;
        if trace.keep_derived {
            for name in order {
                self.derive_one(name, Some(trace))?;
            }
        } else {
            for &i in &def.dynamic_derived {
                self.derive_one(&order[i], None)?;
            }
        }
        Ok(())
    }

    /// Keep an error at its own path until an evaluated expression reads it.
    fn derive_one(&mut self, name: &str, trace: Option<&mut Trace<'_>>) -> Result<(), Failure> {
        let datum = self.def.datums.get(name);
        let path = || match datum {
            Some(d) => format!("#/datums/{}/{}", token(name), d.member),
            None => format!("#/derived/{}/expr", token(name)),
        };
        self.meter.exhausted(path)?;
        let typed = typecheck(&self.def.derived[name], &self.def.env)
            .ok()
            .flatten()
            .expect("typed at load");
        let mut events = Vec::new();
        let value = evaluate_tracking(&typed, &self.values, &mut |event| {
            self.meter.scan(&event)?;
            events.push(event);
            Ok(())
        });
        if self.meter.scans.tripped() {
            return Err(Failure::Pending { path: path() });
        }
        if !events.is_empty() {
            self.deferred.insert(name.to_string(), events);
        }
        match value {
            Ok(v) => {
                if let Some(trace) = trace {
                    let out = match datum {
                        Some(_) => &mut trace.datums,
                        None => &mut trace.derived,
                    };
                    out.insert(name.to_string(), json(&v));
                }
                self.values.value(name, v);
            }
            Err(e) => {
                let e = match e.path {
                    Some(_) => e,
                    None => e.with_path(path()),
                };
                self.values.failed(name, e);
            }
        }
        Ok(())
    }

    /// Evaluates the expression at field path `path`. An error from a derived value it reads
    /// keeps that value's path and takes effect here.
    pub(super) fn eval(&mut self, node: &Node, path: &dyn fmt::Display) -> Result<Val, Failure> {
        self.eval_at(node, path, path)
    }

    /// As [`Run::eval`], for an expression at `pointer` in the document, with or without its `#`,
    /// which differs from its field path for a property written as an object.
    fn eval_at(
        &mut self,
        node: &Node,
        path: &dyn fmt::Display,
        pointer: &dyn fmt::Display,
    ) -> Result<Val, Failure> {
        self.meter.exhausted(|| path.to_string())?;
        let pointer = || pointer.to_string().trim_start_matches('#').to_string();
        // Load lets one expression through untyped: an `ifc.type` attribute, which only a shared
        // child evaluates.
        let typed = typecheck(node, &self.def.env).expect("load reports a type error");
        let Some(typed) = typed else {
            return Err(Failure::Unsupported {
                path: path.to_string(),
                what: UNTYPED.into(),
                at: None,
                source: SourceSpan::of(pointer(), node.span),
            });
        };
        evaluate_tracking(&typed, &self.values, &mut |event| {
            self.meter.apply(event, &mut self.deferred, &mut self.reads)
        })
        .map_err(|e| {
            if self.meter.stopped() {
                let path = path.to_string();
                return Failure::Pending { path };
            }
            if matches!(
                e.code,
                EvalErrorCode::LimitLookup
                    | EvalErrorCode::LimitListBytes
                    | EvalErrorCode::LimitValueBytes
            ) {
                return Failure::Limit {
                    code: e.code.registry_code(),
                };
            }
            let (path, at, source) = match e.path {
                // A derived value's expression is one string: it has no list type.
                Some(p) => {
                    let source = SourceSpan::of(p.trim_start_matches('#').to_string(), e.span);
                    (p, Some(path.to_string()), source)
                }
                None => {
                    let source = e.span.and_then(|span| {
                        let at = item(node, |n| {
                            let t = typecheck(n, &self.def.env)
                                .ok()
                                .flatten()
                                .expect("typed at load");
                            evaluate_tracking(&t, &self.values, &mut |event| {
                                self.meter.scan(&event)
                            })
                            .is_err()
                        });
                        SourceSpan::of(format!("{}{at}", pointer()), Some(span))
                    });
                    if self.meter.scans.tripped() {
                        let path = path.to_string();
                        return Failure::Pending { path };
                    }
                    (path.to_string(), None, source)
                }
            };
            match e.code {
                EvalErrorCode::Unsupported => Failure::Unsupported {
                    path,
                    what: e.message,
                    at,
                    source,
                },
                code => Failure::Evaluation {
                    code: code.registry_code(),
                    path,
                    at,
                    source,
                },
            }
        })
    }

    pub(super) fn boolean(
        &mut self,
        node: &Node,
        path: &dyn fmt::Display,
    ) -> Result<bool, Failure> {
        Ok(matches!(self.eval(node, path)?, Val::Boolean(true)))
    }

    /// The value of a property or an `ifc` attribute in its stored form; `None` when its `when` is
    /// false.
    pub(super) fn output(&mut self, out: &super::Output) -> Result<Option<Value>, Failure> {
        if let Some(when) = &out.when {
            if !self.boolean(when, &At(&out.path, "when"))? {
                return Ok(None);
            }
        }
        let v = self.eval_at(&out.node, &out.path, &out.pointer)?;
        if !out.bound.holds(&v) {
            return Err(Self::fail(&out.path, out.bound.code()));
        }
        Ok(Some(json(&v)))
    }

    /// Step 5: every root check in id order, each one's outcome (`true` when it holds) put in
    /// `outcomes`, and the result: the first check that fails with severity `error`, or reaches
    /// an unsupported construct. An evaluation error that reaches a check fails it; a check that
    /// reaches an unsupported construct has no outcome, and only the first failure is kept.
    pub(super) fn checks(&mut self, outcomes: &mut BTreeMap<String, bool>) -> Result<(), Failure> {
        let mut result = Ok(());
        for (id, node, error) in &self.def.checks {
            let path = format!("#/checks/{}", token(id));
            // The offsets count in the check's `expr` string, not in the check object.
            let (holds, failure) = match self.eval_at(node, &path, &At(&path, "expr")) {
                Ok(Val::Boolean(true)) => (Some(true), None),
                Ok(_) => (Some(false), error.then(|| Failure::Check(id.clone()))),
                Err(f @ Failure::Pending { .. }) => return result.and(Err(f)),
                Err(f @ (Failure::Unsupported { .. } | Failure::Limit { .. })) => (None, Some(f)),
                Err(error) => {
                    let failure = Failure::CheckError {
                        site: String::new(),
                        id: id.clone(),
                        error: Box::new(error),
                    };
                    (Some(false), Some(failure))
                }
            };
            if let Some(holds) = holds {
                outcomes.insert(id.clone(), holds);
            }
            if let (Ok(()), Some(f)) = (&result, failure) {
                result = Err(f);
                // The instance has failed: the checks left only report, so they charge the file
                // nothing and cannot turn the failure into a pending instance.
                self.meter.file = None;
            }
        }
        result
    }

    /// The outcome of each `ui.enabled` and `ui.visible`, `{"enabled"?, "visible"?}` by input id.
    /// One that cannot be computed is left out. They run after all else, with a scan watchdog of
    /// their own and no limit, so they cannot change the result of the instance (Annex C item 53).
    /// The meter is new, since a failure within a shared child leaves this run without its own. `None`
    /// when a watchdog stops them or stopped the derived values, since what is left out then says nothing
    /// about its input.
    fn ui(&self, host: &Host<'_>) -> Option<BTreeMap<String, Value>> {
        let mut derived = self.def.derived_order.iter();
        if !derived.all(|name| self.values.settled(name)) {
            return None;
        }
        let mut meter = Meter::new(None, Some(host));
        let mut out: BTreeMap<String, Value> = BTreeMap::new();
        for (id, member, node) in &self.def.ui {
            let Ok(Some(typed)) = typecheck(node, &self.def.env) else {
                continue;
            };
            let outcome = evaluate_tracking(&typed, &self.values, &mut |event| meter.scan(&event));
            if meter.scans.tripped() || meter.exhausted(String::new).is_err() {
                return None;
            }
            if let Ok(Val::Boolean(holds)) = outcome {
                let input = out.entry(id.clone()).or_insert_with(|| obj([]));
                if let Value::Object(input) = input {
                    input.insert((*member).to_string(), Value::Bool(holds));
                }
            }
        }
        Some(out)
    }

    pub(super) fn fail(path: impl fmt::Display, code: &'static str) -> Failure {
        Failure::Evaluation {
            code,
            path: path.to_string(),
            at: None,
            source: None,
        }
    }

    /// The record of a solid op whose `when` holds, or none when its profile's `when` is false; a
    /// boolean's lacks its `path` and `operands`, which the end of its scope adds
    /// ([`super::expand`]). Members evaluate in name order. Its `frames` are its own `at`, then
    /// those of the ops enclosing it, innermost first.
    pub(super) fn record(
        &mut self,
        op: &Op,
        material: Option<&String>,
        solid: &Solid,
    ) -> Result<Option<Record>, Failure> {
        let p = |m: &'static str| At(&op.path, m);
        // The one member whose name comes before `at`.
        let angle = match solid {
            Solid::Revolve { angle, .. } => Some(self.eval(angle, &p("angle"))?),
            _ => None,
        };
        let frames = self.at(op)?;
        let kind = match solid {
            Solid::Curve { kind, .. } => *kind,
            Solid::Revolve { .. } => "revolve",
            Solid::Mesh(_) => "mesh",
            Solid::Boolean(_) => "boolean",
            Solid::Block(_) | Solid::Extrude { .. } => "extrude",
        };
        let mut r = BTreeMap::from([("record".to_string(), Value::String(kind.into()))]);
        if !matches!(solid, Solid::Boolean(_)) {
            r.insert("path".into(), Value::String(op.path.to_string()));
        }
        let mut ears = None;
        // `material` is read where its name falls among the members.
        match solid {
            Solid::Curve {
                kind,
                class,
                style,
                closed,
                members,
            } => {
                r.insert("style".into(), Value::String(style.clone()));
                r.insert("class".into(), Value::String(class.clone()));
                for &(k, ref node) in members {
                    let v = self.eval(node, &p(k))?;
                    r.insert(k.into(), json(&v));
                }
                // Compare in the same coordinates and at the same precision as the baked run.
                // The records themselves keep the original, unrounded coordinates.
                let key = |point: &Value| {
                    let Value::Array(xy) = point else {
                        unreachable!()
                    };
                    let n = |i: usize| match xy[i] {
                        Value::Number(v) => v,
                        _ => unreachable!(),
                    };
                    let placed = frames
                        .placements()
                        .fold([n(0), n(1), 0.0], |p, f| f.apply(p));
                    let bits = |x| {
                        let v = super::bake::round(x)
                            .ok_or_else(|| Self::fail(&op.path, "nonFinite"))?;
                        Ok::<_, Failure>(if v == 0.0 { 0 } else { v.to_bits() })
                    };
                    Ok::<_, Failure>((bits(placed[0])?, bits(placed[1])?))
                };
                match *kind {
                    "line" if key(&r["from"])? == key(&r["to"])? => {
                        return Err(Self::fail(p("to"), "curvePoints"))
                    }
                    "polyline" => {
                        let Value::Array(points) = &r["points"] else {
                            unreachable!()
                        };
                        if points.len() < (if *closed { 3 } else { 2 }) {
                            return Err(Self::fail(p("points"), "curvePoints"));
                        }
                        let mut seen = BTreeSet::new();
                        for point in points {
                            if !seen.insert(key(point)?) {
                                return Err(Self::fail(p("points"), "curvePoints"));
                            }
                        }
                        r.insert("closed".into(), Value::Bool(*closed));
                    }
                    "arc" => {
                        let number = |k: &str| match &r[k] {
                            Value::Number(n) => *n,
                            _ => unreachable!(),
                        };
                        if number("radius") <= 0.0 {
                            return Err(Self::fail(p("radius"), "nonPositiveSize"));
                        }
                        if super::bake::arc_segments(number("end") - number("start")).is_none() {
                            return Err(Self::fail(p("end"), "arcSweep"));
                        }
                    }
                    _ => {}
                }
            }
            Solid::Block(intervals) => {
                self.material(op, material, &mut r)?;
                let mut block = BTreeMap::new();
                let mut bounds = [[0.0; 2]; 3];
                for ((k, node), pair) in ["x", "y", "z"].into_iter().zip(intervals).zip(&mut bounds)
                {
                    let v = self.eval(node, &p(k))?;
                    let b = numbers(&v);
                    if b[0].partial_cmp(&b[1]) != Some(Ordering::Less) {
                        return Err(Self::fail(p(k), "interval"));
                    }
                    *pair = [b[0], b[1]];
                    block.insert(k.to_string(), json(&v));
                }
                // Even strictly increasing intervals can have a zero orientation after rounding.
                let [[x0, x1], [y0, y1], _] = bounds;
                let corners = [[x0, y0], [x1, y0], [x1, y1], [x0, y1]];
                let cap = polygon::rectangle_cap(&corners, &mut self.steps);
                Self::checked_cap(cap, &op.path)?;
                r.insert("block".into(), Value::Object(block));
            }
            Solid::Extrude { profile, depth } => {
                let d = self.eval(depth, &p("depth"))?;
                if !matches!(d, Val::Number(x) if x > 0.0) {
                    return Err(Self::fail(p("depth"), "nonPositiveSize"));
                }
                r.insert("depth".into(), json(&d));
                self.material(op, material, &mut r)?;
                let Some(prof) = self.profile(profile, true, &op.path)? else {
                    return Ok(None);
                };
                self.profile_cap(&prof, &p("profile"))?;
                r.insert("profile".into(), prof.record);
                ears = prof.ears;
            }
            Solid::Revolve { profile, .. } => {
                let a = angle.expect("evaluated before the `at`");
                r.insert("angle".into(), json(&a));
                self.material(op, material, &mut r)?;
                let capped = !matches!(a, Val::Number(x) if x == std::f64::consts::TAU);
                let prof = self.profile(profile, capped, &op.path)?;
                // O7: the profile, then the angle, then the profile against the axis; the angle
                // even when the profile's `when` is false (O1).
                if !matches!(a, Val::Number(a) if segments(a).is_some()) {
                    return Err(Self::fail(p("angle"), "revolveAngle"));
                }
                let Some(prof) = prof else {
                    return Ok(None);
                };
                if !prof.outline.revolves() {
                    return Err(Self::fail(p("profile"), "revolveProfile"));
                }
                if capped {
                    self.profile_cap(&prof, &p("profile"))?;
                }
                r.insert("profile".into(), prof.record);
                ears = prof.ears;
            }
            Solid::Mesh(digest) => {
                let digest = self.mesh(digest, &p("digest"))?;
                r.insert("digest".into(), Value::String(digest));
                self.material(op, material, &mut r)?;
            }
            Solid::Boolean(boolean) => {
                let operation = match boolean.difference {
                    true => "difference",
                    false => "union",
                };
                r.insert("operation".into(), Value::String(operation.into()));
                self.material(op, material, &mut r)?;
            }
        }
        Ok(Some(Record {
            members: r,
            frames,
            operands: None,
            ears,
        }))
    }

    /// A `mesh` op's digest, evaluated at `path`: a mesh digest (`meshDigest`), then on the pin
    /// list with bytes that resolve (`meshUnresolved`, Annex C item 51). A literal digest passed
    /// the pin list at load. The mesh is kept for bake and `dependencies`.
    fn mesh(&mut self, digest: &Node, path: &dyn fmt::Display) -> Result<String, Failure> {
        let Val::String(d) = self.eval(digest, path)? else {
            return Err(Self::fail(path, "meshDigest"));
        };
        if !pattern::digest(&d) {
            return Err(Self::fail(path, "meshDigest"));
        }
        let Some(mesh) = self.def.meshes.placed(&d) else {
            return Err(Failure::Load {
                code: "meshUnresolved",
                path: path.to_string(),
            });
        };
        self.meshes.insert(d.clone(), Arc::clone(mesh));
        Ok(d)
    }

    /// The record, outlines and ears of the profile an op at `path` holds, or None when its `when`
    /// is false: its own frame, which comes first in name order, its other members, then its
    /// outline as the frame places it (`spec/ops.md`, Placed outlines). The record's other
    /// members are the unplaced ones, with the frame as its `frame` when the op has an `at`
    /// (`spec/hashes-records.md`, H1). The solid is `capped` unless it is a full turn.
    fn profile(
        &mut self,
        profile: &Profile,
        capped: bool,
        path: &str,
    ) -> Result<Option<Swept>, Failure> {
        let at_profile = At(&path, "profile");
        let pp = |m: &'static str| At(&at_profile, m);
        if let Some(when) = &profile.when {
            if !self.boolean(when, &pp("when"))? {
                return Ok(None);
            }
        }
        let at = profile.at.as_ref();
        let frame = at.map(|at| self.profile_frame(at, &pp("at"))).transpose()?;
        let (mut record, mut outline, ears) = match profile.op {
            // Its one member, `points` (`PROFILES`).
            "polygon" => {
                let (r, o, ears) = self.polygon(&profile.members[0].1, &pp("points"))?;
                (r, o, capped.then(|| Arc::new(ears)))
            }
            _ => {
                let (r, o) = self.sized_profile(profile, path)?;
                (r, o, None)
            }
        };
        if let Some(frame) = frame {
            let cap = match &ears {
                Some(ears) => ears.to_vec(),
                None if capped => outline.ears(),
                None => Vec::new(),
            };
            outline = Placement::of(&frame).outline(outline, cap);
            if !outline.is_finite() {
                return Err(Self::fail(at_profile, "nonFinite"));
            }
            if let Value::Object(members) = &mut record {
                members.insert("frame".into(), frame);
            }
        }
        Ok(Some(Swept {
            record,
            outline,
            ears,
        }))
    }

    /// A profile op's own `at`, evaluated and valid, then tested to keep the profile plane:
    /// `profileFrame` at the first member that leaves it.
    fn profile_frame(&mut self, at: &Frame, path: &dyn fmt::Display) -> Result<Value, Failure> {
        let frame = self.frame(at, path)?;
        match leaves_plane(&frame) {
            Some(m) => Err(Self::fail(At(path, m), "profileFrame")),
            None => Ok(frame),
        }
    }

    /// The record members and unplaced outlines of any profile but a `polygon`: its members in
    /// name order, then the conditions between them and its outline points (O7).
    fn sized_profile(
        &mut self,
        profile: &Profile,
        path: &str,
    ) -> Result<(Value, Outline), Failure> {
        let at_profile = At(&path, "profile");
        let pp = |m: &'static str| At(&at_profile, m);
        let mut prof = BTreeMap::from([("profile".to_string(), Value::String(profile.op.into()))]);
        let origin = match &profile.origin {
            Some(o) => json(&self.eval(o, &pp("origin"))?),
            None => Value::Array(vec![Value::Number(0.0); 2]),
        };
        prof.insert("origin".into(), origin);
        let mut got = BTreeMap::new();
        for &(k, ref node) in &profile.members {
            let v = self.eval(node, &pp(k))?;
            let x = match v {
                Val::Number(x) => x,
                _ => f64::NAN,
            };
            if k != "wall" && x.partial_cmp(&0.0) != Some(Ordering::Greater) {
                return Err(Self::fail(pp(k), "nonPositiveSize"));
            }
            got.insert(k, x);
            prof.insert(k.to_string(), json(&v));
        }
        if let Some(&wall) = got.get("wall") {
            let limit = match got.get("radius") {
                Some(&r) => r,
                None => got["x"].min(got["y"]) / 2.0,
            };
            // A NaN wall fails both comparisons.
            if !(wall > 0.0 && wall < limit) {
                return Err(Self::fail(pp("wall"), "hollowWall"));
            }
        }
        // Every outline point finite, after the profile's own conditions, as the reference
        // tool tests them (O7).
        let prof = Value::Object(prof);
        let outline = profile_outline(&prof)
            .filter(Outline::is_finite)
            .ok_or_else(|| Self::fail(at_profile, "nonFinite"))?;
        Ok((prof, outline))
    }

    // A rectangle can collapse when its origin is added in binary64 (#57), and any outline when
    // its profile's own frame places it (`spec/ops.md`, Cap triangulation). A polygon without a
    // frame has already passed ear clipping as a profile condition.
    fn profile_cap(&mut self, profile: &Swept, path: &dyn fmt::Display) -> Result<(), Failure> {
        let record = &profile.record;
        let rectangle = |r: &Value| matches!(r.get_member("profile"), Some(Value::String(k)) if k == "rectangle");
        let cap = match &profile.outline {
            Outline::PlacedPolygon { points, cap } => {
                let frame = record.get_member("frame").map(Placement::of);
                let over = frame.is_some_and(|f| f.turns_over());
                polygon::placed_cap(points, cap, over, &mut self.steps)
            }
            Outline::Polygon(points) if rectangle(record) => {
                polygon::rectangle_cap(points, &mut self.steps)
            }
            _ => Ok(()),
        };
        Self::checked_cap(cap, path)
    }

    fn checked_cap(cap: Result<(), Invalid>, path: &dyn fmt::Display) -> Result<(), Failure> {
        cap.map_err(|e| match e {
            Invalid::Tripped => Failure::Pending {
                path: path.to_string(),
            },
            Invalid::NonFinite(_) => Self::fail(path, "nonFinite"),
            Invalid::Polygon(_) => Self::fail(path, "capTriangulation"),
        })
    }

    /// A `polygon` profile's record, its outline (`spec/ops.md`, Outlines) and the outline's
    /// ears, its conditions tested at `path`, its `points`, in O7's order.
    fn polygon(
        &mut self,
        points: &Node,
        path: &dyn fmt::Display,
    ) -> Result<(Value, Outline, polygon::Cap), Failure> {
        // Typed at load as a list of lists of two lengths.
        let given = match self.eval(points, path)? {
            Val::List(items) => items
                .iter()
                .map(|p| match p {
                    Val::List(p) => match p.as_slice() {
                        [Val::Number(u), Val::Number(v)] => [*u, *v],
                        _ => [f64::NAN; 2],
                    },
                    _ => [f64::NAN; 2],
                })
                .collect(),
            _ => Vec::new(),
        };
        let (outline, ears) = polygon::outline(given, &mut self.steps).map_err(|e| {
            let code = match e {
                Invalid::Polygon(_) => "polygon",
                Invalid::NonFinite(_) => "nonFinite",
                Invalid::Tripped => {
                    let path = path.to_string();
                    return Failure::Pending { path };
                }
            };
            Self::fail(path, code)
        })?;
        let points = outline
            .iter()
            .map(|p| Value::Array(p.map(Value::Number).to_vec()))
            .collect();
        let record = obj([
            ("profile", Value::String("polygon".into())),
            ("points", Value::Array(points)),
        ]);
        Ok((record, Outline::Polygon(outline), ears))
    }

    /// Notes the material of the part of record `r`: a record whose part already holds another
    /// material is `partMaterial` at its path, since one baked child inherits one material
    /// (`spec/hashes-records.md`, Material partition, ruled 2026-12-11). Only a drawn solid's record
    /// is tested (Annex C item 129, ruled 2026-12-22), a boolean's where it stands, whether or not its
    /// result turns out empty (the same item).
    pub(super) fn part(&mut self, op: &Op, r: &Record) -> Result<(), Failure> {
        let (Some(Value::String(part)), Some(material)) =
            (r.get_member("part"), r.get_member("material"))
        else {
            return Ok(());
        };
        let key = (self.key.clone(), part.clone());
        if self.parts.entry(key).or_insert_with(|| material.clone()) != material {
            return Err(Self::fail(&op.path, "partMaterial"));
        }
        Ok(())
    }

    /// The record form of material input `m`, read at `path`: `{ref}` for a root's value, the form
    /// a `use` passed, or `{uri}` for its default URI (V5). An unset one is `unsetInput`, and a node
    /// path or URI over the cap of a string an expression reads is `limitString`: each record
    /// holds a copy of it.
    pub(super) fn material_form(&self, m: &str, path: &dyn fmt::Display) -> Result<Value, Failure> {
        let form = match (self.materials.get(m), &self.def.inputs[m].default_uri) {
            (Some(form), _) => (**form).clone(),
            (None, Some(uri)) => obj([("uri", Value::String(uri.clone()))]),
            (None, None) => return Err(Self::fail(path, "unsetInput")),
        };
        let text = match &form {
            Value::Object(form) => form.values().next(),
            _ => None,
        };
        match text {
            Some(Value::String(s)) if past_string_cap(s) => Err(Self::fail(path, "limitString")),
            _ => Ok(form),
        }
    }

    /// Puts a solid's `material`, in [`Run::material_form`], and `part` in its record `r`, when
    /// it has a material input `m`, read at its `material`.
    pub(super) fn material(
        &self,
        op: &Op,
        m: Option<&String>,
        r: &mut BTreeMap<String, Value>,
    ) -> Result<(), Failure> {
        let Some(m) = m else { return Ok(()) };
        let value = self.material_form(m, &At(&op.path, "material"))?;
        r.insert("material".into(), value);
        r.insert("part".into(), Value::String(m.clone()));
        Ok(())
    }

    /// The records of `all`, the entries of the definition or of an `element`, whose identifier the
    /// bake profile of the instance has: by record-set key, and for each entry with records its key and
    /// their range in that list.
    #[allow(clippy::type_complexity)]
    pub(super) fn drawn(
        &mut self,
        all: &[super::Entry],
    ) -> Result<(BTreeMap<String, Vec<Record>>, Vec<(String, Range<usize>)>), Failure> {
        let listed: Vec<_> = all
            .iter()
            .filter(|e| self.profile.contains(&e.identifier))
            .collect();
        let mut representations = BTreeMap::new();
        let mut entries = Vec::new();
        // The last listed entry of each key, after which its partition is tested.
        let last: BTreeMap<&str, usize> = listed
            .iter()
            .enumerate()
            .map(|(i, e)| (e.key.as_str(), i))
            .collect();
        let mut mixes = Mixes::default();
        for (i, entry) in listed.iter().enumerate() {
            let holds = match &entry.when {
                Some(when) => self.boolean(when, &At(&entry.path, "when"))?,
                None => true,
            };
            if holds {
                let mut list = Vec::new();
                self.key.clone_from(&entry.key);
                self.ops(&entry.ops, &mut list)?;
                mixes.note(&entry.key, &entry.path, &list);
                if !list.is_empty() {
                    let records: &mut Vec<Record> =
                        representations.entry(entry.key.clone()).or_default();
                    let start = records.len();
                    records.extend(list);
                    entries.push((entry.key.clone(), start..records.len()));
                }
            }
            // Tested after the last entry sharing the key, so an op error in any of them comes
            // first (`spec/evaluation.md`, step 6).
            if last[entry.key.as_str()] == i {
                if let Some(path) = mixes.mixed(&entry.key) {
                    return Err(Self::fail(path, "mixedPartition"));
                }
            }
        }
        Ok((representations, entries))
    }

    /// A port's evaluated form, in the object frame: its `when`, then its members in name order.
    /// The frame is written as evaluated, with the object axes when the `at` gives none, since a
    /// derived port's frame has both axes (`record-1.schema.json`); then its labels and each
    /// quantity in SI, unrounded. None when its `when` is false, and a member whose own is false is
    /// left out; a `phases` outside 1 to 3 is
    /// `portPhases`, a `size` or `height` of zero or below `portSize`, a `voltageType` outside its
    /// set `portVoltageType`.
    fn port(&mut self, port: &Port) -> Result<Option<Value>, Failure> {
        if let Some(when) = &port.when {
            if !self.boolean(when, &At(&port.path, "when"))? {
                return Ok(None);
            }
        }
        let mut out: BTreeMap<String, Value> = port
            .labels
            .iter()
            .map(|(k, l)| (k.clone(), Value::String(l.clone())))
            .collect();
        for (name, member) in &port.members {
            let path = At(&port.path, name);
            let value = match member {
                PortMember::Frame(f) => {
                    let mut frame = self.frame(f, &path)?;
                    if let Value::Object(m) = &mut frame {
                        let vector = |v: [f64; 3]| Value::Array(v.map(Value::Number).to_vec());
                        m.entry("axis".into())
                            .or_insert_with(|| vector([0.0, 0.0, 1.0]));
                        m.entry("refDirection".into())
                            .or_insert_with(|| vector([1.0, 0.0, 0.0]));
                        // A mirrored child's port, in the object frame: reflected through x = 0.
                        if self.mirrored {
                            for v in m.values_mut() {
                                if let Value::Array(v) = v {
                                    if let Some(Value::Number(x)) = v.first_mut() {
                                        *x = 0.0 - *x;
                                    }
                                }
                            }
                        }
                    }
                    frame
                }
                PortMember::Value { node, when } => {
                    let v = match when {
                        Some(when) => {
                            if !self.boolean(when, &At(&path, "when"))? {
                                continue;
                            }
                            self.eval_at(node, &path, &At(&path, "expr"))?
                        }
                        None => self.eval(node, &path)?,
                    };
                    if let Some(code) = port_fault(name, &v) {
                        return Err(Self::fail(path, code));
                    }
                    json(&v)
                }
            };
            out.insert(name.clone(), value);
        }
        Ok(Some(Value::Object(out)))
    }

    /// An `at` as the record writes it, unnormalised. Members evaluate in name order (`axis`,
    /// `origin`, `refDirection`), each direction tested as it evaluates, then the two together.
    pub(super) fn frame(&mut self, at: &Frame, path: &dyn fmt::Display) -> Result<Value, Failure> {
        let direction = |run: &mut Self, node: &Node, m: &'static str| {
            let p = At(path, m);
            let v = run.eval(node, &p)?;
            let n = numbers(&v);
            if !normal_length(&n) {
                return Err(Self::fail(p, "frameAxis"));
            }
            Ok((v, n))
        };
        let mut f = BTreeMap::new();
        let axis = match &at.axes {
            Some((axis, _)) => Some(direction(self, axis, "axis")?),
            None => None,
        };
        let origin = match &at.origin {
            Some(o) => json(&self.eval(o, &At(path, "origin"))?),
            None => Value::Array(vec![Value::Number(0.0); 3]),
        };
        let mut origin = origin;
        if let Value::Array(xyz) = &mut origin {
            if xyz.len() == 2 {
                xyz.push(Value::Number(0.0));
            }
        }
        f.insert("origin".to_string(), origin);
        if let (Some((a, av)), Some((_, ref_direction))) = (axis, &at.axes) {
            let (r, rv) = direction(self, ref_direction, "refDirection")?;
            if !orthogonal(&av, &rv) {
                return Err(Self::fail(At(path, "refDirection"), "frameAxis"));
            }
            f.insert("axis".to_string(), json(&a));
            f.insert("refDirection".to_string(), json(&r));
        }
        Ok(Value::Object(f))
    }
}

/// The profile that an op sweeps, evaluated.
struct Swept {
    /// Its record.
    record: Value,
    /// Its outline, as its own frame places it.
    outline: Outline,
    /// The ears of a `polygon`, as [`Record::ears`] keeps them.
    ears: Option<Arc<polygon::Cap>>,
}

/// The material partition (`spec/hashes-records.md`, Material partition).
/// Load refuses entries that could give one child name twice (Annex C item 151) and a `Clearance`
/// entry beside envelopes (item 56), so no two entries of the partition share a name.
fn partition(records: &RecordSet) -> Value {
    let mut children = BTreeMap::new();
    for (key, list) in &records.representations {
        if key.starts_with("FootPrint@") || key.starts_with("Annotation@") {
            let mut groups: BTreeMap<String, Vec<Value>> = BTreeMap::new();
            for (i, record) in list.iter().enumerate() {
                let (Some(Value::String(style)), Some(Value::String(class))) =
                    (record.get_member("style"), record.get_member("class"))
                else {
                    unreachable!()
                };
                groups
                    .entry(format!("{key}.{style}.{class}"))
                    .or_default()
                    .push(Value::Number(i as f64));
            }
            for (name, indices) in groups {
                children.insert(
                    name,
                    obj([
                        ("representation", Value::String(key.clone())),
                        ("records", Value::Array(indices)),
                        ("inherits", obj([])),
                    ]),
                );
            }
            continue;
        }
        // Each part's records and the first record's material, by part name.
        // Records without a part take the object's material: no `part`, no `material`.
        let mut parts: BTreeMap<Option<String>, (Vec<Value>, Option<Value>)> = BTreeMap::new();
        for (i, r) in list.iter().enumerate() {
            let name = match r.get_member("part") {
                Some(Value::String(s)) => Some(s.clone()),
                _ => None,
            };
            let (records, _) = parts.entry(name).or_insert_with(|| {
                let material = r.get_member("material").and_then(|m| m.get_member("ref"));
                (Vec::new(), material.cloned())
            });
            records.push(Value::Number(i as f64));
        }
        let split = parts.len() > 1;
        for (part, (records, material)) in parts {
            let inherits = match material {
                Some(m) => obj([("material", m)]),
                None => obj([]),
            };
            // A split key's records all have a part: evaluation fails a mix (`mixedPartition`).
            let name = match (&part, split) {
                (Some(part), true) => format!("{key}.{part}"),
                _ => key.clone(),
            };
            debug_assert!(!children.contains_key(&name), "load refuses {name} twice");
            let mut child = BTreeMap::from([
                ("representation".to_string(), Value::String(key.clone())),
                ("records".to_string(), Value::Array(records)),
                ("inherits".to_string(), inherits),
            ]);
            if let Some(part) = part {
                child.insert("part".into(), Value::String(part));
            }
            children.insert(name, Value::Object(child));
        }
    }
    for id in records.envelopes.keys() {
        let name = format!("Clearance.{id}");
        debug_assert!(
            !children.contains_key(&name),
            "load rejects {name} beside envelopes"
        );
        children.insert(
            name,
            obj([
                ("envelope", Value::String(id.clone())),
                ("inherits", obj([])),
            ]),
        );
    }
    Value::Object(children)
}

#[cfg(test)]
mod meter_tests {
    use super::*;
    use crate::expr::{NameKind, TypeEnv};

    thread_local! {
        pub(super) static ENUM_MEMBERS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    }

    /// Guards that shared literal derived values and datums match flex on
    /// geometry, outputs and reported values, including negative zero,
    /// promoted integers and strings past the input string limit.
    #[test]
    fn occurrences_share_literal_derived_values_but_flex_reports_them_all() {
        struct NoBooleans;
        impl crate::kernel::Kernel for NoBooleans {
            fn difference(
                &mut self,
                _: &Mesh,
                _: &[Mesh],
            ) -> Result<Mesh, crate::kernel::KernelFailure> {
                Err(crate::kernel::KernelFailure::Rejected(
                    "no boolean kernel".into(),
                ))
            }

            fn union(&mut self, _: &[Mesh]) -> Result<Mesh, crate::kernel::KernelFailure> {
                Err(crate::kernel::KernelFailure::Rejected(
                    "no boolean kernel".into(),
                ))
            }
        }

        let long = "a".repeat(4_097);
        for size in [16, 32] {
            let constants = (0..size)
                .map(|i| format!(r#""a{i}":{{"type":"integer","expr":"= {i}"}}"#))
                .collect::<Vec<_>>()
                .join(",");
            let text = format!(
                r#"{{"form":"source","kind":"definition","id":"example.org/shared",
                "version":"1.0.0","language":"ifcx-param/1.1","class":"IfcBuildingElementProxy",
                "inputs":{{"n":{{"type":"integer","default":0}}}},
                "datums":{{"base":{{"plane":"z","at":"= 0.25 m"}}}},
                "derived":{{{constants},
                    "negZero":{{"type":"length","expr":"= -0 mm"}},
                    "scale":{{"type":"dimensionless","expr":"= 3"}},
                    "longText":{{"type":"string","expr":"= \"{long}\""}},
                    "next":{{"type":"integer","expr":"= n + a1"}}}},
                "representations":[{{"identifier":"Body","ops":[{{"id":"b","op":"block",
                    "x":"= [negZero, base + 1 m]",
                    "y":"= [0 m, scale * 0.5 m]",
                    "z":"= [0 m, 1 m]"}}]}}],
                "interface":{{"outputs":{{
                    "zero":{{"type":"length","expr":"= negZero"}},
                    "level":{{"type":"length","expr":"= base"}},
                    "ratio":{{"type":"dimensionless","expr":"= scale"}},
                    "text":{{"type":"string","expr":"= longText"}}}}}},
                "properties":{{
                    "org.example::prop::Index":"= next + a2",
                    "org.example::prop::Zero":"= negZero",
                    "org.example::prop::Level":"= base",
                    "org.example::prop::Ratio":"= scale",
                    "org.example::prop::Text":"= longText"}}}}"#
            );
            let doc = crate::document::Document::load(&text).unwrap();
            let given = |n| BTreeMap::from([("n".to_string(), Value::Number(n as f64))]);
            Values::take_integer_writes();
            for n in 0..size {
                let evaluation = doc.definition().evaluate(&given(n), &[]).unwrap();
                assert_eq!(
                    evaluation.properties()["org.example::prop::Index"],
                    Value::Number((n + 3) as f64)
                );
            }
            // One changing integer per occurrence, independent of the
            // number of constants, even when some of them are read.
            assert_eq!(Values::take_integer_writes(), size);
            let flex = doc.flex(&given(2), &[]);
            assert_eq!(flex.derived().len(), size + 4);
            for i in 0..size {
                assert_eq!(
                    flex.derived()[format!("a{i}").as_str()],
                    Value::Number(i as f64)
                );
            }
            assert_eq!(flex.derived()["negZero"], Value::Number(0.0));
            assert!(matches!(
                &flex.derived()["negZero"],
                Value::Number(x) if x.to_bits() == 0.0_f64.to_bits()
            ));
            assert_eq!(flex.derived()["scale"], Value::Number(3.0));
            assert_eq!(flex.derived()["longText"], Value::String(long.clone()));
            assert_eq!(flex.derived()["next"], Value::Number(3.0));
            let datums = flex.datums().unwrap();
            assert_eq!(datums.len(), 1);
            assert_eq!(datums["base"], Value::Number(0.25));
            let ordinary = doc.definition().evaluate(&given(2), &[]).unwrap();
            let flexed = flex.evaluation().unwrap();
            assert_eq!(flexed, &ordinary);
            assert_eq!(flexed.records(), ordinary.records());
            assert_eq!(flexed.properties(), ordinary.properties());
            let outputs = ordinary.outputs().unwrap();
            assert_eq!(flexed.outputs(), Some(outputs));
            assert_eq!(outputs.get_member("zero"), Some(&Value::Number(0.0)));
            assert!(matches!(
                outputs.get_member("zero"),
                Some(Value::Number(x)) if x.to_bits() == 0.0_f64.to_bits()
            ));
            assert_eq!(outputs.get_member("level"), Some(&Value::Number(0.25)));
            assert_eq!(outputs.get_member("ratio"), Some(&Value::Number(3.0)));
            assert_eq!(
                outputs.get_member("text"),
                Some(&Value::String(long.clone()))
            );
            assert_eq!(
                ordinary.properties()["org.example::prop::Text"],
                Value::String(long.clone())
            );
            let ordinary_bake = ordinary.bake(&mut NoBooleans).unwrap();
            let flex_bake = flexed.bake(&mut NoBooleans).unwrap();
            assert!(ordinary_bake.children().contains_key("Body"));
            assert_eq!(flex_bake, ordinary_bake);
        }
    }

    #[cfg(feature = "layer")]
    #[test]
    fn stored_values_share_one_enum_scope_per_definition() {
        for size in [16, 32] {
            let members = (0..size)
                .map(|i| format!(r#""m{i}""#))
                .collect::<Vec<_>>()
                .join(",");
            let text = format!(
                r#"{{"form":"source","kind":"definition","id":"example.org/shared",
            "version":"1.0.0","language":"ifcx-param/1.0","class":"IfcBuildingElementProxy",
            "enums":{{"E":[{members}]}},"inputs":{{"x":{{"type":"integer","default":0}}}},
            "representations":[{{"identifier":"Body","ops":[{{"op":"group","ops":[]}}]}}]}}"#
            );
            ENUM_MEMBERS.with(|n| n.set(0));
            let document = crate::document::Document::load(&text).unwrap();
            for i in 0..size {
                let values = BTreeMap::from([("x".to_string(), Value::Number(i as f64))]);
                let stored = document.definition().stored_values(&values).unwrap();
                assert_eq!(stored.values().next(), values.get("x"));
            }
            assert_eq!(ENUM_MEMBERS.with(std::cell::Cell::get), size);
        }
    }

    /// `concat` counts 3 nodes in `limitCost`, whatever it joins, so the scan watchdog counts the
    /// text: 62,500,000 code points an instance, ASCII text not at all.
    #[test]
    fn the_scan_watchdog_counts_the_text_that_concat_joins() {
        let mut scope = Scope::new();
        scope.declare("s", NameKind::Derived).unwrap();
        let mut env = TypeEnv::new();
        env.value("s", Type::String);
        let counted = |text: &str, s: &str| {
            let node = lower(&Value::String(text.into()), &scope).unwrap();
            let typed = typecheck(&node, &env).unwrap().unwrap();
            let mut values = Values::new();
            values.value("s", Val::String(s.into()));
            let mut points = Vec::new();
            let value = evaluate_tracking(&typed, &values, &mut |event| {
                if let Charge::Text(n) = event {
                    points.push(n);
                }
                Ok(())
            });
            (value.map_err(|e| e.code), points)
        };
        let string = |s: &str| -> Result<Val, EvalErrorCode> { Ok(Val::String(s.into())) };
        let twice = r#"= concat(s, "a", s)"#;
        assert_eq!(counted(twice, "bc"), (string("bcabc"), vec![]));
        // `e` and a combining acute, twice: 5 code points joined, 3 in NFC.
        let composed = string("\u{e9}a\u{e9}");
        assert_eq!(counted(twice, "e\u{301}"), (composed, vec![5]));
        // Four code points make one of NFC, so 16,384 may still give the 4,096 of `limitString`. More
        // cannot, and are neither joined nor counted.
        let s = "\u{3b1}\u{313}\u{300}\u{345}".repeat(1_024);
        let longest = string(&"\u{1f82}".repeat(4_096));
        let four = counted("= concat(s, s, s, s)", &s);
        assert_eq!(four, (longest, vec![16_384]));
        let five = counted(r#"= concat(s, s, s, s, "a")"#, &s);
        assert_eq!(five, (Err(EvalErrorCode::LimitString), vec![]));

        let packages = BTreeMap::new();
        let mut reads = Reads {
            packages: &packages,
            prefix: Prefix::default(),
            tables: BTreeSet::new(),
        };
        let mut meter = Meter::new(None, None);
        let most = 1_000_000_000 / TEXT_UNITS;
        assert_eq!(most, 62_500_000);
        // A derived value pays when it is computed, not where it is read.
        let mut deferred = BTreeMap::from([("d".into(), vec![Charge::Text(most)])]);
        meter.scan(&Charge::Text(most - 1)).unwrap();
        let mut apply = |charge| meter.apply(charge, &mut deferred, &mut reads);
        apply(Charge::Read("d".into())).unwrap();
        apply(Charge::Text(1)).unwrap();
        assert!(apply(Charge::Text(1)).is_err());
        assert!(meter.stopped());
    }

    #[test]
    fn at_the_list_byte_limit_a_diamond_charges_the_dependency_once() {
        let mut meter = Meter::new(None, None);
        let mut deferred = BTreeMap::from([
            ("left".into(), vec![Charge::Read("common".into())]),
            ("right".into(), vec![Charge::Read("common".into())]),
            ("common".into(), vec![Charge::List(16_777_216)]),
        ]);
        let packages = BTreeMap::new();
        let mut reads = Reads {
            packages: &packages,
            prefix: Prefix::default(),
            tables: BTreeSet::new(),
        };
        for name in ["left", "right"] {
            meter
                .apply(Charge::Read(name.into()), &mut deferred, &mut reads)
                .unwrap();
        }
        let error = meter
            .apply(Charge::List(8), &mut deferred, &mut reads)
            .unwrap_err();
        assert_eq!(error.code, EvalErrorCode::LimitListBytes);
    }
}
