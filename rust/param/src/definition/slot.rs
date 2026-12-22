// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Slot inputs (`docs/spec-sketch.md`, `use` and slots): the class and the inputs and ports a
//! candidate must have, a slot value naming its candidate, and the carrier checks of a slot
//! value against the candidate it names (`spec/value-resolution.md`, Slots and nested values).

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use super::nest::{Host, Pin};
use super::row_index::{self, Key};
use super::{Definition, Member};
use crate::expr::{input_literal, is_nfc, ErrorCode, Inputs, Scope, Type, Val};
use crate::jcs::{canonical_string, write_string, write_value, Length, Sink, Value};
use crate::schema::pattern;

/// The inputs that the `use` ops naming one slot input bind, in any branch. Each holds the names of the
/// enums of the parent whose members its bindings pass, none for an input of another type.
pub(super) type Bound = BTreeMap<String, BTreeSet<String>>;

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
                    None if super::later_type(t) => {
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

/// Which form the `values` of a slot value hold: typed literals in a slot `default` and a flex
/// case, stored values in a value given to an instance (`spec/value-resolution.md`, Stored
/// values).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Form {
    Literal,
    Stored,
}

/// A slot value, `{definition: "<id>@<version>", digest, values?}`: the candidate it names and
/// the values it sets on the candidate's inputs, as written in `form`.
#[derive(Debug, Clone)]
pub(super) struct SlotValue {
    pub(super) pin: Pin,
    pub(super) values: BTreeMap<String, Value>,
    pub(super) form: Form,
}

/// The `values` of a slot value as the inputs of its candidate, read once for every use that places
/// it, however long they are.
#[derive(Debug)]
pub(super) struct Read {
    pub(super) inputs: Inputs,
    /// Each material, in the form it is written in.
    pub(super) materials: Vec<(String, Arc<Value>)>,
    /// The `sourceHash` form of each other value that is no slot value.
    pub(super) stored: BTreeMap<String, Value>,
    /// Each of `stored` as the rows of a table compare it, when the candidate has an inline table.
    pub(super) keys: Vec<(String, Key)>,
    /// Each input whose value test fails, with its code.
    pub(super) failed: Vec<(String, &'static str)>,
    /// A watchdog stopped the read, so members are missing and the instance is pending. Kept here,
    /// since a caller that watches memory may have room again once the read has ended.
    pub(super) cut: bool,
}

impl SlotValue {
    /// Its `values`, which its carrier checks passed, as the inputs of `candidate`. Asks `host` before
    /// each member, and is [`Read::cut`] where that stops it.
    pub(super) fn read(&self, candidate: &Definition, host: Option<&Host<'_>>) -> Read {
        let mut inputs = Vec::new();
        let (mut materials, mut stored, mut failed) = (Vec::new(), BTreeMap::new(), Vec::new());
        let mut cut = false;
        for (id, member) in &self.values {
            if host.is_some_and(Host::exhausted) {
                cut = true;
                break;
            }
            let Some(declared) = candidate.inputs.get(id) else {
                continue;
            };
            let Ok(v) = read(member, &declared.ty, self.form, &candidate.enums) else {
                continue;
            };
            if let Some(code) = declared.test.as_ref().and_then(|t| t.test_val(&v)) {
                failed.push((id.clone(), code));
            }
            match declared.ty {
                Type::Slot => {}
                Type::Material => materials.push((id.clone(), Arc::new(member.clone()))),
                _ => {
                    stored.insert(id.clone(), super::eval::json(&v));
                }
            }
            inputs.push((id.clone(), v));
        }
        let keys = match candidate.rows.is_empty() {
            true => Vec::new(),
            false => (stored.iter())
                .filter_map(|(id, v)| Some((id.clone(), row_index::key(Some(v))?)))
                .collect(),
        };
        Read {
            inputs: inputs.into_iter().collect(),
            materials,
            stored,
            keys,
            failed,
            cut,
        }
    }

