// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `limitName` (`spec/limits.md`): every name of a document, checked before any other rule reads
//! one, so that the paths, sites and messages built from names are bounded.

use std::collections::btree_map;
use std::iter::Enumerate;
use std::slice;

use super::report::{declaration, Found, LoadErrors};
use super::{coded, token, Member as _, OPS};
use crate::expr::{chars_past, is_nfc, nfc, NOT_NFC};
use crate::jcs::Value;

/// `limitName`: the characters (code points) of a name.
const MAX_NAME: usize = 256;

/// An op can introduce representation entries of its own.
#[derive(Clone, Copy)]
enum Ids {
    Op,
    Other(&'static [&'static str]),
}

impl Ids {
    fn members(self) -> &'static [&'static str] {
        match self {
            Self::Op => &["id", "part", "index"],
            Self::Other(names) => names,
        }
    }
}

/// A step of a field path.
#[derive(Clone, Copy)]
enum Step<'a> {
    Item(usize),
    Member(&'a str),
}

/// An array or object being walked.
enum Items<'a> {
    Array(Enumerate<slice::Iter<'a, Value>>),
    Object(btree_map::Iter<'a, String, Value>),
}

/// One open array or object: the step to it, what is left of it, and which of its string
/// members are ids.
struct Open<'a> {
    step: Step<'a>,
    items: Items<'a>,
    ids: Ids,
}

/// Fails with each name of `doc` past `limitName`: each member name of any object, which is not
/// entered, then each id a string holds ([`ids`]). `doc` is a definition in canonical form or a
/// normalised source, or a data package. Returns the first string or member name not in NFC of each
/// [`declaration`], but for the strings of a `source`: its expression text keeps the author's, and
/// lowering writes NFC.
pub(super) fn check(doc: &Value, source: bool) -> Result<Found, LoadErrors> {
    let mut found = Found::default();
    let mut names = Found::default();
    let mut last = String::new();
    let mut stack: Vec<Open<'_>> = Vec::new();
    stack.extend(open(doc, Step::Item(0), Ids::Other(&["id", "version"])));
    while let Some(top) = stack.last_mut() {
        let next = match &mut top.items {
            Items::Array(items) => items.next().map(|(i, v)| (Step::Item(i), v)),
            Items::Object(members) => members.next().map(|(k, v)| (Step::Member(k), v)),
        };
        let Some((step, v)) = next else {
            stack.pop();
            continue;
        };
        let long = match (step, v) {
            (Step::Member(k), Value::String(s)) if top.ids.members().contains(&k) => {
                past(k).or(past(s))
            }
            (Step::Member(k), _) => past(k),
            (Step::Item(_), _) => None,
        };
        let path = || {
            let steps = stack.iter().skip(1).map(|o| o.step).chain([step]);
            steps.fold(String::new(), |p, s| match s {
                Step::Item(i) => format!("{p}/{i}"),
                Step::Member(k) => p + "/" + &token(k),
            })
        };
        if let Some(n) = long {
            let message = format!("a name of {n} characters, past limitName ({MAX_NAME})");
            names.push(coded("limitName", &path(), message));
            continue;
        }
        let name = matches!(step, Step::Member(k) if !is_nfc(k));
        if name || matches!(v, Value::String(s) if !source && !is_nfc(s)) {
            let path = path();
            if declaration(&path) != last {
                last = declaration(&path).to_string();
                found.before(coded("notNfc", &path, NOT_NFC));
            }
        }
        let ids = ids(&stack, step, v);
        stack.extend(open(v, step, ids));
    }
    match names.is_empty() {
        true => Ok(found),
        false => Err(names.finish()),
    }
}

/// The characters of `name` after NFC, which can triple them, when they pass `limitName`. Member
/// names are still as written here, and one that is not in NFC is an error of its own.
fn past(name: &str) -> Option<usize> {
    if name.len() <= MAX_NAME / 3 {
        return None;
    }
    chars_past(&nfc(name), MAX_NAME)
}

fn open<'a>(v: &'a Value, step: Step<'a>, ids: Ids) -> Option<Open<'a>> {
    let items = match v {
        Value::Array(a) => Items::Array(a.iter().enumerate()),
        Value::Object(m) => Items::Object(m.iter()),
        _ => return None,
    };
    Some(Open { step, items, ids })
}

