// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `element` op (1.1; `spec/ops.md`, Child elements): a child node of its own class, whose
//! geometry, properties and attributes stand in the definition itself and read its names. It is placed
//! and named as a shared `use` is, but has no definition of its own, so no pin, no stored values and no
//! derived record: the record of the instance covers it.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::Arc;

use super::eval::{At, Failure, Run};
use super::record::{Frames, Record, RecordSet, Size};
use super::{
    invalid, obj, present, str_member, Entry, Evaluation, Fate, Loader, Op, OpKind, Output, Work,
};
use crate::expr::{NodeKind, Type};
use crate::identity::step_site;
use crate::jcs::Value;
use crate::kernel::Mesh;

/// An `element` op.
#[derive(Debug, Clone)]
pub(super) struct Element {
    pub(super) id: String,
    class: String,
    /// The material input a bare reference names.
    pub(super) material: Option<String>,
    pub(super) entries: Vec<Entry>,
    /// Its properties in key order, then its attributes in name order.
    outputs: Vec<Output>,
}

impl Element {
    /// The graph slots of the ops of its entries.
    pub(super) fn ops(&self) -> impl Iterator<Item = &usize> {
        self.entries.iter().flat_map(|entry| &entry.ops)
    }
}

/// The elements around an op, innermost first. Its text is the step of each, `flight/tread/`, which
/// comes before the op's own in a use site.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Within {
    id: String,
    around: Option<Arc<Within>>,
    /// How many there are.
    pub(super) depth: u32,
}

impl Within {
    fn new(id: &str, around: Option<&Arc<Within>>) -> Arc<Self> {
        Arc::new(Self {
            id: id.to_string(),
            around: around.cloned(),
            depth: around.map_or(0, |w| w.depth).saturating_add(1),
        })
    }
}

impl fmt::Display for Within {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut steps = vec![self];
        while let Some(around) = steps.last().and_then(|w| w.around.as_deref()) {
            steps.push(around);
        }
        steps.iter().rev().try_for_each(|w| write!(f, "{}/", w.id))
    }
}

/// The text of `within`, empty outside any element.
pub(super) fn steps(within: Option<&Arc<Within>>) -> String {
    within.map_or_else(String::new, |w| w.to_string())
}

/// Where the ops of a representation entry stand, that of an element too.
#[derive(Debug, Clone, Default)]
pub(super) struct Around {
    pub(super) identifier: Option<String>,
    /// Its record-set key.
    pub(super) key: Option<String>,
    pub(super) within: Option<Arc<Within>>,
}

/// What an [`Evaluation`] of an element has beside its records.
#[derive(Debug, Clone, PartialEq)]
pub struct ElementChild {
    /// Its class, `IfcStairFlight`.
    pub class: String,
    /// Its material, `{ref}` or `{uri}`; none when it takes the object's.
    pub material: Option<Value>,
    /// Its use site from the instance, which the paths of its records start at.
    pub(super) site: String,
}

