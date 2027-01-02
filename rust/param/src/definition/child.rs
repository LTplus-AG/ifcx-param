// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The values a generated child stores (`spec/value-resolution.md`, Generated children): in the form a
//! node has them, and the check of a stored child against those its use site resolves, `childValue`.

use std::collections::{BTreeMap, BTreeSet};

use super::eval::Run;
use super::slot::{Form, SlotValue};
use super::{Evaluation, Member};
use crate::carrier::{Node, NodeError, REF};
use crate::expr::Type;
use crate::jcs::Value;

/// The key that names a material node's material.
const MATERIAL: &str = "bsi::ifc::material";

/// The value of each material input of `run` that holds one, `{ref}` or `{uri}`, and the slot value in
/// effect on each slot input, with its digest, by input id. The `sourceHash` form keeps neither the
/// form of a material nor the digest of a slot value.
pub(super) fn carried(run: &Run<'_>) -> BTreeMap<String, Value> {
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
    values
}

fn object(key: &str, text: &str) -> Value {
    Value::Object(BTreeMap::from([(
        key.to_string(),
        Value::String(text.to_string()),
    )]))
}

/// A slot value as a node stores it, the literals of a `default` in their `stored` form.
pub(super) fn stored_slot(value: &SlotValue, stored: &BTreeMap<String, Value>) -> Value {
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

impl Evaluation {
    /// The resolved value of every input of a generated child that has one, by input id: a material
    /// as `{ref}` or `{uri}`, a slot value with its digest.
    pub(crate) fn input_values(&self) -> BTreeMap<String, Value> {
        let mut values = BTreeMap::new();
        if let Some(Value::Object(source)) = self.source_preimage().get_member("values") {
            let set = source.iter().filter(|(_, v)| **v != Value::Null);
            values.extend(set.map(|(id, v)| (id.clone(), v.clone())));
        }
        values.extend(self.carried.clone());
        values
    }

    /// Checks the generated children of this instance, whose node is at `path`, that `nodes` holds, by
    /// path as [`Evaluation::generated_children`] gives them, and theirs. Gives a `childValue` for each
    /// value or slot key of a child that is missing, extra or not the value its use site resolves, and
    /// alone on `ifcxparam::ref` when that is not the definition placed there. A child that `nodes` does not hold is
    /// not checked, and neither are its own.
    ///
    /// An error keeps no instance from being evaluated, since a child's keys are never read. A writer
    /// that evaluates replaces them.
    pub fn check_children(&self, path: &str, nodes: &BTreeMap<String, Node>) -> Vec<NodeError> {
        let mut found = Vec::new();
        for (site, at) in self.generated_children(path) {
            let (_, child) = &self.shared_children()[&site];
            if let Some(node) = nodes.get(&at.path) {
                // An element stores no values.
                if child.element().is_none() {
                    child.check_values(&at.path, node, nodes, &mut found);
                }
                found.extend(child.check_children(&at.path, nodes));
            }
        }
        found
    }

    /// Checks the keys of `node`, this generated child as it is stored at `path`.
    fn check_values(
        &self,
        path: &str,
        node: &Node,
        nodes: &BTreeMap<String, Node>,
        found: &mut Vec<NodeError>,
    ) {
        let mut error = |key: &str| found.push(NodeError::validation("childValue", path, key));
        let pin = Value::Object(BTreeMap::from([
            ("definition".to_string(), Value::String(self.pin.clone())),
            (
                "digest".to_string(),
                Value::String(self.document_digest.clone()),
            ),
        ]));
        if node.attributes.get(REF) != Some(&pin) {
            return error(REF);
        }
        let values = self.input_values();
        let mut resolved = BTreeMap::new();
        for (id, v) in &values {
            let slot = v.get_member("definition").is_some();
            resolved.insert(input_key(&self.key, id, slot), v);
        }
        let ours = [false, true].map(|slot| input_key(&self.key, "", slot));
        let stored = (node.attributes.keys()).filter(|k| ours.iter().any(|p| k.starts_with(p)));
        let keys: BTreeSet<&String> = stored.chain(resolved.keys()).collect();
        for key in keys {
            let same = match (node.attributes.get(key), resolved.get(key)) {
                (Some(stored), Some(v)) => same(stored, v, nodes),
                _ => false,
            };
            if !same {
                error(key);
            }
        }
    }
}

/// Whether `stored` is the value `v` as a node stores it. A `{uri}`, a material at its default, is stored
/// as the node that has that URI. The `values` of a slot value may be left out when it has none, and so may
/// those of a slot value in them.
fn same(stored: &Value, v: &Value, nodes: &BTreeMap<String, Node>) -> bool {
    let (Value::Object(held), Value::Object(members)) = (stored, v) else {
        return stored == v;
    };
    if let Some(uri) = members.get("uri") {
        let Some(Value::String(path)) = held.get("ref").filter(|_| held.len() == 1) else {
            return false;
        };
        let material = nodes.get(path).and_then(|n| n.attributes.get(MATERIAL));
        return material.and_then(|m| m.get_member("uri")) == Some(uri);
    }
    same_slot(held, members)
}

/// Whether two objects, slot values or materials as a node stores them, are equal but for `values` that one
/// of them leaves out and that are empty in the other, at any depth.
fn same_slot(a: &BTreeMap<String, Value>, b: &BTreeMap<String, Value>) -> bool {
    let none = Value::Object(BTreeMap::new());
    let slot = a.contains_key("definition") && b.contains_key("definition");
    let values = |v: &BTreeMap<String, Value>| v.get("values").cloned().unwrap_or(none.clone());
    if !slot {
        return a == b;
    }
    let rest = |v: &BTreeMap<String, Value>| {
        let members = v.iter().filter(|(k, _)| *k != "values");
        members
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect::<Vec<_>>()
    };
    match (values(a), values(b)) {
        (Value::Object(x), Value::Object(y)) => {
            let nested = |(k, x): (&String, &Value)| match (x, y.get(k)) {
                (Value::Object(x), Some(Value::Object(y))) => same_slot(x, y),
                (x, y) => y == Some(x),
            };
            rest(a) == rest(b) && x.len() == y.len() && x.iter().all(nested)
        }
        _ => false,
    }
}