    /// The slot value `v` holds, its `values` in `form`, or None when it is not one.
    pub(super) fn parse(v: &Value, form: Form) -> Option<Self> {
        let Value::Object(m) = v else { return None };
        if m.keys()
            .any(|k| !["definition", "digest", "values"].contains(&k.as_str()))
        {
            return None;
        }
        // A stored pin and digest take the wire schema's forms (`pin`, `digest`), as an
        // `ifcxparam::ref`'s do. A `default`'s are left to the schema check, which names the
        // member that breaks the rule.
        let pin = super::nest::pin(v)
            .filter(|(d, g)| form == Form::Literal || (pattern::pin(d) && pattern::digest(g)))?;
        let values = match m.get("values") {
            None => BTreeMap::new(),
            Some(Value::Object(values)) => values.clone(),
            Some(_) => return None,
        };
        Some(Self { pin, values, form })
    }

    /// What tells this slot value from another: its pin, its form, then each member of
    /// `values` and its canonical JSON. `None` when a member nests too deep to write.
    pub(super) fn key(&self) -> Option<Value> {
        let form = match self.form {
            Form::Literal => "literal",
            Form::Stored => "stored",
        };
        let mut key = vec![
            Value::String(self.pin.0.clone()),
            Value::String(self.pin.1.clone()),
            Value::String(form.into()),
        ];
        for (id, v) in &self.values {
            key.push(Value::String(id.clone()));
            key.push(Value::String(canonical_string(v).ok()?));
        }
        Some(Value::Array(key))
    }

    /// The `sourceHash` form with `values` stored as the candidate declares its inputs, so a slot
    /// `default`'s typed literals take their stored form, SI for a quantity, as a value given
    /// is stored (`spec/hashes-records.md`, sourceHash `values`). A slot `default` holds no
    /// nested slot value, so its members are scalars. `read` gives what [`Self::read`] does, which
    /// only a `default` needs.
    pub(super) fn source_form_of<'r>(&self, read: impl FnOnce() -> &'r Read) -> Value {
        let mut out = self.source_form();
        if let (Form::Literal, Value::Object(m)) = (self.form, &mut out) {
            let read = read();
            let stored = self
                .values
                .iter()
                .map(|(id, v)| (id.clone(), read.stored.get(id).unwrap_or(v).clone()))
                .collect();
            m.insert("values".into(), Value::Object(stored));
        }
        out
    }

    /// Counts in `out` the RFC 8785 bytes of what [`Self::source_form_of`] gives, without building
    /// it. The members come in another order there, which takes as many bytes.
    pub(super) fn count_source_form<'r>(&self, read: impl FnOnce() -> &'r Read, out: &mut Length) {
        let literals = (self.form == Form::Literal).then(|| &read().stored);
        let mut todo = vec![(&*self.pin.0, Some(&self.values))];
        while let Some((pin, values)) = todo.pop() {
            out.push_str("{\"definition\":");
            write_string(out, id_of(pin));
            out.push_str(",\"values\":{");
            for (i, (id, v)) in values.into_iter().flatten().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_string(out, id);
                out.push(':');
                // A value that has no canonical form fails where the preimage is hashed.
                match (literals, nested_value(v)) {
                    (Some(stored), _) => {
                        let _ = write_value(out, stored.get(id).unwrap_or(v));
                    }
                    (None, Some(nested)) => todo.push(nested),
                    (None, None) => {
                        let _ = write_value(out, v);
                    }
                }
            }
            out.push_str("}}");
        }
    }

    /// The `sourceHash` form (`spec/hashes-records.md`, sourceHash `values`): the candidate's
    /// id without its version, and `values` as written, `{}` when it has none, with every slot
    /// value in them reduced the same way at any depth (Ruling 2). Iterative, since slot values
    /// can nest as deep as the document.
    pub(super) fn source_form(&self) -> Value {
        let top = |pin: &str, values: Option<&BTreeMap<String, Value>>| {
            Value::Object(BTreeMap::from([
                ("definition".to_string(), Value::String(id_of(pin).into())),
                (
                    "values".to_string(),
                    Value::Object(values.cloned().unwrap_or_default()),
                ),
            ]))
        };
        let mut out = top(&self.pin.0, Some(&self.values));
        let mut todo = vec![&mut out];
        while let Some(level) = todo.pop() {
            let Value::Object(m) = level else { continue };
            let Some(Value::Object(values)) = m.get_mut("values") else {
                continue;
            };
            for member in values.values_mut() {
                let Some((pin, values)) = nested_value(member) else {
                    continue;
                };
                *member = top(pin, values);
                todo.push(member);
            }
        }
        out
    }
}

