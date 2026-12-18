// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Reports of bounded size: a member past the bound keeps its first entries, and the rest are
//! counted but never copied.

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

    /// The entries of the member at `at` until they take `max` bytes, at least one. `entries`
    /// is not read past the cut.
    fn take<T>(
        &mut self,
        at: &str,
        mut entries: impl ExactSizeIterator<Item = T>,
        size: impl Fn(&T) -> usize,
    ) -> Vec<T> {
        let total = entries.len();
        let mut kept = Vec::new();
        let mut used = 0usize;
        while used < self.max {
            let Some(entry) = entries.next() else { break };
            used = used.saturating_add(size(&entry));
            kept.push(entry);
        }
        if kept.len() < total {
            self.totals.insert(at.into(), Value::Number(total as f64));
        }
        kept
    }

    pub(super) fn map(&mut self, at: &str, map: &BTreeMap<String, Value>) -> Value {
        self.entries(at, map.iter().collect())
    }

    /// The map of `entries`.
    pub(super) fn entries(&mut self, at: &str, entries: Vec<(&String, &Value)>) -> Value {
        let kept = self.take(at, entries.into_iter(), |(k, v)| k.len() + 4 + size(v));
        let own = kept.into_iter().map(|(k, v)| (k.clone(), v.clone()));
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
        let (pending, rest): (Vec<_>, Vec<_>) = diagnostics.iter().partition(|d| d.pending);
        let (failures, unsupported): (Vec<_>, Vec<_>) =
            rest.into_iter().partition(|d| d.kind.is_some());
        let mut list = |at: &str, ds: Vec<&Diagnostic>| {
            let entries = ds.into_iter().map(Diagnostic::to_json);
            Value::Array(self.take(at, entries, |v| 1 + size(v)))
        };
        let mut out = BTreeMap::from([
            ("diagnostics".into(), list("/diagnostics", failures)),
            ("unsupported".into(), list("/unsupported", unsupported)),
        ]);
        // Only when present, so every other report keeps its shape.
        if !pending.is_empty() {
            out.insert("pending".into(), list("/pending", pending));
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
