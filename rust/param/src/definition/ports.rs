// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The check of the ports a derived record stores, for a reader that has no definition or no
//! evaluator (`spec/hashes-records.md`, Port digest; provisional, Annex C item 146).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use super::bake::{normal_length, orthogonal, triple};
use super::{token, utf16_order, Member};
use crate::hash::ports_digest;
use crate::jcs::Value;
use crate::schema::listed;

/// What [`check_ports`] finds: a validation error of the node that holds the record, its `attribute`
/// `ifcxparam::derived`.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct PortIssue {
    /// The registry code, `portShape` or `portDigest`.
    pub code: &'static str,
    /// The JSON Pointer within the record: of the member at fault or missing, or `/portsDigest`.
    pub pointer: String,
}

impl fmt::Display for PortIssue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let what = match self.code {
            "portShape" => "not a port as an evaluator writes it",
            _ => "not the digest of the record's ports",
        };
        write!(f, "{} at {}: {what}", self.code, self.pointer)
    }
}

impl std::error::Error for PortIssue {}

/// Checks the `ports` and `portsDigest` of `record`, an `ifcxparam::derived` value, from the record
/// alone. Gives the first fault: the ports in id order, the members of each in name order with a
/// missing one in its place, and the digest after every port. A record without either member passes.
/// The other members of the record are not looked at.
///
/// The digest finds an accidental edit. It does not show who wrote the record, nor that its ports are
/// those of its definition, which only an evaluation does.
pub fn check_ports(record: &Value) -> Result<(), PortIssue> {
    let shape = |pointer: String| PortIssue {
        code: "portShape",
        pointer,
    };
    let digest = PortIssue {
        code: "portDigest",
        pointer: "/portsDigest".into(),
    };
    let stated = record.get_member("portsDigest");
    let Some(ports) = record.get_member("ports") else {
        return stated.map_or(Ok(()), |_| Err(digest));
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
    match (stated, ports_digest(ports)) {
        (Some(Value::String(stated)), Ok(want)) if *stated == want => Ok(()),
        _ => Err(digest),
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
    let mut names: Vec<&str> = names.into_iter().collect();
    names.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
    names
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
