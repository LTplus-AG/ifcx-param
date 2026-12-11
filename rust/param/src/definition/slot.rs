// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Slot inputs (`docs/spec-sketch.md`, `use` and slots): the class and the inputs and ports a
//! candidate must have, a slot value naming its candidate, and the carrier checks of a slot
//! value against the candidate it names (`spec/value-resolution.md`, Slots and nested values).

use std::collections::{BTreeMap, BTreeSet};

use super::nest::Pin;
use super::Member;
use crate::expr::{input_literal, ErrorCode, Scope, Type};
use crate::jcs::Value;

/// A slot input's type, `{"slot": {class, requires: {inputs?, ports?}}}`.
#[derive(Debug, Clone)]
pub(super) struct SlotSpec {
    pub(super) class: String,
    /// The inputs a candidate must declare, each with exactly this type.
    pub(super) inputs: BTreeMap<String, Type>,
    /// The ports a candidate must declare.
    pub(super) ports: BTreeSet<String>,
}

/// What is wrong with a slot type.
pub(super) enum BadSpec {
    Invalid(&'static str),
    /// A type of a later release than 1.1 in `requires.inputs`.
    Later,
}

impl SlotSpec {
    /// The spec a slot input's `type` declares, or the member path suffix of what is wrong with
    /// it. A canonical document's members have passed the wire schema; a source document's are
    /// checked against it after loading.
    pub(super) fn parse(ty: &Value) -> Result<Self, (String, BadSpec)> {
        let slot = ty.get_member("slot");
        let class = match slot.and_then(|s| s.get_member("class")) {
            Some(Value::String(c)) => c.clone(),
            _ => return Err(("/slot/class".into(), BadSpec::Invalid("not a string"))),
        };
        let requires = slot.and_then(|s| s.get_member("requires"));
        let mut inputs = BTreeMap::new();
        if let Some(Value::Object(m)) = requires.and_then(|r| r.get_member("inputs")) {
            for (id, t) in m {
                let at = || format!("/slot/requires/inputs/{}", super::token(id));
                match Type::declared(t) {
                    None if matches!(t, Value::String(s) if super::LATER_TYPES.contains(&s.as_str())) =>
                    {
                        return Err((at(), BadSpec::Later));
                    }
                    Some(Type::Slot) | None => {
                        return Err((at(), BadSpec::Invalid("not a value type")));
                    }
                    Some(t) => {
                        inputs.insert(id.clone(), t);
                    }
                }
            }
        }
        let ports = match requires.and_then(|r| r.get_member("ports")) {
            Some(Value::Array(p)) => p
                .iter()
                .filter_map(|p| match p {
                    Value::String(s) => Some(s.clone()),
                    _ => None,
                })
                .collect(),
            _ => BTreeSet::new(),
        };
        Ok(Self {
            class,
            inputs,
            ports,
        })
    }
}

/// A slot value, `{definition: "<id>@<version>", digest, values?}`: the candidate it names and
/// the values it sets on the candidate's inputs, as written.
#[derive(Debug, Clone)]
pub(super) struct SlotValue {
    pub(super) pin: Pin,
    pub(super) values: BTreeMap<String, Value>,
}

impl SlotValue {
    /// The slot value `v` holds, or None when it is not one.
    pub(super) fn parse(v: &Value) -> Option<Self> {
        let Value::Object(m) = v else { return None };
        if m.keys()
            .any(|k| !["definition", "digest", "values"].contains(&k.as_str()))
        {
            return None;
        }
        let pin = super::nest::pin(v)?;
        let values = match m.get("values") {
            None => BTreeMap::new(),
            Some(Value::Object(values)) => values.clone(),
            Some(_) => return None,
        };
        Some(Self { pin, values })
    }
}

/// The carrier checks of slot value `value` against the candidate document it names
/// (`spec/value-resolution.md`, Slots and nested values), read from the document without loading
/// it: at most one of `slotClass` and `slotRequires`, in that order, with no pointer; then for
/// each member of `values`, in input id order, at most one of `slotBound`, `undeclaredKey`,
/// `valueType` and `enumMember`, in that order, with the pointer `/values/<input id>`. Each
/// comes with its message. `bound`
/// holds the inputs a `use` naming this slot binds. A value of `values` is a typed literal, the
/// form a slot `default` holds.
pub(super) fn check(
    spec: &SlotSpec,
    value: &SlotValue,
    candidate: &Value,
    bound: &BTreeSet<String>,
) -> Vec<(&'static str, &'static str, Option<String>)> {
    let mut out = Vec::new();
    let types = input_types(candidate);
    let class = candidate.get_member("class");
    if !matches!(class, Some(Value::String(c)) if *c == spec.class) {
        out.push(("slotClass", "the candidate's class is not the slot's", None));
    } else {
        let ports = candidate
            .get_member("interface")
            .and_then(|i| i.get_member("ports"));
        let has_port = |p: &String| ports.and_then(|ports| ports.get_member(p)).is_some();
        let has_input =
            |(id, t): (&String, &Type)| types.get(id).and_then(Option::as_ref) == Some(t);
        if !spec.inputs.iter().all(has_input) || !spec.ports.iter().all(has_port) {
            out.push((
                "slotRequires",
                "the candidate lacks an input or port the slot requires",
                None,
            ));
        }
    }
    let scope = enum_scope(candidate);
    for (id, v) in &value.values {
        const VALUE_TYPE: (&str, &str) =
            ("valueType", "not a literal of the candidate input's type");
        let found = match types.get(id) {
            _ if bound.contains(id) => Some(("slotBound", "a use of this slot binds this input")),
            None => Some(("undeclaredKey", "the candidate declares no such input")),
            // An input whose type does not read takes no literal.
            Some(None) => Some(VALUE_TYPE),
            Some(Some(t)) => match input_literal(v, t, &scope) {
                Ok(_) => None,
                // A literal of the input's own enum naming no member of it; a literal of another
                // enum is of another type.
                Err(e) if e.code == ErrorCode::UnknownMember && names_enum(v, t) => {
                    Some(("enumMember", "not a member of the candidate input's enum"))
                }
                Err(_) => Some(VALUE_TYPE),
            },
        };
        if let Some((code, message)) = found {
            out.push((code, message, Some(format!("/values/{}", super::token(id)))));
        }
    }
    out
}

/// Whether `v` is an enum literal of `t`'s enum.
fn names_enum(v: &Value, t: &Type) -> bool {
    matches!((v.get_member("enum"), t), (Some(Value::String(e)), Type::Enum(name)) if e == name)
}

/// Each input the candidate declares, with its type when the declaration reads as one.
fn input_types(candidate: &Value) -> BTreeMap<String, Option<Type>> {
    match candidate.get_member("inputs") {
        Some(Value::Object(m)) => m
            .iter()
            .map(|(id, decl)| {
                let ty = decl.get_member("type").and_then(Type::declared);
                (id.clone(), ty)
            })
            .collect(),
        _ => BTreeMap::new(),
    }
}

/// A scope holding the candidate's enums, so its enum literals type. Each member is `{id}`:
/// the candidate is read in canonical form or normalised from source form.
fn enum_scope(candidate: &Value) -> Scope {
    let mut scope = Scope::new();
    if let Some(Value::Object(enums)) = candidate.get_member("enums") {
        for (name, members) in enums {
            let Value::Array(members) = members else {
                continue;
            };
            let ids = members.iter().filter_map(|m| match m.get_member("id") {
                Some(Value::String(id)) => Some(id.as_str()),
                _ => None,
            });
            // A candidate's own load reports a malformed enum.
            let _ = scope.declare_enum(name, ids);
        }
    }
    scope
}
