// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The published schema descriptors of the `ifcxparam::` keys, and how a file's own copy of one
//! compares with them (`spec/wire-schemas.md`, Schema versions). The files are copies of
//! `spec/schemas`, which a test keeps equal. A new version is a new file and one more entry in
//! [`CORE`] or [`GENERATED`].
//!
//! The descriptors compared come from a file. `==` stops where two values part, so it never goes
//! deeper than a published descriptor does.

use std::sync::OnceLock;

use crate::definition::Member as _;
use crate::jcs::{parse, Value};

/// Each version of the core schema, in order.
const CORE: &[&str] = &[include_str!("core-1.ifcx")];
/// Each version of the generated-schema projection, in order.
const GENERATED: &[&str] = &[include_str!("generated-1.json")];

/// How a descriptor compares with the published versions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Match {
    /// It equals one of them.
    Equal,
    /// It is the one of a version that lets the type gain a `quantityKind`, plus a `quantityKind`.
    AddedKind,
    /// Neither.
    Differs,
}

/// The published versions, parsed.
pub(crate) struct Published {
    core: Vec<Value>,
    generated: Vec<Value>,
}

/// The versions this crate knows, parsed once.
pub(crate) fn published() -> &'static Published {
    static PUBLISHED: OnceLock<Published> = OnceLock::new();
    PUBLISHED.get_or_init(|| {
        let all = |texts: &[&str]| -> Vec<Value> {
            let parsed = texts.iter().map(|t| parse(t).expect("a published schema"));
            parsed.collect()
        };
        Published {
            core: all(CORE),
            generated: all(GENERATED),
        }
    })
}

impl Published {
    /// Compares the descriptor of a fixed key; `None` when no version of the core schema has the
    /// key.
    pub(crate) fn core(&self, key: &str, descriptor: &Value) -> Option<Match> {
        let mut found = None;
        for version in &self.core {
            let schemas = version.get_member("schemas");
            match schemas.and_then(|s| s.get_member(key)) {
                Some(published) if published == descriptor => return Some(Match::Equal),
                Some(_) => found = Some(Match::Differs),
                None => {}
            }
        }
        found
    }

    /// Compares the descriptor of an input whose type takes `row` of the projection
    /// (`Type::projected`).
    pub(crate) fn generated(&self, row: &str, descriptor: &Value) -> Match {
        let mut found = Match::Differs;
        for version in &self.generated {
            let published = match row {
                "slot" => version.get_member("slot"),
                _ => version.get_member("value").and_then(|v| v.get_member(row)),
            };
            let Some(published) = published else { continue };
            if published == descriptor {
                return Match::Equal;
            }
            if gains_kind(version, row) && adds_kind(descriptor, published) {
                found = Match::AddedKind;
            }
        }
        found
    }
}

/// Whether `version` lists `row` among the types whose descriptor may gain a `quantityKind`.
fn gains_kind(version: &Value, row: &str) -> bool {
    match version.get_member("mayGainQuantityKind") {
        Some(Value::Array(rows)) => rows
            .iter()
            .any(|r| matches!(r, Value::String(r) if r == row)),
        _ => false,
    }
}

/// Whether `descriptor` is `published`, which has no `quantityKind`, with one added: a string.
fn adds_kind(descriptor: &Value, published: &Value) -> bool {
    let (Value::Object(outer), Some(Value::Object(with)), Some(Value::Object(without))) = (
        descriptor,
        descriptor.get_member("value"),
        published.get_member("value"),
    ) else {
        return false;
    };
    outer.len() == 1
        && with.len() == without.len() + 1
        && matches!(with.get("quantityKind"), Some(Value::String(_)))
        && without.iter().all(|(k, v)| with.get(k) == Some(v))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn json(text: &str) -> Value {
        parse(text).expect("test JSON")
    }

    fn plain(data_type: &str) -> Value {
        json(&format!(r#"{{"value": {{"dataType": "{data_type}"}}}}"#))
    }

    fn real(kind: &str) -> Value {
        json(&format!(
            r#"{{"value": {{"dataType": "Real", "quantityKind": "{kind}"}}}}"#
        ))
    }

    /// Version 1 of each schema, and an invented version 2 that gives `voltage` a kind and
    /// `ifcxparam::row` another descriptor, and adds a key and a type.
    fn two_versions() -> Published {
        let core = r#"{"schemas": {"ifcxparam::row": {"value": {"dataType": "Object"}},
            "ifcxparam::new": {"value": {"dataType": "String"}}}}"#;
        let generated = r#"{"value": {
            "voltage": {"value": {"dataType": "Real", "quantityKind": "Electric voltage"}},
            "current": {"value": {"dataType": "Real"}}}}"#;
        Published {
            core: vec![json(CORE[0]), json(core)],
            generated: vec![json(GENERATED[0]), json(generated)],
        }
    }

    #[test]
    fn a_generated_descriptor_of_any_version_is_equal() {
        let (one, two) = (published(), two_versions());
        let volt = real("Electric voltage");
        assert_eq!(two.generated("voltage", &plain("Real")), Match::Equal);
        assert_eq!(two.generated("voltage", &volt), Match::Equal);
        assert_eq!(two.generated("voltage", &real("Volt")), Match::AddedKind);
        // Only version 2 has the type, and it lets none gain a kind.
        assert_eq!(two.generated("current", &plain("Real")), Match::Equal);
        assert_eq!(two.generated("current", &real("Current")), Match::Differs);
        // A reader of version 1 alone takes the kind of version 2 with a warning.
        assert_eq!(one.generated("voltage", &volt), Match::AddedKind);
    }

    #[test]
    fn a_core_descriptor_of_any_version_is_equal() {
        let (one, two) = (published(), two_versions());
        let (row, new) = ("ifcxparam::row", "ifcxparam::new");
        assert_eq!(two.core(row, &plain("String")), Some(Match::Equal));
        assert_eq!(two.core(row, &plain("Object")), Some(Match::Equal));
        assert_eq!(two.core(row, &plain("Real")), Some(Match::Differs));
        assert_eq!(two.core(new, &plain("String")), Some(Match::Equal));
        // A reader of version 1 alone refuses a later core descriptor.
        assert_eq!(one.core(row, &plain("Object")), Some(Match::Differs));
        assert_eq!(one.core(new, &plain("String")), None);
    }
}
