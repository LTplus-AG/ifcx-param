// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The checks of a stored derived record, for a reader that has no definition or no evaluator: its
//! shape (`spec/hashes-records.md`, Record shape; Annex C item 190) and its ports (Port
//! digest; item 146).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use super::bake::{normal_length, orthogonal, triple};
use super::{token, utf16_order, Member};
use crate::hash::ports_digest;
use crate::jcs::Value;
use crate::schema::{listed, pattern};

/// What [`check_record`] and [`check_ports`] find: a validation error of the node that holds the record,
/// its `attribute` `ifcxparam::derived`.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct RecordIssue {
    /// The registry code, `recordShape`, `portShape` or `portDigest`.
    pub code: &'static str,
    /// The JSON Pointer within the record: of the member at fault or missing, or `/portsDigest`. Empty
    /// for a record that is no object.
    pub pointer: String,
}

/// The name of [`RecordIssue`] when only the ports were checked.
pub type PortIssue = RecordIssue;

impl fmt::Display for RecordIssue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let what = match self.code {
            "recordShape" if self.pointer.is_empty() => {
                return write!(f, "recordShape: the derived record is no object");
            }
            "recordShape" => {
                "a member that is missing, unknown, of a later release or outside its type"
            }
            "portShape" => "not a port as an evaluator writes it",
            _ => "not the digest of the record's ports",
        };
        write!(f, "{} at {}: {what}", self.code, self.pointer)
    }
}

impl std::error::Error for RecordIssue {}

/// The last minor release of 1 whose record members this crate knows.
const RELEASES: u64 = 3;

/// The members every record of an instance has, but for its ports.
const REQUIRED: [&str; 7] = [
    "bakeProfileDigest",
    "dependencies",
    "evaluator",
    "inputsHash",
    "language",
    "outputDigest",
    "sourceHash",
];

/// Checks `record`, an `ifcxparam::derived` value, from the record alone. Gives the first member, by
/// name, that is missing, unknown, of a later release than the record's `language` or outside its type
/// (`recordShape`), and without one what [`check_ports`] finds.
///
/// The record of a plain host (1.1) is checked for its ports only, and one of a release this crate does
/// not know only for the digest of them, since a port may have new members there. No issue keeps the
/// instance from being evaluated; an evaluation replaces the record.
pub fn check_record(record: &Value) -> Result<(), RecordIssue> {
    let shape = |pointer: String| RecordIssue {
        code: "recordShape",
        pointer,
    };
    let Value::Object(m) = record else {
        return Err(shape(String::new()));
    };
    let has = |k: &str| m.contains_key(k);
    let release = m.get("language").and_then(release).unwrap_or(0);
    let plain_host = !has("language") && !has("inputsHash") && has("cuts");
    if release > RELEASES {
        return check_digest(record);
    }
    if plain_host {
        return check_ports(record);
    }
    let mut names: BTreeSet<&str> = m.keys().map(String::as_str).chain(REQUIRED).collect();
    if release >= 1 && (has("cuts") || has("baseKnown")) {
        names.extend(["baseKnown", "cuts"]);
    }
    for ports in ["ports", "portsDigest"] {
        names.remove(ports);
    }
    let fault = in_name_order(names)
        .into_iter()
        .find(|name| !m.get(*name).is_some_and(|v| record_holds(name, v, release)));
    match fault {
        Some(name) => Err(shape(format!("/{}", token(name)))),
        None => check_ports(record),
    }
}

/// The minor release `language` names, from 1.0 on; `u64::MAX` for one of a later major release.
fn release(language: &Value) -> Option<u64> {
    let Value::String(language) = language else {
        return None;
    };
    let (major, minor) = language.strip_prefix("ifcx-param/")?.split_once('.')?;
    let number = |s: &str| {
        let digits = !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
        (digits && (s == "0" || !s.starts_with('0'))).then(|| s.parse().unwrap_or(u64::MAX))
    };
    match (number(major)?, number(minor)?) {
        (0, _) => None,
        (1, minor) => Some(minor),
        _ => Some(u64::MAX),
    }
}

/// Whether `v` is a value of the record member `name` in a record of the minor release `release`, as
/// `spec/schemas/record-1.schema.json` types it; false for a member the record does not have there.
fn record_holds(name: &str, v: &Value, release: u64) -> bool {
    match name {
        "bakeProfileDigest" | "inputsHash" | "sourceHash" => is_digest(v),
        "dependencies" => dependencies(v),
        "outputDigest" => {
            // From 1.1 on a name can be that of a child of an `element`, `flight/Body`.
            let one = |k: &String| k.split('/').all(|step| !step.is_empty());
            digests(v)
                && matches!(v, Value::Object(m) if m.keys().all(|k| one(k) && (release >= 1 || !k.contains('/'))))
        }
        "evaluator" => matches!(v, Value::String(s) if evaluator(s)),
        "language" => self::release(v).is_some(),
        "context" => context(v),
        "outputs" => release >= 1 && matches!(v, Value::Object(_)),
        "cuts" => release >= 1 && matches!(v, Value::Array(list) if cuts(list)),
        "baseKnown" => release >= 1 && matches!(v, Value::Bool(_)),
        _ => false,
    }
}

