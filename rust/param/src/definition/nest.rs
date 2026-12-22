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

use super::cost::Bounds;
use super::slot::Facts;
use super::{normalise_source, Definition, LoadError, Member, Meshes};
use crate::jcs::{parse_document, Value};

/// Finds the definition documents a `use` pins by `ref` (`spec/evaluation.md`, step 2).
///
/// Checking the digest and the pin list is the resolver's: a document it returns is loaded as
/// the one pinned. A closure `Fn(&str, &str) -> Option<String>` is a resolver, with no supplied
/// meshes.
pub trait Resolve {
    /// The text of the definition or canonical data package pinned as `definition`
    /// (`<id>@<version>`) with `digest`, in either form, or `None` when it is found nowhere (`unresolved`).
    fn resolve(&self, definition: &str, digest: &str) -> Option<String>;

    /// The supplied meshes: the mesh digests on the pin list and the bytes found for each
    /// (spec sketch, Supplied meshes). A load reads them once, for the root and every definition
    /// it uses, and the definitions keep them for evaluation; a slot candidate loaded at
    /// evaluation takes the root's. `None`, the default, pins no mesh.
    fn meshes(&self) -> Option<&Meshes> {
        None
    }

    /// Whether the host has run out of what it can spend on this load or evaluation, such as
    /// memory: a watchdog (`spec/limits.md`, Watchdogs). Once true, the document or the instance
    /// is pending, so it stays true until the load or evaluation ends. Asked before each op,
    /// expression, table row and nested document, so it must be fast. `false`, the default, sets
    /// no watchdog.
    fn exhausted(&self) -> bool {
        false
    }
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

/// `limitNodeOps`: what the walks of step 4 go over on the nodes of an instance.
pub(super) const MAX_NODE_OPS: u64 = 1_000_000;

/// `limitSlotBytes`: the bytes of the slots by path that the body keys of an instance can hold.
pub(super) const MAX_SLOT_BYTES: u64 = 16_777_216;

/// What a pin resolved to.
#[derive(Debug, Clone)]
pub(super) enum Nested {
    Loaded(Arc<Definition>),
    /// The document failed to load: the registry codes of its load errors, and the Uses(d)
    /// and Cost(d) its load reached.
    Failed(BTreeSet<&'static str>, Bounds),
    /// The resolver found no document.
    Unresolved,
    /// The document found has this other `<id>@<version>`.
    PinMismatch(String),
    /// The definition is on a cycle of refs: a chain of them returns to it.
    Cycle,
    /// A watchdog stopped its load, which leaves the definition that uses it pending.
    Pending,
}

/// A pin and its digest.
pub(super) type Pin = (String, String);

/// What the pins of one document resolved to, and its Depth(d) (`spec/limits.md`, The static
/// recurrence): 0 without uses, otherwise the greatest 1 + Depth(d′) over its uses, at any
/// depth of its ops. Depth is read off the pins, so it is known whether or not each nested
/// definition loads.
#[derive(Debug, Clone, Default)]
pub(super) struct Prepared {
    pub(super) packages: BTreeMap<String, Result<Arc<Value>, LoadError>>,
    pub(super) uses: BTreeMap<Pin, Nested>,
    pub(super) depth: u32,
    /// The facts of the candidate document each slot `default` pins, read without loading it, or None
    /// when it does not resolve to the definition pinned. The load checks of a slot default read them.
    pub(super) candidates: BTreeMap<Pin, Option<Arc<Facts>>>,
    /// The resolver's supplied meshes.
    pub(super) meshes: Meshes,
}

/// The nested definitions of one root load.
pub(crate) struct Nest<'r> {
    pub(super) resolver: &'r dyn Resolve,
    loaded: BTreeMap<Pin, Nested>,
    /// Depth(d) of each pin read and not on a cycle.
    depths: BTreeMap<Pin, u32>,
    /// The root's `<id>@<version>`, once its load prepares.
    root: Option<String>,
    /// The facts of each slot default's candidate read so far.
    candidates: BTreeMap<Pin, Option<Arc<Facts>>>,
    /// The pins each definition loaded names.
    refs: BTreeMap<Pin, Vec<Pin>>,
    /// A digest read under each `<id>@<version>`.
    digests: BTreeMap<String, String>,
    /// Whether one `<id>@<version>` was read under two digests.
    twins: bool,
    meshes: Meshes,
}

impl<'r> Nest<'r> {
    pub(crate) fn new(resolver: &'r dyn Resolve) -> Self {
        Self {
            resolver,
            loaded: BTreeMap::new(),
            depths: BTreeMap::new(),
            root: None,
            candidates: BTreeMap::new(),
            refs: BTreeMap::new(),
            digests: BTreeMap::new(),
            twins: false,
            meshes: resolver.meshes().cloned().unwrap_or_default(),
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
        let new: Vec<Pin> = pins
            .iter()
            .filter(|p| !self.loaded.contains_key(*p))
            .cloned()
            .collect();
        if !new.is_empty() {
            self.walk(new);
        }
        let candidates = default_pins(doc)
            .into_iter()
            .map(|pin| {
                let facts = self.candidate(&pin);
                (pin, facts)
            })
            .collect();
        let mut packages = BTreeMap::new();
        if let Some(Value::Object(tables)) = doc.get_member("tables") {
            for (name, table) in tables {
                if let (Some(Value::String(pin)), Some(Value::String(digest))) =
                    (table.get_member("package"), table.get_member("digest"))
                {
                    let path = format!("/tables/{}", super::token(name));
                    let package = match self.resolver.exhausted() {
                        true => Err(LoadError::Pending { path }),
                        false => super::table::package(self.resolver, pin, digest, doc, &path),
                    };
                    packages.insert(name.clone(), package.map(Arc::new));
                }
            }
        }
        Prepared {
            packages,
            meshes: self.meshes.clone(),
            candidates,
            depth: self.depth(&pins),
            uses: pins
                .into_iter()
                .map(|pin| {
                    let nested = self.loaded[&pin].clone();
                    (pin, nested)
                })
                .collect(),
        }
    }

    /// Depth(d) of a document that names `pins`, as deep as it can be measured: a pin on a
    /// cycle, reported where it is named, or one that resolved to no definition counts as a
    /// definition without uses, so a cycle hides no chain past `limitUseDepth`.
    fn depth(&self, pins: &[Pin]) -> u32 {
        pins.iter()
            .map(|p| self.depths.get(p).map_or(1, |d| d.saturating_add(1)))
            .max()
            .unwrap_or(0)
    }

    /// Resolves and parses every pin reachable from `starts` that is not loaded yet, each once.
    /// Then each pin whose `<id>@<version>` is on a cycle of refs is one: a cycle is found over
    /// `<id>@<version>`, whatever the digests, with the root a definition like the others. Then
    /// the other pins load, each after the pins it names. A pin that does not read keeps what it
    /// resolved to (`unresolved`, `pinMismatch`, its parse error) even when its `<id>@<version>`
    /// is on a cycle, since that says more. Iterative, and no outcome depends on the order the
    /// pins are reached in.
    fn walk(&mut self, starts: Vec<Pin>) {
        let root = self.root.clone().unwrap_or_default();
        let mut docs: BTreeMap<Pin, (Vec<Pin>, Value)> = BTreeMap::new();
        let mut todo = starts.clone();
        while let Some(pin) = todo.pop() {
            if self.loaded.contains_key(&pin) || docs.contains_key(&pin) {
                continue;
            }
            if self.resolver.exhausted() {
                self.loaded.insert(pin, Nested::Pending);
                continue;
            }
            let Some(doc) = self.read(&pin) else {
                continue;
            };
            if pin.0 == root {
                // The root's own id under some digest: a cycle, read only so that a pin that
                // does not read keeps its outcome, as at any other id.
                self.loaded.insert(pin, Nested::Cycle);
            } else {
                let refs = ref_pins(&doc);
                todo.extend(refs.iter().rev().cloned());
                docs.insert(pin, (refs, doc));
            }
        }
        // The refs between the definitions read, and from the root, by `<id>@<version>`. A ref
        // to a pin that did not read is no edge: it closes no cycle. A pin of the root's id that
        // read is a cycle, the root's node.
        let loaded = &self.loaded;
        let edge = |p: &Pin| {
            docs.contains_key(p) || (p.0 == root && matches!(loaded.get(p), Some(Nested::Cycle)))
        };
        let mut ids: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
        ids.insert(
            &root,
            starts.iter().filter(|p| edge(p)).map(|p| &*p.0).collect(),
        );
        for (pin, (refs, _)) in &docs {
            let to = refs.iter().filter(|p| edge(p)).map(|p| &*p.0);
            ids.entry(&pin.0).or_default().extend(to);
        }
        let cyclic: BTreeSet<String> = cyclic(&ids).into_iter().map(str::to_string).collect();
        let (cycle, mut acyclic): (BTreeMap<_, _>, BTreeMap<_, _>) = docs
            .into_iter()
            .partition(|(pin, _)| cyclic.contains(&pin.0));
        for pin in cycle.into_keys() {
            self.loaded.insert(pin, Nested::Cycle);
        }
        // The rest form no cycle, so each loads after the pins it names, depth first.
        while let Some(first) = acyclic.keys().next().cloned() {
            let mut stack = vec![(first, 0)];
            while let Some((pin, next)) = stack.pop() {
                let Some((refs, _)) = acyclic.get(&pin) else {
                    continue;
                };
                match refs.get(next).cloned() {
                    Some(child) => {
                        stack.push((pin, next + 1));
                        stack.push((child, 0));
                    }
                    None => {
                        let (refs, doc) = acyclic.remove(&pin).expect("read");
                        let depth = self.depth(&refs);
                        self.depths.insert(pin.clone(), depth);
                        let nested = self.load(doc);
                        self.refs.insert(pin.clone(), refs);
                        self.loaded.insert(pin, nested);
                    }
                }
            }
        }
    }

    /// The document `pin` resolves to, parsed, when it is the definition pinned; otherwise
    /// None, with what it resolved to recorded.
    fn read(&mut self, pin: &Pin) -> Option<Value> {
        let outcome = match self.resolver.resolve(&pin.0, &pin.1) {
            None => Nested::Unresolved,
            Some(text) => match parse_document(&text).map(source_normalised) {
                Err(e) => {
                    let code = LoadError::from_json(e).registry_code();
                    Nested::Failed(BTreeSet::from([code]), Bounds::default())
                }
                Ok(doc) => match pin_of(&doc) {
                    Some(found) if found == pin.0 => {
                        let digest = self.digests.entry(found).or_insert_with(|| pin.1.clone());
                        self.twins |= *digest != pin.1;
                        return Some(doc);
                    }
                    found => Nested::PinMismatch(found.unwrap_or_default()),
                },
            },
        };
        self.loaded.insert(pin.clone(), outcome);
        None
    }

    /// The facts of the candidate document `pin` resolves to, parsed and in NFC as it would load,
    /// when it is the definition pinned. Read once per root load.
    /// A candidate is not loaded here, so a cycle through a slot default never recurses; step 4
    /// finds it (`slotCycle`).
    fn candidate(&mut self, pin: &Pin) -> Option<Arc<Facts>> {
        if let Some(facts) = self.candidates.get(pin) {
            return facts.clone();
        }
        let facts = (!self.resolver.exhausted())
            .then(|| self.resolver.resolve(&pin.0, &pin.1))
            .flatten()
            .and_then(|text| parse_document(&text).ok())
            .map(source_normalised)
            .filter(|doc| pin_of(doc).as_deref() == Some(&*pin.0))
            .map(|doc| Arc::new(Facts::of_document(&doc)));
        self.candidates.insert(pin.clone(), facts.clone());
        facts
    }

    /// Loads a nested document in either form, as [`crate::document::Document::load`] does,
    /// every pin it names already resolved.
    fn load(&mut self, doc: Value) -> Nested {
        match Definition::load_any(doc, self) {
            Ok((def, ..)) => Nested::Loaded(Arc::new(def)),
            Err(f) if matches!(f.errors[0], LoadError::Pending { .. }) => Nested::Pending,
            Err(f) => Nested::Failed(f.errors.codes().clone(), *f.bounds),
        }
    }
}

/// Why a slot candidate does not load.
#[derive(Debug, Clone)]
pub(super) enum NotLoaded {
    /// It is not evaluable (`spec/value-resolution.md`, Slots and nested values): the registry
    /// code `unresolved`, `pinMismatch`, or that of its first load error.
    Code(&'static str),
    /// It is valid as far as the crate checked it, and uses what the crate does not implement
    /// yet: its first such member's path and what it is.
    Unsupported { path: String, what: String },
    /// A watchdog stopped its load.
    Pending,
}

/// The slot candidates of one instance. One [`Nest`] loads them all, so each definition loads once.
pub(super) struct Candidates<'r> {
    nest: Nest<'r>,
}

impl<'r> Candidates<'r> {
    /// Candidates resolved through `resolver`, with the supplied meshes `meshes`, the root's, so
    /// one instance sees one pin list.
    pub(super) fn new(resolver: &'r dyn Resolve, meshes: &Meshes) -> Self {
        let mut nest = Nest::new(resolver);
        nest.meshes = meshes.clone();
        Self { nest }
    }

