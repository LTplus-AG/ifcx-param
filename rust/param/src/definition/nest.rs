// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Nested definitions (`spec/ops.md`, `use`): each definition a document's `use` ops pin by
//! `ref`, resolved through the caller's [`Resolve`] and loaded before the document that uses it.
//! One root load resolves and loads each pin once, however many sites and documents use it, and
//! holds it once. The same goes for each lookup package their tables pin. A walk over the pins
//! finds the cycles first (`spec/limits.md`, The static recurrence), then the definitions load from
//! the leaves up, so loading never recurses and what a pin resolves to does not depend on where it
//! is used.

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use super::cost::Bounds;
use super::slot::Facts;
use super::table::Pinned;
use super::{coded, normalise_source, Definition, LoadError, Member, Meshes};
use crate::hash::{digest, value_digest};
use crate::jcs::{parse_document, Value};

/// Finds the definition documents a `use` pins by `ref` (`spec/evaluation.md`, step 2).
///
/// Checking the digest and the pin list is the resolver's: a document it returns is loaded as
/// the one pinned, and must be the one that has the digest. Once a load has read the document of a
/// digest, it may take a later pin of that digest to name the same document, whatever text the
/// resolver returns. A closure `Fn(&str, &str) -> Option<String>` is a resolver, with no supplied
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
    /// memory: a watchdog (`spec/limits.md`, Watchdogs). Its first `true` leaves the document or the
    /// instance pending, whatever it would answer later in that load or evaluation. Asked before each op,
    /// expression, table row and nested document, so it must be fast. `false`, the default, sets
    /// no watchdog.
    fn exhausted(&self) -> bool {
        false
    }
}

/// The caller's resolver for one load or evaluation. What stops on a watchdog asks here, so its first
/// `true` holds until the end: a caller that measures memory has room again once the stopped work is
/// dropped, and a later `false` would let what is left of that work pass as whole.
pub(crate) struct Host<'r> {
    resolver: &'r dyn Resolve,
    stopped: Cell<bool>,
}

impl<'r> Host<'r> {
    pub(crate) fn new(resolver: &'r dyn Resolve) -> Self {
        Self {
            resolver,
            stopped: Cell::new(false),
        }
    }

    /// As [`Resolve::exhausted`], and true from its first `true` on.
    pub(super) fn exhausted(&self) -> bool {
        if !self.stopped.get() {
            self.stopped.set(self.resolver.exhausted());
        }
        self.stopped.get()
    }

    /// As [`Resolve::resolve`].
    pub(super) fn resolve(&self, definition: &str, digest: &str) -> Option<String> {
        self.resolver.resolve(definition, digest)
    }

    /// As [`Resolve::meshes`].
    fn meshes(&self) -> Option<&Meshes> {
        self.resolver.meshes()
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
    /// The document found has this other `<id>@<version>`, cut as [`Named::shown`] is.
    PinMismatch(Arc<str>),
    /// The definition is on a cycle of refs: a chain of them returns to it.
    Cycle,
    /// A watchdog stopped its load, which leaves the definition that uses it pending.
    Pending,
}

/// A pin and its digest.
pub(super) type Pin = (String, String);

/// What the pins of one document resolved to, and its Depth(d) (`spec/limits.md`, The static
/// recurrence): 0 without uses and elements, otherwise the greatest 1 + Depth(d′) over its uses, at any
/// depth of its ops, each element around one and each element itself counting 1. Depth is read off the pins, so it is known whether or not each nested
/// definition loads.
#[derive(Debug, Clone, Default)]
pub(super) struct Prepared {
    /// The lookup package each table pins, by the table's name, or its error at that table.
    pub(super) packages: BTreeMap<String, Result<Arc<Pinned>, LoadError>>,
    pub(super) uses: BTreeMap<Pin, Nested>,
    pub(super) depth: u32,
    /// How deep its elements nest.
    pub(super) elements: u32,
    /// The facts of the candidate document each slot `default` pins, read without loading it, or None
    /// when it does not resolve to the definition pinned. The load checks of a slot default read them.
    pub(super) candidates: BTreeMap<Pin, Option<Arc<Facts>>>,
    /// The resolver's supplied meshes.
    pub(super) meshes: Meshes,
}

/// The `<id>@<version>` of a document.
#[derive(Debug, Clone)]
struct Named {
    /// `None` when it has no id or no version.
    pin: Option<String>,
    /// As a message quotes it, cut, and one for every pin that finds the document.
    shown: Arc<str>,
}

impl Named {
    fn of(doc: &Value) -> Self {
        let pin = pin_of(doc);
        let mut shown = pin.clone().unwrap_or_default();
        super::report::cut(&mut shown, 0);
        Self {
            pin,
            shown: shown.into(),
        }
    }

