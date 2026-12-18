// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The settable-attribute allowlist (`spec/settable-attributes.md`): which `ifc.type` and
//! `ifc.occurrence` keys a definition's class allows, and the members of each IFC enumeration.
//! The list is a copy of `spec/settable-attributes.json`, which a test keeps equal.

use std::sync::OnceLock;

use super::{invalid, LoadError, Member};
use crate::expr::{Type, Val};
use crate::jcs::{parse, Value};

const LIST: &str = include_str!("settable-attributes.json");

/// The bound an attribute's IFC type puts on its values (`spec/settable-attributes.md`,
/// decision 3): outside it a value is `ifcBound`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Bound {
    /// The IFC type has no bound.
    None,
    /// `IfcPositiveLengthMeasure`: above zero.
    Positive,
}

impl Bound {
    /// Whether `v` is within the bound.
    pub(super) fn holds(self, v: &Val) -> bool {
        match (self, v) {
            (Self::Positive, Val::Number(x)) => *x > 0.0,
            _ => true,
        }
    }
}

fn list() -> &'static Value {
    static LIST_VALUE: OnceLock<Value> = OnceLock::new();
    LIST_VALUE.get_or_init(|| parse(LIST).expect("the embedded allowlist parses"))
}

fn get<'a>(v: &'a Value, path: &[&str]) -> Option<&'a Value> {
    path.iter().try_fold(v, |v, k| v.get_member(k))
}

fn text(v: &Value) -> Option<&str> {
    match v {
        Value::String(s) => Some(s),
        _ => None,
    }
}

/// Checks the attribute `name` of `ifc.<node>` (`type` or `occurrence`), whose expression is
/// `expr`, against the definition's `class` (rules 4 and 6): a key the class does not allow in
/// either schema is a load error, as is a literal enumeration value that is not a member in a
/// schema that covers the class (provisional, open item 7). Gives the type of the attribute's
/// value kind, which the caller holds the expression to, and the bound of its IFC type, which the
/// caller tests on a literal and on the value. `label` and `description` are member metadata and
/// are not checked here.
pub(super) fn check(
    class: Option<&str>,
    node: &str,
    name: &str,
    expr: &Value,
    path: &str,
) -> Result<(Type, Bound), LoadError> {
    let list = list();
    let entry = class.and_then(|c| get(list, &["classes", c]));
    let Some(attribute) = entry.and_then(|e| get(e, &[node, name])) else {
        let class = class.unwrap_or("a definition without a class");
        return Err(invalid(
            path,
            format!("{class} does not allow ifc.{node}.{name}"),
        ));
    };
    let ifc = attribute
        .get_member("ifc")
        .and_then(text)
        .unwrap_or_default();
    let kind = attribute
        .get_member("value")
        .and_then(text)
        .unwrap_or_default();
    // Every kind but an enumeration, whose values are strings, is the declared type of its name.
    let ty = match kind {
        "enum" => Type::String,
        _ => Type::declared(&Value::String(kind.into())).expect("the list's kinds are types"),
    };
    let literal = match (
        expr.get_member("op").and_then(text),
        expr.get_member("args"),
    ) {
        (Some("lit"), Some(Value::Array(args))) if kind == "enum" => match args.as_slice() {
            [Value::String(literal)] => Some(literal),
            _ => None,
        },
        _ => None,
    };
    if let Some(literal) = literal {
        let covering = match entry.and_then(|e| e.get_member("schemas")) {
            Some(Value::Array(s)) => s.as_slice(),
            _ => &[],
        };
        let member = covering.iter().filter_map(text).any(|schema| {
            matches!(
                get(list, &["enumerations", ifc, schema]),
                Some(Value::Array(members)) if members.iter().any(|m| text(m) == Some(literal))
            )
        });
        if !member {
            let message = format!("{literal:?} is not a member of {ifc}");
            return Err(invalid(path, message));
        }
    }
    let bound = match ifc {
        "IfcPositiveLengthMeasure" => Bound::Positive,
        _ => Bound::None,
    };
    Ok((ty, bound))
}
