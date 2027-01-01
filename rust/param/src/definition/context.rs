// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Evaluation context outside a definition's own inputs (`spec/hashes-records.md`, `sourceHash`
//! `context` and `cuts`).

use std::cmp::Ordering;
use std::collections::BTreeMap;

use super::eval::{Failure, Run};
use crate::jcs::Value;

/// Side of an evaluated instance (`spec/hashes-records.md`, `sourceHash` `context`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Handedness {
    /// Default unmirrored orientation (`"normal"`).
    #[default]
    Normal,
    /// Mirrored orientation (`"mirrored"`).
    Mirrored,
}

impl Handedness {
    /// The canonical string form written to `handedness` bindings and `sourceHash` preimages.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Mirrored => "mirrored",
        }
    }

    /// The side a reflection gives.
    pub(crate) fn other(self) -> Self {
        match self {
            Self::Normal => Self::Mirrored,
            Self::Mirrored => Self::Normal,
        }
    }

    /// The side [`Handedness::as_str`] writes as `s`, or `None` for another string.
    pub fn parse(s: &str) -> Option<Self> {
        [Self::Normal, Self::Mirrored]
            .into_iter()
            .find(|side| side.as_str() == s)
    }
}

/// An opening cut recorded in a cut host's stamp (`spec/hashes-records.md`, `sourceHash` `cuts`).
#[derive(Debug, Clone, PartialEq)]
pub struct Cut {
    /// Generated child name of the opening.
    pub child: String,
    /// Void identifier within the opening.
    pub void: String,
    /// Digest of the evaluated void geometry.
    pub digest: String,
    /// 4x4 transform matrix placing the void in the host frame.
    pub transform: [[f64; 4]; 4],
}

/// External context supplied to [`super::Definition::evaluate_in`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Context {
    /// Instance handedness inherited across non-shared and shared `use` evaluations.
    pub handedness: Handedness,
    /// Whether this evaluation is a generated child (`use`), which always records handedness.
    pub generated: bool,
    /// A generated child's stored `$mirrorX` flag, independent of expression handedness.
    pub mirror_x: bool,
    /// Cut host `BodyBase` digest, omitted unless evaluating a cut host with a known base.
    pub base: Option<String>,
    /// Cuts applied to a cut host, sorted canonically by `(child, void)`.
    pub cuts: Vec<Cut>,
}

fn utf16_cmp(a: &str, b: &str) -> Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

/// Validates and canonically sorts `cuts` for `sourceHash` and `bodyKey` preimages.
pub(super) fn cuts_value(cuts: &[Cut]) -> Result<Value, Failure> {
    let mut ordered: Vec<&Cut> = cuts.iter().collect();
    ordered.sort_by(|a, b| utf16_cmp(&a.child, &b.child).then_with(|| utf16_cmp(&a.void, &b.void)));
    let mut out = Vec::with_capacity(ordered.len());
    for cut in ordered {
        let mut matrix = Vec::with_capacity(4);
        for row in cut.transform {
            let mut row_vals = Vec::with_capacity(4);
            for cell in row {
                if !cell.is_finite() {
                    return Err(Run::fail("#/inputs", "nonFinite"));
                }
                row_vals.push(Value::Number(if cell == 0.0 { 0.0 } else { cell }));
            }
            matrix.push(Value::Array(row_vals));
        }
        out.push(Value::Object(BTreeMap::from([
            ("child".to_string(), Value::String(cut.child.clone())),
            ("void".to_string(), Value::String(cut.void.clone())),
            ("digest".to_string(), Value::String(cut.digest.clone())),
            ("transform".to_string(), Value::Array(matrix)),
        ])));
    }
    Ok(Value::Array(out))
}