    /// Whether it is the `<id>@<version>` of `pin`.
    fn is(&self, pin: &Pin) -> bool {
        self.pin.as_deref() == Some(&*pin.0)
    }
}

/// What a root load keeps of the documents it read, none of which depends on who pins them. By
/// digest once a resolver gave the document of that digest, whatever name a later pin has.
#[derive(Default)]
struct Held {
    /// The name of each document a `use` or a slot `default` pins, by its digest, or the code it does
    /// not parse with.
    names: BTreeMap<String, Result<Named, &'static str>>,
    /// The lookup packages, each checked as far as no definition matters, or its error, at the
    /// empty path.
    packages: BTreeMap<Pin, Result<Arc<Pinned>, LoadError>>,
    /// Those by digest.
    documents: BTreeMap<String, Result<Arc<Pinned>, LoadError>>,
    /// The documents `names` was no help for, which were parsed.
    #[cfg(test)]
    parsed: usize,
}

/// The nested definitions of one root load.
pub(crate) struct Nest<'r> {
    pub(super) resolver: &'r Host<'r>,
    loaded: BTreeMap<Pin, Nested>,
    /// Depth(d) of each pin read and not on a cycle.
    depths: BTreeMap<Pin, u32>,
    /// The root's `<id>@<version>`, once its load prepares.
    root: Option<String>,
    /// The facts of each slot default's candidate read so far.
    candidates: BTreeMap<Pin, Option<Arc<Facts>>>,
    held: Held,
    /// The pins each definition loaded names.
    refs: Refs,
    /// A digest read under each `<id>@<version>`.
    digests: BTreeMap<String, String>,
    /// Whether one `<id>@<version>` was read under two digests.
    twins: bool,
    meshes: Meshes,
}