/// The members of `v`, at `step` of the value on top of `stack`, whose strings are ids: an enum
/// member's `id`, a representation entry's `targetView`, and an op's `id`, `part` and `index`.
/// The root's are its `id` and `version`.
fn ids(stack: &[Open<'_>], step: Step<'_>, v: &Value) -> Ids {
    let section = match stack.get(1).map_or(step, |o| o.step) {
        Step::Member(k) => k,
        Step::Item(_) => return Ids::Other(&[]),
    };
    match section {
        "enums" if stack.len() == 3 => Ids::Other(&["id"]),
        "representations" if entry(stack) => Ids::Other(&["targetView"]),
        "representations" | "interface" if !free(stack, step) => match v.get_member("op") {
            Some(Value::String(op)) if OPS.iter().any(|(o, _)| *o == op) => Ids::Op,
            _ => Ids::Other(&[]),
        },
        _ => Ids::Other(&[]),
    }
}

/// Whether an item of the value on top of `stack` is a representation entry, of the definition or of an
/// op, which its `representations` holds. A `switch` case may have that name, and its map has no ids.
fn entry(stack: &[Open<'_>]) -> bool {
    let holder = stack.len().checked_sub(2).map(|n| &stack[n]);
    let list = stack.last().map(|top| top.step);
    matches!(list, Some(Step::Member("representations")))
        && (stack.len() == 2 || holder.is_some_and(|op| matches!(op.ids, Ids::Op)))
}

/// Whether the member at `step` holds no op whatever its members are: the `values` of a use and
/// a text, whose keys the author chooses. In a map of ops that an author keys, the same names
/// are an op's.
fn free(stack: &[Open<'_>], step: Step<'_>) -> bool {
    let map = |o: &Open<'_>| {
        let ops = matches!(o.step, Step::Member("cases" | "envelopes" | "voids"));
        ops && o.ids.members().is_empty()
    };
    matches!(step, Step::Member("values" | "label" | "description"))
        && !stack.last().is_some_and(map)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jcs::parse;

    /// The code and path of each error.
    fn found(doc: &str) -> Vec<String> {
        match check(&parse(doc).unwrap(), false) {
            Ok(_) => Vec::new(),
            Err(e) => e.iter().map(|e| e.path().to_string()).collect(),
        }
    }

    #[test]
    fn element_views_are_names_even_below_another_element() {
        let doc = r#"{"representations":[{"ops":[{"op":"element","representations":[{"ops":[
            {"op":"element","representations":[{"targetView":"VIEW"}]}
        ]}]}]}]}"#;
        let path = "/representations/0/ops/0/representations/0/ops/0/representations/0/targetView";
        for source in [true, false] {
            let at = |n| parse(&doc.replace("VIEW", &"x".repeat(n))).unwrap();
            assert!(check(&at(256), source).is_ok());
            let Err(errors) = check(&at(257), source) else {
                panic!("long view accepted")
            };
            let got: Vec<_> = errors
                .iter()
                .map(|e| (e.registry_code(), e.path()))
                .collect();
            assert_eq!(got, [("limitName", path)]);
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
                r#"{"representations": [{"ops": [{"op": "element", "representations": [{"targetView": "N"}]}]}]}"#,
                "/representations/0/ops/0/representations/0/targetView",
            ),
            (
                r#"{"representations": [{"ops": [{"op": "switch", "cases": {"representations": [{"op": "block", "id": "N"}]}}]}]}"#,
                "/representations/0/ops/0/cases/representations/0/id",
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
            // A case and an envelope with the name of a member that holds no op.
            (
                r#"{"representations": [{"ops": [{"op": "switch", "cases": {"values": {"op": "block", "id": "N"}}}]}]}"#,
                "/representations/0/ops/0/cases/values/id",
            ),
            (
                r#"{"interface": {"envelopes": {"label": {"op": "block", "id": "N"}}}}"#,
                "/interface/envelopes/label/id",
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

    /// 400 code points as written, 200 after NFC; and 129, 258 after it.
    #[test]
    fn a_name_is_counted_after_nfc() {
        assert!(found(&format!(r#"{{"{}": 1}}"#, "e\u{301}".repeat(200))).is_empty());
        assert!(found(&format!(r#"{{"{}": 1}}"#, "\u{958}".repeat(128))).is_empty());
        let long = "\u{958}".repeat(129);
        assert_eq!(found(&format!(r#"{{"{long}": 1}}"#)), [format!("/{long}")]);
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
