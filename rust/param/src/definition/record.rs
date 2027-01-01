// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The procedural records an evaluation holds (`spec/hashes-records.md`, Procedural records). The
//! frames of the ops around a record are held once for all the records in them, so a record takes
//! the memory of its own members, however deep it stands. [`RecordSet::to_value`] writes the JSON,
//! where each record lists every one of its frames.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

use super::bake::Placement;
use crate::jcs::{write_value, Length, Value};
use crate::kernel::polygon::Cap;

/// The frames of a record or of a shared child, innermost first: each evaluated `at`, as
/// `{"origin": [...], "axis"?: [...], "refDirection"?: [...]}`, and the plane of each `mirror`
/// (1.1), as `{"mirror": {"x": ...}}`, with `y` or `z` for the other axes. A clone shares them.
#[derive(Clone, Default)]
pub struct Frames(Option<Arc<Link>>);

/// One frame and those around it.
struct Link {
    at: Value,
    placement: Placement,
    len: usize,
    /// Whether this frame and those around it hold an odd number of mirror planes.
    mirrored: bool,
    around: Frames,
}

impl Frames {
    /// The number of frames.
    pub fn len(&self) -> usize {
        self.0.as_ref().map_or(0, |link| link.len)
    }

    /// Whether there are none.
    pub fn is_empty(&self) -> bool {
        self.0.is_none()
    }

    /// Each frame, innermost first.
    pub fn iter(&self) -> impl Iterator<Item = &Value> {
        self.links().map(|link| &link.at)
    }

    fn links(&self) -> impl Iterator<Item = &Arc<Link>> {
        std::iter::successors(self.0.as_ref(), |link| link.around.0.as_ref())
    }

    /// These frames around `at`, the evaluated `at` of an op they enclose.
    pub(super) fn around(&self, at: Value) -> Self {
        Self(Some(Arc::new(Link {
            placement: Placement::of(&at),
            at,
            len: self.len() + 1,
            mirrored: self.mirrored(),
            around: self.clone(),
        })))
    }

    /// These frames around the plane of a `mirror`, normal to `axis` (0 for x) at `at`.
    pub(super) fn around_mirror(&self, axis: usize, at: f64) -> Self {
        let plane = BTreeMap::from([(["x", "y", "z"][axis].to_string(), Value::Number(at))]);
        let plane = BTreeMap::from([("mirror".to_string(), Value::Object(plane))]);
        Self(Some(Arc::new(Link {
            placement: Placement::mirror(axis, at),
            at: Value::Object(plane),
            len: self.len() + 1,
            mirrored: !self.mirrored(),
            around: self.clone(),
        })))
    }

    /// What a mirrored generated child starts with: the plane x = 0 of its own object frame.
    pub(super) fn mirrored_child() -> Self {
        Self::default().around_mirror(0, 0.0)
    }

    /// Whether they turn an outward mesh inside out: an odd number of them are mirror planes.
    pub(super) fn mirrored(&self) -> bool {
        self.0.as_ref().is_some_and(|link| link.mirrored)
    }

    /// The composed frame of a generated child placed in them, with its local x negated when they
    /// are mirrored, which keeps it rigid (`spec/transforms-identity.md`, Reflection and winding).
    pub(super) fn composed(&self) -> Placement {
        let mut frame = Placement::composed(self.placements());
        if self.mirrored() {
            frame.axes[0] = frame.axes[0].map(|v| -v);
        }
        frame
    }

    /// The frames that place a generated child, innermost first. Those of a mirrored one start with the
    /// plane x = 0 of its own object frame, which its records end with, so composed in order they give
    /// the rigid placement that [`Frames::composed`] does.
    pub(crate) fn placing(&self) -> Value {
        let own = self.mirrored().then(Self::mirrored_child);
        let own = own.iter().flat_map(Self::iter);
        Value::Array(own.chain(self.iter()).cloned().collect())
    }

    /// Each frame as a placement, innermost first.
    pub(super) fn placements(&self) -> impl Iterator<Item = &Placement> {
        self.links().map(|link| &link.placement)
    }

    fn to_value(&self) -> Value {
        Value::Array(self.iter().cloned().collect())
    }
}

/// Frames that are shared from some point on are equal from there.
impl PartialEq for Frames {
    fn eq(&self, other: &Self) -> bool {
        if self.len() != other.len() {
            return false;
        }
        for (a, b) in self.links().zip(other.links()) {
            if Arc::ptr_eq(a, b) {
                return true;
            }
            if a.at != b.at {
                return false;
            }
        }
        true
    }
}

impl fmt::Debug for Frames {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.iter()).finish()
    }
}

/// What stands before the paths and use sites of a run once the runs around it have put their use
/// sites there: its length. Nothing at the root or in a shared child, whose paths start at itself.
///
/// A path or a use site is ids, repeat keys and indices, which their grammars and load keep to ASCII
/// that JSON does not escape. So its length is known without going over it.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Prefix(u64);

impl Prefix {
    /// The prefix of the run that the `use` at `site` of this one expands.
    pub(super) fn within(self, site: &str) -> Self {
        Self(self.length(site))
    }

    /// The RFC 8785 bytes of `path`, a path or a use site of the run, with this before it.
    pub(super) fn quoted(self, path: &str) -> u64 {
        self.length(path).saturating_add(2)
    }

    /// As [`super::eval::under`] joins them, without the quotes.
    fn length(self, path: &str) -> u64 {
        let plain = |b: u8| b.is_ascii_graphic() && !matches!(b, b'"' | b'\\');
        debug_assert!(path.bytes().all(plain), "{path:?} in canonical JSON");
        let own = path.len() as u64;
        match self.0 {
            0 => own,
            before => {
                let slash = u64::from(!path.starts_with('#'));
                before.saturating_add(slash).saturating_add(own)
            }
        }
    }
}