impl<'r> Nest<'r> {
    pub(crate) fn new(resolver: &'r Host<'r>) -> Self {
        Self {
            resolver,
            loaded: BTreeMap::new(),
            depths: BTreeMap::new(),
            root: None,
            candidates: BTreeMap::new(),
            held: Held::default(),
            refs: Refs::default(),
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
        let refs = Uses::of(doc);
        let new: Vec<Pin> = (refs.pins)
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
                    let package = self.package((pin.clone(), digest.clone()), doc);
                    packages.insert(name.clone(), package.map_err(|e| e.below(&path)));
                }
            }
        }
        Prepared {
            packages,
            meshes: self.meshes.clone(),
            candidates,
            depth: self.depth(&refs),
            elements: refs.elements,
            uses: (refs.pins)
                .into_iter()
                .map(|pin| {
                    let nested = self.loaded[&pin].clone();
                    (pin, nested)
                })
                .collect(),
        }
    }

    /// The lookup package `pin` names, for a table of `doc`. Read and checked once per root load.
    /// An error is at its path in the package, the empty one for the package itself.
    fn package(&mut self, pin: Pin, doc: &Value) -> Result<Arc<Pinned>, LoadError> {
        if self.resolver.exhausted() {
            let path = String::new();
            return Err(LoadError::Pending { path });
        }
        let package = match self.held.packages.get(&pin) {
            Some(known) => known.clone(),
            None => {
                let read = self.read_package(&pin);
                if !matches!(read, Err(LoadError::Pending { .. })) {
                    self.held.packages.insert(pin, read.clone());
                }
                read
            }
        }?;
        package.is_for(doc)?;
        Ok(package)
    }

    fn read_package(&mut self, pin: &Pin) -> Result<Arc<Pinned>, LoadError> {
        let error = |code| coded(code, "", &*pin.0);
        let text = self.resolver.resolve(&pin.0, &pin.1);
        let text = text.ok_or_else(|| error("unresolved"))?;
        let package = match self.held.documents.get(&pin.1) {
            Some(known) => known.clone(),
            None => {
                let (read, own) = Pinned::read(self.resolver, &text, &pin.1);
                let read = read.map(Arc::new);
                if own && !matches!(read, Err(LoadError::Pending { .. })) {
                    let digest = pin.1.clone();
                    self.held.documents.insert(digest, read.clone());
                }
                read
            }
        }?;
        match package.pin == pin.0 {
            true => Ok(package),
            false => Err(error("pinMismatch")),
        }
    }

    /// Depth(d) of a document that names `refs`, as deep as it can be measured: a pin on a
    /// cycle, reported where it is named, or one that resolved to no definition counts as a
    /// definition without uses, so a cycle hides no chain past `limitUseDepth`.
    fn depth(&self, refs: &Uses) -> u32 {
        let below = |pin: &Pin| self.depths.get(pin).copied().unwrap_or(0);
        let uses = refs.pins.iter().zip(&refs.levels);
        let uses = uses.map(|(pin, level)| below(pin).saturating_add(*level));
        uses.max().unwrap_or(0).max(refs.elements)
    }

    /// Resolves and parses every pin reachable from `starts` that is not loaded yet, each once.
    /// Then each pin whose `<id>@<version>` is on a cycle of refs is one: a cycle is found over
    /// `<id>@<version>`, whatever the digests, with the root a definition like the others. Then
    /// the other pins load, each after the pins it names. A pin that does not read keeps what it
    /// resolved to (`unresolved`, `pinMismatch`, its parse error) even when its `<id>@<version>`
    /// is on a cycle, since that says more. Iterative, and no outcome depends on the order the
    /// pins are reached in, as long as the resolver returns the document of each digest
    /// ([`Resolve`]).
    fn walk(&mut self, starts: Vec<Pin>) {
        let root = self.root.clone().unwrap_or_default();
        let mut docs: BTreeMap<Pin, (Uses, Value)> = BTreeMap::new();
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
                let refs = Uses::of(&doc);
                todo.extend(refs.pins.iter().rev().cloned());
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
            let to = refs.pins.iter().filter(|p| edge(p)).map(|p| &*p.0);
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
                match refs.pins.get(next).cloned() {
                    Some(child) => {
                        stack.push((pin, next + 1));
                        stack.push((child, 0));
                    }
                    None => {
                        let (refs, doc) = acyclic.remove(&pin).expect("read");
                        let depth = self.depth(&refs);
                        self.depths.insert(pin.clone(), depth);
                        let nested = self.load(doc);
                        self.refs.insert(&pin, &refs.pins);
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
            Some(text) => match self.document(pin, &text) {
                Ok(doc) => {
                    let digest = self.digests.entry(pin.0.clone());
                    self.twins |= *digest.or_insert_with(|| pin.1.clone()) != pin.1;
                    return Some(doc);
                }
                Err(outcome) => outcome,
            },
        };
        self.loaded.insert(pin.clone(), outcome);
        None
    }

    /// The document in `text`, which the resolver gave for `pin`, parsed and in NFC as it would
    /// load, when it is the definition pinned; otherwise what the pin resolved to. A pin whose
    /// digest is known is checked against the name kept for it.
    fn document(&mut self, pin: &Pin, text: &str) -> Result<Value, Nested> {
        let failed = |code| Nested::Failed(BTreeSet::from([code]), Bounds::default());
        match self.held.names.get(&pin.1) {
            Some(Err(code)) => return Err(failed(*code)),
            Some(Ok(name)) if !name.is(pin) => {
                return Err(Nested::PinMismatch(Arc::clone(&name.shown)))
            }
            _ => {}
        }
        #[cfg(test)]
        {
            self.held.parsed += 1;
        }
        let parsed = parse_document(text).map_err(|e| LoadError::from_json(e).registry_code());
        // Checking the digest is the resolver's, and one that gives another document is no witness
        // for the next pin.
        let own = digest(text.as_bytes()) == pin.1
            || matches!(&parsed, Ok(doc) if value_digest(doc).as_deref() == Ok(&*pin.1));
        let parsed = parsed.map(source_normalised);
        let name = parsed.as_ref().map(Named::of).map_err(|code| *code);
        if own {
            self.held.names.insert(pin.1.clone(), name.clone());
        }
        match (parsed, name) {
            (Ok(doc), Ok(name)) if name.is(pin) => Ok(doc),
            (_, Ok(name)) => Err(Nested::PinMismatch(name.shown)),
            (_, Err(code)) => Err(failed(code)),
        }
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
            .and_then(|text| self.document(pin, &text).ok())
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
    pub(super) fn new(resolver: &'r Host<'r>, meshes: &Meshes) -> Self {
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
        if !self.nest.twins {
            return loaded;
        }
        let resolver = self.nest.resolver;
        let cycle = match loaded {
            Ok(_) => self.nest.refs.reaches_cycle(pin, || resolver.exhausted()),
            Err(_) => Some(true),
        };
        let Some(cycle) = cycle else {
            return Err(NotLoaded::Pending);
        };
        if cycle {
            let mut alone = Self::new(self.nest.resolver, &self.nest.meshes);
            std::mem::swap(&mut alone.nest.held, &mut self.nest.held);
            let loaded = alone.nest.load_root(pin);
            std::mem::swap(&mut alone.nest.held, &mut self.nest.held);
            return loaded;
        }
        loaded
    }
}

/// What the candidates that the slot cells of a table's rows name declare. Each is read once, and
/// none loads.
#[derive(Default)]
pub(super) struct Declared {
    read: BTreeMap<Pin, Result<Arc<Facts>, NotLoaded>>,
    held: Held,
}

impl Declared {
    /// What the candidate `pin` names declares, or why it is not read.
    pub(super) fn of(&mut self, pin: &Pin, host: &Host<'_>) -> Result<Arc<Facts>, NotLoaded> {
        if let Some(known) = self.read.get(pin) {
            return known.clone();
        }
        if host.exhausted() {
            return Err(NotLoaded::Pending);
        }
        let mut nest = Nest::new(host);
        std::mem::swap(&mut nest.held, &mut self.held);
        let read = match nest.read(pin) {
            Some(doc) => Ok(Arc::new(Facts::of_document(&doc))),
            None => Err(nest.unread(pin)),
        };
        std::mem::swap(&mut nest.held, &mut self.held);
        self.read.insert(pin.clone(), read.clone());
        read
    }
}

impl Nest<'_> {
    /// Why [`Nest::read`] gave no document for `pin`.
    fn unread(&self, pin: &Pin) -> NotLoaded {
        NotLoaded::Code(match self.loaded.get(pin) {
            Some(Nested::PinMismatch(_)) => "pinMismatch",
            Some(Nested::Failed(codes, _)) => codes.first().copied().unwrap_or("load"),
            _ => "unresolved",
        })
    }

    /// The definition `pin` names, loaded as the root, or as it loaded before.
    fn load_root(&mut self, pin: &Pin) -> Result<Arc<Definition>, NotLoaded> {
        if let Some(Nested::Loaded(def)) = self.loaded.get(pin) {
            return Ok(Arc::clone(def));
        }
        let Some(doc) = self.read(pin) else {
            return Err(self.unread(pin));
        };
        self.root = Some(pin.0.clone());
        let refs = Uses::of(&doc);
        let errors = match Definition::load_any(doc, self) {
            Ok((def, ..)) => {
                let def = Arc::new(def);
                self.depths.insert(pin.clone(), self.depth(&refs));
                self.refs.insert(pin, &refs.pins);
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
}

/// The refs between the definitions loaded, each pin and each `<id>@<version>` by a number, since
/// where one has two digests every candidate goes over all the refs below it.
#[derive(Default)]
struct Refs {
    pins: BTreeMap<Pin, usize>,
    names: BTreeMap<String, usize>,
    /// The number of its `<id>@<version>` and the pins it names, for each pin; none until it loads.
    of: Vec<(usize, Vec<usize>)>,
}

impl Refs {
    fn number(&mut self, pin: &Pin) -> usize {
        if let Some(&n) = self.pins.get(pin) {
            return n;
        }
        let next = self.names.len();
        let name = *self.names.entry(pin.0.clone()).or_insert(next);
        self.pins.insert(pin.clone(), self.of.len());
        self.of.push((name, Vec::new()));
        self.of.len() - 1
    }

    fn insert(&mut self, pin: &Pin, refs: &[Pin]) {
        let to = refs.iter().map(|p| self.number(p)).collect();
        let n = self.number(pin);
        self.of[n].1 = to;
    }

    /// Whether `pin`, loaded, reaches a cycle over `<id>@<version>`, whatever the digests, or None
    /// when `stopped`, asked at each definition, says to stop.
    fn reaches_cycle(&self, pin: &Pin, stopped: impl Fn() -> bool) -> Option<bool> {
        let start = self.pins[pin];
        // The pins reached of each `<id>@<version>`, and the refs that lead to it.
        let mut pins: Vec<Vec<usize>> = vec![Vec::new(); self.names.len()];
        let mut into = vec![0usize; self.names.len()];
        let mut seen = vec![false; self.of.len()];
        seen[start] = true;
        let mut todo = vec![start];
        while let Some(n) = todo.pop() {
            if stopped() {
                return None;
            }
            let (name, refs) = &self.of[n];
            pins[*name].push(n);
            for &c in refs {
                into[self.of[c].0] += 1;
                if !std::mem::replace(&mut seen[c], true) {
                    todo.push(c);
                }
            }
        }
        // Takes away each one that no ref leads to any more, the first being `pin`'s. Those on a
        // cycle, and those below one, stay.
        let mut left = pins.iter().filter(|p| !p.is_empty()).count();
        let first = self.of[start].0;
        let mut free: Vec<usize> = (into[first] == 0).then_some(first).into_iter().collect();
        while let Some(name) = free.pop() {
            left -= 1;
            for &n in &pins[name] {
                if stopped() {
                    return None;
                }
                for &c in &self.of[n].1 {
                    let to = self.of[c].0;
                    into[to] -= 1;
                    if into[to] == 0 {
                        free.push(to);
                    }
                }
            }
        }
        Some(left > 0)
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

/// What the ops of a document name.
#[derive(Default)]
struct Uses {
    /// The pins of every `use` op that has a well-formed `ref` and no `slot`, each once, in document
    /// order.
    pins: Vec<Pin>,
    /// For each, the most elements around a use of it, and 1 for the use.
    levels: Vec<u32>,
    /// How deep its elements nest.
    elements: u32,
}

impl Uses {
    /// Those of `doc`. Iterative, since ops nest as deep as the document does.
    fn of(doc: &Value) -> Self {
        let mut uses = Self::default();
        let mut seen: BTreeMap<Pin, usize> = BTreeMap::new();
        let reps = doc.get_member("representations");
        let mut todo: Vec<(&Value, u32)> = reps.into_iter().map(|v| (v, 0)).collect();
        while let Some((v, around)) = todo.pop() {
            match v {
                Value::Array(items) => todo.extend(items.iter().rev().map(|v| (v, around))),
                Value::Object(m) => {
                    let op = match m.get("op") {
                        Some(Value::String(op)) => op.as_str(),
                        _ => "",
                    };
                    // A use with both `ref` and `slot` is a load error that names no pin.
                    if op == "use" && !m.contains_key("slot") {
                        if let Some(pin) = m.get("ref").and_then(pin) {
                            let at = *seen.entry(pin).or_insert_with_key(|pin| {
                                uses.pins.push(pin.clone());
                                uses.levels.push(0);
                                uses.pins.len() - 1
                            });
                            uses.levels[at] = uses.levels[at].max(around + 1);
                        }
                    }
                    let inside = around + u32::from(op == "element");
                    uses.elements = uses.elements.max(inside);
                    todo.extend(m.values().rev().map(|v| (v, inside)));
                }
                _ => {}
            }
        }
        uses
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jcs::{canonical_string, parse};

    /// A document that pins `text` by its digest under each of `names`, in a `use` op and as a slot
    /// `default`.
    fn pinning(names: &[String], text: &str) -> Value {
        let pins: Vec<String> = names
            .iter()
            .map(|name| {
                let digest = digest(text.as_bytes());
                format!(r#"{{"definition": "{name}", "digest": "{digest}"}}"#)
            })
            .collect();
        let uses: Vec<String> = pins
            .iter()
            .map(|pin| format!(r#"{{"op": "use", "ref": {pin}}}"#))
            .collect();
        let inputs: Vec<String> = pins
            .iter()
            .enumerate()
            .map(|(i, pin)| format!(r#""s{i}": {{"type": {{"slot": {{}}}}, "default": {pin}}}"#))
            .collect();
        let doc = format!(
            r#"{{"id": "example.org/root", "version": "1.0.0", "inputs": {{{}}},
            "representations": [{{"ops": [{}]}}]}}"#,
            inputs.join(", "),
            uses.join(", ")
        );
        parse(&doc).expect("test JSON")
    }

    /// One document pinned under many names is parsed for the name it has, in the walk and as a
    /// candidate, and once more when another name comes first.
    #[test]
    fn a_document_pinned_under_many_names_is_not_parsed_for_each() {
        let child = r#"{"form": "canonical", "kind": "definition", "id": "example.org/child",
            "version": "1.0.0", "language": "ifcx-param/1.0"}"#;
        let child = canonical_string(&parse(child).expect("test JSON")).expect("finite");
        let own = "example.org/child@1.0.0";
        let mut names: Vec<String> = (0..200)
            .map(|i| format!("example.org/a{i}@1.0.0"))
            .collect();
        // The walk takes the last first, so another name comes before it there.
        names.insert(0, own.to_string());
        let resolved = std::cell::Cell::new(0);
        let resolver = |_: &str, _: &str| {
            resolved.set(resolved.get() + 1);
            Some(child.clone())
        };
        let host = Host::new(&resolver);
        let mut nest = Nest::new(&host);
        let prepared = nest.prepare(&pinning(&names, &child));
        assert_eq!(nest.held.parsed, 3);
        // Each pin asks the resolver once in the walk and once as a candidate, as before.
        assert_eq!(resolved.get(), 2 * names.len());
        assert_eq!(prepared.uses.len(), names.len());
        for ((name, _), nested) in &prepared.uses {
            match nested {
                Nested::PinMismatch(found) => assert!(name != own && &**found == own, "{name}"),
                _ => assert_eq!(name, own),
            }
        }
        for ((name, _), facts) in &prepared.candidates {
            assert_eq!(facts.is_some(), name == own, "{name}");
        }

        // Text that does not parse fails alike under each name.
        let resolver = |_: &str, _: &str| Some("[".to_string());
        let host = Host::new(&resolver);
        let mut nest = Nest::new(&host);
        let prepared = nest.prepare(&pinning(&names, "["));
        assert_eq!(nest.held.parsed, 1);
        let failed = |n: &Nested| matches!(n, Nested::Failed(codes, _) if codes.contains("load"));
        assert!(prepared.uses.values().all(failed));

        // A document that is not the one of the digest says nothing of the next pin.
        let host = Host::new(&resolver);
        let mut nest = Nest::new(&host);
        nest.prepare(&pinning(&names, "other"));
        assert_eq!(nest.held.parsed, 2 * names.len());
    }

    /// The name of the document found is held once, and cut.
    #[test]
    fn a_long_name_is_not_kept_for_each_pin_that_finds_it() {
        let child = format!(
            r#"{{"id":"example.org/{}","version":"1.0.0"}}"#,
            "x".repeat(1_000_000)
        );
        let names: Vec<String> = (0..200)
            .map(|i| format!("example.org/a{i}@1.0.0"))
            .collect();
        let resolver = |_: &str, _: &str| Some(child.clone());
        let host = Host::new(&resolver);
        let mut nest = Nest::new(&host);
        let prepared = nest.prepare(&pinning(&names, &child));
        let found: Vec<&Arc<str>> = [&prepared.uses, &nest.loaded]
            .into_iter()
            .flat_map(BTreeMap::values)
            .map(|nested| match nested {
                Nested::PinMismatch(found) => found,
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(found.len(), 2 * names.len());
        assert!(found.iter().all(|name| Arc::ptr_eq(name, found[0])));
        assert!(found[0].starts_with("example.org/xxx") && found[0].len() < 5_000);
    }

    /// A pin without a name is not that of a document without one.
    #[test]
    fn an_empty_pin_names_no_document() {
        for child in ["{}", r#"{"version":"1.0.0"}"#] {
            let resolver = |_: &str, _: &str| Some(child.to_string());
            let host = Host::new(&resolver);
            let mut nest = Nest::new(&host);
            let prepared = nest.prepare(&pinning(&[String::new()], child));
            let nested: Vec<&Nested> = prepared.uses.values().collect();
            assert!(matches!(nested[..], [Nested::PinMismatch(_)]), "{nested:?}");
        }
    }

    /// A candidate that loads again with nothing kept still knows the documents read before, and
    /// so do the candidates after it.
    #[test]
    fn a_candidate_that_loads_again_reads_no_package_again() {
        let pin = |name: &str, digit: &str| {
            let digest = digit.repeat(64);
            format!(r#"{{"definition": "example.org/{name}@1.0.0", "digest": "sha256-{digest}"}}"#)
        };
        // One id and version under two digests, and a package found nowhere, so it does not load.
        let candidate = |name: &str| {
            format!(
                r#"{{"form": "source", "kind": "definition", "id": "example.org/{name}",
                "version": "1.0.0", "language": "ifcx-param/1.0", "class": "IfcWall", "inputs": {{}},
                "tables": {{"t": {{"package": "example.org/sizes@1.0.0", "digest": "sha256-{}"}}}},
                "representations": [{{"identifier": "Body", "ops": [
                    {{"op": "use", "id": "a", "ref": {}}}, {{"op": "use", "id": "b", "ref": {}}}]}}]}}"#,
                "0".repeat(64),
                pin("leaf", "1"),
                pin("leaf", "2")
            )
        };
        let (packages, leaves) = (std::cell::Cell::new(0), std::cell::Cell::new(0));
        let resolver = |name: &str, _: &str| match name {
            "example.org/sizes@1.0.0" => {
                packages.set(packages.get() + 1);
                None
            }
            "example.org/leaf@1.0.0" => {
                leaves.set(leaves.get() + 1);
                Some(r#"{"id": "example.org/leaf", "version": "1.0.0"}"#.to_string())
            }
            _ => Some(candidate(
                name.strip_prefix("example.org/")?.strip_suffix("@1.0.0")?,
            )),
        };
        let host = Host::new(&resolver);
        let mut candidates = Candidates::new(&host, &Meshes::default());
        for name in ["one", "two"] {
            let pin = (format!("example.org/{name}@1.0.0"), String::new());
            candidates.load(&pin).expect_err("no package");
        }
        assert!(candidates.nest.twins);
        // Twice for the first two, then twice for each candidate that loads again.
        assert_eq!(leaves.get(), 6);
        assert_eq!(packages.get(), 1);
    }

    fn pin(name: &str, digest: &str) -> Pin {
        (name.into(), digest.into())
    }

    /// A cycle over `<id>@<version>` is found where a candidate reaches both digests of `x`, and by no
    /// candidate that reaches one, though both are loaded.
    #[test]
    fn a_cycle_through_two_digests_is_of_the_candidates_that_reach_both() {
        let (x1, x2, y) = (pin("x", "1"), pin("x", "2"), pin("y", "1"));
        let mut refs = Refs::default();
        refs.insert(&x1, &[]);
        refs.insert(&y, std::slice::from_ref(&x1));
        refs.insert(&x2, std::slice::from_ref(&y));
        refs.insert(&pin("one", "1"), &[y.clone(), x1.clone()]);
        refs.insert(&pin("both", "1"), &[y, x2.clone()]);
        let reaches = |pin: &Pin| refs.reaches_cycle(pin, || false);
        assert_eq!(reaches(&x1), Some(false));
        assert_eq!(reaches(&pin("one", "1")), Some(false));
        assert_eq!(reaches(&x2), Some(true));
        assert_eq!(reaches(&pin("both", "1")), Some(true));
        assert_eq!(refs.reaches_cycle(&x1, || true), None);
    }
}
