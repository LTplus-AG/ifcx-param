// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Generated identity (`spec/transforms-identity.md`, Generated identity): the use site, child
//! name, node path and IFC GlobalId of each child a shared `use` generates. A child's address
//! is a list of [`Step`]s from its parent node, the top-level instance or another generated
//! child. [`crate::definition::Evaluation::generated_children`] gives those of an evaluation.

use std::fmt;

use crate::expr::is_id;
use crate::hash::identity_uuid;

/// One step of an address: an op id and the keys of the `repeat`s that enclose the op within
/// the definition holding it, outermost first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    /// The op id.
    pub op: String,
    /// The `repeat` keys.
    pub keys: Vec<String>,
}

/// Why an address has no identity.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum IdentityError {
    /// The address has no steps, so it names the parent node itself.
    NoSteps,
    /// An op id outside the id grammar.
    OpId(String),
    /// A key outside `[A-Za-z0-9_.-]{1,64}`: the evaluation error `malformedKey`.
    MalformedKey(String),
}

impl fmt::Display for IdentityError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoSteps => f.write_str("an address without steps"),
            Self::OpId(id) => write!(f, "op id {id:?}"),
            Self::MalformedKey(key) => write!(f, "key {key:?}"),
        }
    }
}

impl std::error::Error for IdentityError {}

/// The identity of one generated child.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct GeneratedChild {
    /// The use site, relative to the parent node: `leaf:left/handle:h1`.
    pub use_site: String,
    /// The name in the parent node's `children`: `leaf:left~handle:h1`.
    pub child_name: String,
    /// The node path, a UUIDv5 in the lowercase RFC 9562 form.
    pub path: String,
    /// The IFC GlobalId of the path.
    pub global_id: String,
}

impl GeneratedChild {
    /// The child at the address `steps`, outermost first, under the node at `parent_path`,
    /// which is taken as the file writes it.
    pub fn new(parent_path: &str, steps: &[Step]) -> Result<Self, IdentityError> {
        if steps.is_empty() {
            return Err(IdentityError::NoSteps);
        }
        for step in steps {
            if !is_id(&step.op) {
                return Err(IdentityError::OpId(step.op.clone()));
            }
            if let Some(key) = step.keys.iter().find(|k| !is_key(k)) {
                return Err(IdentityError::MalformedKey(key.clone()));
            }
        }
        let sites: Vec<String> = steps.iter().map(|s| step_site(&s.op, &s.keys)).collect();
        Ok(Self::at(parent_path, &sites.join("/")))
    }

    /// The child at a use site whose op ids and keys are well formed.
    pub(crate) fn at(parent_path: &str, use_site: &str) -> Self {
        let path = identity_uuid(&path_name(parent_path, use_site));
        Self {
            use_site: use_site.to_string(),
            child_name: child_name(use_site),
            global_id: global_id(&path).expect("a generated path is a UUID"),
            path,
        }
    }
}

/// The name of the child at a use site in the `children` of its parent node.
pub(crate) fn child_name(use_site: &str) -> String {
    use_site.replace('/', "~")
}

/// The name a generated path is the UUIDv5 of: the parent path, then `/` and each op id and key
/// of the use site. Neither holds `/` or `:`, so the use site gives them back.
pub(crate) fn path_name(parent_path: &str, use_site: &str) -> String {
    format!("{parent_path}/{}", use_site.replace(':', "/"))
}

/// One step of a use site: the op id, then `:` and each key.
pub(crate) fn step_site(op: &str, keys: &[String]) -> String {
    keys.iter().fold(op.to_string(), |site, k| site + ":" + k)
}

/// Whether a `repeat` key is well formed: `[A-Za-z0-9_.-]{1,64}`.
pub(crate) fn is_key(key: &str) -> bool {
    (1..=64).contains(&key.len())
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
}

/// The IFC GlobalId of a node path: its 128 bits, most significant first, in 22 characters of
/// the IFC base-64 alphabet. `None` when `path` is not a UUID in the RFC 9562 form, 32 hex
/// digits of either case in groups of 8-4-4-4-12.
pub fn global_id(path: &str) -> Option<String> {
    const ALPHABET: &[u8; 64] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz_$";
    let bits = uuid_bits(path)?;
    // The first character holds the top 2 bits, each later one 6.
    let character = |i: u32| char::from(ALPHABET[(bits >> (6 * i) & 63) as usize]);
    Some((0..22).rev().map(character).collect())
}

/// The 128 bits of a UUID in the RFC 9562 form, hex digits of either case.
fn uuid_bits(uuid: &str) -> Option<u128> {
    if uuid.len() != 36 {
        return None;
    }
    uuid.bytes().enumerate().try_fold(0, |bits, (i, b)| {
        if [8, 13, 18, 23].contains(&i) {
            return (b == b'-').then_some(bits);
        }
        Some(bits << 4 | u128::from(char::from(b).to_digit(16)?))
    })
}
