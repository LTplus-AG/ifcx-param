// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Value resolution and evaluation order vectors (`spec/evaluation.md`, Vectors). A flex case
//! runs through [`crate::definition::Definition`]'s flex evaluation under the bake profile
//! `Body`; a node case waits for carrier composition. A case whose definition, or one it uses,
//! loads as unsupported waits on the subset.

use super::*;
use crate::definition::{Failure, Trace};
use crate::document::{checks_json, Diagnostic, Document};

const DIAGNOSTIC: Shape = Shape::Object(
    &[
        ("kind", Shape::Str),
        ("code", Shape::Str),
        ("path", Shape::Str),
        ("at", Shape::Str),
        ("check", Shape::Str),
        ("node", Shape::Str),
        ("attribute", Shape::Str),
        ("pointer", Shape::Str),
    ],
    &["kind"],
);

const EXPECT: Shape = Shape::Object(
    &[
        ("status", Shape::Str),
        ("values", Shape::Map(&Shape::Any)),
        ("uses", Shape::Map(&Shape::Map(&Shape::Any))),
        ("checks", Shape::Map(&Shape::Str)),
        ("diagnostic", DIAGNOSTIC),
        ("diagnostics", Shape::List(&DIAGNOSTIC)),
    ],
    &["status"],
);

const CASE: Shape = Shape::Object(
    &[
        ("id", Shape::Str),
        ("section", Shape::Str),
        ("note", Shape::Str),
        ("definition", Shape::Str),
        (
            "flex",
            Shape::Object(&[("values", Shape::Map(&Shape::Any))], &["values"]),
        ),
        ("nodes", Shape::Map(&Shape::Any)),
        ("instance", Shape::Str),
        ("expect", EXPECT),
    ],
    &["id", "section", "expect"],
);

pub(super) fn run(file: &Value, case: &Value) -> Outcome {
    if let Err(e) = check_case(file, case, CASE, Shape::Any, &["definition", "nodes"]) {
        return Outcome::Fail(e);
    }
    // `expect` holds only its status's members (`spec/evaluation.md`, Vectors), checked before a
    // case waits, so a malformed vector never hides behind a wait.
    let expect = get(case, "expect").unwrap_or(&Value::Null);
    let status = string(get(expect, "status")).unwrap_or_default();
    let members: &[&str] = match status {
        "current" => &["status", "values", "uses", "checks"],
        "failed" => &["status", "diagnostic", "values", "checks"],
        "notEvaluable" => &["status", "diagnostics"],
        _ => return Outcome::Fail(format!("an expect status {status:?}")),
    };
    if let Some((k, _)) = entries(Some(expect))
        .into_iter()
        .find(|(k, _)| !members.contains(&k.as_str()))
    {
        return Outcome::Fail(format!("expect.{k} is not a member of a {status} case"));
    }
    if get(case, "nodes").is_some() {
        return Outcome::NotYet(NotYet::Resolution);
    }
    flex(file, case).unwrap_or_else(Outcome::Fail)
}

