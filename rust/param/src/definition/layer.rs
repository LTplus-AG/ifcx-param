// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What [`crate::layer`] reads of a definition and an evaluation beside the public API.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use super::child::{input_key, stored_slot};
use super::nest::Declared;
use super::slot;
use super::type_node::Read;
use super::{Definition, Evaluation, Host, Input, Member, Resolve, TypeNode, TypeNodes};
use crate::document::Diagnostic;
use crate::expr::Type;
use crate::jcs::Value;
use crate::kernel::Mesh;

impl Definition {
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

    /// Adds to `into` every supplied mesh this evaluation and its shared children resolved, by digest.
    pub(crate) fn supplied_meshes(&self, into: &mut BTreeMap<String, Arc<Mesh>>) {
        let meshes = self.meshes.iter();
        into.extend(meshes.map(|(digest, mesh)| (digest.clone(), Arc::clone(mesh))));
        for (_, child) in self.shared_children().values() {
            child.supplied_meshes(into);
        }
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
