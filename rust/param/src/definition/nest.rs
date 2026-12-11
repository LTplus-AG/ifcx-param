// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Nested definitions (`spec/ops.md`, `use`): each definition a document's `use` ops pin by
//! `ref`, resolved through the caller's [`Resolve`] and loaded before the document that uses it.
//! One root load loads each pin once, however many sites and documents use it, and holds it once.

use std::collections::BTreeMap;
use std::sync::Arc;

use super::Definition;
use crate::jcs::{canonical_string, parse_document, Value};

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
    /// The pin is a definition being loaded around this use.
    Cycle,
    /// The use sits deeper than `limitUseDepth` below the root, so it was not loaded.
    TooDeep,
}

/// A pin and its digest.
pub(super) type Pin = (String, String);

/// The nested definitions of one root load.
pub(super) struct Nest<'r> {
    resolver: &'r dyn Resolve,
    loaded: BTreeMap<Pin, Nested>,
    /// The `<id>@<version>` of each document being loaded, the root first.
    loading: Vec<String>,
}

impl<'r> Nest<'r> {
    pub(super) fn new(resolver: &'r dyn Resolve) -> Self {
        Self {
            resolver,
            loaded: BTreeMap::new(),
            loading: Vec::new(),
        }
    }

    /// What each pin of `doc`'s `use` ops resolves to, loading every one not loaded yet. `doc`
    /// is the document about to load.
    pub(super) fn prepare(&mut self, doc: &Value) -> BTreeMap<Pin, Nested> {
        let mut out = BTreeMap::new();
        self.loading.push(pin_of(doc).unwrap_or_default());
        for pin in ref_pins(doc) {
            if let std::collections::btree_map::Entry::Vacant(e) = out.entry(pin) {
                let nested = self.nested(e.key());
                e.insert(nested);
            }
        }
        self.loading.pop();
        out
    }

    fn nested(&mut self, pin: &Pin) -> Nested {
        if let Some(n) = self.loaded.get(pin) {
            return n.clone();
        }
        if self.loading.contains(&pin.0) {
            return Nested::Cycle;
        }
        // The definitions being loaded are levels 0 to len − 1; this one is at level len.
        if self.loading.len() > MAX_USE_DEPTH as usize {
            return Nested::TooDeep;
        }
        let nested = match self.resolver.resolve(&pin.0, &pin.1) {
            None => Nested::Unresolved,
            Some(text) => self.load(&pin.0, &text),
        };
        self.loaded.insert(pin.clone(), nested.clone());
        nested
    }

    /// Loads a nested document in either form, as [`crate::document::Document::load`] does.
    fn load(&mut self, pin: &str, text: &str) -> Nested {
        let codes = |errors: Vec<super::LoadError>| {
            Nested::Failed(errors.iter().map(|e| e.registry_code()).collect())
        };
        let parsed = match parse_document(text) {
            Ok(parsed) => parsed,
            Err(e) => return codes(vec![super::LoadError::from_json(e)]),
        };
        match pin_of(&parsed) {
            Some(found) if found == pin => {}
            found => return Nested::PinMismatch(found.unwrap_or_default()),
        }
        let loaded = match get(&parsed, "form") {
            Some(Value::String(f)) if f == "source" => {
                Definition::load_source_in(&parsed, self).map(|(d, ..)| d)
            }
            _ => canonical_string(&parsed)
                .map_err(|e| vec![super::LoadError::from_json(e)])
                .and_then(|bytes| Definition::load_in(&bytes, self)),
        };
        match loaded {
            Ok(def) => Nested::Loaded(Arc::new(def)),
            Err(errors) => codes(errors),
        }
    }
}

fn get<'a>(v: &'a Value, k: &str) -> Option<&'a Value> {
    match v {
        Value::Object(m) => m.get(k),
        _ => None,
    }
}

/// A document's `<id>@<version>`.
fn pin_of(doc: &Value) -> Option<String> {
    match (get(doc, "id"), get(doc, "version")) {
        (Some(Value::String(id)), Some(Value::String(v))) => Some(format!("{id}@{v}")),
        _ => None,
    }
}

/// The pins of every `use` op in `doc`'s representations that has a well-formed `ref`, in
/// document order. Iterative, since ops nest as deep as the document does.
fn ref_pins(doc: &Value) -> Vec<Pin> {
    let mut out = Vec::new();
    let mut todo: Vec<&Value> = get(doc, "representations").into_iter().collect();
    while let Some(v) = todo.pop() {
        match v {
            Value::Array(items) => todo.extend(items.iter().rev()),
            Value::Object(m) => {
                if get(v, "op") == Some(&Value::String("use".into())) {
                    let r = m.get("ref");
                    let (d, g) = (
                        r.and_then(|r| get(r, "definition")),
                        r.and_then(|r| get(r, "digest")),
                    );
                    if let (Some(Value::String(d)), Some(Value::String(g))) = (d, g) {
                        out.push((d.clone(), g.clone()));
                    }
                }
                todo.extend(m.values().rev());
            }
            _ => {}
        }
    }
    out
}