/// A flex case: its definition loaded from the bundle, evaluated with its values over the
/// defaults, and compared with `expect`.
fn flex(file: &Value, case: &Value) -> Result<Outcome, String> {
    let resolve = bundle_resolver(get(file, "definitions"));
    let pin = string(get(case, "definition")).unwrap_or_default();
    let text = resolve(pin, "").ok_or_else(|| format!("no definition {pin} in the bundle"))?;
    let doc = match Document::load_with(&text, &resolve) {
        Ok(doc) => doc,
        Err(ds) if ds.iter().any(|d| d.code == Some("unsupported")) => {
            return Ok(Outcome::NotYet(NotYet::Subset))
        }
        Err(ds) => {
            let ds: Vec<String> = ds.iter().map(|d| d.message.clone()).collect();
            return Err(format!("{pin} does not load: {}", ds.join("; ")));
        }
    };
    let given = owned(get(case, "flex").and_then(|f| get(f, "values")));
    let mut trace = Trace {
        values: Some(BTreeMap::new()),
        uses: Some(BTreeMap::new()),
        ..Trace::default()
    };
    let result = doc
        .definition()
        .flex_traced(&given, &["Body".to_string()], &resolve, &mut trace);
    let expect = get(case, "expect").unwrap_or(&Value::Null);
    let status = string(get(expect, "status")).unwrap_or_default();
    let values = Value::Object(trace.values.take().unwrap_or_default());
    match (result, status) {
        (Err(Failure::Unsupported { .. }), _) => return Ok(Outcome::NotYet(NotYet::Subset)),
        // A watchdog is not conformance-tested (`spec/limits.md`): a trip decides nothing.
        (Err(Failure::Pending { .. }), _) => return Ok(Outcome::NotYet(NotYet::Limit)),
        // A slot candidate the vectors do not hold waits, as a `use` of one does.
        (
            Err(Failure::Slot {
                code: "unresolved", ..
            }),
            _,
        ) => return Ok(Outcome::NotYet(NotYet::Definition)),
        (Ok(_), "current") => {
            same("values", &values, get(expect, "values"))?;
            let uses = Value::Object(
                trace
                    .uses
                    .take()
                    .unwrap_or_default()
                    .into_iter()
                    .map(|(site, v)| (site, Value::Object(v)))
                    .collect(),
            );
            let none = Value::Object(BTreeMap::new());
            same("uses", &uses, Some(get(expect, "uses").unwrap_or(&none)))?;
        }
        (Err(f), "failed") => {
            let got = diagnostic(&f).ok_or_else(|| format!("failed with {f}"))?;
            same("diagnostic", &got, get(expect, "diagnostic"))?;
            if let Some(want) = get(expect, "values") {
                same("values", &values, Some(want))?;
            }
        }
        (Ok(_), _) => return Err(format!("evaluates, expected {status}")),
        (Err(f), _) => return Err(format!("{f}, expected {status}")),
    }
    if let Some(want) = get(expect, "checks") {
        same("checks", &checks_json(&trace.checks), Some(want))?;
    }
    Ok(Outcome::Pass)
}

/// A failure as `spec/evaluation.md` writes its diagnostic, for a flex case: `None` for one
/// that writes no marker, which no flex case can expect.
fn diagnostic(f: &Failure) -> Option<Value> {
    f.marker()?;
    let d = Diagnostic::evaluation(f).into_iter().next()?;
    get(&d.to_json(), "diagnostic").cloned()
}

/// Compares `got` with `want`, each `{"real": "<decimal>"}` in it read as its double.
fn same(what: &str, got: &Value, want: Option<&Value>) -> Result<(), String> {
    let want = want.ok_or_else(|| format!("no expected {what}"))?;
    let want = real(want)?;
    match differ(got, &want, "") {
        None => Ok(()),
        Some(at) => Err(format!(
            "{what} {}, expected {}: {at}",
            canon(got),
            canon(&want)
        )),
    }
}

/// Where `a` and `b` first differ, each number compared bit for bit (`-0` is not `0`): the JSON
/// Pointer and both sides, a number as its `f64` debug form; `None` when equal.
fn differ(a: &Value, b: &Value, at: &str) -> Option<String> {
    let here = || Some(format!("at {at:?}, {} against {}", show(a), show(b)));
    match (a, b) {
        (Value::Number(x), Value::Number(y)) if x.to_bits() != y.to_bits() => here(),
        (Value::Number(_), Value::Number(_)) => None,
        (Value::Object(x), Value::Object(y)) if x.keys().eq(y.keys()) => x
            .iter()
            .zip(y.values())
            .find_map(|((k, v), w)| differ(v, w, &format!("{at}/{k}"))),
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => x
            .iter()
            .zip(y)
            .enumerate()
            .find_map(|(i, (v, w))| differ(v, w, &format!("{at}/{i}"))),
        _ if a == b => None,
        _ => here(),
    }
}

/// A value for a message: a number as its `f64` debug form, which keeps `-0.0`.
fn show(v: &Value) -> String {
    match v {
        Value::Number(x) => format!("{x:?}"),
        other => canon(other),
    }
}

/// `v` with every `{"real": "<decimal>"}` replaced by the double it rounds to.
fn real(v: &Value) -> Result<Value, String> {
    Ok(match v {
        Value::Object(m) if m.len() == 1 && m.contains_key("real") => match &m["real"] {
            Value::String(d) => Value::Number(
                d.parse::<f64>()
                    .map_err(|e| format!("{{\"real\": {d:?}}}: {e}"))?,
            ),
            other => return Err(format!("a real that is not a string: {}", canon(other))),
        },
        Value::Object(m) => Value::Object(
            m.iter()
                .map(|(k, x)| Ok((k.clone(), real(x)?)))
                .collect::<Result<_, String>>()?,
        ),
        Value::Array(a) => Value::Array(a.iter().map(real).collect::<Result<_, _>>()?),
        other => other.clone(),
    })
}