/// The id of `<id>@<version>`.
fn id_of(pin: &str) -> &str {
    pin.rsplit_once('@').map_or(pin, |(id, _)| id)
}

/// The pin and the `values` of the slot value that a member of another holds.
fn nested_value(member: &Value) -> Option<(&str, Option<&BTreeMap<String, Value>>)> {
    let Value::Object(m) = member else {
        return None;
    };
    let (true, Some(Value::String(pin))) = (m.contains_key("digest"), m.get("definition")) else {
        return None;
    };
    let values = match m.get("values") {
        Some(Value::Object(values)) => Some(values),
        _ => None,
    };
    Some((pin, values))
}

/// A diagnostic code and its message.
pub(super) type Code = (&'static str, &'static str);
const VALUE_TYPE: Code = ("valueType", "not a value of the candidate input's type");
const NOT_NFC: Code = ("notNfc", crate::expr::NOT_NFC);
const ENUM_MEMBER: Code = ("enumMember", "not a member of the candidate input's enum");

/// What the carrier checks read of a candidate: its `class`, each input with its type when the
/// declaration reads as one, its ports, and each enum's member ids.
#[derive(Debug, Default)]
pub(super) struct Facts {
    class: Option<String>,
    inputs: BTreeMap<String, Option<Type>>,
    ports: BTreeSet<String>,
    enums: BTreeMap<String, BTreeSet<String>>,
}

impl Facts {
    /// Read from a candidate document without loading it, in canonical form or normalised from
    /// source form, so each enum member is `{id}`.
    pub(super) fn of_document(candidate: &Value) -> Self {
        #[cfg(test)]
        super::step4::tests::READ.with(|n| n.set(n.get() + 1));
        let class = match candidate.get_member("class") {
            Some(Value::String(c)) => Some(c.clone()),
            _ => None,
        };
        let inputs = match candidate.get_member("inputs") {
            Some(Value::Object(m)) => m
                .iter()
                .map(|(id, decl)| {
                    let ty = decl.get_member("type").and_then(Type::declared);
                    (id.clone(), ty)
                })
                .collect(),
            _ => BTreeMap::new(),
        };
        let ports = match candidate
            .get_member("interface")
            .and_then(|i| i.get_member("ports"))
        {
            Some(Value::Object(p)) => p.keys().cloned().collect(),
            _ => BTreeSet::new(),
        };
        let mut enums = BTreeMap::new();
        if let Some(Value::Object(declared)) = candidate.get_member("enums") {
            for (name, members) in declared {
                let Value::Array(members) = members else {
                    continue;
                };
                let ids = members.iter().filter_map(|m| match m.get_member("id") {
                    Some(Value::String(id)) => Some(id.clone()),
                    _ => None,
                });
                enums.insert(name.clone(), ids.collect());
            }
        }
        Self {
            class,
            inputs,
            ports,
            enums,
        }
    }

    /// Read from a loaded candidate.
    pub(super) fn of(def: &Definition) -> Self {
        Self {
            class: Some(def.class.clone()),
            inputs: def
                .inputs
                .iter()
                .map(|(id, input)| (id.clone(), Some(input.ty.clone())))
                .collect(),
            ports: def.ports.iter().map(|p| p.id.clone()).collect(),
            enums: def.enums.clone(),
        }
    }

    /// Why `v` is not a value of input type `t` in `form`: `valueType`, `enumMember` or `notNfc`.
    fn value(&self, v: &Value, t: &Type, form: Form) -> Option<Code> {
        read(v, t, form, &self.enums).err()
    }
}

