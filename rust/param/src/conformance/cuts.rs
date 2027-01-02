// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Cut contract vectors (`spec/cuts.md`). A `compare` case's two lists must have the differences it states, a
//! `recut` case the recut or the refusal, a `plainSource` case its preimage and digest. A `protocol` case is a host with
//! its openings and a list of steps of the parties that write them: after each the host must be pending and current as
//! `expect` says, and at the end have the stamp of `record`.

use super::hashes::{parse_base, parse_cuts};
use super::*;
use crate::cut::{differences, is_current, plain_source_preimage, recut, CutFrom, Recut};
use crate::definition::Cut;
use crate::hash::value_digest;

const CASE: Shape = Shape::Object(
    &[
        ("name", Shape::Str),
        ("stored", Shape::Any),
        ("composed", Shape::Any),
        ("differs", Shape::Any),
        ("baseKnown", Shape::Bool),
        ("result", Shape::Any),
        ("base", Shape::Any),
        ("cuts", Shape::Any),
        ("preimage", Shape::Any),
        ("digest", Shape::Str),
        ("openings", Shape::Any),
        ("steps", Shape::List(&Shape::Any)),
        ("expect", Shape::List(&Shape::Any)),
        ("record", Shape::Any),
    ],
    &["name"],
);

pub(super) fn run(list: &str, case: &Value) -> Outcome {
    let checked = check(case, CASE, "case").and_then(|()| match list {
        "compare" => compare(case),
        "recut" => recuts(case),
        "plainSource" => plain(case),
        _ => protocol(case),
    });
    checked.map_or_else(Outcome::Fail, |()| Outcome::Pass)
}

fn object<const N: usize>(members: [(&str, Value); N]) -> Value {
    Value::Object(members.map(|(k, v)| (k.to_string(), v)).into())
}

fn string_value(s: &str) -> Value {
    Value::String(s.to_string())
}

/// That `got` is the member `key` of `of`.
fn same(of: &Value, key: &str, got: &Value) -> Result<(), String> {
    match differ(got, member(of, key)?, &format!("/{key}")) {
        Some(why) => Err(why),
        None => Ok(()),
    }
}

/// The member `key`, a list of cuts.
fn cuts(of: &Value, key: &str) -> Result<Vec<Cut>, String> {
    parse_cuts(Some(member(of, key)?))
}

fn known(case: &Value) -> Result<bool, String> {
    match member(case, "baseKnown")? {
        Value::Bool(b) => Ok(*b),
        _ => Err("baseKnown is not a boolean".into()),
    }
}

fn compare(case: &Value) -> Result<(), String> {
    let found = differences(&cuts(case, "stored")?, &cuts(case, "composed")?);
    let found = found.iter().map(|d| {
        object([
            ("child", string_value(&d.child)),
            ("void", string_value(&d.void)),
            ("change", string_value(d.change.as_str())),
        ])
    });
    same(case, "differs", &Value::Array(found.collect()))
}

/// A refused recut as the vectors write one.
fn refusal(e: &crate::cut::RecutError) -> Value {
    object([
        ("error", string_value(e.code)),
        ("child", string_value(&e.child)),
        ("void", string_value(&e.void)),
    ])
}

fn recuts(case: &Value) -> Result<(), String> {
    // Preserve the order returned by the recut. The stamp serializer would sort it again.
    let entries = |cuts: &[Cut]| {
        let entry = |c: &Cut| {
            let rows = c
                .transform
                .map(|row| Value::Array(row.map(Value::Number).into()));
            object([
                ("child", string_value(&c.child)),
                ("void", string_value(&c.void)),
                ("digest", string_value(&c.digest)),
                ("transform", Value::Array(rows.into())),
            ])
        };
        Value::Array(cuts.iter().map(entry).collect())
    };
    let got = match recut(
        known(case)?,
        &cuts(case, "stored")?,
        &cuts(case, "composed")?,
    ) {
        Ok(Recut { from, voids, cuts }) => {
            let from = match from {
                CutFrom::BodyBase => "BodyBase",
                CutFrom::Body => "Body",
            };
            object([
                ("from", string_value(from)),
                ("voids", entries(&voids)),
                ("cuts", entries(&cuts)),
            ])
        }
        Err(e) => refusal(&e),
    };
    same(case, "result", &got)
}

fn plain(case: &Value) -> Result<(), String> {
    let base = get(case, "base").map(parse_base).transpose()?;
    let preimage = plain_source_preimage(base.as_ref(), &cuts(case, "cuts")?);
    let preimage = preimage.ok_or("no preimage")?;
    same(case, "preimage", &preimage)?;
    let digest = value_digest(&preimage).map_err(|e| e.to_string())?;
    same(case, "digest", &string_value(&digest))
}

fn protocol(case: &Value) -> Result<(), String> {
    let known = known(case)?;
    // What the host evaluates to now, its openings, each with whether it is stale, and its stamp.
    let mut now = parse_base(member(case, "base")?)?;
    let openings = cuts(case, "openings")?;
    let mut stamp = (now.clone(), crate::cut::sorted(&openings));
    let mut openings: Vec<(Cut, bool)> = openings.into_iter().map(|c| (c, false)).collect();
    let mut job: Option<(BTreeMap<String, String>, Recut)> = None;
    let composed = |openings: &[(Cut, bool)]| -> Vec<Cut> {
        openings.iter().map(|(cut, _)| cut.clone()).collect()
    };
    let steps = items(Some(member(case, "steps")?));
    let expected = items(Some(member(case, "expect")?));
    if steps.len() != expected.len() {
        return Err("expect has not one entry for each step".into());
    }
    for (i, (step, expect)) in steps.iter().zip(expected).enumerate() {
        let mut refused = None;
        match text(step, "do")? {
            "host" => {
                now = parse_base(member(step, "base")?)?;
                let stale = items(get(step, "stale"));
                for (cut, old) in &mut openings {
                    *old = stale
                        .iter()
                        .any(|s| string(Some(s)) == Some(cut.child.as_str()));
                }
            }
            "opening" => {
                let child = text(step, "child")?;
                openings.retain(|(cut, _)| cut.child != child);
                if get(step, "digest").is_some() {
                    let list = Value::Array(vec![step.clone()]);
                    openings.extend(parse_cuts(Some(&list))?.into_iter().map(|c| (c, false)));
                }
            }
            "read" => match recut(known, &stamp.1, &composed(&openings)) {
                Ok(plan) => job = Some((now.clone(), plan)),
                Err(e) => refused = Some(refusal(&e)),
            },
            "write" => {
                if let Some((base, plan)) = job.take() {
                    stamp = (base, plan.cuts);
                }
            }
            "stop" => job = None,
            other => return Err(format!("no step {other}")),
        }
        let there = composed(&openings);
        let stale = openings.iter().any(|(_, stale)| *stale);
        let pending = !differences(&stamp.1, &there).is_empty();
        let current = is_current(stamp.0 != now, &stamp.1, &there, stale);
        let mut got = BTreeMap::from([
            ("pending".to_string(), Value::Bool(pending)),
            ("current".to_string(), Value::Bool(current)),
        ]);
        got.extend(refused.map(|r| ("refused".to_string(), r)));
        if let Some(why) = differ(&Value::Object(got), expect, &format!("/expect/{i}")) {
            return Err(why);
        }
    }
    let record = member(case, "record")?;
    same(record, "base", &crate::cut::base_value(&stamp.0))?;
    let list = crate::definition::cuts_value(&stamp.1).map_err(|e| e.to_string())?;
    same(record, "cuts", &list)
}
