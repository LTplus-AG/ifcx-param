// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Value resolution and evaluation order vectors (`spec/evaluation.md`, Vectors). A flex case
//! runs through [`crate::definition::Definition`]'s flex evaluation under the bake profile
//! `Body`; a node case waits for carrier composition. A case whose definition, or one it uses,
//! loads as unsupported waits on the subset.

use super::*;
use crate::definition::{token, Failure, Trace};
use crate::document::Document;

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
    match flex(file, case) {
        Ok(outcome) => outcome,
        Err(why) => Outcome::Fail(why),
    }
}

/// A flex case: its definition loaded from the bundle, evaluated with its values over the
/// defaults, and compared with `expect`.
fn flex(file: &Value, case: &Value) -> Result<Outcome, String> {
    let definitions = get(file, "definitions");
    let source = |pin: &str| get(definitions?, pin).and_then(|d| canonical_string(d).ok());
    let pin = string(get(case, "definition")).unwrap_or_default();
    let text = source(pin).ok_or_else(|| format!("no definition {pin} in the bundle"))?;
    let resolve = |pin: &str, _: &str| source(pin);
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
        .flex_traced(&given, &["Body".to_string()], &mut trace);
    let expect = get(case, "expect").unwrap_or(&Value::Null);
    let status = string(get(expect, "status")).unwrap_or_default();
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
        let got = trace
            .checks
            .iter()
            .map(|(id, holds)| {
                let outcome = if *holds { "pass" } else { "fail" };
                (id.clone(), Value::String(outcome.into()))
            })
            .collect();
        same("checks", &Value::Object(got), Some(want))?;
    }
    Ok(Outcome::Pass)
}

/// A failure as `spec/evaluation.md` writes its diagnostic, for a flex case: `None` for one no
/// flex case can expect.
fn diagnostic(f: &Failure) -> Option<Value> {
    let s = |v: &str| Value::String(v.to_string());
    let mut d = BTreeMap::from([("kind".to_string(), s("evaluation"))]);
    match f {
        Failure::Check(id) => {
            d.insert("check".into(), s(&format!("#/checks/{}", token(id))));
        }
        Failure::NestedCheck { site, id } => {
            d.insert("check".into(), s(&format!("{site}#/checks/{}", token(id))));
        }
        Failure::Evaluation { code, path, at, .. } => {
            d.insert("code".into(), s(code));
            d.insert("path".into(), s(path));
            if let Some(at) = at {
                d.insert("at".into(), s(at));
            }
        }
        Failure::Limit { code } => {
            d.insert("code".into(), s(code));
        }
        _ => return None,
    }
    Some(Value::Object(d))
}

/// Compares `got` with `want`, each `{"real": "<decimal>"}` in it read as its double.
fn same(what: &str, got: &Value, want: Option<&Value>) -> Result<(), String> {
    let want = want.ok_or_else(|| format!("no expected {what}"))?;
    let want = canon(&real(want)?);
    let got = canon(got);
    match got == want {
        true => Ok(()),
        false => Err(format!("{what} {got}, expected {want}")),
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