/// Member `v` of a slot value's `values`, written in `form`, as evaluation reads it for an input
/// of type `t` whose enums are `enums`; or why it is no such value, `valueType`, `enumMember` or
/// `notNfc`. A slot input reads its presence marker, the pin, which `isSet` reads; a
/// material its node path.
pub(super) fn read(
    v: &Value,
    t: &Type,
    form: Form,
    enums: &BTreeMap<String, BTreeSet<String>>,
) -> Result<Val, Code> {
    #[cfg(test)]
    super::step4::tests::VALUES.with(|n| n.set(n.get() + 1));
    if *t == Type::Slot {
        return match form {
            // A slot `default` holds scalar literals only (`spec/hashes-records.md`).
            Form::Literal => Err(VALUE_TYPE),
            Form::Stored => SlotValue::parse(v, form)
                .map(|s| Val::String(s.pin.0))
                .ok_or(VALUE_TYPE),
        };
    }
    match (form, t, v) {
        (Form::Stored, Type::Enum(e), Value::String(m)) => match enums.get(e) {
            Some(ids) if ids.contains(m) => Ok(Val::Enum(m.clone())),
            _ => Err(ENUM_MEMBER),
        },
        (Form::Stored, Type::Material, Value::Object(m)) => match m.get("ref") {
            Some(Value::String(r)) if m.len() == 1 => Ok(Val::String(r.clone())),
            _ => Err(VALUE_TYPE),
        },
        (Form::Stored, Type::String, Value::String(s)) if !is_nfc(s) => Err(NOT_NFC),
        (Form::Stored, t, v) => super::eval::stored(v, t).ok_or(VALUE_TYPE),
        (Form::Literal, t, v) => {
            let mut scope = Scope::new();
            // Only the member it names, so that a read does not go over the whole enum.
            if let (Type::Enum(e), Some(Value::String(m))) = (t, v.get_member("member")) {
                if enums.get(e).is_some_and(|ids| ids.contains(m)) {
                    // Declared by the candidate's load, so it fits the grammar.
                    let _ = scope.declare_enum(e, [m.as_str()]);
                }
            }
            match input_literal(v, t, &scope) {
                Ok(lit) => Ok(Val::from_lit(&lit)),
                // A literal of the input's own enum naming no member of it; a literal of
                // another enum is of another type.
                Err(e) if e.code == ErrorCode::UnknownMember && names_enum(v, t) => {
                    Err(ENUM_MEMBER)
                }
                Err(_) => Err(VALUE_TYPE),
            }
        }
    }
}

/// A carrier check code's place in the table, which settles the one diagnostic of a key or
/// member that several slots check, as when a `use` by `ref` passes the value on.
pub(super) fn rank(code: &str) -> usize {
    const TABLE: [&str; 7] = [
        "slotClass",
        "slotRequires",
        "slotBound",
        "undeclaredKey",
        "valueType",
        "enumMember",
        "notNfc",
    ];
    TABLE.iter().position(|c| *c == code).unwrap_or(TABLE.len())
}

/// The carrier checks of slot value `value` against what its candidate declares
/// (`spec/value-resolution.md`, Slots and nested values): at most one of `slotClass` and
/// `slotRequires`, in that order, with no pointer; then for each member of `values`, in input id
/// order, at most one of `slotBound`, `undeclaredKey`, `valueType`, `enumMember` and `notNfc`, in that
/// order, with the pointer `/values/<input id>`. Each comes with its message. `bound` holds the
/// inputs a `use` naming this slot binds, and `lacks` what [`lacks_member`] says of the candidate.
pub(super) fn check(
    spec: &SlotSpec,
    value: &SlotValue,
    candidate: &Facts,
    bound: Option<&Bound>,
    lacks: Option<&str>,
) -> Vec<Finding> {
    let members = members(value, candidate);
    checked(spec, value, candidate, bound, lacks, &members)
}

/// What [`lacks_member`] compared, so that each pair of enums is compared once for a candidate, however many
/// inputs, uses and slots share it: by the number of the parent definition, its enum's name, the
/// candidate and the name of the candidate's enum, the first member id that one lacks.
pub(super) type Compared = BTreeMap<(usize, String, Pin, String), Option<String>>;