fn is_digest(v: &Value) -> bool {
    matches!(v, Value::String(s) if pattern::digest(s))
}

fn digests(v: &Value) -> bool {
    matches!(v, Value::Object(m) if m.values().all(is_digest))
}

/// Whether `v` is an object with the members `required` and no other.
fn members(v: &Value, required: &[&str]) -> bool {
    matches!(v, Value::Object(m)
        if m.len() == required.len() && required.iter().all(|k| m.contains_key(*k)))
}

fn dependencies(v: &Value) -> bool {
    let Value::Object(m) = v else { return false };
    let meshes = match m.get("meshes") {
        None => true,
        Some(Value::Array(meshes)) => {
            let mut seen = BTreeSet::new();
            let new = |v: &Value| matches!(v, Value::String(s) if seen.insert(s.clone()));
            !meshes.is_empty() && meshes.iter().all(is_digest) && meshes.iter().all(new)
        }
        Some(_) => false,
    };
    meshes
        && m.keys()
            .all(|k| ["definition", "uses", "packages", "meshes"].contains(&k.as_str()))
        && m.get("definition").is_some_and(is_digest)
        && ["uses", "packages"]
            .iter()
            .all(|k| m.get(*k).is_some_and(digests))
}

/// `<name>@<semver>`, the name without white space as ECMAScript's `\s` has it.
fn evaluator(s: &str) -> bool {
    let white = |c: char| (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}';
    s.rsplit_once('@').is_some_and(|(name, version)| {
        !name.is_empty() && !name.contains(white) && pattern::semver(version)
    })
}

fn context(v: &Value) -> bool {
    let side = |v: &Value| matches!(v, Value::String(s) if s == "normal" || s == "mirrored");
    matches!(v, Value::Object(m) if !m.is_empty() && m.iter().all(|(k, v)| match k.as_str() {
        "handedness" => side(v),
        "$mirrorX" if matches!(v, Value::Bool(true)) => m.contains_key("handedness"),
        _ => matches!(v, Value::Object(_)),
    }))
}

/// Whether `list` is the `cuts` of a stamp: each entry complete, and after the one before it by `child` and then `void`
/// (`spec/cuts.md`, The stamp), so no pair is there twice.
fn cuts(list: &[Value]) -> bool {
    let name = |v: &Value, k: &str| match v.get_member(k) {
        Some(Value::String(s)) => s.encode_utf16().collect(),
        _ => Vec::new(),
    };
    let key = |v: &Value| (name(v, "child"), name(v, "void"));
    list.iter().all(cut) && list.windows(2).all(|w| key(&w[0]) < key(&w[1]))
}

fn cut(v: &Value) -> bool {
    let string = |k: &str| matches!(v.get_member(k), Some(Value::String(_)));
    let row =
        |v: &Value| matches!(v, Value::Array(row) if row.len() == 4 && row.iter().all(finite));
    let rows =
        |v: &Value| matches!(v, Value::Array(rows) if rows.len() == 4 && rows.iter().all(row));
    members(v, &["child", "void", "digest", "transform"])
        && string("child")
        && string("void")
        && v.get_member("digest").is_some_and(is_digest)
        && v.get_member("transform").is_some_and(rows)
}

/// `names` by UTF-16 code units.
fn in_name_order(names: BTreeSet<&str>) -> Vec<&str> {
    let mut names: Vec<&str> = names.into_iter().collect();
    names.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
    names
}

/// Checks the `ports` and `portsDigest` of `record`, an `ifcxparam::derived` value, from the record
/// alone. Gives the first fault: the ports in id order, the members of each in name order with a
/// missing one in its place, and the digest after every port. A record without either member passes.
/// The other members of the record are not looked at: [`check_record`] checks them first.
///
/// The digest finds an accidental edit. It does not show who wrote the record, nor that its ports are
/// those of its definition, which only an evaluation does.
pub fn check_ports(record: &Value) -> Result<(), RecordIssue> {
    let shape = |pointer: String| RecordIssue {
        code: "portShape",
        pointer,
    };
    let Some(ports) = record.get_member("ports") else {
        return check_digest(record);
    };
    let Value::Object(by_id) = ports else {
        return Err(shape("/ports".into()));
    };
    for (id, port) in utf16_order(by_id) {
        let at = || format!("/ports/{}", token(id));
        let Value::Object(port) = port else {
            return Err(shape(at()));
        };
        if let Some(member) = first_fault(port) {
            return Err(shape(format!("{}/{}", at(), token(member))));
        }
    }
    check_digest(record)
}