/// Records, the frames they list and the bytes of their text, for `limitRecords`, `limitFrames` and
/// `limitRecordText`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Size {
    pub(super) curve_points: usize,
    pub(super) records: usize,
    pub(super) frames: usize,
    pub(super) text: u64,
}

impl Size {
    /// One record in `frames` with `text` bytes of text.
    pub(super) fn one(frames: &Frames, text: u64) -> Self {
        Self {
            curve_points: 0,
            records: 1,
            frames: frames.len(),
            text,
        }
    }

    pub(super) fn and(self, other: Self) -> Self {
        Self {
            curve_points: self.curve_points.saturating_add(other.curve_points),
            records: self.records.saturating_add(other.records),
            frames: self.frames.saturating_add(other.frames),
            text: self.text.saturating_add(other.text),
        }
    }
}

/// A procedural record. Booleans nest at most 256 deep (`limitBooleanDepth`), which bounds what
/// recurses here.
#[derive(Debug, PartialEq)]
pub(super) struct Record {
    /// Its members but `frames` and `operands`.
    pub(super) members: BTreeMap<String, Value>,
    pub(super) frames: Frames,
    /// The operands of a boolean, none until they are known.
    pub(super) operands: Option<Vec<Record>>,
    /// The ears of a `polygon` profile that caps the solid, before the profile's own frame places
    /// it, as evaluation found and charged them. Bake meshes this record and each copy of it that
    /// a boolean holds with them, so it does not search again. Not part of the JSON.
    pub(super) ears: Option<Arc<Cap>>,
}

impl Record {
    /// The member `name`, neither `frames` nor `operands`.
    pub(super) fn get_member(&self, name: &str) -> Option<&Value> {
        self.members.get(name)
    }

    pub(super) fn operands(&self) -> &[Record] {
        self.operands.as_deref().unwrap_or_default()
    }

    /// This record alone, without its operands, in a run with this prefix. Its text is the RFC 8785
    /// bytes of the values of `path`, `material`, `part`, `style` and `class`; a member it lacks has none.
    pub(super) fn own(&self, prefix: Prefix) -> Size {
        let mut text = Length::default();
        for name in ["material", "part", "style", "class"] {
            if let Some(value) = self.members.get(name) {
                // A string, or an object of one, which has a canonical form.
                let _ = write_value(&mut text, value);
            }
        }
        let path = match self.members.get("path") {
            Some(Value::String(path)) => prefix.quoted(path),
            _ => 0,
        };
        Size {
            curve_points: super::bake::curve_count(self).unwrap_or(0),
            ..Size::one(&self.frames, text.0.saturating_add(path))
        }
    }

    /// Drops the members that count as text, for a record that is not counted yet.
    pub(super) fn without_text(mut self) -> Self {
        for name in ["path", "material", "part"] {
            self.members.remove(name);
        }
        self
    }

    /// As [`Record::own`], for this record and those in its operands, at any depth.
    pub(super) fn size(&self, prefix: Prefix) -> Size {
        let sizes = self.nested().map(|record| record.own(prefix));
        sizes.fold(Size::default(), Size::and)
    }

    /// This record and every record in its operands, at any depth. Iterative.
    pub(super) fn nested(&self) -> impl Iterator<Item = &Record> {
        let mut stack = vec![self];
        std::iter::from_fn(move || {
            let record = stack.pop()?;
            stack.extend(record.operands());
            Some(record)
        })
    }

    fn to_value(&self) -> Value {
        let mut members = self.members.clone();
        members.insert("frames".into(), self.frames.to_value());
        if let Some(operands) = &self.operands {
            let mut list = Vec::with_capacity(operands.len());
            for operand in operands {
                list.push(operand.to_value());
            }
            members.insert("operands".into(), Value::Array(list));
        }
        Value::Object(members)
    }
}

/// Written out, so that a level of operands takes one stack frame. A derived clone takes several.
impl Clone for Record {
    fn clone(&self) -> Self {
        let mut operands = None;
        if let Some(of) = &self.operands {
            let list: &mut Vec<Self> = operands.insert(Vec::with_capacity(of.len()));
            for operand in of {
                list.push(operand.clone());
            }
        }
        Self {
            members: self.members.clone(),
            frames: self.frames.clone(),
            operands,
            ears: self.ears.clone(),
        }
    }
}

/// The record set of one evaluation.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct RecordSet {
    /// The records of each representation key that has any.
    pub(super) representations: BTreeMap<String, Vec<Record>>,
    /// The record of each envelope drawn, by id.
    pub(super) envelopes: BTreeMap<String, Record>,
}

impl RecordSet {
    /// The frames that all records list, those in operands included.
    pub(super) fn frame_count(&self) -> usize {
        let drawn = self.representations.values().flatten();
        let records = drawn.chain(self.envelopes.values());
        let all = records.flat_map(Record::nested);
        all.map(|record| record.frames.len()).sum()
    }

    /// `{"representations": {...}, "envelopes"?: {...}}`.
    pub(super) fn to_value(&self) -> Value {
        let list = |records: &Vec<Record>| records.iter().map(Record::to_value).collect();
        let representations = self.representations.iter();
        let representations = representations.map(|(key, r)| (key.clone(), Value::Array(list(r))));
        let mut set = BTreeMap::from([(
            "representations".to_string(),
            Value::Object(representations.collect()),
        )]);
        if !self.envelopes.is_empty() {
            let envelopes = self.envelopes.iter();
            let envelopes = envelopes.map(|(id, r)| (id.clone(), r.to_value()));
            set.insert("envelopes".into(), Value::Object(envelopes.collect()));
        }
        Value::Object(set)
    }
}
