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
    // `expect` holds only its status's members (`spec/evaluation.md`, Vectors), each compared.
    let expect = get(case, "expect").unwrap_or(&Value::Null);
    let status = string(get(expect, "status")).unwrap_or_default();
    let members: &[&str] = match status {
        "current" => &["status", "values", "uses", "checks"],
        "failed" => &["status", "diagnostic", "values", "checks"],
        _ => return Err(format!("a flex case that is {status:?}")),
    };
    if let Some((k, _)) = entries(Some(expect))
        .into_iter()
        .find(|(k, _)| !members.contains(&k.as_str()))
    {
        return Err(format!("expect.{k} is not a member of a {status} case"));
    }
    let given = owned(get(case, "flex").and_then(|f| get(f, "values")));
    let mut trace = Trace {
        values: Some(BTreeMap::new()),
        uses: Some(BTreeMap::new()),
        ..Trace::default()
    };
    let result = doc
        .definition()
        .flex_traced(&given, &["Body".to_string()], &mut trace);
    let values = Value::Object(trace.values.take().unwrap_or_default());
    match (result, status) {
        (Err(Failure::Unsupported { .. }), _) => return Ok(Outcome::NotYet(NotYet::Subset)),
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

/// A failure as `spec/evaluation.md` writes its diagnostic, for a flex case: `None` for one no
/// flex case can expect.
fn diagnostic(f: &Failure) -> Option<Value> {
    if matches!(f, Failure::Validation(_) | Failure::Unsupported { .. }) {
        return None;
    }
    let d = Diagnostic::evaluation(f).into_iter().next()?;
    get(&d.to_json(), "diagnostic").cloned()
}

/// Compares `got` with `want`, each `{"real": "<decimal>"}` in it read as its double.
fn same(what: &str, got: &Value, want: Option<&Value>) -> Result<(), String> {
    let want = want.ok_or_else(|| format!("no expected {what}"))?;
    let want = real(want)?;
    match bitwise(got, &want) {
        true => Ok(()),
        false => Err(format!("{what} {}, expected {}", canon(got), canon(&want))),
    }
}

/// Whether `a` and `b` are equal, each number bit for bit (`-0` is not `0`).
fn bitwise(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.to_bits() == y.to_bits(),
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len()
                && x.iter()
                    .zip(y)
                    .all(|((k, v), (l, w))| k == l && bitwise(v, w))
        }
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(v, w)| bitwise(v, w))
        }
        _ => a == b,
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
