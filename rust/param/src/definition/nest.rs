// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Nested definitions (`spec/ops.md`, `use`): each definition a document's `use` ops pin by
//! `ref`, resolved through the caller's [`Resolve`] and loaded before the document that uses it.
//! One root load loads each pin once, however many sites and documents use it, and holds it once.

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use super::{Definition, LoadError, Member};
use crate::jcs::{parse_document, Value};

/// Finds the definition documents a `use` pins by `ref` (`spec/evaluation.md`, step 2).
///
/// Checking the digest and the pin list is the resolver's: a document it returns is loaded as
/// the one pinned. A closure `Fn(&str, &str) -> Option<String>` is a resolver.
pub trait Resolve {
    /// The text of the definition document pinned as `definition` (`<id>@<version>`) with
    /// `digest`, in either form, or `None` when it is found nowhere (`unresolved`).
    fn resolve(&self, definition: &str, digest: &str) -> Option<String>;
}

impl<F: Fn(&str, &str) -> Option<String>> Resolve for F {
    fn resolve(&self, definition: &str, digest: &str) -> Option<String> {
        self(definition, digest)
    }
}

/// `limitUseDepth`: the deepest chain of nested uses.
pub(super) const MAX_USE_DEPTH: u32 = 8;

/// `limitUseCount`: the use occurrences a definition's expansion can reach.
pub(super) const MAX_USE_COUNT: u64 = 4096;

/// What a pin resolved to.
#[derive(Debug, Clone)]
pub(super) enum Nested {
    Loaded(Arc<Definition>),
    /// The document failed to load: the registry code of each of its load errors.
    Failed(Vec<&'static str>),
    /// The resolver found no document.
    Unresolved,
    /// The document found has this other `<id>@<version>`.
    PinMismatch(String),
    /// A chain of refs from the pin returns to a definition being loaded, or closes below it.
    Cycle,
    /// The use sits deeper than `limitUseDepth` below the root, so it was not loaded.
    TooDeep,
}

/// A pin and its digest.
pub(super) type Pin = (String, String);

/// What a pin resolved to, and the level it was loaded at when the depth stop cut a use below
/// it: such an outcome holds at that level and deeper, and a use nearer the root loads it again.
struct Outcome {
    nested: Nested,
    cut_at: Option<usize>,
}

/// The nested definitions of one root load.
pub(crate) struct Nest<'r> {
    resolver: &'r dyn Resolve,
    loaded: BTreeMap<Pin, Outcome>,
    /// The `<id>@<version>` of each document being loaded, the root first.
    loading: Vec<String>,
    /// Whether the depth stop cut a use while the current pin loaded.
    cut: bool,
    /// The pins each document names, for the cycle check past the depth stop.
    edges: BTreeMap<Pin, Vec<Pin>>,
}

impl<'r> Nest<'r> {
    pub(crate) fn new(resolver: &'r dyn Resolve) -> Self {
        Self {
            resolver,
            loaded: BTreeMap::new(),
            loading: Vec::new(),
            cut: false,
            edges: BTreeMap::new(),
        }
    }

    /// What each pin of `doc`'s `use` ops resolves to, loading every one not loaded yet. `doc`
    /// is the document about to load.
    pub(super) fn prepare(&mut self, doc: &Value) -> BTreeMap<Pin, Nested> {
        let mut out = BTreeMap::new();
        self.loading.push(pin_of(doc).unwrap_or_default());
        for pin in ref_pins(doc) {
            if let Entry::Vacant(e) = out.entry(pin) {
                let nested = self.nested(e.key());
                e.insert(nested);
            }
        }
        self.loading.pop();
        out
    }

