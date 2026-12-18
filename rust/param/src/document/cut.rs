// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Reports of bounded size: past the bound a list keeps its first entries and a map its smallest,
//! and the rest are counted but never copied.

use std::collections::BTreeMap;

use super::Diagnostic;
use crate::jcs::Value;

/// Cuts each list and map of one report at about `max` bytes of JSON.
pub(super) struct Cut {
    max: usize,
    /// The JSON Pointer of each member cut, to the number of entries it has in all.
    totals: BTreeMap<String, Value>,
}

impl Cut {
    pub(super) fn new(max: usize) -> Self {
        Self {
            max,
            totals: BTreeMap::new(),
        }
    }

    /// The entries of the member at `at` that come before `max` bytes, at least one. `entries` is
    /// read to the first left out.
    fn take<T>(
        &mut self,
        at: &str,
        entries: impl ExactSizeIterator<Item = T>,
        size: impl Fn(&T) -> usize,
    ) -> Vec<T> {
        let total = entries.len();
        let mut kept = Vec::new();
        let mut used = 0usize;
        for entry in entries {
            used = used.saturating_add(size(&entry));
            if used > self.max && !kept.is_empty() {
                break;
            }
            kept.push(entry);
        }
        if kept.len() < total {
            self.totals.insert(at.into(), Value::Number(total as f64));
        }
        kept
    }

    pub(super) fn map(&mut self, at: &str, map: &BTreeMap<String, Value>) -> Value {
        self.entries(at, map.iter().collect(), |_| false)
    }

    /// The map of `entries`: those `first` picks, then the smallest, so that one huge value
    /// hides no other.
    pub(super) fn entries(
        &mut self,
        at: &str,
        entries: Vec<(&String, &Value)>,
        first: impl Fn(&str) -> bool,
    ) -> Value {
        let weight = |(k, v): &(&String, &Value)| k.len() + 4 + size(v);
        let mut weighed: Vec<_> = entries.into_iter().map(|e| (weight(&e), e)).collect();
        let whole = weighed
            .iter()
            .fold(0usize, |n, (w, _)| n.saturating_add(*w))
            <= self.max;
        if !whole {
            weighed.sort_by_key(|(w, (k, _))| (!first(k), *w));
        }
        let kept = self.take(at, weighed.into_iter(), |(w, _)| *w);
        let kept = kept.into_iter().map(|(_, e)| e);
        let own = kept.map(|(k, v)| (k.clone(), v.clone()));
        Value::Object(own.collect())
    }

    pub(super) fn list(&mut self, at: &str, list: &[Value]) -> Value {
        let kept = self.take(at, list.iter(), |v| 1 + size(v));
        Value::Array(kept.into_iter().cloned().collect())
    }

    /// `v`, cut when it is a list or a map.
    pub(super) fn value(&mut self, at: &str, v: &Value) -> Value {
        match v {
            Value::Object(m) => self.map(at, m),
            Value::Array(a) => self.list(at, a),
            _ => v.clone(),
        }
    }

    /// The members of [`super::report`].
    pub(super) fn report(&mut self, diagnostics: &[Diagnostic]) -> BTreeMap<String, Value> {
        self.report_of(diagnostics, 0, 0)
    }

    /// As [`Cut::report`], for diagnostics already cut: `failures` and `unsupported` is how many
    /// there were of each, when more than `diagnostics` holds.
    pub(super) fn report_of(
        &mut self,
        diagnostics: &[Diagnostic],
        failures: usize,
        unsupported: usize,
    ) -> BTreeMap<String, Value> {
        let totals = (failures, unsupported);
        let (pending, rest): (Vec<_>, Vec<_>) = diagnostics.iter().partition(|d| d.pending);
        let (failures, unsupported): (Vec<_>, Vec<_>) =
            rest.into_iter().partition(|d| d.kind.is_some());
        let mut list = |at: &str, ds: Vec<&Diagnostic>, total: usize| {
            let held = ds.len();
            let entries = ds.into_iter().map(Diagnostic::to_json);
            let list = Value::Array(self.take(at, entries, |v| 1 + size(v)));
            if total > held {
                self.totals.insert(at.into(), Value::Number(total as f64));
            }
            list
        };
        let mut out = BTreeMap::from([
            (
                "diagnostics".into(),
                list("/diagnostics", failures, totals.0),
            ),
            (
                "unsupported".into(),
                list("/unsupported", unsupported, totals.1),
            ),
        ]);
        // Only when present, so every other report keeps its shape.
        if !pending.is_empty() {
            out.insert("pending".into(), list("/pending", pending, 0));
        }
        out
    }

    /// `out` with `truncated` when a member was cut.
    pub(super) fn finish(self, mut out: BTreeMap<String, Value>) -> Value {
        if !self.totals.is_empty() {
            out.insert("truncated".into(), Value::Object(self.totals));
        }
        Value::Object(out)
    }
}

/// About the bytes of `v` as JSON: escapes are not counted, and a number counts as eight.
fn size(v: &Value) -> usize {
    match v {
        Value::Null | Value::Bool(_) => 4,
        Value::Number(_) => 8,
        Value::String(s) => s.len() + 2,
        Value::Array(a) => a.iter().map(|v| 1 + size(v)).sum::<usize>() + 2,
        Value::Object(m) => m.iter().map(|(k, v)| k.len() + 4 + size(v)).sum::<usize>() + 2,
    }
}
