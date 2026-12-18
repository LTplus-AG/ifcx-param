// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The settable-attribute allowlist (`spec/settable-attributes.md`): which `ifc.type` and
//! `ifc.occurrence` keys a definition's class allows, and the members of each IFC enumeration.
//! The list is a copy of `spec/settable-attributes.json`, which a test keeps equal.

use std::sync::OnceLock;

use super::{invalid, LoadError, Member};
use crate::expr::Val;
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
/// schema that covers the class (provisional, open item 7). Gives the bound of the attribute's IFC
/// type, which the caller tests on the typed expression and on its value. `label` and
/// `description` are member metadata and are not checked here.
pub(super) fn check(
    class: Option<&str>,
    node: &str,
    name: &str,
    expr: &Value,
    path: &str,
) -> Result<Bound, LoadError> {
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
    if attribute.get_member("value").and_then(text) != Some("enum") {
        return Ok(match ifc {
            "IfcPositiveLengthMeasure" => Bound::Positive,
            _ => Bound::None,
        });
    }
    let (Some("lit"), Some(Value::Array(args))) = (
        expr.get_member("op").and_then(text),
        expr.get_member("args"),
    ) else {
        return Ok(Bound::None);
    };
    let [Value::String(literal)] = args.as_slice() else {
        return Ok(Bound::None);
    };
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
    match member {
        true => Ok(Bound::None),
        false => Err(invalid(
            path,
            format!("{literal:?} is not a member of {ifc}"),
        )),
    }
}
