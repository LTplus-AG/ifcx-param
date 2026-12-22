// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What [`crate::layer`] reads of a definition and an evaluation beside the public API: the outputs of
//! a type node, the `ifc` attributes, and the materials and slot values of a generated child in the
//! form a node stores them.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use super::eval::{FlexGiven, Run, Trace};
use super::nest::Declared;
use super::slot::{self, Form, SlotValue};
use super::type_node::Read;
use super::{
    refs, Context, Definition, Evaluation, Failure, Host, Input, Member, Output, Resolve, TypeNode,
    TypeNodes,
};
use crate::document::Diagnostic;
use crate::expr::Type;
use crate::jcs::Value;
use crate::kernel::Mesh;

/// What an evaluation keeps for the writer.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Carried {
    /// Each `ifc` attribute evaluated, by its pointer, `/ifc/type/PredefinedType`.
    pub(super) ifc: BTreeMap<String, Value>,
    /// The value of each material input that holds one, `{ref}` or `{uri}`, and the slot value in
    /// effect on each slot input, with its digest, by input id. The `sourceHash` form keeps neither
    /// the form of a material nor the digest of a slot value.
    values: BTreeMap<String, Value>,
}

impl Carried {
    /// The values of `run`, before its evaluation takes them.
    pub(super) fn of(run: &Run<'_>) -> Self {
        let mut values = BTreeMap::new();
        for (id, input) in &run.def.inputs {
            let value = match input.ty {
                Type::Material => (run.materials.get(id).map(|form| (**form).clone()))
                    .or_else(|| input.default_uri.as_deref().map(|uri| object("uri", uri))),
                Type::Slot => run.node.and_then(|(nodes, n)| {
                    let (value, _) = nodes.slot(n, id)?;
                    let read = nodes.read(n, id, run.meter.host())?;
                    Some(stored_slot(value, &read.stored))
                }),
                _ => None,
            };
            values.extend(value.map(|v| (id.clone(), v)));
        }
        Self {
            ifc: BTreeMap::new(),
            values,
        }
    }
}

fn object(key: &str, text: &str) -> Value {
    Value::Object(BTreeMap::from([(
        key.to_string(),
        Value::String(text.to_string()),
    )]))
}

/// A slot value as a node stores it, the literals of a `default` in their `stored` form.
fn stored_slot(value: &SlotValue, stored: &BTreeMap<String, Value>) -> Value {
    let member = |(id, v): (&String, &Value)| {
        let v = match value.form {
            Form::Literal => stored.get(id).unwrap_or(v),
            Form::Stored => v,
        };
        (id.clone(), v.clone())
    };
    let values = value.values.iter().map(member).collect();
    Value::Object(BTreeMap::from([
        ("definition".to_string(), Value::String(value.pin.0.clone())),
        ("digest".to_string(), Value::String(value.pin.1.clone())),
        ("values".to_string(), Value::Object(values)),
    ]))
}

/// The key under which a node stores the value of input `id` of a definition with this
/// `definitionKey`.
pub(crate) fn input_key(definition: &str, id: &str, slot: bool) -> String {
    let family = if slot { "slot" } else { "value" };
    format!("ifcxparam::{family}::{definition}::{id}")
}

/// The outputs that belong on a type node.
#[derive(Debug, Default)]
pub(crate) struct TypeOutputs {
    /// The properties, by key.
    pub(crate) properties: BTreeMap<String, Value>,
    /// The attributes of `ifc.type`, by name.
    pub(crate) ifc: BTreeMap<String, Value>,
}

impl Definition {
    /// Whether the value of property `out` belongs on the type node
    /// (`docs/spec-sketch.md`, Properties and IFC attributes): every input that it and its `when`
    /// read, directly or through derived values, is type-scoped, and they do not read `handedness`.
    fn on_type_node(&self, out: &Output) -> bool {
        let mut names = BTreeSet::new();
        for node in [Some(&out.node), out.when.as_ref()].into_iter().flatten() {
            refs(node, &mut names);
        }
        let mut open: Vec<String> = names.into_iter().collect();
        let mut seen = BTreeSet::new();
        while let Some(name) = open.pop() {
            if name == "handedness" || self.inputs.get(&name).is_some_and(|i| i.instance) {
                return false;
            }
            if let Some(node) = self.derived.get(&name) {
                if seen.insert(name) {
                    let mut names = BTreeSet::new();
                    refs(node, &mut names);
                    open.extend(names);
                }
            }
        }
        true
    }

    /// The keys of the properties whose values belong on the type node.
    pub(crate) fn type_properties(&self) -> BTreeSet<&str> {
        (self.outputs.iter())
            .filter(|out| self.on_type_node(out))
            .filter_map(|out| out.property.as_deref())
            .collect()
    }

    /// The key of every property.
    pub(crate) fn property_keys(&self) -> impl Iterator<Item = &str> {
        (self.outputs.iter()).filter_map(|out| out.property.as_deref())
    }

    /// The outputs of a type node with `values`, in stored form by input id (`docs/spec-sketch.md`,
    /// Expanding a type node, step 6): no check runs, and nothing is drawn.
    pub(crate) fn type_outputs(
        &self,
        values: &BTreeMap<String, Value>,
        resolver: &dyn Resolve,
    ) -> Result<TypeOutputs, Failure> {
        // An input that the occurrences set has no value yet, a material included.
        let unset = FlexGiven::stored();
        let host = Host::new(resolver);
        let (context, mut trace) = (Context::default(), Trace::default());
        self.with_run(
            values,
            Some(&unset),
            &[],
            &context,
            &host,
            &mut trace,
            |run, trace| {
                run.derive(&mut trace.derived)?;
                let mut found = TypeOutputs::default();
                for out in &self.outputs {
                    let attribute = out.pointer.strip_prefix("/ifc/type/");
                    let property = (out.property.as_ref()).filter(|_| self.on_type_node(out));
                    if attribute.is_none() && property.is_none() {
                        continue;
                    }
                    let Some(v) = run.output(out)? else { continue };
                    if let Some(name) = attribute {
                        found.ifc.insert(name.to_string(), v);
                    } else if let Some(key) = property {
                        found.properties.insert(key.clone(), v);
                    }
                }
                Ok(found)
            },
        )
    }