/// Why `candidate`, which `pin` names, does not take every enum member that a `use` naming the slot can
/// pass it, or None when it does: each id of an enum of the parent, `number` with its enums, that a
/// binding has as its type is an id of the enum the slot requires of the input it binds
/// (Annex C item 150).
pub(super) fn lacks_member(
    spec: &SlotSpec,
    bound: Option<&Bound>,
    (number, parent): (usize, &BTreeMap<String, BTreeSet<String>>),
    (pin, candidate): (&Pin, &Facts),
    compared: &mut Compared,
) -> Option<String> {
    let mut pairs = BTreeMap::new();
    for (id, enums) in bound.into_iter().flatten() {
        if let Some(Type::Enum(required)) = spec.inputs.get(id) {
            for own in enums {
                pairs.entry((own, required)).or_insert(id);
            }
        }
    }
    pairs.into_iter().find_map(|((own, required), id)| {
        let pair = (number, own.clone(), pin.clone(), required.clone());
        let lacks = compared.entry(pair).or_insert_with(|| {
            // An enum here that failed to load has reported its error.
            let ids = parent.get(own)?;
            let first = match candidate.enums.get(required) {
                Some(nested) => ids.difference(nested).next(),
                None => ids.iter().next(),
            };
            first.cloned()
        });
        let member = lacks.as_ref()?;
        Some(format!(
            "a use of this slot binds {id:?} to {own}, every member of which must be a member of \
             the candidate's enum {required}, which lacks {member:?}"
        ))
    })
}

/// What a carrier check finds: its code, its message and the pointer within the slot value.
pub(super) type Finding = (&'static str, Cow<'static, str>, Option<String>);

/// The members of `value` that `candidate` does not take, whichever slot holds it.
pub(super) fn members(value: &SlotValue, candidate: &Facts) -> BTreeMap<String, Code> {
    let refused = |id: &String, v: &Value| match candidate.inputs.get(id) {
        None => Some(("undeclaredKey", "the candidate declares no such input")),
        // An input whose type does not read takes no value.
        Some(None) => Some(VALUE_TYPE),
        Some(Some(t)) => candidate.value(v, t, value.form),
    };
    let found = value.values.iter();
    let found = found.filter_map(|(id, v)| Some((id.clone(), refused(id, v)?)));
    found.collect()
}

/// The `values` of `value` in stored form, as `candidate` declares its inputs, or what [`members`]
/// finds when it does not take them all.
pub(super) fn stored_values(
    value: &SlotValue,
    candidate: &Facts,
) -> Result<BTreeMap<String, Value>, BTreeMap<String, Code>> {
    let refused = members(value, candidate);
    if !refused.is_empty() {
        return Err(refused);
    }
    let stored = value.values.iter().filter_map(|(id, v)| {
        let ty = candidate.inputs.get(id)?.as_ref()?;
        let v = read(v, ty, value.form, &candidate.enums).ok()?;
        Some((id.clone(), super::eval::json(&v)))
    });
    Ok(stored.collect())
}

/// [`check`] with what [`members`] found, so that a slot value is read once.
pub(super) fn checked(
    spec: &SlotSpec,
    value: &SlotValue,
    candidate: &Facts,
    bound: Option<&Bound>,
    lacks: Option<&str>,
    members: &BTreeMap<String, Code>,
) -> Vec<Finding> {
    let mut out = Vec::new();
    if candidate.class.as_deref() != Some(&*spec.class) {
        let message = Cow::Borrowed("the candidate's class is not the slot's");
        out.push(("slotClass", message, None));
    } else {
        let has_input = |(id, t): (&String, &Type)| {
            candidate.inputs.get(id).and_then(Option::as_ref) == Some(t)
        };
        if !spec.inputs.iter().all(has_input) || !spec.ports.is_subset(&candidate.ports) {
            let message = Cow::Borrowed("the candidate lacks an input or port the slot requires");
            out.push(("slotRequires", message, None));
        } else if let Some(message) = lacks {
            out.push(("slotRequires", Cow::Owned(message.to_string()), None));
        }
    }
    // In id order, and an input that a use binds reports that alone.
    let bound = bound.into_iter().flat_map(|bound| bound.keys());
    let bound = bound.filter(|id| value.values.contains_key(*id));
    let mut found: BTreeMap<&String, Code> = members.iter().map(|(id, code)| (id, *code)).collect();
    found.extend(bound.map(|id| (id, ("slotBound", "a use of this slot binds this input"))));
    out.extend(found.into_iter().map(|(id, (code, message))| {
        let pointer = format!("/values/{}", super::token(id));
        (code, Cow::Borrowed(message), Some(pointer))
    }));
    out
}

