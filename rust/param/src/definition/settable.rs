// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The settable-attribute allowlist (`spec/settable-attributes.md`): which `ifc.type` and
//! `ifc.occurrence` keys a definition's class allows, and the members of each IFC enumeration.
//! The list is a copy of `spec/settable-attributes.json`, which a test keeps equal.

use std::sync::OnceLock;

use super::{invalid, LoadError, Member};
use crate::jcs::{parse, Value};

const LIST: &str = include_str!("settable-attributes.json");

fn list() -> &'static Value {
    static LIST_VALUE: OnceLock<Value> = OnceLock::new();
    LIST_VALUE.get_or_init(|| parse(LIST).expect("the embedded allowlist parses"))
}

fn get<'a>(v: &'a Value, path: &[&str]) -> Option<&'a Value> {
    path.iter().try_fold(v, |v, k| match v {
        Value::Object(m) => m.get(*k),
        _ => None,
    })
}

fn text(v: Option<&Value>) -> Option<&str> {
    match v {
        Some(Value::String(s)) => Some(s),
        _ => None,
    }
}

/// Checks the attribute `name` of `ifc.<node>` (`type` or `occurrence`), whose expression is
/// `expr`, against the definition's `class` (rules 4 and 6): a key the class does not allow in
/// either schema is a load error, as is a literal enumeration value that is not a member in a
/// schema that covers the class (provisional, open item 7). `label` and `description` are member
/// metadata and are not checked here.
pub(super) fn check(
    class: Option<&str>,
    node: &str,
    name: &str,
    expr: &Value,
    path: &str,
) -> Result<(), LoadError> {
    let list = list();
    let entry = class.and_then(|c| get(list, &["classes", c]));
    let Some(attribute) = entry.and_then(|e| get(e, &[node, name])) else {
        let class = class.unwrap_or("a definition without a class");
        return Err(invalid(
            path,
            format!("{class} does not allow ifc.{node}.{name}"),
        ));
    };
    if text(attribute.get_member("value")) != Some("enum") {
        return Ok(());
    }
    let literal = match (expr.get_member("op"), expr.get_member("args")) {
        (Some(Value::String(op)), Some(Value::Array(args))) if op == "lit" => match args.as_slice()
        {
            [Value::String(s)] => s.as_str(),
            _ => return Ok(()),
        },
        _ => return Ok(()),
    };
    let enumeration = text(attribute.get_member("ifc")).unwrap_or_default();
    let covering = match entry.and_then(|e| e.get_member("schemas")) {
        Some(Value::Array(s)) => s.as_slice(),
        _ => &[],
    };
    let member = covering.iter().filter_map(|s| text(Some(s))).any(|schema| {
        matches!(
            get(list, &["enumerations", enumeration, schema]),
            Some(Value::Array(members)) if members.iter().any(|m| text(Some(m)) == Some(literal))
        )
    });
    match member {
        true => Ok(()),
        false => Err(invalid(
            path,
            format!("{literal:?} is not a member of {enumeration}"),
        )),
    }
}
