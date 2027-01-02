// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The cut contract between a host and its openings (`spec/cuts.md`, 1.1): what differs between the cuts a
//! host is stamped with and its openings as composed, whether the host is current, and what a recut cuts
//! from what. [`cut_host`] and [`cut_parts`] then make the cut.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

use crate::definition::{cuts_value, utf16_cmp, Cut};
use crate::hash::value_digest;
use crate::jcs::Value;

mod solids;

pub use solids::{cut_host, cut_parts, CutError, CutHost, HostVoid};
#[cfg(feature = "layer")]
pub(crate) use solids::{cut_host_in, StampSize};
#[cfg(feature = "conformance")]
pub(crate) use solids::{pairs_fit, voids_near, work_of_call, work_of_host, work_of_void};

/// The first of the openings of a host, by the UTF-16 code units of its path, that is not finished. A host that is cut is then pending
/// (`spec/cuts.md`, Which host is cut, and when).
#[cfg(any(feature = "layer", feature = "conformance"))]
pub(crate) fn first_unfinished<'a>(
    openings: impl IntoIterator<Item = &'a str>,
    unfinished: &BTreeSet<String>,
) -> Option<&'a str> {
    let openings = openings
        .into_iter()
        .filter(|path| unfinished.contains(*path));
    openings.min_by(|a, b| utf16_cmp(a, b))
}

/// How a void differs from the one a host is stamped with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    /// Only the openings have it.
    Added,
    /// Only the stamp has it.
    Removed,
    /// Its digest or its transform is another one.
    Changed,
}

impl Change {
    /// `added`, `removed` or `changed`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Added => "added",
            Self::Removed => "removed",
            Self::Changed => "changed",
        }
    }
}

/// A void that differs between a stamp and the openings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Difference {
    /// The node path of the opening.
    pub child: String,
    /// The name of its void child.
    pub void: String,
    /// How it differs.
    pub change: Change,
}

/// The geometry a recut starts from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CutFrom {
    /// The uncut `BodyBase`.
    BodyBase,
    /// The stored `Body`, of a host without a base.
    Body,
}

/// A recut: what to cut from what, and the stamp of the result.
#[derive(Debug, Clone, PartialEq)]
pub struct Recut {
    /// What the voids are cut from.
    pub from: CutFrom,
    /// The voids to cut, in the order of `cuts`.
    pub voids: Vec<Cut>,
    /// The `cuts` of the record once the cut is made. A cut that does not finish stamps nothing.
    pub cuts: Vec<Cut>,
}

/// A refusal before any cutting, at the first affected void in stamp order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecutError {
    /// The registry code, `duplicateCut` or `baseUnknown`.
    pub code: &'static str,
    /// The node path of the opening.
    pub child: String,
    /// The name of its void child.
    pub void: String,
}

impl std::fmt::Display for RecutError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Self { child, void, code } = self;
        if *code == "duplicateCut" {
            return write!(f, "{void} of {child} occurs twice in the composed openings");
        }
        write!(
            f,
            "{void} of {child} was changed or removed, and the host has no uncut base"
        )
    }
}

impl std::error::Error for RecutError {}

/// `cuts` by opening and then void, by UTF-16 code units: the order of a stamp, and of cutting.
pub fn sorted(cuts: &[Cut]) -> Vec<Cut> {
    let mut out = cuts.to_vec();
    out.sort_by(in_order);
    out
}

fn in_order(a: &Cut, b: &Cut) -> Ordering {
    utf16_cmp(&a.child, &b.child).then_with(|| utf16_cmp(&a.void, &b.void))
}