/// Whether `v` is an enum literal of `t`'s enum.
fn names_enum(v: &Value, t: &Type) -> bool {
    matches!((v.get_member("enum"), t), (Some(Value::String(e)), Type::Enum(name)) if e == name)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A slot `default` holds scalar literals only (`spec/hashes-records.md`), so a slot value
    /// is a typed literal of no input type, a slot input's included; stored, it is one.
    #[test]
    fn a_slot_value_is_a_stored_value_only() {
        let pin = "example.org/test/bracket@1.0.0";
        let digest = format!("sha256-{}", "0".repeat(64));
        let v = Value::Object(BTreeMap::from([
            ("definition".to_string(), Value::String(pin.into())),
            ("digest".to_string(), Value::String(digest)),
        ]));
        let facts = Facts::default();
        assert_eq!(
            facts.value(&v, &Type::Slot, Form::Literal),
            Some(VALUE_TYPE)
        );
        assert_eq!(facts.value(&v, &Type::Slot, Form::Stored), None);
    }

    /// A literal of the input's enum reads as the member it names, one the enum lacks is
    /// `enumMember`, and one of another enum `valueType`, whether that one has the member or not.
    #[test]
    fn an_enum_literal_names_a_member_of_the_input_enum() {
        let ids = |ids: &[&str]| ids.iter().map(|id| id.to_string()).collect::<BTreeSet<_>>();
        let enums = BTreeMap::from([
            ("Hand".to_string(), ids(&["left", "right"])),
            ("Side".to_string(), ids(&["back", "left"])),
        ]);
        let read = |name: &str, member: &str| {
            let v = Value::Object(BTreeMap::from([
                ("enum".to_string(), Value::String(name.into())),
                ("member".to_string(), Value::String(member.into())),
            ]));
            super::read(&v, &Type::Enum("Hand".into()), Form::Literal, &enums)
        };
        assert_eq!(read("Hand", "right"), Ok(Val::Enum("right".into())));
        assert_eq!(read("Hand", "back"), Err(ENUM_MEMBER));
        assert_eq!(read("Side", "back"), Err(VALUE_TYPE));
        assert_eq!(read("Side", "left"), Err(VALUE_TYPE));
    }

    /// Slots, inputs and uses that pass one enum to one enum of a candidate share one comparison,
    /// and the answer names the input, both enums and the member (Annex C item 150).
    #[test]
    fn a_pair_of_enums_is_compared_once_for_a_candidate() {
        let ids = |ids: &[&str]| ids.iter().map(|id| id.to_string()).collect::<BTreeSet<_>>();
        let spec = |input: &str| SlotSpec {
            class: "IfcDoor".into(),
            inputs: BTreeMap::from([(input.to_string(), Type::Enum("Side".into()))]),
            ports: BTreeSet::new(),
        };
        let bound = |input: &str| Bound::from([(input.to_string(), ids(&["Way"]))]);
        let parent = BTreeMap::from([("Way".to_string(), ids(&["left", "up"]))]);
        let facts = Facts {
            enums: BTreeMap::from([("Side".to_string(), ids(&["left", "right"]))]),
            ..Facts::default()
        };
        let pin = |name: &str| (name.to_string(), String::new());
        let mut compared = Compared::new();
        for input in ["a", "b", "c"] {
            let lacks = lacks_member(
                &spec(input),
                Some(&bound(input)),
                (0, &parent),
                (&pin("door"), &facts),
                &mut compared,
            );
            let message = lacks.expect("up is lacking");
            for part in [format!("{input:?}").as_str(), "Way", "Side", "\"up\""] {
                assert!(message.contains(part), "{message}");
            }
        }
        assert_eq!(compared.len(), 1);
        // Another candidate, and another definition with an enum of the same name, are other pairs.
        for (number, name) in [(0, "gate"), (1, "door")] {
            let _ = lacks_member(
                &spec("a"),
                Some(&bound("a")),
                (number, &parent),
                (&pin(name), &facts),
                &mut compared,
            );
        }
        assert_eq!(compared.len(), 3);
    }
}