/// Checks that `record` has `portsDigest` exactly when it has `ports`, and that it is their digest.
fn check_digest(record: &Value) -> Result<(), RecordIssue> {
    let same = match (record.get_member("ports"), record.get_member("portsDigest")) {
        (None, None) => true,
        (Some(ports), Some(Value::String(stated))) => {
            ports_digest(ports).is_ok_and(|d| d == *stated)
        }
        _ => false,
    };
    match same {
        true => Ok(()),
        false => Err(RecordIssue {
            code: "portDigest",
            pointer: "/portsDigest".into(),
        }),
    }
}

/// The first member of a stored port, by name, that is missing or that no evaluator writes.
fn first_fault(port: &BTreeMap<String, Value>) -> Option<&str> {
    let cable = port.get("domain") == Some(&Value::String("CABLE".into()));
    let mut names: BTreeSet<&str> = port.keys().map(String::as_str).collect();
    names.extend(["domain", "flow", "frame"]);
    if !cable || port.contains_key("height") {
        names.insert("size");
    }
    in_name_order(names)
        .into_iter()
        .find(|name| !port.get(*name).is_some_and(|v| holds(name, v, cable)))
}

/// Whether `v` is a value of the port member `name`; false for a member no port has.
fn holds(name: &str, v: &Value, cable: bool) -> bool {
    let string = |v: &Value| matches!(v, Value::String(_));
    match name {
        "domain" => listed("portDomain", v),
        "flow" => listed("portFlow", v),
        "system" => listed("portSystem", v),
        "frame" => frame(v),
        "code" | "nominalSize" => string(v),
        "connectionTypes" => matches!(v, Value::Array(types) if types.iter().all(string)),
        "size" | "height" => matches!(v, Value::Number(n) if n.is_finite() && *n > 0.0),
        "voltage" | "crossSection" => cable && finite(v),
        "phases" => cable && matches!(v, Value::Number(n) if [1.0, 2.0, 3.0].contains(n)),
        "voltageType" => cable && listed("portVoltageType", v),
        _ => false,
    }
}

fn finite(v: &Value) -> bool {
    matches!(v, Value::Number(n) if n.is_finite())
}

/// A port's frame has all three members, each three finite numbers, and directions that pass the
/// evaluator's own `frameAxis` test.
fn frame(v: &Value) -> bool {
    let Value::Object(m) = v else { return false };
    let vector = |k: &str| triple(m.get(k)).filter(|v| v.iter().all(|n| n.is_finite()));
    let (Some(axis), Some(_), Some(reference)) =
        (vector("axis"), vector("origin"), vector("refDirection"))
    else {
        return false;
    };
    m.len() == 3
        && normal_length(&axis)
        && normal_length(&reference)
        && orthogonal(&axis, &reference)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jcs::parse;

    fn record(ports: &str) -> Value {
        let ports = parse(ports).expect("parses");
        let digest = ports_digest(&ports).unwrap_or_default();
        Value::Object(BTreeMap::from([
            ("ports".to_string(), ports),
            ("portsDigest".to_string(), Value::String(digest)),
        ]))
    }

    /// The vectors hold each shape rule; no JSON text holds a number that is not finite.
    #[test]
    fn a_number_that_is_not_finite_is_no_port_value() {
        let text = r#"{"p": {"domain": "CABLE", "flow": "SINK", "size": 0.01, "voltage": 230,
            "frame": {"axis": [0, 0, 1], "origin": [0, 0, 0], "refDirection": [1, 0, 0]}}}"#;
        assert_eq!(check_ports(&record(text)), Ok(()));
        for member in ["size", "voltage"] {
            for n in [f64::NAN, f64::INFINITY] {
                let mut record = record(text);
                let Value::Object(top) = &mut record else {
                    panic!("an object")
                };
                let Some(Value::Object(ports)) = top.get_mut("ports") else {
                    panic!("the ports")
                };
                let Some(Value::Object(port)) = ports.get_mut("p") else {
                    panic!("the port")
                };
                port.insert(member.into(), Value::Number(n));
                let issue = check_ports(&record).expect_err("not finite");
                assert_eq!(
                    (issue.code, issue.pointer),
                    ("portShape", format!("/ports/p/{member}"))
                );
            }
        }
    }

    /// A record without ports has no digest, and a value that is no object has neither.
    #[test]
    fn a_record_without_ports_passes() {
        for text in ["{}", r#"{"sourceHash": "x"}"#, "[]", "null"] {
            assert_eq!(check_ports(&parse(text).expect("parses")), Ok(()), "{text}");
        }
    }
}
