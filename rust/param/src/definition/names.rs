// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `limitName` (`spec/limits.md`): every name of a document, checked before any other rule reads
//! one, so that the paths, sites and messages built from names are bounded.

use std::collections::btree_map;
use std::iter::Enumerate;
use std::slice;

use super::report::{Found, LoadErrors};
use super::{coded, token, OPS};
use crate::jcs::Value;

/// `limitName`: the characters (code points) of a name.
const MAX_NAME: usize = 256;

/// An array or object being walked.
enum Items<'a> {
    Array(Enumerate<slice::Iter<'a, Value>>),
    Object(btree_map::Iter<'a, String, Value>),
}

/// One open array or object: its own token in the path, what is left of it, and which of its
/// string members are ids.
struct Open<'a> {
    token: String,
    items: Items<'a>,
    ids: &'static [&'static str],
}

/// Fails with each name of `doc` past `limitName`: each member name of any object, which is not
/// entered, then each id a string holds ([`ids`]). `doc` is a definition in canonical form or a
/// normalised source, or a data package.
pub(super) fn check(doc: &Value) -> Result<(), LoadErrors> {
    let mut found = Found::default();
    let mut stack: Vec<Open<'_>> = Vec::new();
    stack.extend(open(doc, String::new(), &["id", "version"]));
    while let Some(top) = stack.last_mut() {
        let (name, v, named) = match &mut top.items {
            Items::Array(items) => match items.next() {
                Some((i, v)) => (i.to_string(), v, false),
                None => {
                    stack.pop();
                    continue;
                }
            },
            Items::Object(members) => match members.next() {
                Some((k, v)) => (k.clone(), v, true),
                None => {
                    stack.pop();
                    continue;
                }
            },
        };
        let held = match v {
            Value::String(s) if top.ids.contains(&name.as_str()) => length(s),
            _ => None,
        };
        let long = if named { length(&name) } else { None }.or(held);
        if let Some(n) = long {
            let parents = stack.iter().skip(1).map(|o| &*o.token);
            let path = parents
                .chain([&*token(&name)])
                .fold(String::new(), |p, t| p + "/" + t);
            let message = format!("a name of {n} characters, past limitName ({MAX_NAME})");
            found.push(coded("limitName", &path, message));
            continue;
        }
        let ids = ids(&stack, &name, v);
        stack.extend(open(v, token(&name), ids));
    }
    match found.is_empty() {
        true => Ok(()),
        false => Err(found.finish()),
    }
}

/// The characters of `s` when they pass `limitName`.
fn length(s: &str) -> Option<usize> {
    // No character takes less than a byte.
    let n = if s.len() > MAX_NAME {
        s.chars().count()
    } else {
        0
    };
    (n > MAX_NAME).then_some(n)
}

fn open<'a>(v: &'a Value, token: String, ids: &'static [&'static str]) -> Option<Open<'a>> {
    let items = match v {
        Value::Array(a) => Items::Array(a.iter().enumerate()),
        Value::Object(m) => Items::Object(m.iter()),
        _ => return None,
    };
    Some(Open { token, items, ids })
}

/// The members of `v`, the member or item `name` of the value on top of `stack`, whose strings
/// are ids: an enum member's `id`, a representation entry's `targetView`, and an op's `id`,
/// `part` and `index`. The root's are its `id` and `version`.
fn ids(stack: &[Open<'_>], name: &str, v: &Value) -> &'static [&'static str] {
    let at = |i: usize| stack.get(i).map_or(name, |o| &*o.token);
    match at(1) {
        "enums" if stack.len() == 3 => &["id"],
        "representations" if stack.len() == 2 => &["targetView"],
        // The members of `values` and of a text are keyed by the author.
        "representations" | "interface" if !["values", "label", "description"].contains(&name) => {
            match v {
                Value::Object(m) => match m.get("op") {
                    Some(Value::String(op)) if OPS.iter().any(|(o, _)| o == op) => {
                        &["id", "part", "index"]
                    }
                    _ => &[],
                },
                _ => &[],
            }
        }
        _ => &[],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jcs::parse;

    /// The code and path of each error.
    fn found(doc: &str) -> Vec<String> {
        match check(&parse(doc).unwrap()) {
            Ok(()) => Vec::new(),
            Err(e) => e.iter().map(|e| e.path().to_string()).collect(),
        }
    }

    /// Every place a name stands, at 256 characters and at 257, one of them outside the BMP.
    #[test]
    fn a_name_is_at_most_256_characters_wherever_it_stands() {
        let places = [
            (r#"{"inputs": {"N": 1}}"#, "/inputs/N"),
            (r#"{"N": 1}"#, "/N"),
            (r#"{"id": "N"}"#, "/id"),
            (r#"{"version": "N"}"#, "/version"),
            (r#"{"enums": {"E": [{"id": "N"}]}}"#, "/enums/E/0/id"),
            (r#"{"flex": [{"values": {"N": 1}}]}"#, "/flex/0/values/N"),
            (r#"{"rows": {"a": {"N": 1}}}"#, "/rows/a/N"),
            (
                r#"{"representations": [{"targetView": "N"}]}"#,
                "/representations/0/targetView",
            ),
            (
                r#"{"representations": [{"ops": [{"op": "use", "id": "N"}]}]}"#,
                "/representations/0/ops/0/id",
            ),
            (
                r#"{"representations": [{"ops": [{"op": "block", "part": "N"}]}]}"#,
                "/representations/0/ops/0/part",
            ),
            (
                r#"{"representations": [{"ops": [{"op": "switch", "cases": {"a/b": {"op": "repeat", "index": "N"}}}]}]}"#,
                "/representations/0/ops/0/cases/a~1b/index",
            ),
            (
                r#"{"interface": {"envelopes": {"e": {"op": "block", "id": "N"}}}}"#,
                "/interface/envelopes/e/id",
            ),
        ];
        for (doc, path) in places {
            let name = |n: usize| format!("\u{1f600}{}", "n".repeat(n - 1));
            assert!(found(&doc.replace('N', &name(256))).is_empty(), "{path}");
            let long = name(257);
            assert_eq!(found(&doc.replace('N', &long)), [path.replace('N', &long)]);
        }
    }

    #[test]
    fn a_string_that_is_no_name_takes_any_length() {
        let docs = [
            r#"{"label": {"en": "N"}, "class": "N"}"#,
            r#"{"inputs": {"id": {"default": "N"}}}"#,
            r#"{"enums": {"E": [{"id": "a", "code": "N"}]}}"#,
            r#"{"representations": [{"label": {"id": "N"}, "ops": [{"op": "use", "values": {"op": "use", "id": "N"}}]}]}"#,
            r#"{"interface": {"ports": {"id": {"domain": "N"}}}}"#,
        ];
        for doc in docs {
            assert!(
                found(&doc.replace('N', &"n".repeat(300))).is_empty(),
                "{doc}"
            );
        }
    }

    #[test]
    fn nothing_below_a_long_name_is_read() {
        let long = "n".repeat(300);
        let doc = format!(r#"{{"{long}": {{"{long}": 1}}, "a": {{"{long}": 1}}}}"#);
        assert_eq!(found(&doc), [format!("/a/{long}"), format!("/{long}")]);
    }
}