    /// The candidate `pin` names, resolved and loaded as a document on its own is, in either form;
    /// or why it does not load, which ends the evaluation. So every definition kept from the
    /// candidates before it loaded, and so did all it reaches. Whether a definition is on a cycle
    /// can still depend on the candidate that reaches it, but only where one `<id>@<version>` has
    /// two digests: then a candidate that fails or reaches a cycle loads again with nothing kept.
    pub(super) fn load(&mut self, pin: &Pin) -> Result<Arc<Definition>, NotLoaded> {
        if let Some(Nested::Loaded(def)) = self.nest.loaded.get(pin) {
            if !self.nest.twins {
                return Ok(Arc::clone(def));
            }
        }
        let loaded = self.nest.load_root(pin);
        if self.nest.twins && (loaded.is_err() || self.nest.reaches_cycle(pin)) {
            let mut alone = Self::new(self.nest.resolver, &self.nest.meshes);
            return alone.nest.load_root(pin);
        }
        loaded
    }
}

impl Nest<'_> {
    /// The definition `pin` names, loaded as the root, or as it loaded before.
    fn load_root(&mut self, pin: &Pin) -> Result<Arc<Definition>, NotLoaded> {
        if let Some(Nested::Loaded(def)) = self.loaded.get(pin) {
            return Ok(Arc::clone(def));
        }
        let Some(doc) = self.read(pin) else {
            return Err(NotLoaded::Code(match self.loaded.get(pin) {
                Some(Nested::PinMismatch(_)) => "pinMismatch",
                Some(Nested::Failed(codes, _)) => codes.first().copied().unwrap_or("load"),
                _ => "unresolved",
            }));
        };
        self.root = Some(pin.0.clone());
        let refs = ref_pins(&doc);
        let errors = match Definition::load_any(doc, self) {
            Ok((def, ..)) => {
                let def = Arc::new(def);
                self.depths.insert(pin.clone(), self.depth(&refs));
                self.refs.insert(pin.clone(), refs);
                self.loaded
                    .insert(pin.clone(), Nested::Loaded(Arc::clone(&def)));
                return Ok(def);
            }
            Err(f) => f.errors,
        };
        // A load error makes it not evaluable, whatever else it uses.
        let first = errors
            .iter()
            .find(|e| matches!(e, LoadError::Invalid { .. }))
            .or(errors.first());
        Err(match first {
            Some(LoadError::Unsupported { path, what }) => NotLoaded::Unsupported {
                path: path.clone(),
                what: what.clone(),
            },
            Some(LoadError::Pending { .. }) => NotLoaded::Pending,
            e => NotLoaded::Code(e.map_or("load", LoadError::registry_code)),
        })
    }