/// What differs between `stored`, the `cuts` of a host's record, and `composed`, the voids of its openings as
/// the file has them, in the order of `cuts`. The host is cut pending unless this is empty. A pair that occurs twice on
/// either side, and an entry of `stored` that does not come after the one before it, is changed: no stamp has either.
/// `composed` may have any order.
pub fn differences(stored: &[Cut], composed: &[Cut]) -> Vec<Difference> {
    let name = |cut: &Cut| (cut.child.clone(), cut.void.clone());
    let unsorted = stored.windows(2).filter(|w| in_order(&w[0], &w[1]).is_ge());
    let mut changed: BTreeSet<_> = unsorted.map(|w| name(&w[1])).collect();
    let mut by_name = |cuts: &[Cut]| {
        let mut map = BTreeMap::new();
        for cut in cuts {
            if map.insert(name(cut), cut.clone()).is_some() {
                changed.insert(name(cut));
            }
        }
        map
    };
    let (was, is) = (by_name(stored), by_name(composed));
    let mut all = was.clone();
    for (name, cut) in &is {
        all.entry(name.clone()).or_insert_with(|| cut.clone());
    }
    let all: Vec<Cut> = all.into_values().collect();
    let change = |cut: Cut| {
        let name = (cut.child, cut.void);
        let change = match (was.get(&name), is.get(&name)) {
            _ if changed.contains(&name) => Change::Changed,
            (None, _) => Change::Added,
            (_, None) => Change::Removed,
            (Some(a), Some(b)) if a.digest == b.digest && a.transform == b.transform => {
                return None;
            }
            _ => Change::Changed,
        };
        let (child, void) = name;
        Some(Difference {
            child,
            void,
            change,
        })
    };
    sorted(&all).into_iter().filter_map(change).collect()
}

/// Whether a host is shown as current: it is not stale itself, it is not cut pending, and none of its openings
/// is stale. `stale_opening` is true too where a reader cannot tell.
pub fn is_current(stale: bool, stored: &[Cut], composed: &[Cut], stale_opening: bool) -> bool {
    // Equal infinities compare equal in the Rust API, but cannot be hashed.
    !stale
        && !stale_opening
        && composed
            .iter()
            .all(|cut| cut.transform.iter().flatten().all(|v| v.is_finite()))
        && differences(stored, composed).is_empty()
}

/// The recut of a host whose record has `base_known` and `stored`, for its openings `composed`, as both were
/// read.
///
/// # Errors
///
/// The first repeated composed void, or otherwise the first changed or removed void
/// where there is no base. Both follow the order of `cuts`.
pub fn recut(base_known: bool, stored: &[Cut], composed: &[Cut]) -> Result<Recut, RecutError> {
    let cuts = sorted(composed);
    for pair in cuts.windows(2) {
        let (a, b) = (&pair[0], &pair[1]);
        if a.child == b.child && a.void == b.void {
            return Err(RecutError {
                code: "duplicateCut",
                child: a.child.clone(),
                void: a.void.clone(),
            });
        }
    }
    if base_known {
        return Ok(Recut {
            from: CutFrom::BodyBase,
            voids: cuts.clone(),
            cuts,
        });
    }
    let mut added = BTreeSet::new();
    for Difference {
        child,
        void,
        change,
    } in differences(stored, composed)
    {
        if change != Change::Added {
            return Err(RecutError {
                code: "baseUnknown",
                child,
                void,
            });
        }
        added.insert((child, void));
    }
    let voids = cuts.iter();
    let voids = voids.filter(|c| added.contains(&(c.child.clone(), c.void.clone())));
    Ok(Recut {
        from: CutFrom::Body,
        voids: voids.cloned().collect(),
        cuts,
    })
}

/// The `sourceHash` preimage of a plain host, one without a definition: `base` maps the name of each
/// `BodyBase` child to its digest, `None` while `baseKnown` is false. `None` for a transform that is not finite.
pub fn plain_source_preimage(
    base: Option<&BTreeMap<String, String>>,
    cuts: &[Cut],
) -> Option<Value> {
    let mut out = BTreeMap::from([
        ("v".to_string(), Value::String("ifcx-param-source/1".into())),
        ("cuts".to_string(), cuts_value(cuts).ok()?),
    ]);
    out.extend(base.map(|base| ("base".to_string(), base_value(base))));
    Some(Value::Object(out))
}

/// The `sourceHash` of a plain host, over [`plain_source_preimage`].
pub fn plain_source_hash(base: Option<&BTreeMap<String, String>>, cuts: &[Cut]) -> Option<String> {
    value_digest(&plain_source_preimage(base, cuts)?).ok()
}

/// The `base` of a `sourceHash` preimage.
pub(crate) fn base_value(base: &BTreeMap<String, String>) -> Value {
    let digests = base.iter();
    let digests = digests.map(|(name, digest)| (name.clone(), Value::String(digest.clone())));
    Value::Object(digests.collect())
}
