// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Nested definitions (`spec/ops.md`, `use`): each definition a document's `use` ops pin by
//! `ref`, resolved through the caller's [`Resolve`] and loaded before the document that uses it.
//! One root load resolves and loads each pin once, however many sites and documents use it, and
//! holds it once. A walk over the pins finds the cycles first (`spec/limits.md`, The static
//! recurrence), then the definitions load from the leaves up, so loading never recurses and what
//! a pin resolves to does not depend on where it is used.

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
    /// A chain of refs from the definition returns to it.
    Cycle,
}

/// A pin and its digest.
pub(super) type Pin = (String, String);

/// What the pins of one document resolved to, and its Depth(d) (`spec/limits.md`, The static
/// recurrence): 0 without uses, otherwise the greatest 1 + Depth(d′) over its uses, at any
/// depth of its ops. Depth is read off the pins, so it is known whether or not each nested
/// definition loads.
#[derive(Debug, Clone, Default)]
pub(super) struct Prepared {
    pub(super) uses: BTreeMap<Pin, Nested>,
    pub(super) depth: u32,
}

/// The nested definitions of one root load.
pub(crate) struct Nest<'r> {
    resolver: &'r dyn Resolve,
    loaded: BTreeMap<Pin, Nested>,
    /// Depth(d) of each pin read, None for one that reaches a cycle: the cycle check comes
    /// first, and through a cycle there is no depth.
    depths: BTreeMap<Pin, Option<u32>>,
    /// The `<id>@<version>` of each document being loaded, the root first.
    loading: Vec<String>,
}

impl<'r> Nest<'r> {
    pub(crate) fn new(resolver: &'r dyn Resolve) -> Self {
        Self {
            resolver,
            loaded: BTreeMap::new(),
            depths: BTreeMap::new(),
            loading: Vec::new(),
        }
    }

    /// What each pin of `doc`'s `use` ops resolves to, loading every one not loaded yet. `doc`
    /// is the document about to load.
    pub(super) fn prepare(&mut self, doc: &Value) -> Prepared {
        self.loading.push(pin_of(doc).unwrap_or_default());
        let pins = ref_pins(doc);
        for pin in &pins {
            if !self.loaded.contains_key(pin) {
                self.walk(pin.clone());
            }
        }
        self.loading.pop();
        Prepared {
            depth: self.depth(&pins).unwrap_or(0),
            uses: pins
                .into_iter()
                .map(|pin| {
                    let nested = self.loaded[&pin].clone();
                    (pin, nested)
                })
                .collect(),
        }
    }

    /// Depth(d) of a document that names `pins`, none when one of them closes or reaches a
    /// cycle. A pin that resolved to no document counts as a definition without uses.
    fn depth(&self, pins: &[Pin]) -> Option<u32> {
        pins.iter()
            .map(|p| match (self.depths.get(p), self.loaded.get(p)) {
                (Some(d), _) => d.map(|d| d.saturating_add(1)),
                (None, Some(Nested::Cycle) | None) => None,
                (None, Some(_)) => Some(1),
            })
            .try_fold(0, |most, d| d.map(|d| most.max(d)))
    }

    /// Resolves every pin reachable from `start` that is not loaded yet, depth first, then
    /// loads each after the pins it names. A pin whose `<id>@<version>` is being walked or
    /// loaded when a ref reaches it again closes a cycle. Iterative, and each document is
    /// resolved and parsed once.
    fn walk(&mut self, start: Pin) {
        let mut open: BTreeSet<String> = self.loading.iter().cloned().collect();
        // Each pin being walked: its document, its pins, and the next of them to visit.
        let mut stack: Vec<(Pin, Value, Vec<Pin>, usize)> = Vec::new();
        let mut next = Some(start);
        loop {
            if let Some(pin) = next.take() {
                if let Some(doc) = self.read(&pin) {
                    open.insert(pin.0.clone());
                    let pins = ref_pins(&doc);
                    stack.push((pin, doc, pins, 0));
                }
            }
            let Some((_, _, pins, at)) = stack.last_mut() else {
                return;
            };
            if let Some(child) = pins.get(*at).cloned() {
                *at += 1;
                if self.loaded.contains_key(&child) {
                    continue;
                }
                if open.contains(&child.0) {
                    self.loaded.insert(child, Nested::Cycle);
                } else {
                    next = Some(child);
                }
                continue;
            }
            let (pin, doc, pins, _) = stack.pop().expect("a pin being walked");
            open.remove(&pin.0);
            let depth = self.depth(&pins);
            self.depths.insert(pin.clone(), depth);
            // A pin a ref closed a cycle on keeps that outcome.
            if !self.loaded.contains_key(&pin) {
                let nested = self.load(doc);
                self.loaded.insert(pin, nested);
            }
        }
    }

    /// The document `pin` resolves to, parsed, when it is the definition pinned; otherwise
    /// None, with what it resolved to recorded.
    fn read(&mut self, pin: &Pin) -> Option<Value> {
        let outcome = match self.resolver.resolve(&pin.0, &pin.1) {
            None => Nested::Unresolved,
            Some(text) => match parse_document(&text) {
                Err(e) => Nested::Failed(vec![LoadError::from_json(e).registry_code()]),
                Ok(doc) => match pin_of(&doc) {
                    Some(found) if found == pin.0 => return Some(doc),
                    found => Nested::PinMismatch(found.unwrap_or_default()),
                },
            },
        };
        self.loaded.insert(pin.clone(), outcome);
        None
    }

    /// Loads a nested document in either form, as [`crate::document::Document::load`] does,
    /// every pin it names already resolved.
    fn load(&mut self, doc: Value) -> Nested {
        match Definition::load_any(doc, self) {
            Ok((def, ..)) => Nested::Loaded(Arc::new(def)),
            Err(errors) => Nested::Failed(errors.iter().map(LoadError::registry_code).collect()),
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
