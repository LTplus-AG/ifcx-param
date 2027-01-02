// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a failed load reports (`spec/evaluation.md`, Load report): the first [`MAX_ERRORS`] load
//! errors in field path order and how many were found, each path at most [`MAX_PATH`] characters.
//! Errors past the limit are counted and dropped as they are found, so collecting them takes the
//! same memory however many a document holds.

use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeMap, BTreeSet};
use std::hash::{Hash, Hasher};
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

impl LoadErrors {
    /// About how many bytes it takes.
    pub(super) fn size(&self) -> usize {
        let text = |e: &LoadError| match e {
            LoadError::Invalid { path, message, .. } => path.len() + message.len(),
            LoadError::Unsupported { path, what } => path.len() + what.len(),
            LoadError::Pending { path } => path.len(),
        };
        self.entries.iter().map(|e| 160 + text(e)).sum()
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
/// [`CHARGES`] in that order, then the code. Last the hash of a path that was cut, which tells
/// apart the members whose paths are reported alike; 0 for a whole one.
type Key = (Vec<u16>, usize, &'static str, u64);

/// The limits at the document itself in load report order. Only the
/// first five are charged again in step 4 (`spec/evaluation.md`, Load report).
const CHARGES: [&str; 6] = [
    "limitUseDepth",
    "limitUseCount",
    "limitSlotBytes",
    "limitCost",
    "limitBooleanDepth",
    "limitDrawn",
];

/// The first [`MAX_ERRORS`] entries of one kind, and how many were found.
#[derive(Default)]
struct First {
    kept: BTreeMap<Key, LoadError>,
    total: usize,
    codes: BTreeSet<&'static str>,
}

impl First {
    /// Whether an error at `path` is past the last one kept, so it only counts.
    fn past(&self, path: &str) -> bool {
        let last = self.kept.last_key_value().map(|((path, ..), _)| path);
        self.kept.len() == MAX_ERRORS
            && last.is_some_and(|last| path.encode_utf16().gt(last.iter().copied()))
    }

    fn push(&mut self, e: LoadError, hash: u64) {
        let code = e.registry_code();
        self.codes.insert(code);
        if self.past(e.path()) {
            self.total += 1;
            return;
        }
        let rank = CHARGES.iter().position(|c| *c == code);
        let path = e.path().encode_utf16().collect();
        let key = (path, rank.unwrap_or(CHARGES.len()), code, hash);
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

/// The declaration `path` is in: a member of the document, or a member or item of one. The checks
/// before the loader report one mistake in each, so their paths take no more than the document's
/// own text.
pub(crate) fn declaration(path: &str) -> &str {
    let end = path.match_indices('/').nth(2).map(|(at, _)| at);
    &path[..end.unwrap_or(path.len())]
}

/// The load errors and unsupported members found so far.
#[derive(Default)]
pub(super) struct Found {
    /// The first place a watchdog stopped the load: the report is then this alone.
    pending: Option<LoadError>,
    /// What the checks before the loader found ([`Found::before`]), by path, each with whether the
    /// loader found the same mistake.
    before: BTreeMap<Vec<u16>, (LoadError, bool)>,
    /// How many errors the loader reported, those that repeat a mistake included.
    pushed: usize,
    invalid: First,
    unsupported: First,
    /// The errors [`Found::below`] wrote a path for.
    #[cfg(test)]
    joined: usize,
}

impl Found {
    pub(super) fn push(&mut self, mut e: LoadError) {
        self.pushed += 1;
        if self.repeats(&e) {
            return;
        }
        match &mut e {
            LoadError::Invalid {
                path,
                message,
                source,
                ..
            } => {
                let hash = cut(path, 1);
                cut(message, 0);
                if let Some(SourceSpan { pointer, .. }) = source {
                    cut(pointer, 1);
                }
                self.invalid.push(e, hash);
            }
            LoadError::Unsupported { path, what } => {
                let hash = cut(path, 1);
                cut(what, 0);
                self.unsupported.push(e, hash);
            }
            LoadError::Pending { path } => {
                cut(path, 1);
                self.pending.get_or_insert(e);
            }
        }
    }

    /// Adds what `errors` holds, with the paths below `path`. Once the report is full, the errors
    /// past it cost no more than their count, so one report may stand at many members.
    pub(super) fn below(&mut self, path: &str, errors: &LoadErrors) {
        let (mut total, mut unsupported) = (errors.total, errors.unsupported);
        let (mut full, mut full_unsupported) = (false, false);
        for e in errors {
            let (first, full, left) = match e {
                LoadError::Unsupported { .. } => {
                    (&self.unsupported, &mut full_unsupported, &mut unsupported)
                }
                _ => (&self.invalid, &mut full, &mut total),
            };
            // In path order, so the others of its kind are past it too.
            if *full {
                continue;
            }
            #[cfg(test)]
            {
                self.joined += 1;
            }
            let e = e.below(path);
            *full = first.past(e.path());
            *left = left.saturating_sub(1);
            self.push(e);
        }
        self.pushed += total + unsupported;
        self.invalid.total += total;
        self.unsupported.total += unsupported;
        for code in &errors.codes {
            match *code {
                "unsupported" => self.unsupported.codes.insert(code),
                _ => self.invalid.codes.insert(code),
            };
        }
    }

    /// Adds `errors`, `count` errors with the code `load` at members of the object at `path`. Once the
    /// report is full, those past it cost no more than their count and are not built: they may be at
    /// members the document leaves out, so its text does not bound how many there are.
    pub(super) fn members(
        &mut self,
        path: &str,
        count: usize,
        mut errors: impl Iterator<Item = LoadError>,
    ) {
        // `limitName` keeps these paths short of the cut, so a member's sorts after this one.
        if !self.invalid.past(&format!("{path}/")) {
            errors.for_each(|e| self.push(e));
            return;
        }
        // One stands for all in the mistakes that an earlier check found at the object or around it.
        if !self.before.is_empty() {
            if let Some(e) = errors.next() {
                self.repeats(&e);
            }
        }
        self.pushed += count;
        self.invalid.total += count;
        self.invalid.codes.insert("load");
    }

    /// How many errors the loader reported, which tells whether a step reported any.
    pub(super) fn pushed(&self) -> usize {
        self.pushed
    }

    pub(super) fn is_empty(&self) -> bool {
        self.pushed == 0 && self.before.is_empty()
    }

    /// Adds `e`, found by a check of the whole document before the loader reads it: its schema or
    /// its NFC. The loader may find the same mistake, which [`Found::push`] then reports once.
    pub(super) fn before(&mut self, e: LoadError) {
        let path = e.path().encode_utf16().collect();
        if e.registry_code() == "notNfc" {
            self.before.insert(path, (e, false));
        } else {
            self.before.entry(path).or_insert((e, false));
        }
    }

    /// Whether an earlier check found a mistake at `path`.
    pub(super) fn found_at(&self, path: &str) -> bool {
        let path: Vec<u16> = path.encode_utf16().collect();
        self.before.contains_key(&path)
    }

    /// Whether an earlier check found the loader's error `e` at a member inside its own, which says
    /// more. `e` in turn stands for what they found at its member or around it. So one mistake is
    /// one error, at the deeper path. A member they refuse is not reported as unsupported. Text that is not in
    /// NFC is always reported, in place of an `e` with the code `load` at the same member.
    fn repeats(&mut self, e: &LoadError) -> bool {
        if self.before.is_empty() {
            return false;
        }
        let unsupported = matches!(e, LoadError::Unsupported { .. });
        let slash = u16::from(b'/');
        let mut path: Vec<u16> = e.path().encode_utf16().collect();
        path.push(slash);
        for at in (0..path.len()).filter(|&at| path[at] == slash) {
            if let Some((found, repeated)) = self.before.get_mut(&path[..at]) {
                let nfc = found.registry_code() == "notNfc";
                if unsupported || (nfc && at + 1 == path.len() && e.registry_code() == "load") {
                    return true;
                }
                *repeated = !nfc;
            }
        }
        // A limit of the document itself, at the empty path, says nothing of its members.
        let inside = self.before.range(path.clone()..).next();
        e.registry_code() == "load"
            && path.len() > 1
            && inside.is_some_and(|(p, _)| p.starts_with(&path))
    }

    pub(super) fn finish(mut self) -> LoadErrors {
        for (e, repeated) in std::mem::take(&mut self.before).into_values() {
            if !repeated {
                self.push(e);
            }
        }
        let Self {
            pending,
            invalid,
            mut unsupported,
            ..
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
                let mut next = invalid.kept.range((from.to_vec(), 0, "", 0)..);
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
/// them. `hidden` characters more count in both: 1 for a field path, whose `#` `s` leaves out and
/// whose escapes stay whole. Returns the hash of an `s` that was cut, or 0.
pub(super) fn cut(s: &mut String, hidden: usize) -> u64 {
    let max = MAX_PATH - hidden;
    let Some(length) = chars_past(s, max) else {
        return 0;
    };
    let mut hash = DefaultHasher::new();
    s.hash(&mut hash);
    let mut at = s.char_indices().nth(max).map_or(s.len(), |(at, _)| at);
    if hidden == 1 && s[..at].ends_with('~') {
        at -= 1;
    }
    s.truncate(at);
    s.push_str(&format!("…({})", length + hidden));
    s.shrink_to_fit();
    hash.finish()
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

    /// A report added below several members gives what its errors give one by one.
    #[test]
    fn a_report_below_members_counts_each_error_there() {
        let errors = |n: usize| {
            let mut found = Found::default();
            for i in 0..n {
                found.push(invalid(&format!("/r{i:04}"), "wrong"));
            }
            found.push(coded("limitDigits", "/s", "long"));
            found.push(unsupported("/t", "later"));
            found.finish()
        };
        for n in [0, 1, 400, 999, 1_000, 1_500] {
            let report = errors(n);
            let (mut whole, mut single) = (Found::default(), Found::default());
            for member in ["/c", "/a", "/b"] {
                whole.below(member, &report);
                for i in 0..n {
                    single.push(invalid(&format!("{member}/r{i:04}"), "wrong"));
                }
                single.push(coded("limitDigits", &format!("{member}/s"), "long"));
                single.push(unsupported(&format!("{member}/t"), "later"));
            }
            assert_eq!(whole.pushed(), single.pushed(), "{n}");
            assert_eq!(whole.finish(), single.finish(), "{n}");
        }
    }

    /// Once the report is full, a report that stands at one more member costs one path.
    #[test]
    fn a_report_below_members_past_the_limit_is_only_counted() {
        let mut errors = Found::default();
        for i in 0..1_500 {
            errors.push(invalid(&format!("/r{i:04}"), "wrong"));
        }
        let errors = errors.finish();
        let mut found = Found::default();
        for i in 0..100 {
            found.below(&format!("/t{i:03}"), &errors);
        }
        assert_eq!(found.joined, MAX_ERRORS + 99);
        assert_eq!(found.finish().total(), 150_000);
    }

    /// Errors at members of many objects give what they give one by one, and are built only until
    /// the report is full. An earlier failure around them is the same mistake.
    #[test]
    fn errors_at_members_past_the_limit_are_only_counted() {
        for (earlier, built_past) in [(None, 0), (Some("/t"), 90)] {
            let (mut whole, mut single) = (Found::default(), Found::default());
            for found in [&mut whole, &mut single] {
                if let Some(path) = earlier {
                    found.before(invalid(path, "schema"));
                }
            }
            let mut built = 0;
            for row in 0..100 {
                let path = format!("/t/rows/r{row:02}");
                let error = |i: i32| invalid(&format!("{path}/c{i:03}"), "empty");
                let counted = (0..100).map(error).inspect(|_| built += 1);
                whole.members(&path, 100, counted);
                (0..100).for_each(|i| single.push(error(i)));
            }
            assert_eq!(built, 1_000 + built_past);
            assert_eq!(whole.pushed(), single.pushed());
            let report = whole.finish();
            assert_eq!((report.len(), report.total()), (1_000, 10_000));
            assert_eq!(report, single.finish());
        }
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
            found.before(invalid(schema, "schema"));
            found.push(invalid(loader, "loader"));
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
            "limitDrawn",
            "ifcBound",
            "limitCost",
            "limitSlotBytes",
            "limitUseCount",
            "limitBooleanDepth",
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
            [
                "limitUseDepth",
                "limitUseCount",
                "limitSlotBytes",
                "limitCost",
                "limitBooleanDepth",
                "limitDrawn",
                "ifcBound",
                "load"
            ]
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
        // An escape is not split.
        let long = format!("/{}~0", "p".repeat(4_093));
        let cut = LoadErrors::from(invalid(&long, ""));
        assert_eq!(cut[0].path(), format!("{}…(4097)", &long[..4_094]));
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
