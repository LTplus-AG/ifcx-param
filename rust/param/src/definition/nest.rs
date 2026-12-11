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

use super::{normalise_source, Definition, LoadError, Member};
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
    /// The document failed to load: the registry codes of its load errors.
    Failed(BTreeSet<&'static str>),
    /// The resolver found no document.
    Unresolved,
    /// The document found has this other `<id>@<version>`.
    PinMismatch(String),
    /// The definition is on a cycle of refs: a chain of them returns to it.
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
    /// The root's `<id>@<version>`, once its load prepares.
    root: Option<String>,
}

impl<'r> Nest<'r> {
    pub(crate) fn new(resolver: &'r dyn Resolve) -> Self {
        Self {
            resolver,
            loaded: BTreeMap::new(),
            depths: BTreeMap::new(),
            root: None,
        }
    }

    /// What each pin of `doc`'s `use` ops resolves to, loading every one not loaded yet. `doc`
    /// is the document about to load, the root first. A nested document's pins are all loaded
    /// by then, since the walk loads each definition after the pins it names.
    pub(super) fn prepare(&mut self, doc: &Value) -> Prepared {
        if self.root.is_none() {
            self.root = Some(pin_of(doc).unwrap_or_default());
        }
        let pins = ref_pins(doc);
        for pin in &pins {
            if !self.loaded.contains_key(pin) {
                self.walk(pin.clone());
            }
        }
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
    /// loads each after the pins it names. Every definition on a cycle of refs is one: each
    /// member of a strongly connected component with a cycle, by Tarjan's algorithm, the root
    /// counting as reachable from every pin of the walk, since the walk starts from its pins.
    /// Iterative, and each document is resolved and parsed once.
    fn walk(&mut self, start: Pin) {
        let root = self.root.clone().unwrap_or_default();
        if start.0 == root {
            self.loaded.insert(start, Nested::Cycle);
            return;
        }
        // Tarjan's index, from 1: 0 stands for the root.
        let mut count = 0;
        let mut frames: Vec<Frame> = Vec::new();
        // The pins visited and not yet placed in a component, and the index of each by
        // `<id>@<version>`, the identity a cycle is found by. A placed pin leaves `index`, so a
        // ref with its `<id>@<version>` and another digest is a pin of its own.
        let mut unplaced: Vec<Pin> = Vec::new();
        let mut index: BTreeMap<String, usize> = BTreeMap::new();
        let mut docs: BTreeMap<Pin, (Vec<Pin>, Value)> = BTreeMap::new();
        let mut next = Some(start);
        loop {
            if let Some(pin) = next.take() {
                if let Some(doc) = self.read(&pin) {
                    count += 1;
                    index.insert(pin.0.clone(), count);
                    unplaced.push(pin.clone());
                    docs.insert(pin.clone(), (ref_pins(&doc), doc));
                    frames.push(Frame {
                        pin,
                        next: 0,
                        index: count,
                        low: count,
                        to_itself: false,
                    });
                }
            }
            let Some(f) = frames.last_mut() else { break };
            if let Some(child) = docs[&f.pin].0.get(f.next).cloned() {
                f.next += 1;
                if self.loaded.contains_key(&child) {
                    continue;
                }
                match index.get(&child.0) {
                    Some(&i) => {
                        f.low = f.low.min(i);
                        f.to_itself |= i == f.index;
                    }
                    None if child.0 == root => f.low = 0,
                    None => next = Some(child),
                }
                continue;
            }
            let f = frames.pop().expect("a pin being walked");
            if let Some(parent) = frames.last_mut() {
                parent.low = parent.low.min(f.low);
            }
            if f.low == f.index {
                let at = unplaced.iter().rposition(|p| *p == f.pin).expect("visited");
                let component = unplaced.split_off(at);
                for pin in &component {
                    index.remove(&pin.0);
                }
                self.place(component, f.to_itself, &mut docs);
            }
        }
        // What is left reaches the root, which reaches it: one cycle.
        self.place(unplaced, true, &mut docs);
    }

    /// Records a strongly connected component: each member a cycle when it has more than one or
    /// refs itself, otherwise its one definition loaded.
    fn place(
        &mut self,
        component: Vec<Pin>,
        to_itself: bool,
        docs: &mut BTreeMap<Pin, (Vec<Pin>, Value)>,
    ) {
        if let ([pin], false) = (&component[..], to_itself) {
            let (pins, doc) = docs.remove(pin).expect("read");
            let depth = self.depth(&pins);
            self.depths.insert(pin.clone(), depth);
            let nested = self.load(doc);
            self.loaded.insert(pin.clone(), nested);
            return;
        }
        for pin in component {
            docs.remove(&pin);
            self.depths.insert(pin.clone(), None);
            self.loaded.insert(pin, Nested::Cycle);
        }
    }

    /// The document `pin` resolves to, parsed, when it is the definition pinned; otherwise
    /// None, with what it resolved to recorded.
    fn read(&mut self, pin: &Pin) -> Option<Value> {
        let outcome = match self.resolver.resolve(&pin.0, &pin.1) {
            None => Nested::Unresolved,
            Some(text) => match parse_document(&text).map(source_normalised) {
                Err(e) => Nested::Failed(BTreeSet::from([LoadError::from_json(e).registry_code()])),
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

/// A source document as it loads, every string in NFC, so its pins are those its load reads;
/// any other as it stands.
fn source_normalised(doc: Value) -> Value {
    match doc.get_member("form") == Some(&Value::String("source".into())) {
        true => normalise_source(&doc),
        false => doc,
    }
}

/// A pin being walked: the next of its pins to visit, its Tarjan index and low link, and
/// whether one of its refs names its own `<id>@<version>`.
struct Frame {
    pin: Pin,
    next: usize,
    index: usize,
    low: usize,
    to_itself: bool,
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
