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

/// What an attribute's IFC type asks of a value beyond its kind (`spec/settable-attributes.md`,
/// decisions 3, 4 and 7).
#[derive(Debug, Clone, Copy)]
pub(super) enum Bound {
    /// Nothing.
    None,
    /// `IfcPositiveLengthMeasure`: above zero.
    Positive,
    /// `IfcNormalisedRatioMeasure`: from 0 to 1, both included.
    Ratio,
    /// An enumeration: a member in a schema that covers the class.
    Member {
        /// The enumeration's name.
        ifc: &'static str,
        /// The names of the covering schemas.
        schemas: &'static [Value],
    },
}

impl Bound {
    /// Whether `v` is within the bound.
    pub(super) fn holds(self, v: &Val) -> bool {
        match (self, v) {
            (Self::Positive, Val::Number(x)) => *x > 0.0,
            (Self::Ratio, Val::Number(x)) => (0.0..=1.0).contains(x),
            // An integer expression is promoted, so a literal `1` is within the bound.
            (Self::Ratio, Val::Integer(n)) => (0..=1).contains(n),
            (Self::Member { ifc, schemas }, Val::String(s)) => {
                schemas.iter().filter_map(text).any(|schema| {
                    matches!(get(list(), &["enumerations", ifc, schema]), Some(Value::Array(m))
                        if m.iter().any(|m| text(m) == Some(s.as_str())))
                })
            }
            _ => true,
        }
    }

    /// The evaluation error of a computed value outside the bound.
    pub(super) fn code(self) -> &'static str {
        match self {
            Self::Member { .. } => "ifcEnumeration",
            Self::None | Self::Positive | Self::Ratio => "ifcBound",
        }
    }

    /// The code and message of the load error of a literal outside the bound.
    pub(super) fn load_error(self) -> (&'static str, String) {
        match self {
            Self::Member { ifc, .. } => ("load", format!("not a member of {ifc}")),
            Self::Ratio => ("ifcBound", "not from 0 to 1".into()),
            Self::None | Self::Positive => ("ifcBound", "not above zero".into()),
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

/// Looks up the attribute `name` of `ifc.<node>` (`type` or `occurrence`) for the definition's
/// `class` (rules 4 and 6): a key the class does not allow in either schema is a load error. Gives
/// the type of the attribute's value kind, which the caller holds the expression to, and the bound
/// of its IFC type, which the caller tests on a literal and on the value. `label` and
/// `description` are member metadata and are not looked up here.
pub(super) fn attribute(
    class: Option<&str>,
    node: &str,
    name: &str,
    path: &str,
) -> Result<(Type, Bound), LoadError> {
    let list = list();
    let entry = class.and_then(|c| get(list, &["classes", c]));
    let Some((entry, attribute)) = entry.and_then(|e| Some((e, get(e, &[node, name])?))) else {
        let class = class.unwrap_or("a definition without a class");
        return Err(invalid(
            path,
            format!("{class} does not allow ifc.{node}.{name}"),
        ));
    };
    let member = |name| attribute.get_member(name).and_then(text);
    let ifc = member("ifc").expect("an attribute names its IFC type");
    let kind = member("value").expect("an attribute names its value kind");
    // An enumeration's values are strings; every other kind is the declared type of its name.
    if kind == "enum" {
        let Some(Value::Array(schemas)) = entry.get_member("schemas") else {
            panic!("a class lists its schemas");
        };
        return Ok((Type::String, Bound::Member { ifc, schemas }));
    }
    let ty = Type::declared(&Value::String(kind.into())).expect("the list's kinds are types");
    let bound = match ifc {
        "IfcPositiveLengthMeasure" => Bound::Positive,
        "IfcNormalisedRatioMeasure" => Bound::Ratio,
        _ => Bound::None,
    };
    Ok((ty, bound))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// [`attribute`] reads each row of the embedded list without a panic, and an enumeration rejects a
    /// string that is no member.
    #[test]
    fn every_listed_attribute_has_a_type_and_a_bound() {
        let Some(Value::Object(classes)) = list().get_member("classes") else {
            panic!("the list has classes");
        };
        for (class, entry) in classes {
            for node in ["type", "occurrence"] {
                let Some(Value::Object(rows)) = entry.get_member(node) else {
                    continue;
                };
                for name in rows.keys() {
                    let (_, bound) = attribute(Some(class), node, name, "").expect("listed");
                    if let Bound::Member { .. } = bound {
                        let other = Val::String("NOTDEFINED".into());
                        let none = Val::String("not a member".into());
                        assert!(!bound.holds(&none), "{class} {name}");
                        assert!(bound.holds(&other) || name != "PredefinedType", "{class}");
                    }
                }
            }
        }
    }
}
