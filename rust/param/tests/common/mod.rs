// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! JSON helpers shared by the vector tests.

#![allow(dead_code)]

use ifcx_param::jcs::{canonical_string, Value};

pub fn get<'a>(v: &'a Value, key: &str) -> Option<&'a Value> {
    match v {
        Value::Object(m) => m.get(key),
        _ => None,
    }
}

pub fn entries(v: Option<&Value>) -> Vec<(&String, &Value)> {
    match v {
        Some(Value::Object(m)) => m.iter().collect(),
        _ => Vec::new(),
    }
}

pub fn items(v: Option<&Value>) -> &[Value] {
    match v {
        Some(Value::Array(a)) => a,
        _ => &[],
    }
}

pub fn text(v: &Value) -> &str {
    match v {
        Value::String(s) => s,
        other => panic!("expected a string, got {other:?}"),
    }
}

pub fn canon(v: &Value) -> String {
    canonical_string(v).unwrap()
}

/// An enum's member ids: each a string or `{id, ...}`.
pub fn member_ids(members: &Value) -> Vec<String> {
    items(Some(members))
        .iter()
        .map(|m| text(get(m, "id").unwrap_or(m)).to_string())
        .collect()
}