    /// Whether input `id` is instance-scoped; `None` when there is no such input.
    pub(crate) fn scoped_to_instance(&self, id: &str) -> Option<bool> {
        self.inputs.get(id).map(|input| input.instance)
    }

    /// The `default` of each slot input, by input id, as a node stores it
    /// (`docs/spec-sketch.md`, Expanding a type node, step 3). One whose candidate `resolver` does not
    /// find is left out, since no evaluation succeeds without it.
    pub(crate) fn slot_defaults(&self, resolver: &dyn Resolve) -> BTreeMap<String, Value> {
        let (host, mut candidates) = (Host::new(resolver), Declared::default());
        let mut stored = BTreeMap::new();
        for (id, input) in &self.inputs {
            let Some(default) = &input.slot_default else {
                continue;
            };
            let values = candidates.of(&default.pin, &host).ok();
            let values = values.and_then(|of| slot::stored_values(default, &of).ok());
            stored.extend(values.map(|values| (id.clone(), stored_slot(default, &values))));
        }
        stored
    }

    /// The type-scoped material inputs, each of which a type node gives a value.
    pub(crate) fn type_materials(&self) -> impl Iterator<Item = &str> {
        let on_type = |i: &Input| i.ty == Type::Material && !i.instance;
        let inputs = self.inputs.iter();
        inputs.filter_map(move |(id, i)| on_type(i).then_some(id.as_str()))
    }

    /// `values`, given as [`Document::type_nodes`](crate::document::Document::type_nodes) takes
    /// them, by the key a node stores each under.
    pub(crate) fn stored_values(
        &self,
        values: &BTreeMap<String, Value>,
    ) -> Result<BTreeMap<String, Value>, Vec<Diagnostic>> {
        let scope = self.enum_scope();
        let (mut stored, mut wrong) = (BTreeMap::new(), Vec::new());
        for (id, v) in values {
            match self.given(&scope, id, v) {
                Ok(v) => {
                    let slot = self.inputs[id].ty == Type::Slot;
                    stored.insert(input_key(&self.key, id, slot), v);
                }
                Err(code) => wrong.push(Diagnostic {
                    attribute: Some(id.clone()),
                    ..Diagnostic::new(
                        Some("validation"),
                        Some(code),
                        format!("{code}: the value given for {id}"),
                    )
                }),
            }
        }
        match wrong.is_empty() {
            true => Ok(stored),
            false => Err(wrong),
        }
    }
}

impl TypeNodes<'_> {
    /// The type node without a row, of the values given alone. Fails with a `rowNoMatch` for each table no
    /// row of which has them (`spec/value-resolution.md`, Rows, rule 3).
    pub(crate) fn without_row(&self) -> Result<TypeNode, Vec<Diagnostic>> {
        self.check_tables(&self.set, true, &mut Read::default())?;
        self.complete(self.fields.clone(), BTreeMap::new(), self.set.clone())
    }
}

impl Evaluation {
    /// The digest of the document evaluated.
    pub(crate) fn document_digest(&self) -> &str {
        &self.document_digest
    }

    /// The attributes evaluated of `ifc.type` or `ifc.occurrence`, `member`, by name.
    pub(crate) fn ifc(&self, member: &str) -> BTreeMap<String, Value> {
        let prefix = format!("/ifc/{member}/");
        let attributes = self.carried.ifc.iter();
        attributes
            .filter_map(|(at, v)| Some((at.strip_prefix(&prefix)?.to_string(), v.clone())))
            .collect()
    }

    /// The resolved value of every input of a generated child that has one, by input id: a material
    /// as `{ref}` or `{uri}`, a slot value with its digest.
    pub(crate) fn input_values(&self) -> BTreeMap<String, Value> {
        let mut values = BTreeMap::new();
        if let Some(Value::Object(source)) = self.source_preimage().get_member("values") {
            let set = source.iter().filter(|(_, v)| **v != Value::Null);
            values.extend(set.map(|(id, v)| (id.clone(), v.clone())));
        }
        values.extend(self.carried.values.clone());
        values
    }

    /// Every supplied mesh this evaluation and its shared children resolved, by digest.
    pub(crate) fn supplied_meshes(&self, into: &mut BTreeMap<String, Arc<Mesh>>) {
        self.resolved(into);
    }

    /// The default URI of each baked child whose material is one, which inherits no material node
    /// (`spec/hashes-records.md`, H7), by child name.
    pub(crate) fn default_materials(&self) -> BTreeMap<String, String> {
        let mut found = BTreeMap::new();
        let Value::Object(children) = self.partition() else {
            return found;
        };
        for (name, child) in children {
            let (Some(Value::String(key)), Some(Value::Array(records))) = (
                child.get_member("representation"),
                child.get_member("records"),
            ) else {
                continue;
            };
            let first = match records.first() {
                Some(Value::Number(i)) => *i as usize,
                _ => continue,
            };
            // The records of a part name one material (`partMaterial`).
            let record = self.records.representations.get(key);
            let material = (record.and_then(|list| list.get(first)))
                .and_then(|record| record.get_member("material"));
            if let Some(Value::String(uri)) = material.and_then(|m| m.get_member("uri")) {
                found.insert(name.clone(), uri.clone());
            }
        }
        found
    }
}