impl Loader<'_> {
    /// An `element`, whose ops are queued in `work`. Its entries are loaded as the definition's own are.
    pub(super) fn element<'v>(
        &mut self,
        m: &'v BTreeMap<String, Value>,
        path: &str,
        inputs: &BTreeMap<String, super::Input>,
        work: &mut Work<'v>,
    ) -> Option<Op> {
        let p = |k: &str| format!("{path}/{k}");
        let holder = self.place.holder;
        let around = self.arounds[self.place.entry].clone();
        let misplaced = match self.in_repeat().cloned() {
            Some(repeat) => {
                let what = format!("an element in the body of the repeat at {repeat}");
                Some(self.beyond("1.3", &p("op"), what))
            }
            None if around.identifier.as_deref().is_some_and(|i| i != "Body") => {
                let what = "an element in an entry that is not Body";
                Some(invalid(&p("op"), what))
            }
            None => None,
        };
        if let Some(e) = misplaced {
            self.op_id(m, path);
            self.report(e);
            return None;
        }
        let members = ["class", "material", "ifc", "representations", "properties"];
        let common = self.common(m, path, &members, false);
        let id = match m.get("id") {
            Some(Value::String(id)) => Some(id.clone()),
            Some(_) => None,
            None => {
                self.report(invalid(&p("id"), "missing: an element needs an id"));
                None
            }
        };
        let class = self.keep(str_member(m, "class", path).map(str::to_string));
        let material = match m.get("material") {
            None => Some(None),
            Some(v) => self.material_input(v, &p("material"), inputs).map(Some),
        };
        let within = Within::new(id.as_deref().unwrap_or_default(), around.within.as_ref());
        let mut entries = Vec::new();
        let mut loaded = true;
        match m.get("representations") {
            None => {}
            Some(Value::Array(list)) => {
                let base = p("representations");
                for (i, entry) in list.iter().enumerate() {
                    let path = format!("{base}/{i}");
                    let parts = self.entry_parts(entry, &path);
                    let Some((entry, ops)) = parts else {
                        loaded = false;
                        continue;
                    };
                    self.element_reps.extend(entry.identifier.clone());
                    self.arounds.push(Around {
                        identifier: entry.identifier.clone(),
                        key: entry.key.clone(),
                        within: Some(Arc::clone(&within)),
                    });
                    let stands = self.place;
                    self.place = super::boolean::Place {
                        entry: self.arounds.len() - 1,
                        ..self.of_scope(holder)
                    };
                    let scope = self.scope_id;
                    let ops = self.reserve(ops, &format!("{path}/ops"), scope, work);
                    self.place = stands;
                    match entry.complete(ops) {
                        Some(entry) => entries.push(entry),
                        None => loaded = false,
                    }
                }
                self.child_names(list, &base);
            }
            Some(_) => self.report(invalid(&p("representations"), "not an array")),
        }
        let mut outputs = self.property_outputs(m.get("properties"), &p("properties"));
        self.same_properties(&[(p("properties"), m.get("properties"))]);
        let attributes = m.get("ifc");
        if let Some(ifc) = attributes.and_then(|i| self.keep(obj(i, &p("ifc")))) {
            // A class that is wrong has its own error, and allows nothing to check against.
            if class.is_some() {
                let class = class.as_deref();
                let found = self.attribute_outputs(ifc, &p("ifc"), (class, "occurrence"), None);
                outputs.extend(found);
            }
        }
        let (when, at) = common?;
        if !loaded {
            return None;
        }
        Some(Op {
            path: super::OpPath::default(),
            when,
            at,
            fate: Fate::of(m.get("emit")),
            rank: 0,
            kind: OpKind::Element(Box::new(Element {
                id: id?,
                class: class?,
                material: material?,
                entries,
                outputs,
            })),
        })
    }

    /// The material input that a `material` names, a bare reference to one, since no expression
    /// gives a material (Annex C item 147).
    pub(super) fn material_input(
        &mut self,
        v: &Value,
        path: &str,
        inputs: &BTreeMap<String, super::Input>,
    ) -> Option<String> {
        match self.expr(Some(v), path, &Type::Material)?.kind {
            NodeKind::Ref(names)
                if names.len() == 1
                    && matches!(inputs.get(&names[0]), Some(i) if i.ty == Type::Material) =>
            {
                Some(names[0].clone())
            }
            _ => {
                self.report(invalid(path, "not a bare reference to a material input"));
                None
            }
        }
    }
}

/// A representation entry without its ops, which are still to load.
pub(super) struct EntryParts {
    pub(super) path: String,
    pub(super) identifier: Option<String>,
    pub(super) key: Option<String>,
    pub(super) when: Option<Option<super::Node>>,
}

impl EntryParts {
    /// The entry with its `ops` in the graph, or None when a part of it failed to load.
    pub(super) fn complete(self, ops: Vec<usize>) -> Option<Entry> {
        Some(Entry {
            path: format!("#{}", self.path),
            identifier: self.identifier?,
            key: self.key?,
            when: present(self.when)?,
            ops,
        })
    }
}