    fn nested(&mut self, pin: &Pin) -> Nested {
        // The definitions being loaded are levels 0 to len − 1; this one is at level len.
        let level = self.loading.len();
        if let Some(o) = self.loaded.get(pin) {
            if o.cut_at.is_none_or(|at| level >= at) {
                self.cut |= o.cut_at.is_some();
                return o.nested.clone();
            }
        }
        if self.loading.contains(&pin.0) {
            return Nested::Cycle;
        }
        // The cycle check comes before the depth bound (`spec/limits.md`, The static
        // recurrence), so a cycle that closes past the stop is still one.
        if level > MAX_USE_DEPTH as usize {
            if self.cycles(pin) {
                return Nested::Cycle;
            }
            self.cut = true;
            return Nested::TooDeep;
        }
        let outer = std::mem::replace(&mut self.cut, false);
        let nested = match self.resolver.resolve(&pin.0, &pin.1) {
            None => Nested::Unresolved,
            Some(text) => self.load(&pin.0, &text),
        };
        let cut_at = self.cut.then_some(level);
        self.cut |= outer;
        let outcome = Outcome {
            nested: nested.clone(),
            cut_at,
        };
        self.loaded.insert(pin.clone(), outcome);
        nested
    }

    /// Whether a chain of refs from `start` returns to a definition being loaded or closes on
    /// itself, walked over the pins each document names without loading it. Iterative, and each
    /// document is read once.
    fn cycles(&mut self, start: &Pin) -> bool {
        let mut open: BTreeSet<String> = self.loading.iter().cloned().collect();
        let mut closed = BTreeSet::new();
        let mut stack: Vec<(Pin, usize)> = vec![(start.clone(), 0)];
        open.insert(start.0.clone());
        while let Some((pin, next)) = stack.pop() {
            let Some(child) = self.edges(&pin).get(next).cloned() else {
                open.remove(&pin.0);
                closed.insert(pin);
                continue;
            };
            stack.push((pin, next + 1));
            if open.contains(&child.0) {
                return true;
            }
            if !closed.contains(&child) {
                open.insert(child.0.clone());
                stack.push((child, 0));
            }
        }
        false
    }

    /// The pins the document `pin` resolves to names; none when it resolves to nothing.
    fn edges(&mut self, pin: &Pin) -> &Vec<Pin> {
        if !self.edges.contains_key(pin) {
            let doc = self.resolver.resolve(&pin.0, &pin.1);
            let pins = doc
                .and_then(|text| parse_document(&text).ok())
                .map(|doc| ref_pins(&doc))
                .unwrap_or_default();
            self.edges.insert(pin.clone(), pins);
        }
        &self.edges[pin]
    }

    /// Loads a nested document in either form, as [`crate::document::Document::load`] does.
    fn load(&mut self, pin: &str, text: &str) -> Nested {
        let failed = |errors: Vec<LoadError>| {
            Nested::Failed(errors.iter().map(LoadError::registry_code).collect())
        };
        let parsed = match parse_document(text) {
            Ok(parsed) => parsed,
            Err(e) => return failed(vec![LoadError::from_json(e)]),
        };
        match pin_of(&parsed) {
            Some(found) if found == pin => {}
            found => return Nested::PinMismatch(found.unwrap_or_default()),
        }
        match Definition::load_any(parsed, self) {
            Ok((def, ..)) => Nested::Loaded(Arc::new(def)),
            Err(errors) => failed(errors),
        }
    }
}

/// A document's `<id>@<version>`.
fn pin_of(doc: &Value) -> Option<String> {
    match (doc.get_member("id"), doc.get_member("version")) {
        (Some(Value::String(id)), Some(Value::String(v))) => Some(format!("{id}@{v}")),
        _ => None,
    }
}

/// The pin a `use` op's `ref` holds, when it is a `{definition, digest}` of strings.
pub(super) fn pin(r: &Value) -> Option<Pin> {
    match (r.get_member("definition"), r.get_member("digest")) {
        (Some(Value::String(d)), Some(Value::String(g))) => Some((d.clone(), g.clone())),
        _ => None,
    }
}

/// The pins of every `use` op in `doc`'s representations that has a well-formed `ref`, in
/// document order. Iterative, since ops nest as deep as the document does.
fn ref_pins(doc: &Value) -> Vec<Pin> {
    let mut out = Vec::new();
    let mut todo: Vec<&Value> = doc.get_member("representations").into_iter().collect();
    while let Some(v) = todo.pop() {
        match v {
            Value::Array(items) => todo.extend(items.iter().rev()),
            Value::Object(m) => {
                if v.get_member("op") == Some(&Value::String("use".into())) {
                    out.extend(m.get("ref").and_then(pin));
                }
                todo.extend(m.values().rev());
            }
            _ => {}
        }
    }
    out
}