    /// Whether `pin`, loaded, reaches a cycle over `<id>@<version>`, whatever the digests.
    fn reaches_cycle(&self, pin: &Pin) -> bool {
        let mut ids: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
        let mut seen = BTreeSet::from([pin]);
        let mut todo = vec![pin];
        while let Some(pin) = todo.pop() {
            let to = ids.entry(&pin.0).or_default();
            for child in self.refs.get(pin).into_iter().flatten() {
                to.insert(&child.0);
                if seen.insert(child) {
                    todo.push(child);
                }
            }
        }
        !cyclic(&ids).is_empty()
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

/// The nodes of `graph` on a cycle: each member of a strongly connected component with more
/// than one member or an edge to itself, by Tarjan's algorithm, iteratively. Every node an edge
/// names is a key of `graph`.
fn cyclic<'a>(graph: &BTreeMap<&'a str, BTreeSet<&'a str>>) -> BTreeSet<&'a str> {
    let mut out = BTreeSet::new();
    let mut index: BTreeMap<&str, (usize, usize)> = BTreeMap::new();
    let mut stack: Vec<&str> = Vec::new();
    let mut on_stack: BTreeSet<&str> = BTreeSet::new();
    for &start in graph.keys() {
        if index.contains_key(start) {
            continue;
        }
        let mut calls = vec![(start, graph[start].iter())];
        index.insert(start, (index.len(), index.len()));
        stack.push(start);
        on_stack.insert(start);
        while let Some((v, edges)) = calls.last_mut() {
            let v = *v;
            if let Some(&w) = edges.next() {
                if !index.contains_key(w) {
                    index.insert(w, (index.len(), index.len()));
                    stack.push(w);
                    on_stack.insert(w);
                    calls.push((w, graph[w].iter()));
                } else if on_stack.contains(w) {
                    let i = index[w].0;
                    let low = &mut index.get_mut(v).expect("visited").1;
                    *low = (*low).min(i);
                }
                continue;
            }
            calls.pop();
            let (i, low) = index[v];
            if let Some((u, _)) = calls.last() {
                let up = &mut index.get_mut(u).expect("visited").1;
                *up = (*up).min(low);
            }
            if low == i {
                let at = stack.iter().rposition(|&n| n == v).expect("on the stack");
                let component = stack.split_off(at);
                for n in &component {
                    on_stack.remove(n);
                }
                if component.len() > 1 || graph[v].contains(v) {
                    out.extend(component);
                }
            }
        }
    }
    out
}

/// A document's `<id>@<version>`.
pub(super) fn pin_of(doc: &Value) -> Option<String> {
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

/// The pins of `doc`'s slot inputs' `default`s, in input id order.
fn default_pins(doc: &Value) -> Vec<Pin> {
    let Some(Value::Object(inputs)) = doc.get_member("inputs") else {
        return Vec::new();
    };
    inputs
        .values()
        .filter(|i| {
            i.get_member("type")
                .and_then(|t| t.get_member("slot"))
                .is_some()
        })
        .filter_map(|i| i.get_member("default").and_then(pin))
        .collect()
}

/// The pins of every `use` op in `doc`'s representations that has a well-formed `ref` and no
/// `slot`, each once, in document order. Iterative, since ops nest as deep as the document does.
fn ref_pins(doc: &Value) -> Vec<Pin> {
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    let mut todo: Vec<&Value> = doc.get_member("representations").into_iter().collect();
    while let Some(v) = todo.pop() {
        match v {
            Value::Array(items) => todo.extend(items.iter().rev()),
            Value::Object(m) => {
                // A use with both `ref` and `slot` is a load error that names no pin.
                if v.get_member("op") == Some(&Value::String("use".into()))
                    && !m.contains_key("slot")
                {
                    let pin = m.get("ref").and_then(pin);
                    out.extend(pin.filter(|pin| seen.insert(pin.clone())));
                }
                todo.extend(m.values().rev());
            }
            _ => {}
        }
    }
    out
}