impl<'d> Run<'d> {
    /// Places an `element` where it stands: its `at`, its `material`, its entries as the definition's own,
    /// its properties in key order and its attributes in name order. Its names and handedness are
    /// those of the definition; the frames, names and children in it are its own. `fate` and `decides`
    /// are as for a shared `use`. Kept out of the walk's own frame, since elements nest.
    #[inline(never)]
    pub(super) fn element(
        &mut self,
        op: &'d Op,
        element: &'d Element,
        (fate, decides): (Fate, Option<usize>),
    ) -> Result<(), Failure> {
        let frames = self.at(op)?;
        if fate != Fate::Drawn {
            return Err(self.shared_undrawn(fate, decides));
        }
        let site = step_site(&element.id, self.keys.current());
        if self.children.contains_key(&site) {
            return Err(Self::fail(At(&op.path, "id"), "duplicateKey"));
        }
        self.count(Size {
            frames: frames.len(),
            ..Size::default()
        })?;
        if !self.meter.child() {
            return Err(Failure::Pending {
                path: op.path.to_string(),
            });
        }
        let material = match &element.material {
            Some(m) => Some(self.material_form(m, &At(&op.path, "material"))?),
            None => None,
        };
        let own = match frames.mirrored() {
            true => Frames::mirrored_child(),
            false => Frames::default(),
        };
        let within = format!("{}{site}", self.within);
        let around = Outside {
            frames: std::mem::replace(&mut self.frames, own),
            within: std::mem::replace(&mut self.within, format!("{within}/")),
            keys: std::mem::take(&mut self.keys),
            placing: self.placing,
            key: std::mem::take(&mut self.key),
            parts: std::mem::take(&mut self.parts),
            meshes: std::mem::take(&mut self.meshes),
            composed: std::mem::take(&mut self.composed),
            child_order: std::mem::take(&mut self.child_order),
            children: std::mem::take(&mut self.children),
        };
        let of = ElementChild {
            class: element.class.clone(),
            material,
            site: within,
        };
        let result = self.draw_element(element, of);
        // Restore the enclosing node before propagating a failure. An
        // unfinished placement inside the element can have hidden keys.
        self.frames = around.frames;
        self.within = around.within;
        self.keys = around.keys;
        self.placing = around.placing;
        self.key = around.key;
        self.parts = around.parts;
        let order = std::mem::replace(&mut self.child_order, around.child_order);
        let children = std::mem::replace(&mut self.children, around.children);
        let composed = std::mem::replace(&mut self.composed, around.composed);
        let meshes = std::mem::replace(&mut self.meshes, around.meshes);
        let mut child = result?;
        child.child_order = order;
        child.children = children;
        child.composed = composed;
        child.meshes = meshes;
        let meshes = child.meshes.iter();
        self.meshes
            .extend(meshes.map(|(digest, mesh)| (digest.clone(), Arc::clone(mesh))));
        self.child_order.push(site.clone());
        self.children.insert(site, (frames, child));
        Ok(())
    }
    fn draw_element(
        &mut self,
        element: &'d Element,
        of: ElementChild,
    ) -> Result<Evaluation, Failure> {
        let (representations, entries) = self.drawn(&element.entries)?;
        let (mut properties, mut ifc) = (BTreeMap::new(), BTreeMap::new());
        for out in &element.outputs {
            let Some(v) = self.output(out)? else { continue };
            match (&out.property, out.path.rsplit_once('/')) {
                (Some(key), _) => properties.insert(key.clone(), v),
                (None, Some((_, name))) => ifc.insert(name.to_string(), v),
                (None, None) => None,
            };
        }
        let records = RecordSet {
            representations,
            envelopes: BTreeMap::new(),
        };
        Ok(Evaluation::of_element(
            of, records, entries, properties, ifc,
        ))
    }
}

/// What a run holds for the node around an element.
struct Outside {
    frames: Frames,
    within: String,
    keys: super::expand::Keys,
    placing: usize,
    key: String,
    parts: BTreeMap<(String, String), Value>,
    meshes: BTreeMap<String, Arc<Mesh>>,
    composed: BTreeSet<String>,
    child_order: Vec<String>,
    children: BTreeMap<String, (Frames, Evaluation)>,
}

/// Puts the use site `site` before the path of `record` and of each of its operands, at any depth.
pub(super) fn root_record(
    record: &mut Record,
    site: &str,
    asked: &impl Fn() -> Result<(), Failure>,
) -> Result<(), Failure> {
    let mut stack = vec![record];
    while let Some(record) = stack.pop() {
        asked()?;
        if let Some(Value::String(path)) = record.members.get_mut("path") {
            *path = super::eval::under(site, path);
        }
        stack.extend(record.operands.iter_mut().flatten());
    }
    Ok(())
}
