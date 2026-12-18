// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a failed load reports (`spec/evaluation.md`, Load report): the first [`MAX_ERRORS`] load
//! errors in field path order and how many were found, each path at most [`MAX_PATH`] characters.
//! Errors past the limit are counted and dropped as they are found, so collecting them takes the
//! same memory however many a document holds.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Deref;

use super::{LoadError, SourceSpan};
use crate::expr::chars_past;

/// The load errors one report holds.
pub(crate) const MAX_ERRORS: usize = 1_000;

/// The characters (code points) of a field path, its `#` included, that a report keeps.
pub(super) const MAX_PATH: usize = 4_096;

/// Why a document did not load: the first 1,000 load errors in field path order, then apart from
/// them the first 1,000 members the crate does not support yet, merged in one list by path. It
/// reads as a slice of them, and is never empty. A path longer than 4,096 characters is cut and
/// ends in `…` and its length in parentheses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadErrors<E = LoadError> {
    entries: Vec<E>,
    total: usize,
    unsupported: usize,
    /// The registry code of every error found, of those the list leaves out too.
    codes: BTreeSet<&'static str>,
}

impl<E> LoadErrors<E> {
    /// The load errors found: how many the list holds, or more than 1,000 when it was cut. Past
    /// 1,000 an error that two rules find may count twice. 0 when the document is pending or
    /// only holds members the crate does not support yet, which is not loaded either.
    pub fn total(&self) -> usize {
        self.total
    }

    /// The members found that the crate does not support yet, counted as [`LoadErrors::total`]
    /// counts load errors. They are no load errors.
    pub(crate) fn unsupported(&self) -> usize {
        self.unsupported
    }

    pub(super) fn codes(&self) -> &BTreeSet<&'static str> {
        &self.codes
    }

    pub(crate) fn map<F>(self, f: impl FnMut(E) -> F) -> LoadErrors<F> {
        LoadErrors {
            entries: self.entries.into_iter().map(f).collect(),
            total: self.total,
            unsupported: self.unsupported,
            codes: self.codes,
        }
    }
}

impl<E> Deref for LoadErrors<E> {
    type Target = [E];

    fn deref(&self) -> &[E] {
        &self.entries
    }
}

impl<E> IntoIterator for LoadErrors<E> {
    type Item = E;
    type IntoIter = std::vec::IntoIter<E>;

    fn into_iter(self) -> Self::IntoIter {
        self.entries.into_iter()
    }
}

impl<'a, E> IntoIterator for &'a LoadErrors<E> {
    type Item = &'a E;
    type IntoIter = std::slice::Iter<'a, E>;

    fn into_iter(self) -> Self::IntoIter {
        self.entries.iter()
    }
}

impl From<LoadError> for LoadErrors {
    fn from(e: LoadError) -> Self {
        let mut found = Found::default();
        found.push(e);
        found.finish()
    }
}

