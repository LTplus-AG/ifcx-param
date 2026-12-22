// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Intake vectors (`spec/limits.md`, Intake vectors). The crate reads no IFCX file, so it applies no
//! intake limit. It is a second builder of the files: each recipe of the classes it builds must
//! give the length and the SHA-256 its case states. A small file must be UTF-8 without a byte order
//! mark unless the case expects `fileEncoding`. It is then parsed, which must fail on a duplicate
//! member name exactly when the case expects `duplicateMember`.

use super::*;
use crate::hash::{hex, sha::Sha256};
use crate::jcs::JcsError;

const CASE: Shape = Shape::Object(
    &[
        ("id", Shape::Str),
        ("section", Shape::Str),
        ("note", Shape::Str),
        ("limits", Shape::Map(&Shape::Map(&Shape::Any))),
        ("file", Shape::List(&Shape::Any)),
        ("bytes", Shape::Any),
        ("sha256", Shape::Str),
        (
            "expect",
            Shape::Object(&[("accept", Shape::Bool), ("code", Shape::Str)], &[]),
        ),
    ],
    &["id", "section", "file", "bytes", "sha256", "expect"],
);
const DUPLICATE: &str = "duplicateMember";
const ENCODING: &str = "fileEncoding";
/// The bytes hashed at once where a part repeats.
const BLOCK: usize = 1 << 16;

/// Runs a case, building its file up to the class `largest`.
pub(super) fn run(file: &Value, case: &Value, largest: &str) -> Result<Outcome, String> {
    check(case, CASE, "case")?;
    let limits = member(file, "limits")?;
    for (code, lowered) in entries(get(case, "limits")) {
        for (name, n) in entries(Some(lowered)) {
            let most = integer(member(member(limits, code)?, name)?)?;
            if integer(n)? >= most {
                return Err(format!("{code} {name} is not lowered"));
            }
        }
    }
    let code = match (get(member(case, "expect")?, "accept"), code(case)) {
        (Some(Value::Bool(true)), None) => None,
        (None, Some(code))
            if [DUPLICATE, ENCODING].contains(&code) || get(limits, code).is_some() =>
        {
            Some(code)
        }
        _ => return Err("expect is neither accept nor a code of these vectors".into()),
    };

    let parts = items(get(case, "file"));
    let length = length(parts)?;
    let stated = integer(member(case, "bytes")?)?;
    if length != stated {
        return Err(format!("the file has {length} bytes, not {stated}"));
    }
    let class = |name| integer(member(member(file, "classes")?, name)?);
    if length > class(largest)? {
        return Ok(Outcome::NotYet(NotYet::Unbuilt));
    }
    let mut sha = Sha256::new();
    let mut small = (length <= class("small")?).then(Vec::new);
    build(parts, &mut |bytes| {
        sha.update(bytes);
        if let Some(small) = &mut small {
            small.extend_from_slice(bytes);
        }
    })?;
    same(
        "the SHA-256",
        &hex("", &sha.finish()),
        text(case, "sha256")?,
    )?;

    if let Some(bytes) = small {
        let read = String::from_utf8(bytes)
            .ok()
            .filter(|text| !text.starts_with('\u{feff}'));
        if read.is_none() != (code == Some(ENCODING)) {
            let is = if read.is_some() { "is" } else { "is not" };
            return Err(format!("the file {is} UTF-8 without a byte order mark"));
        }
        let Some(text) = read else {
            return Ok(Outcome::Pass);
        };
        let duplicate = match parse(&text) {
            Ok(_) => false,
            Err(JcsError::DuplicateKey { .. }) => true,
            Err(e) => return Err(format!("the file is not JSON: {e}")),
        };
        if duplicate != (code == Some(DUPLICATE)) {
            return Err(format!("a member name occurs twice: {duplicate}"));
        }
    }
    Ok(Outcome::Pass)
}

fn code(case: &Value) -> Option<&str> {
    string(get(get(case, "expect")?, "code"))
}

fn integer(v: &Value) -> Result<u64, String> {
    match v {
        Value::Number(n) if *n >= 1.0 && n.fract() == 0.0 && *n < 9e15 => Ok(*n as u64),
        _ => Err(format!("{} is not a positive integer", canon(v))),
    }
}

/// A part: what stands there, a string, `{"hex": "<bytes>"}` or a list of parts, and how often.
fn part(v: &Value) -> Result<(&Value, u64), String> {
    match v {
        Value::String(_) | Value::Object(_) => Ok((v, 1)),
        Value::Array(pair) => match pair.as_slice() {
            [what, n] if !matches!(what, Value::Number(_) | Value::Bool(_) | Value::Null) => {
                Ok((what, integer(n)?))
            }
            _ => Err(format!("{} is no part", canon(v))),
        },
        _ => Err(format!("{} is no part", canon(v))),
    }
}

/// The bytes of `{"hex": "<bytes>"}`, two lower-case digits each.
fn bytes(v: &Value) -> Result<Vec<u8>, String> {
    check(v, Shape::Object(&[("hex", Shape::Str)], &["hex"]), "part")?;
    let digit = |b: u8| match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        _ => None,
    };
    let hex = text(v, "hex")?.as_bytes();
    let pairs = hex.chunks_exact(2);
    let byte = |pair: &[u8]| Some(digit(pair[0])? << 4 | digit(pair[1])?);
    match pairs.remainder().is_empty() && !hex.is_empty() {
        true => pairs.map(byte).collect::<Option<_>>(),
        false => None,
    }
    .ok_or_else(|| format!("{} is no part", canon(v)))
}

/// The bytes the parts stand for, counted before any is built.
fn length(parts: &[Value]) -> Result<u64, String> {
    parts.iter().try_fold(0u64, |sum, v| {
        let (what, n) = part(v)?;
        let one = match what {
            Value::String(s) => s.len() as u64,
            Value::Object(_) => bytes(what)?.len() as u64,
            list => length(items(Some(list)))?,
        };
        one.checked_mul(n)
            .and_then(|all| sum.checked_add(all))
            .ok_or("a file of more bytes than a u64 counts".to_string())
    })
}

/// Hands the bytes of the parts to `out` in order, a repeated part in blocks.
fn build(parts: &[Value], out: &mut dyn FnMut(&[u8])) -> Result<(), String> {
    for v in parts {
        let (what, n) = part(v)?;
        let one = match what {
            Value::String(s) => s.as_bytes().to_vec(),
            Value::Object(_) => bytes(what)?,
            list => {
                let mut one = Vec::new();
                build(items(Some(list)), &mut |bytes| one.extend_from_slice(bytes))?;
                one
            }
        };
        let most = (BLOCK / one.len().max(1)).max(1) as u64;
        let block = one.repeat(most.min(n) as usize);
        for _ in 0..n / most {
            out(&block);
        }
        out(&block[..one.len() * (n % most) as usize]);
    }
    Ok(())
}