/// The order of a report: the path as reported by UTF-16 code units, then the limits of
/// [`CHARGES`] in that order, then the code.
type Key = (Vec<u16>, usize, &'static str);

/// The limits a load finds at the document itself, in the order step 4 charges them
/// (`spec/limits.md`, Rules).
const CHARGES: [&str; 3] = ["limitUseDepth", "limitUseCount", "limitCost"];

/// The first [`MAX_ERRORS`] entries of one kind, and how many were found.
#[derive(Default)]
struct First {
    kept: BTreeMap<Key, LoadError>,
    total: usize,
    codes: BTreeSet<&'static str>,
}

impl First {
    fn push(&mut self, e: LoadError) {
        let code = e.registry_code();
        self.codes.insert(code);
        if self.kept.len() == MAX_ERRORS {
            let last = self.kept.last_key_value().map(|((path, ..), _)| path);
            if last.is_some_and(|last| e.path().encode_utf16().gt(last.iter().copied())) {
                self.total += 1;
                return;
            }
        }
        let rank = CHARGES.iter().position(|c| *c == code);
        let path = e.path().encode_utf16().collect();
        let key = (path, rank.unwrap_or(CHARGES.len()), code);
        // Two errors of one code at one path are one error; the first one found gives its message.
        if self.kept.contains_key(&key) {
            return;
        }
        self.total += 1;
        self.kept.insert(key, e);
        if self.kept.len() > MAX_ERRORS {
            self.kept.pop_last();
        }
    }
}

/// The load errors and unsupported members found so far.
#[derive(Default)]
pub(super) struct Found {
    /// The first place a watchdog stopped the load: the report is then this alone.
    pending: Option<LoadError>,
    invalid: First,
    unsupported: First,
}

impl Found {
    pub(super) fn push(&mut self, mut e: LoadError) {
        match &mut e {
            LoadError::Invalid {
                path,
                message,
                source,
                ..
            } => {
                cut(path, 1);
                cut(message, 0);
                if let Some(SourceSpan { pointer, .. }) = source {
                    cut(pointer, 1);
                }
                self.invalid.push(e);
            }
            LoadError::Unsupported { path, what } => {
                cut(path, 1);
                cut(what, 0);
                self.unsupported.push(e);
            }
            LoadError::Pending { path } => {
                cut(path, 1);
                self.pending.get_or_insert(e);
            }
        }
    }

    /// How many were found, which tells whether a step found any.
    pub(super) fn len(&self) -> usize {
        self.invalid.total + self.unsupported.total + usize::from(self.pending.is_some())
    }

    pub(super) fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Reports `e`, the schema's view of a document the loader has read, unless the loader says the
    /// same: an error at its member or below it stands for `e`. One at a member above says less
    /// than `e`, which takes its place. So one mistake is one error, at the deeper path.
    pub(super) fn push_schema(&mut self, e: LoadError) {
        let below = |a: &str, b: &str| a.strip_prefix(b).is_some_and(|r| r.starts_with('/'));
        let path = e.path();
        let kept = &self.invalid.kept;
        if kept
            .values()
            .any(|k| k.path() == path || below(k.path(), path))
        {
            return;
        }
        // A limit of the document itself, at the empty path, says nothing of its members.
        let above = |k: &LoadError| {
            k.registry_code() == "load" && !k.path().is_empty() && below(path, k.path())
        };
        let coarse = kept.iter().rfind(|(_, k)| above(k));
        if let Some(key) = coarse.map(|(key, _)| key.clone()) {
            // Once errors were dropped, taking one out would leave the list short.
            if self.invalid.total > MAX_ERRORS {
                return;
            }
            self.invalid.kept.remove(&key);
            self.invalid.total -= 1;
        }
        self.push(e);
    }

    pub(super) fn finish(self) -> LoadErrors {
        let Self {
            pending,
            invalid,
            mut unsupported,
        } = self;
        if let Some(e) = pending {
            return LoadErrors {
                codes: BTreeSet::from([e.registry_code()]),
                entries: vec![e],
                total: 0,
                unsupported: 0,
            };
        }
        // An unsupported member that a load error names, or that holds one, is not reported too.
        // Every path starting with `{path}/` sorts at or after it, so the first one there decides.
        let found = unsupported.kept.len();
        unsupported.kept.retain(|(path, ..), _| {
            let first = |from: &[u16]| {
                let mut next = invalid.kept.range((from.to_vec(), 0, "")..);
                next.next().map(|((p, ..), _)| p)
            };
            let mut inside = path.clone();
            inside.push(u16::from(b'/'));
            first(path) != Some(path) && !first(&inside).is_some_and(|p| p.starts_with(&inside))
        });
        let dropped = found - unsupported.kept.len();
        let mut codes = invalid.codes;
        if unsupported.total > dropped {
            codes.append(&mut unsupported.codes);
        }
        let mut entries = invalid.kept;
        entries.append(&mut unsupported.kept);
        LoadErrors {
            entries: entries.into_values().collect(),
            total: invalid.total,
            unsupported: unsupported.total - dropped,
            codes,
        }
    }
}

/// Cuts `s` to [`MAX_PATH`] characters, with `…` and the characters it had in parentheses after
/// them. `hidden` characters more count in both: 1 for a field path, whose `#` `s` leaves out.
fn cut(s: &mut String, hidden: usize) {
    let max = MAX_PATH - hidden;
    let Some(length) = chars_past(s, max) else {
        return;
    };
    let at = s.char_indices().nth(max).map_or(s.len(), |(at, _)| at);
    s.truncate(at);
    s.push_str(&format!("…({})", length + hidden));
    s.shrink_to_fit();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::definition::{coded, invalid, unsupported};

    #[test]
    fn a_report_holds_the_first_thousand_in_order_and_the_total() {
        let mut found = Found::default();
        for i in (0..2_500).rev() {
            found.push(invalid(&format!("/u{i:04}"), "unknown"));
        }
        found.push(invalid("/u0000", "again"));
        let report = found.finish();
        assert_eq!((report.len(), report.total()), (1_000, 2_500));
        assert_eq!(report[0].path(), "/u0000");
        assert_eq!(report[999].path(), "/u0999");
    }

    #[test]
    fn a_code_past_the_thousandth_error_is_still_known() {
        let mut found = Found::default();
        for i in 0..1_000 {
            found.push(invalid(&format!("/a{i:04}"), "wrong"));
        }
        found.push(coded("ifcBound", "/b", "past"));
        let report = found.finish();
        assert!(report.iter().all(|e| e.registry_code() == "load"));
        assert!(report.codes().iter().eq(&["ifcBound", "load"]));
    }

    /// The schema's failure and the loader's of one mistake are one error, at the deeper path.
    #[test]
    fn a_schema_failure_repeats_no_mistake() {
        for (loader, schema, reported) in [
            ("/a/b", "/a", vec!["/a/b"]),
            ("/a", "/a", vec!["/a"]),
            ("/a", "/a/b", vec!["/a/b"]),
            ("/a", "/ab", vec!["/a", "/ab"]),
            ("", "/a", vec!["", "/a"]),
        ] {
            let mut found = Found::default();
            found.push(invalid(loader, "loader"));
            found.push_schema(invalid(schema, "schema"));
            let report = found.finish();
            assert_eq!(report.total(), reported.len());
            let paths: Vec<_> = report.iter().map(LoadError::path).collect();
            assert_eq!(paths, reported, "{loader} {schema}");
        }
    }

    #[test]
    fn errors_at_one_path_are_in_the_order_of_their_codes() {
        let mut found = Found::default();
        for code in [
            "load",
            "limitCost",
            "limitUseCount",
            "limitCost",
            "limitUseDepth",
        ] {
            found.push(coded(code, "", "past"));
        }
        let codes: Vec<_> = found
            .finish()
            .iter()
            .map(LoadError::registry_code)
            .collect();
        assert_eq!(
            codes,
            ["limitUseDepth", "limitUseCount", "limitCost", "load"]
        );
    }

    /// 4,096 characters with the `#` stay; one more is cut there, a pair of surrogates whole.
    #[test]
    fn a_path_past_the_limit_is_cut_at_a_character() {
        for c in ["p", "\u{1f600}"] {
            let path = |n: usize| format!("/{}", c.repeat(n));
            let whole = LoadErrors::from(invalid(&path(4_094), ""));
            assert_eq!(whole[0].path(), path(4_094));
            let long = LoadErrors::from(invalid(&path(5_000), ""));
            assert_eq!(long[0].path(), format!("{}…(5002)", path(4_094)));
        }
    }

    #[test]
    fn an_unsupported_member_that_holds_a_load_error_is_not_reported() {
        let mut found = Found::default();
        found.push(unsupported("/a", "a"));
        found.push(unsupported("/ab", "ab"));
        found.push(invalid("/a/b", "wrong"));
        found.push(unsupported("/a/b", "b"));
        let report = found.finish();
        assert_eq!((report.total(), report.unsupported()), (1, 1));
        let paths: Vec<_> = report.iter().map(LoadError::path).collect();
        assert_eq!(paths, ["/a/b", "/ab"]);
    }
}
