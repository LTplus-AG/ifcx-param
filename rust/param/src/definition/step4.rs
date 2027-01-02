// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Step 4 for slots (`spec/evaluation.md`, Canonical order; `spec/limits.md`, Nodes in step 4). A
//! node is a definition with the slot values in effect for its slot inputs: the instance's own at
//! the root, a slot value's `values` for a candidate, and otherwise each slot input's `default`.
//! The walk reaches every node the expansion can reach, every branch included, loads each
//! definition once, and runs the carrier checks of every slot value in effect. Every walk goes over
//! the ops of each node, so `limitUseCount` bounds the nodes and `limitNodeOps` what they hold,
//! before a node is added. Then, over the nodes,
//! `slotCycle` and the per-instance charges `limitUseDepth`, `limitUseCount`, `limitSlotBytes`,
//! `limitCost` and `limitBooleanDepth`, counted with the candidates in effect. Iterative
//! throughout, since a chain of candidates can be as long as the resolver makes it.

use std::cell::OnceCell;
use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Deref;
use std::rc::Rc;
use std::sync::Arc;

use super::body_key::{self, Paths, Slots};
use super::boolean;
use super::cost::{self, Bounds};
use super::eval::{under, Failure, ValidationError};
use super::file::{self, FileMeter};
use super::nest::{self, Candidates, Host, NotLoaded, Pin};
use super::slot::{self, Facts, SlotValue};
use super::{element, token, Definition, OpKind, Solid, Target};
use crate::expr::NodeKind;
use crate::jcs::{canonical_string, Length, Value};

/// A node's definition: the root, borrowed, or one a `use` or slot value reaches.
#[derive(Clone)]
enum Held<'d> {
    Root(&'d Definition),
    Shared(Arc<Definition>),
}

impl Deref for Held<'_> {
    type Target = Definition;

    fn deref(&self) -> &Definition {
        match self {
            Held::Root(d) => d,
            Held::Shared(d) => d,
        }
    }
}

/// Where a slot value in effect sits, when a diagnostic can name it.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Origin {
    /// Given to the instance: the slot input that holds it and the JSON Pointer to it within
    /// that input's value, empty for the value itself.
    Given { input: String, pointer: String },
    /// In a `default` of the definition evaluated: the field path of the member.
    Default { path: String },
}

impl Origin {
    /// The origin of member `k` of this slot value's `values`.
    pub(super) fn member(&self, k: &str) -> Origin {
        match self {
            Origin::Given { input, pointer } => Origin::Given {
                input: input.clone(),
                pointer: format!("{pointer}/values/{}", token(k)),
            },
            Origin::Default { path } => Origin::Default {
                path: format!("{path}/values/{}", token(k)),
            },
        }
    }

    /// The instance's slot key that holds the value.
    fn key(&self) -> Option<&str> {
        match self {
            Origin::Given { input, .. } => Some(input),
            Origin::Default { .. } => None,
        }
    }
}

/// An origin, held once with the number that tells it from the others.
struct Place {
    origin: Origin,
    number: usize,
}

/// A slot value, held once for all the nodes it is in effect on.
#[derive(Clone)]
struct Passed {
    value: Rc<SlotValue>,
    /// A number that equal slot values have in common; none for one too deep to write, which is
    /// like no other.
    same: Option<usize>,
    /// What [`SlotValue::read`] gives, once a use places it.
    read: Rc<OnceCell<slot::Read>>,
}

/// A slot value set from above with its origin; `None` for a value that is not a slot value,
/// which its holder's checks report and which leaves the slot unset.
type Given = (Option<Passed>, Option<Rc<Place>>);

/// The slot values set from above on a node, by slot input, held once for all the nodes that one
/// slot value sets them on.
type Set = Rc<BTreeMap<String, Given>>;

/// What tells one node from another (`spec/limits.md`, Nodes in step 4): the number of its
/// definition, its key, and the numbers of the slot value and the origin of each of [`Set`].
type Index = (
    usize,
    Option<String>,
    Vec<(String, Option<usize>, Option<usize>)>,
);

struct Node<'d> {
    def: Held<'d>,
    /// The node it was reached from first, and the step from there; none at the root. A path is
    /// written only for a diagnostic, since it can be long.
    from: Option<(usize, Step)>,
    /// The instance's slot key whose value selects this candidate, when one does.
    key: Option<String>,
    /// The slot values set from above, by slot input: none for a definition a `use` reaches by
    /// `ref`, which reads its defaults.
    given: Set,
    /// The node each `use` op reaches, by graph slot; a slot use whose slot is unset reaches
    /// none.
    uses: BTreeMap<usize, usize>,
    /// The slot value in effect for each slot input that is set, with its origin, which step 6
    /// reads when it expands a use of the slot, and its candidate's node.
    slots: BTreeMap<String, (Passed, Option<Rc<Place>>, usize)>,
    /// Those of `slots` that `given` set, in id order.
    set: Vec<String>,
}

/// A step of a slot path (`spec/hashes-records.md`, H6).
#[derive(Clone, Copy)]
enum Step {
    /// To the candidate of the slot input at this place of the definition's inputs: `frame.`.
    Slot(usize),
    /// Through the `use` by `ref` in this graph slot: `leaf/`.
    Use(usize),
}

/// A use of a node: its graph slot and the node it reaches.
type Edge = (usize, usize);

/// The most that the slot values an instance gives, those nested in them included, times the ops
/// `limitNodeOps` counts may be for a failed charge to name a slot key (`spec/evaluation.md`,
/// Diagnostics), which bounds the work of finding it.
const MAX_NAMED: u64 = 1_000_000;

/// The nodes of one instance, the root first.
pub(super) struct Nodes<'d> {
    nodes: Vec<Node<'d>>,
    /// The slot values the instance gives, those nested in them included.
    given: u64,
    /// What `limitNodeOps` counts.
    ops: u64,
}

/// Walks the nodes from `root`, whose instance gives `given`. Fails with the first candidate,
/// in walk order, that does not resolve, resolves to another definition or fails to load, or
/// with the first failed load check of a slot `default` found once its candidate loads (both
/// kind `load`), or with a candidate that is unsupported (`Failure::Unsupported` at its member
/// under the slot path). Otherwise returns the nodes and the validation errors of the carrier
/// checks of the instance's own slot values, `given` by slot input (`None` for a value that is
/// not a slot value, which resolution reports), each on the input that holds it.
pub(super) fn walk<'d>(
    root: &'d Definition,
    given: BTreeMap<String, Option<SlotValue>>,
    resolver: &Host<'_>,
) -> Result<(Nodes<'d>, Vec<ValidationError>), Failure> {
    let mut w = Walker {
        resolver,
        loads: Candidates::new(resolver, &root.meshes),
        nodes: Vec::new(),
        ops: 0,
        index: BTreeMap::new(),
        definitions: BTreeMap::new(),
        addresses: BTreeMap::new(),
        candidates: BTreeMap::new(),
        errors: Vec::new(),
        found: BTreeMap::new(),
        same: BTreeMap::new(),
        places: BTreeMap::new(),
        defaults: BTreeMap::new(),
        nested: BTreeMap::new(),
        members: BTreeMap::new(),
        checked: BTreeSet::new(),
        lacks: BTreeMap::new(),
        compared: slot::Compared::new(),
    };
    let given = given
        .into_iter()
        .map(|(id, value)| {
            let origin = Origin::Given {
                input: id.clone(),
                pointer: String::new(),
            };
            (id, (value.map(|v| w.pass(v)), Some(w.place(origin))))
        })
        .collect();
    w.node(Held::Root(root), None, None, Rc::new(given))?;
    let mut next = 0;
    while next < w.nodes.len() {
        w.expand(next)?;
        next += 1;
    }
    // Without an error each is a slot value for a slot input, and the walk has met them all.
    let given = |origin: &&Origin| matches!(origin, Origin::Given { .. });
    let given = w.places.keys().filter(given).count() as u64;
    let (nodes, ops) = (w.nodes, w.ops);
    Ok((Nodes { nodes, given, ops }, w.errors))
}

/// A loaded candidate and the facts its carrier checks read.
type Candidate = (Arc<Definition>, Rc<Facts>);

struct Walker<'d, 'r> {
    resolver: &'r Host<'r>,
    /// The definitions of the candidates.
    loads: Candidates<'r>,
    nodes: Vec<Node<'d>>,
    /// What `limitNodeOps` counts, over `nodes`.
    ops: u64,
    /// Each node by what tells it from another, so a node reached again is expanded once.
    index: BTreeMap<Index, usize>,
    /// The number of each definition, by its `<id>@<version>` and its digest: the root and its
    /// candidates each load what they use, so one definition can stand at two addresses.
    definitions: BTreeMap<(String, String), usize>,
    /// The number and the [`size`] of the definition at each address.
    addresses: BTreeMap<usize, (usize, u64)>,
    /// Each candidate loaded so far, with the facts its carrier checks read, or why it does not
    /// load.
    candidates: BTreeMap<Pin, Result<Candidate, NotLoaded>>,
    /// The validation errors, in the order found.
    errors: Vec<ValidationError>,
    /// The place in `errors` of each, by its input, its pointer and the length of the part of
    /// the pointer that names the given value whose check found it.
    found: BTreeMap<(String, Option<String>, usize), usize>,
    /// The number of each slot value, by its canonical key ([`Passed::same`]).
    same: BTreeMap<String, usize>,
    places: BTreeMap<Origin, Rc<Place>>,
    /// Each slot `default` met so far, by its address in its definition.
    defaults: BTreeMap<usize, Passed>,
    /// What each slot value sets on its candidate's slot inputs, by its number and that of its
    /// origin.
    nested: BTreeMap<(usize, Option<usize>), Set>,
    /// What [`slot::members`] finds in each slot value, by its number.
    members: BTreeMap<usize, Rc<BTreeMap<String, slot::Code>>>,
    /// The carrier checks done: the number of the definition, the slot input, and the numbers of
    /// the slot value in effect and of its origin.
    checked: BTreeSet<(usize, String, usize, Option<usize>)>,
    /// What [`slot::lacks_member`] says, by the number of the definition, the slot input and the
    /// candidate.
    lacks: BTreeMap<(usize, String, Pin), Option<String>>,
    /// The enums it compared, across the slot inputs.
    compared: slot::Compared,
}

impl<'d> Walker<'d, '_> {
    /// `value` to pass on, with its number.
    fn pass(&mut self, value: SlotValue) -> Passed {
        let key = value.key().and_then(|key| canonical_string(&key).ok());
        #[cfg(test)]
        tests::WRITTEN.with(|w| w.set(w.get() + key.as_ref().map_or(0, String::len)));
        let next = self.same.len();
        let same = key.map(|key| *self.same.entry(key).or_insert(next));
        Passed {
            value: Rc::new(value),
            same,
            read: Rc::default(),
        }
    }

    /// The slot `default` that a definition of the walk holds, which outlives it.
    fn default(&mut self, value: &SlotValue) -> Passed {
        let address = std::ptr::from_ref(value) as usize;
        if let Some(passed) = self.defaults.get(&address) {
            return passed.clone();
        }
        let passed = self.pass(value.clone());
        self.defaults.insert(address, passed.clone());
        passed
    }

    /// `origin`, held once.
    fn place(&mut self, origin: Origin) -> Rc<Place> {
        let number = self.places.len();
        let place = self.places.entry(origin).or_insert_with_key(|origin| {
            let origin = origin.clone();
            Rc::new(Place { origin, number })
        });
        Rc::clone(place)
    }

    /// The number and the [`size`] of `def`, which outlives the walk.
    fn definition(&mut self, def: &Definition) -> (usize, u64) {
        let address = std::ptr::from_ref(def) as usize;
        if let Some(&known) = self.addresses.get(&address) {
            return known;
        }
        let next = self.definitions.len();
        let key = (def.pin.clone(), def.document_digest.clone());
        let known = (*self.definitions.entry(key).or_insert(next), size(def));
        self.addresses.insert(address, known);
        known
    }

    /// The slot values `passed`, which sits at `place`, sets on the slot inputs of `candidate`, its
    /// own.
    fn nested(
        &mut self,
        passed: &Passed,
        place: Option<&Rc<Place>>,
        candidate: &Definition,
    ) -> Set {
        let at = passed.same.map(|same| (same, place.map(|p| p.number)));
        if let Some(nested) = at.and_then(|at| self.nested.get(&at)) {
            return Rc::clone(nested);
        }
        let mut nested = BTreeMap::new();
        for (k, v) in &passed.value.values {
            if candidate.inputs.get(k).is_some_and(|c| c.slot.is_some()) {
                let set = SlotValue::parse(v, passed.value.form).map(|v| self.pass(v));
                let place = place.map(|p| self.place(p.origin.member(k)));
                nested.insert(k.clone(), (set, place));
            }
        }
        let nested = Rc::new(nested);
        if let Some(at) = at {
            self.nested.insert(at, Rc::clone(&nested));
        }
        nested
    }

    /// What the carrier checks of slot input `id` of `def`, of type `spec`, find in `passed`, which
    /// sits at `place`: nothing where they ran before.
    fn check(
        &mut self,
        def: &Definition,
        (id, spec): (&str, &slot::SlotSpec),
        (passed, place): (&Passed, Option<&Rc<Place>>),
        facts: &Facts,
    ) -> Vec<slot::Finding> {
        let value = &*passed.value;
        let bound = def.slot_bound.get(id);
        let (number, _) = self.definition(def);
        if let Some(same) = passed.same {
            let at = (number, id.to_string(), same, place.map(|p| p.number));
            if !self.checked.insert(at) {
                return Vec::new();
            }
        }
        let (parent, named) = ((number, &def.enums), (&value.pin, facts));
        let compared = &mut self.compared;
        let lacks = self
            .lacks
            .entry((number, id.to_string(), value.pin.clone()))
            .or_insert_with(|| slot::lacks_member(spec, bound, parent, named, compared))
            .as_deref();
        let Some(same) = passed.same else {
            return slot::check(spec, value, facts, bound, lacks);
        };
        let members = self.members.entry(same);
        let members = members.or_insert_with(|| Rc::new(slot::members(value, facts)));
        slot::checked(spec, value, facts, bound, lacks, members)
    }

    /// The node of `def` with `given` set from above, added when it is new, unless that passes
    /// `limitUseCount`, which bounds the nodes below the root, or `limitNodeOps`.
    fn node(
        &mut self,
        def: Held<'d>,
        from: Option<(usize, Step)>,
        key: Option<String>,
        given: Set,
    ) -> Result<usize, Failure> {
        self.stopped(from)?;
        let (number, size) = self.definition(&def);
        // Origins are part of the index, so each diagnostic finds its own holder. A slot value
        // too deep to write is never merged with another.
        let index = given
            .iter()
            .map(|(id, (v, place))| {
                let v = match v {
                    Some(v) => Some(v.same?),
                    None => None,
                };
                Some((id.clone(), v, place.as_ref().map(|p| p.number)))
            })
            .collect::<Option<_>>()
            .map(|given| (number, key.clone(), given));
        if let Some(&i) = index.as_ref().and_then(|index| self.index.get(index)) {
            return Ok(i);
        }
        let i = self.nodes.len();
        // Each slot value in effect counts what it sets, which the walk goes over on every node.
        let values = def.inputs.iter().filter_map(|(id, input)| {
            let set = match given.get(id) {
                Some((set, _)) => set.as_ref().map(|passed| &*passed.value),
                None => input.slot_default.as_ref(),
            };
            Some(set?.values.len() as u64)
        });
        self.ops = values.fold(self.ops.saturating_add(size), u64::saturating_add);
        for (code, past) in [
            ("limitUseCount", i as u64 > nest::MAX_USE_COUNT),
            ("limitNodeOps", self.ops > nest::MAX_NODE_OPS),
        ] {
            if past {
                return Err(Failure::Charge { code, key: None });
            }
        }
        if let Some(index) = index {
            self.index.insert(index, i);
        }
        self.nodes.push(Node {
            def,
            from,
            key,
            given,
            uses: BTreeMap::new(),
            slots: BTreeMap::new(),
            set: Vec::new(),
        });
        Ok(i)
    }

    /// Pending, at the slot path or use site that `from` leads to, when a watchdog stops the
    /// evaluation.
    fn stopped(&self, from: Option<(usize, Step)>) -> Result<(), Failure> {
        match self.resolver.exhausted() {
            true => Err(Failure::Pending {
                path: format!("{}#", self.path(from)),
            }),
            false => Ok(()),
        }
    }

    /// The slot path or use site that `from` leads to, without what a step further would add.
    fn path(&self, mut from: Option<(usize, Step)>) -> String {
        let mut steps = Vec::new();
        while let Some((n, step)) = from {
            let node = &self.nodes[n];
            let (id, end) = match step {
                Step::Slot(at) => (node.def.inputs.keys().nth(at).cloned(), '.'),
                Step::Use(slot) => match &node.def.graph[slot].kind {
                    OpKind::Use { id, within, .. } => {
                        (Some(element::steps(within.as_ref()) + id), '/')
                    }
                    _ => (None, '/'),
                },
            };
            steps.extend(id.map(|id| (id, end)));
            from = node.from;
        }
        #[cfg(test)]
        tests::PATHS.with(|n| n.set(n.get() + steps.len()));
        let mut path = String::new();
        for (i, (id, end)) in steps.iter().rev().enumerate() {
            path.push_str(id);
            if i + 1 < steps.len() {
                path.push(*end);
            }
        }
        path
    }

    /// The candidate `pin` names, loaded on first use.
    fn candidate(&mut self, pin: &Pin) -> Result<Candidate, NotLoaded> {
        let loads = &mut self.loads;
        self.candidates
            .entry(pin.clone())
            .or_insert_with(|| {
                let def = loads.load(pin)?;
                let facts = Rc::new(Facts::of(&def));
                Ok((def, facts))
            })
            .clone()
    }

    /// Resolves node `i`'s slot inputs, checks each slot value in effect against its
    /// candidate, and records the node each of its uses reaches.
    fn expand(&mut self, i: usize) -> Result<(), Failure> {
        let def = self.nodes[i].def.clone();
        let given = std::mem::take(&mut self.nodes[i].given);
        let mut in_effect = BTreeMap::new();
        let mut set = Vec::new();
        for (at_input, (id, input)) in def.inputs.iter().enumerate() {
            let Some(spec) = &input.slot else { continue };
            let (value, place) = match given.get(id) {
                Some((Some(v), place)) => {
                    set.push(id.clone());
                    (v.clone(), place.clone())
                }
                Some((None, _)) => continue,
                None => match &input.slot_default {
                    Some(v) => {
                        let path = format!("/inputs/{}/default", token(id));
                        let place = (i == 0).then(|| self.place(Origin::Default { path }));
                        (self.default(v), place)
                    }
                    None => continue,
                },
            };
            let origin = place.as_ref().map(|p| &p.origin);
            let from = Some((i, Step::Slot(at_input)));
            let at = |slot: String, code, pointer: Option<String>| {
                let pointer = pointer.unwrap_or_default();
                let (key, pointer, path) = match origin {
                    Some(Origin::Given { input, pointer: to }) => {
                        let pointer = Some(format!("{to}{pointer}")).filter(|p| !p.is_empty());
                        (Some(input.clone()), pointer, None)
                    }
                    Some(Origin::Default { path }) => {
                        (None, None, Some(format!("{path}{pointer}")))
                    }
                    None => (None, None, None),
                };
                Failure::Slot {
                    code,
                    slot,
                    key,
                    pointer,
                    path,
                }
            };
            // A candidate that uses what the crate does not implement yet is reported as a
            // nested definition is, its member under the slot path.
            let (candidate, facts) = self.candidate(&value.value.pin).map_err(|e| match e {
                NotLoaded::Code(code) => at(self.path(from), code, None),
                NotLoaded::Pending => Failure::Pending {
                    path: format!("{}#", self.path(from)),
                },
                NotLoaded::Unsupported { path, what } => Failure::Unsupported {
                    path: under(&self.path(from), &format!("#{path}")),
                    what: format!("the slot candidate {}: {what}", value.value.pin.0),
                    at: None,
                    source: None,
                },
            })?;
            let found = self.check(&def, (id, spec), (&value, place.as_ref()), &facts);
            for (code, _, pointer) in found {
                self.stopped(from)?;
                match origin {
                    // A value the instance gives: a validation error on the input holding it. A
                    // `use` by `ref` that passes the value on checks it against another slot too;
                    // its key and each member still get one, the first in table order
                    // (`spec/value-resolution.md`, Slots and nested values).
                    Some(Origin::Given { input, pointer: to }) => {
                        let pointer = Some(format!("{to}{}", pointer.unwrap_or_default()))
                            .filter(|p| !p.is_empty());
                        match self.found.entry((input.clone(), pointer, to.len())) {
                            Entry::Occupied(at) => {
                                let e = &mut self.errors[*at.get()];
                                if slot::rank(code) < slot::rank(e.code) {
                                    e.code = code;
                                }
                            }
                            Entry::Vacant(at) => {
                                let (input, pointer, _) = at.key().clone();
                                at.insert(self.errors.len());
                                self.errors.push(ValidationError {
                                    code,
                                    input,
                                    pointer,
                                });
                            }
                        }
                    }
                    // A `default`, or a slot value inside one: a load check of the definition
                    // that declares it, found once its candidate loads.
                    _ => return Err(at(self.path(from), code, pointer)),
                }
            }
            // The slot values this one sets on its candidate's own slot inputs.
            let nested = self.nested(&value, place.as_ref(), &candidate);
            let key = origin.and_then(Origin::key).map(str::to_string);
            let child = Held::Shared(candidate);
            let child = self.node(child, from, key, nested)?;
            in_effect.insert(id.clone(), (value, place, child));
        }
        let mut uses = BTreeMap::new();
        for (graph_slot, op) in def.graph.iter().enumerate() {
            let OpKind::Use { target, values, .. } = &op.kind else {
                continue;
            };
            let reached = match target {
                Target::Ref(d) => {
                    // A binding of a nested slot input, a bare reference to a slot input here,
                    // passes that slot's value in effect with its origin; an unset one leaves
                    // the nested slot unset, its `default` out.
                    let passed = values
                        .iter()
                        .filter(|(k, _)| d.inputs.get(*k).is_some_and(|i| i.slot.is_some()))
                        .filter_map(|(k, node)| match &node.kind {
                            NodeKind::Ref(names) => Some((k, &names[0])),
                            _ => None,
                        })
                        .map(|(k, from)| {
                            let given = in_effect
                                .get(from)
                                .map_or((None, None), |(v, o, _)| (Some(v.clone()), o.clone()));
                            (k.clone(), given)
                        })
                        .collect();
                    let def = Held::Shared(Arc::clone(d));
                    Some(self.node(def, Some((i, Step::Use(graph_slot))), None, Rc::new(passed))?)
                }
                Target::Slot(s) => in_effect.get(s).map(|&(_, _, child)| child),
            };
            if let Some(n) = reached {
                uses.insert(graph_slot, n);
            }
        }
        self.nodes[i].uses = uses;
        self.nodes[i].slots = in_effect;
        self.nodes[i].set = set;
        Ok(())
    }
}

impl<'d> Nodes<'d> {
    /// The definition of node `n`.
    pub(super) fn def(&self, n: usize) -> &Definition {
        &self.nodes[n].def
    }

    /// The node the `use` op in graph slot `op` of node `n` reaches; none for a slot use whose
    /// slot is unset.
    pub(super) fn reached(&self, n: usize, op: usize) -> Option<usize> {
        self.nodes[n].uses.get(&op).copied()
    }

    /// The slot value in effect for slot input `id` of node `n`, with its origin.
    pub(super) fn slot(&self, n: usize, id: &str) -> Option<(&SlotValue, Option<&Origin>)> {
        let (value, place, _) = self.nodes[n].slots.get(id)?;
        Some((&value.value, place.as_ref().map(|p| &p.origin)))
    }

    /// The `values` of the slot value in effect for slot input `id` of node `n`, read once for all the
    /// nodes it is in effect on.
    pub(super) fn read(&self, n: usize, id: &str, host: Option<&Host<'_>>) -> Option<&slot::Read> {
        let held = self.nodes[n].slots.get(id)?;
        Some(self.read_of(held, host))
    }

    fn read_of<'n>(
        &'n self,
        (value, _, candidate): &'n (Passed, Option<Rc<Place>>, usize),
        host: Option<&Host<'_>>,
    ) -> &'n slot::Read {
        let candidate = &self.nodes[*candidate].def;
        value.read.get_or_init(|| value.value.read(candidate, host))
    }

    /// Reads the slot `default`s in effect on node `n`, whose literals [`Self::source_forms`] and
    /// [`Self::count_source_form`] take. False when a watchdog stopped a read.
    pub(super) fn read_defaults(&self, n: usize, host: Option<&Host<'_>>) -> bool {
        let mut held = self.nodes[n].slots.values();
        held.all(|held| held.0.value.form != slot::Form::Literal || !self.read_of(held, host).cut)
    }

    /// The node of the candidate in effect for slot input `id` of node `n`.
    pub(super) fn slot_node(&self, n: usize, id: &str) -> Option<usize> {
        self.nodes[n].slots.get(id).map(|&(_, _, c)| c)
    }

    /// The slot inputs of node `n` whose slot value was set from above, in id order, each with the
    /// node of its candidate: for a candidate, the slot values nested in the one that selects it.
    pub(super) fn set(&self, n: usize) -> impl Iterator<Item = (&str, usize)> + '_ {
        let node = &self.nodes[n];
        node.set.iter().map(|id| (id.as_str(), node.slots[id].2))
    }

    /// The `sourceHash` form of each slot value in effect on node `n`, by slot input, its
    /// `values` stored as its candidate declares them. [`Self::read_defaults`] comes first.
    pub(super) fn source_forms(&self, n: usize) -> impl Iterator<Item = (&str, Value)> + '_ {
        self.nodes[n].slots.iter().map(move |(id, held)| {
            let form = held.0.value.source_form_of(|| self.read_of(held, None));
            (id.as_str(), form)
        })
    }

    /// Counts in `out` the RFC 8785 bytes of the form [`Self::source_forms`] gives slot input `id` of
    /// node `n`; false when no slot value is in effect there. [`Self::read_defaults`] comes first.
    pub(super) fn count_source_form(&self, n: usize, id: &str, out: &mut Length) -> bool {
        let held = self.nodes[n].slots.get(id);
        if let Some(held) = held {
            let read = || self.read_of(held, None);
            held.0.value.count_source_form(read, out);
        }
        held.is_some()
    }
}

/// What the walks go over on a node of `def`, whatever its slot values (`spec/limits.md`, Nodes in
/// step 4): its ops, each with its cases, its operands and the values a `use` sets, and its inputs,
/// each with what a slot requires.
fn size(def: &Definition) -> u64 {
    let ops = def.graph.iter().map(|op| match &op.kind {
        OpKind::Switch { cases, .. } => 1 + cases.len() as u64,
        OpKind::Use { values, .. } => 1 + values.len() as u64,
        OpKind::Solid {
            solid: Solid::Boolean(boolean),
            ..
        } => 1 + boolean.of.len() as u64,
        OpKind::Place { of, .. } => of
            .iter()
            .fold(1u64, |n, drawn| n.saturating_add(drawn.with.len() as u64)),
        _ => 1,
    });
    let inputs = def.inputs.values().map(|input| {
        let requires = input.slot.as_ref();
        1 + requires.map_or(0, |slot| slot.inputs.len() + slot.ports.len()) as u64
    });
    ops.chain(inputs).fold(0, u64::saturating_add)
}

/// A set of the definitions the nodes have, a bit for each.
type Bits = Vec<u64>;

/// Whether two sets of definitions meet.
fn meet(a: &Bits, b: &Bits) -> bool {
    a.iter().zip(b).any(|(a, b)| a & b != 0)
}

/// Depth(d) and the bounds of one node.
#[derive(Clone, Copy, Default)]
struct Measured {
    depth: u32,
    bounds: Bounds,
}

impl Nodes<'_> {
    /// `slotCycle`, then the per-instance charges in the order step 4 reports them:
    /// `limitUseDepth`, `limitUseCount`, `limitSlotBytes`, `limitCost`, `limitBooleanDepth`
    /// (`spec/limits.md`, The static recurrence). The cost also charges `file`, whose limit comes
    /// first where both are exceeded.
    pub(super) fn charge(
        &self,
        file: Option<&FileMeter>,
        resolver: &Host<'_>,
    ) -> Result<(), Failure> {
        let order = self.acyclic(resolver)?;
        let nested = self.nested();
        // Each node is measured after every node it reaches, so the root is last.
        let mut all = vec![Measured::default(); self.nodes.len()];
        for &n in &order {
            stopped(resolver)?;
            all[n] = self.measure(n, None, &nested, |_| true, |c| all[c]);
        }
        let code = failed(&all[0]);
        if matches!(code, None | Some("limitCost" | "limitBooleanDepth")) {
            file::charge_cost(file, all[0].bounds.cost)?;
        }
        let Some(code) = code else {
            return Ok(());
        };
        if self.given.saturating_mul(self.ops) > MAX_NAMED {
            return Err(Failure::Charge { code, key: None });
        }
        // The instance's slot key whose candidates the charge fails through: the one key such
        // that, with that slot's uses counted as at load, a charge with `code` would pass
        // (`spec/evaluation.md`, Diagnostics). A later charge may still fail then, and names
        // its own key where exactly one qualifies for it. A key's candidate can sit below a
        // `use` by `ref` that passes it on, so every node that reaches one is measured again: at
        // worst all their ops for each key, [`MAX_NAMED`] in all. Only what `code`
        // bounds is: a key left out makes no bound greater, so those that passed still pass.
        let mut keys: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
        let mut users: Vec<Vec<usize>> = vec![Vec::new(); self.nodes.len()];
        let mut rank = vec![0; self.nodes.len()];
        for (at, &n) in order.iter().enumerate() {
            rank[n] = at;
            if let Some(key) = self.nodes[n].key.as_deref() {
                keys.entry(key).or_default().push(n);
            }
            for (_, c) in self.children(n) {
                users[c].push(n);
            }
        }
        let mut passing = None;
        for (key, mut below) in keys {
            stopped(resolver)?;
            let mut above = BTreeSet::new();
            while let Some(c) = below.pop() {
                let new = users[c].iter().filter(|&&n| above.insert((rank[n], n)));
                below.extend(new);
            }
            let kept = |c: usize| self.nodes[c].key.as_deref() != Some(key);
            let mut again: Vec<Option<Measured>> = vec![None; self.nodes.len()];
            for (_, n) in above {
                let of = |c: usize| again[c].unwrap_or(all[c]);
                again[n] = Some(self.measure(n, Some(code), &nested, kept, of));
            }
            if again[0].is_some_and(|root| failed(&root) != Some(code)) {
                if passing.is_some() {
                    passing = None;
                    break;
                }
                passing = Some(key.to_string());
            }
        }
        Err(Failure::Charge { code, key: passing })
    }

    /// The slot values nested in the one that selects each node, at any depth, by the part of their
    /// path that follows it.
    fn nested(&self) -> Vec<Paths> {
        fn count(nodes: &Nodes<'_>, node: usize, known: &mut [Option<Paths>]) -> Paths {
            if let Some(n) = known[node] {
                return n;
            }
            let mut n = Paths::default();
            for (id, c) in nodes.set(node) {
                n = n.and(Paths::member(id, count(nodes, c, known)));
            }
            known[node] = Some(n);
            n
        }
        let mut known = vec![None; self.nodes.len()];
        (0..self.nodes.len())
            .map(|n| count(self, n, &mut known))
            .collect()
    }

    /// Depth and bounds of node `n` from those `of` gives for the nodes it reaches, counting a
    /// candidate only when `kept` keeps its node, and otherwise its use as at load. With `code`, only
    /// what that charge bounds, the rest being 0.
    fn measure(
        &self,
        n: usize,
        code: Option<&str>,
        nested: &[Paths],
        kept: impl Fn(usize) -> bool,
        of: impl Fn(usize) -> Measured,
    ) -> Measured {
        let node = &self.nodes[n];
        let reached = |slot| node.uses.get(&slot).copied().filter(|&c| kept(c));
        let wanted = |other| code.is_none_or(|code| code == other);
        let mut measured = Measured::default();
        if wanted("limitUseDepth") {
            let depths = node.uses.iter().filter(|(_, &c)| kept(c));
            let depth = depths.map(|(&slot, &c)| {
                let level = match &node.def.graph[slot].kind {
                    OpKind::Use { within, .. } => within.as_ref().map_or(0, |w| w.depth),
                    _ => 0,
                };
                of(c).depth.saturating_add(level + 1)
            });
            measured.depth = depth.max().unwrap_or(0).max(node.def.element_depth);
        }
        if wanted("limitBooleanDepth") {
            let reach = |slot, _: &Target| reached(slot).map_or(0, |c| of(c).bounds.booleans);
            let (graph, ranked) = (&node.def.graph, &node.def.ranked);
            measured.bounds.booleans = boolean::depth(graph, ranked, |_| None, reach);
        }
        if !["limitUseCount", "limitSlotBytes", "limitCost"]
            .map(wanted)
            .contains(&true)
        {
            return measured;
        }
        let r = &node.def.recurrence;
        let mut bounds = cost::bounds(
            &node.def.graph,
            &r.own,
            &BTreeMap::new(),
            r.weight,
            (&r.envelopes, &r.entries, &node.def.ranked),
            |slot, target| {
                let Some(c) = reached(slot) else {
                    return Bounds::default();
                };
                let b = of(c).bounds;
                // The use reads the members of its slot value each time it places the candidate.
                let members = match target {
                    Target::Slot(id) => {
                        let set = node.slots.get(id);
                        set.map_or(0, |(v, ..)| cost::members(&v.value.values))
                    }
                    Target::Ref(_) => 0,
                };
                let placed = self.nodes[c].def.recurrence.placed.saturating_add(members);
                Bounds {
                    uses: b.uses.saturating_add(1),
                    cost: b.cost.saturating_add(placed),
                    ..b
                }
            },
        );
        if wanted("limitSlotBytes") {
            let held = |id: &str| match self.slot_node(n, id) {
                Some(c) if kept(c) => nested[c],
                _ => Paths::default(),
            };
            let below = |slot, _: &Definition| of(node.uses[&slot]).bounds.slots;
            let none = |_| Slots::default();
            bounds.slots = body_key::paths(&node.def.graph, &r.reps, none, held, below);
        }
        bounds.booleans = measured.bounds.booleans;
        Measured { bounds, ..measured }
    }

    /// The nodes in an order that puts each after every node it reaches, or `slotCycle` when a
    /// chain of uses from the root reaches a definition already on it, whatever the slot
    /// values in effect at each. A finished node keeps the definitions it reaches, which are
    /// tested against any chain that reaches it again, so each use of a node costs the same
    /// however much is below it. A cycle of `ref` uses alone fails to load, so a cycle here closes
    /// through a slot.
    fn acyclic(&self, resolver: &Host<'_>) -> Result<Vec<usize>, Failure> {
        let mut numbers: BTreeMap<&str, usize> = BTreeMap::new();
        let defs: Vec<usize> = (self.nodes.iter())
            .map(|node| {
                let next = numbers.len();
                *numbers.entry(&node.def.pin).or_insert(next)
            })
            .collect();
        let none: Bits = vec![0; numbers.len().div_ceil(64)];
        let bit = |n: usize| (defs[n] / 64, 1u64 << (defs[n] % 64));
        let mut reach: Vec<Option<Bits>> = vec![None; self.nodes.len()];
        let mut order = Vec::new();
        // The definitions on the chain, each once.
        let mut on = none.clone();
        // Each node on the chain, the graph slot of the use that reaches it, its uses, and how many
        // of them it has followed.
        let mut stack: Vec<(usize, usize, Vec<Edge>, usize)> = Vec::new();
        let (word, mask) = bit(0);
        on[word] |= mask;
        stack.push((0, 0, self.children(0), 0));
        // A cycle found on following the use at graph slot `slot` of the node on top of the
        // stack to `c`. Its slot path is the chain's own, since a node is shared by every chain
        // that reaches it, and the chain's first node with a slot key names the key that
        // selects it, when one does: the first after the root, or one a `use` by `ref` passes
        // the instance's value to.
        let cycle = |stack: &[(usize, usize, Vec<Edge>, usize)], (slot, c): Edge| {
            let hops = stack.windows(2).map(|w| (w[0].0, w[1].1));
            let last = stack.last().map(|&(n, ..)| (n, slot));
            let path: String = hops.chain(last).map(|(n, s)| self.step(n, s)).collect();
            let mut chain = stack.iter().skip(1).map(|&(n, ..)| n).chain([c]);
            Failure::SlotCycle {
                slot: path.trim_end_matches(['.', '/']).to_string(),
                key: chain.find_map(|n| self.nodes[n].key.clone()),
            }
        };
        while let Some((n, _, children, followed)) = stack.last_mut() {
            let n = *n;
            let Some(&(slot, c)) = children.get(*followed) else {
                let mut reached = none.clone();
                let (word, mask) = bit(n);
                reached[word] |= mask;
                on[word] &= !mask;
                for &(_, c) in children.iter() {
                    for (all, below) in reached.iter_mut().zip(reach[c].iter().flatten()) {
                        *all |= below;
                    }
                }
                reach[n] = Some(reached);
                order.push(n);
                stack.pop();
                continue;
            };
            *followed += 1;
            let (word, mask) = bit(c);
            match &reach[c] {
                Some(reached) if meet(reached, &on) => return Err(cycle(&stack, (slot, c))),
                Some(_) => {}
                None if on[word] & mask != 0 => return Err(cycle(&stack, (slot, c))),
                None => {
                    stopped(resolver)?;
                    on[word] |= mask;
                    stack.push((c, slot, self.children(c), 0));
                }
            }
        }
        Ok(order)
    }

    /// The uses of node `n` that reach distinct nodes, by graph slot, the first use of each.
    fn children(&self, n: usize) -> Vec<Edge> {
        let mut seen = BTreeSet::new();
        let uses = self.nodes[n].uses.iter().map(|(&slot, &c)| (slot, c));
        uses.filter(|&(_, c)| seen.insert(c)).collect()
    }

    /// The step of the slot path that node `n`'s use at graph slot `slot` takes: `leaf/` for a
    /// use by `ref`, `frame.` through slot `frame` (`spec/hashes-records.md`, H6).
    fn step(&self, n: usize, slot: usize) -> String {
        match &self.nodes[n].def.graph[slot].kind {
            OpKind::Use {
                target: Target::Slot(s),
                ..
            } => format!("{s}."),
            OpKind::Use { id, within, .. } => {
                format!("{}{id}/", element::steps(within.as_ref()))
            }
            _ => String::new(),
        }
    }
}

/// Pending, at the root, when a watchdog stops the evaluation.
fn stopped(resolver: &Host<'_>) -> Result<(), Failure> {
    match resolver.exhausted() {
        true => Err(Failure::Pending { path: "#".into() }),
        false => Ok(()),
    }
}

/// The per-instance charge that a root measured so fails, in the order step 4 reports them
/// (`spec/limits.md`, The static recurrence).
fn failed(Measured { depth, bounds }: &Measured) -> Option<&'static str> {
    if *depth > nest::MAX_USE_DEPTH {
        Some("limitUseDepth")
    } else if bounds.uses > nest::MAX_USE_COUNT {
        Some("limitUseCount")
    } else if bounds.slot_bytes() > nest::MAX_SLOT_BYTES {
        Some("limitSlotBytes")
    } else if bounds.cost > cost::MAX_COST {
        Some("limitCost")
    } else if bounds.booleans > boolean::MAX_BOOLEAN_DEPTH {
        Some("limitBooleanDepth")
    } else {
        None
    }
}

#[cfg(test)]
pub(super) mod tests {
    use std::cell::Cell;
    use std::collections::BTreeMap;

    use super::super::{nest::Nest, Resolve};
    use super::{Definition, Failure, Host};
    use crate::jcs::parse;

    thread_local! {
        /// The bytes written to number slot values.
        pub(super) static WRITTEN: Cell<usize> = const { Cell::new(0) };
        /// The members of slot values read as inputs.
        pub(in crate::definition) static VALUES: Cell<usize> = const { Cell::new(0) };
        /// The candidate documents read for the load checks of slot `default`s.
        pub(in crate::definition) static READ: Cell<usize> = const { Cell::new(0) };
        /// The steps of the slot paths written.
        pub(super) static PATHS: Cell<usize> = const { Cell::new(0) };
    }

    /// The root `text`, in source form, which [`Definition::load_with`] does not take.
    fn load(text: &str, resolve: &dyn Resolve) -> Definition {
        let parsed = parse(text).expect("JSON");
        let host = Host::new(resolve);
        let loaded = Definition::load_any(parsed, &mut Nest::new(&host));
        loaded.map_err(|f| f.errors).expect("loads").0
    }

    /// A slot value that uses pass on is written once.
    #[test]
    fn a_slot_value_is_written_once_however_many_uses_pass_it() {
        let zeros = "0".repeat(64);
        let pin = |name: &str| {
            format!(r#""definition": "example.org/test/{name}@1.0.0", "digest": "sha256-{zeros}""#)
        };
        let definition = |name: &str, inputs: &str, ops: &str| {
            format!(
                r#"{{"form": "source", "kind": "definition", "id": "example.org/test/{name}",
                "version": "1.0.0", "language": "ifcx-param/1.0", "class": "IfcWall",
                "inputs": {{{inputs}}},
                "representations": [{{"identifier": "Body", "ops": [{ops}]}}]}}"#
            )
        };
        let slot =
            r#""s": {"type": {"slot": {"class": "IfcWall", "requires": {}}}, "optional": true}"#;
        let text = r#""t": {"type": "string", "scope": "instance", "default": ""}"#;
        let resolve = |name: &str, _: &str| match name {
            "example.org/test/leaf@1.0.0" => Some(definition("leaf", slot, "")),
            "example.org/test/held@1.0.0" => Some(definition("held", text, "")),
            _ => None,
        };
        let written = |uses: usize, length: usize| {
            let uses: Vec<String> = (0..uses)
                .map(|i| {
                    let leaf = pin("leaf");
                    format!(
                        r#"{{"op": "use", "id": "u{i}", "ref": {{{leaf}}}, "values": {{"s": "= s"}}}}"#
                    )
                })
                .collect();
            let root = load(&definition("root", slot, &uses.join(", ")), &resolve);
            let given = format!(
                r#"{{{}, "values": {{"t": "{}"}}}}"#,
                pin("held"),
                "x".repeat(length)
            );
            let given = BTreeMap::from([("s".to_string(), parse(&given).expect("JSON"))]);
            WRITTEN.with(|w| w.set(0));
            let evaluated = root.evaluate_with(&given, &[], &resolve);
            evaluated.expect("evaluates");
            WRITTEN.with(Cell::get)
        };
        let once = written(1, 4000);
        assert!((4000..4500).contains(&once), "{once}");
        assert_eq!(written(500, 4000), once);
    }

    fn pin(name: &str) -> String {
        let zeros = "0".repeat(64);
        format!(r#""definition": "example.org/test/{name}@1.0.0", "digest": "sha256-{zeros}""#)
    }

    /// Definition `name` in source form, with an enum `Hand`.
    fn definition(name: &str, inputs: &str, ops: &str) -> String {
        format!(
            r#"{{"form": "source", "kind": "definition", "id": "example.org/test/{name}",
            "version": "1.0.0", "language": "ifcx-param/1.0", "class": "IfcWall",
            "enums": {{"Hand": ["left", "right"]}}, "inputs": {{{inputs}}},
            "representations": [{{"identifier": "Body", "ops": [{ops}]}}]}}"#
        )
    }

    /// The `values` of a slot value are read once for all the uses that place it, shared or not, here
    /// and in the definitions it is passed to: those of a value given and the literals of a
    /// `default`.
    #[test]
    fn the_values_of_a_slot_value_are_read_once_however_many_uses_place_it() {
        let slot =
            r#""s": {"type": {"slot": {"class": "IfcWall", "requires": {}}}, "optional": true}"#;
        let held = r#""t": {"type": "string", "scope": "instance", "default": ""},
            "n": {"type": "integer", "scope": "instance", "default": 0},
            "h": {"type": {"enum": "Hand"}, "default": {"enum": "Hand", "member": "left"}}"#;
        let placing = |n: usize| {
            let uses = (0..n).map(|i| {
                let shared = i % 2 == 1;
                format!(r#"{{"op": "use", "id": "u{i}", "slot": "s", "shared": {shared}}}"#)
            });
            uses.collect::<Vec<_>>().join(", ")
        };
        let drawn = r#"{"op": "block", "id": "b", "when": "= t == \"long\" && n == 2 && h == Hand.right",
            "x": "= [0 m, 1 m]", "y": "= [0 m, 1 m]", "z": "= [0 m, 1 m]"}"#;
        let resolve = |name: &str, _: &str| match name {
            "example.org/test/below@1.0.0" => Some(definition("below", slot, &placing(10))),
            "example.org/test/held@1.0.0" => Some(definition("held", held, drawn)),
            _ => None,
        };
        let read = |n: usize, default: bool| {
            let below = pin("below");
            let below = format!(
                r#", {{"op": "use", "id": "below", "ref": {{{below}}}, "values": {{"s": "= s"}}}}"#
            );
            let hand = match default {
                true => r#"{"enum": "Hand", "member": "right"}"#,
                false => r#""right""#,
            };
            let value = format!(
                r#"{{{}, "values": {{"t": "long", "n": 2, "h": {hand}}}}}"#,
                pin("held")
            );
            let (slot, given) = match default {
                true => (
                    slot.replace(r#""optional": true"#, &format!(r#""default": {value}"#)),
                    BTreeMap::new(),
                ),
                false => {
                    let value = parse(&value).expect("JSON");
                    (slot.to_string(), BTreeMap::from([("s".to_string(), value)]))
                }
            };
            let root = load(&definition("root", &slot, &(placing(n) + &below)), &resolve);
            VALUES.with(|v| v.set(0));
            let evaluated = root
                .evaluate_with(&given, &[], &resolve)
                .expect("evaluates");
            assert_eq!(evaluated.shared_children().len(), n / 2 + 5);
            VALUES.with(Cell::get)
        };
        for default in [false, true] {
            // At most once for the carrier checks and once as inputs, three members each.
            let once = read(2, default);
            assert!((3..=6).contains(&once), "{once}");
            assert_eq!(read(200, default), once);
        }
    }

    /// A caller that asks to stop at its answer `after`, counted from 0, and at the later ones, or only
    /// at that one, as a caller may that watches memory. It counts its answers.
    struct Stops<'a> {
        resolve: &'a dyn Fn(&str, &str) -> Option<String>,
        after: usize,
        once: bool,
        asked: Cell<usize>,
    }

    impl Resolve for Stops<'_> {
        fn resolve(&self, definition: &str, digest: &str) -> Option<String> {
            (self.resolve)(definition, digest)
        }
        fn exhausted(&self) -> bool {
            self.asked.set(self.asked.get() + 1);
            let answer = self.asked.get() - 1;
            answer == self.after || (answer > self.after && !self.once)
        }
    }

    /// The read of a slot value asks the watchdog before each member, and wherever it stops the
    /// instance is pending: no value counts that was read in part.
    #[test]
    fn a_watchdog_stops_the_read_of_a_slot_value() {
        const MEMBERS: usize = 40;
        let each =
            |one: &dyn Fn(usize) -> String| (0..MEMBERS).map(one).collect::<Vec<_>>().join(", ");
        let held = each(&|i| format!(r#""n{i}": {{"type": "integer", "default": 0}}"#));
        let resolve = |name: &str, _: &str| match name {
            "example.org/test/held@1.0.0" => Some(definition("held", &held, "")),
            _ => None,
        };
        let evaluate = |members: &str, shared: bool, after: usize, once: bool| {
            let slot = format!(
                r#""s": {{"type": {{"slot": {{"class": "IfcWall", "requires": {{}}}}}},
                "default": {{{}, "values": {{{members}}}}}}}"#,
                pin("held")
            );
            let using = format!(r#"{{"op": "use", "id": "u", "slot": "s", "shared": {shared}}}"#);
            let root = load(&definition("root", &slot, &using), &resolve);
            let host = Stops {
                resolve: &resolve,
                after,
                once,
                asked: Cell::new(0),
            };
            let result = root.evaluate_with(&BTreeMap::new(), &[], &host);
            (result.err(), host.asked.get())
        };
        let all = each(&|i| format!(r#""n{i}": {i}"#));
        for shared in [false, true] {
            let (failure, least) = evaluate("", shared, usize::MAX, false);
            assert_eq!(failure, None);
            let (failure, asked) = evaluate(&all, shared, usize::MAX, false);
            assert_eq!(failure, None);
            assert_eq!(asked, least + MEMBERS);
            for (after, once) in (0..asked).flat_map(|after| [(after, false), (after, true)]) {
                let (failure, _) = evaluate(&all, shared, after, once);
                assert!(
                    matches!(failure, Some(Failure::Pending { .. })),
                    "after {after}, once {once}: {failure:?}"
                );
            }
        }
    }

    /// A chain of 60 slot `default`s, none of which a `use` names, writes no slot path when it
    /// evaluates, and one path when its last candidate does not resolve.
    #[test]
    fn a_slot_path_is_written_only_for_a_diagnostic() {
        let zeros = "0".repeat(64);
        let link = |i: usize, last: bool| {
            let next = i + 1;
            let default = match last {
                true => r#""optional": true"#.to_string(),
                false => format!(
                    r#""default": {{"definition": "example.org/test/c{next}@1.0.0", "digest": "sha256-{zeros}"}}"#
                ),
            };
            format!(
                r#"{{"form": "source", "kind": "definition", "id": "example.org/test/c{i}",
                "version": "1.0.0", "language": "ifcx-param/1.0", "class": "IfcWall",
                "inputs": {{"s": {{"type": {{"slot": {{"class": "IfcWall", "requires": {{}}}}}}, {default}}}}},
                "representations": [{{"identifier": "Body", "ops": []}}]}}"#
            )
        };
        let run = |last: Option<usize>| {
            let resolve = |name: &str, _: &str| {
                let i = name.strip_prefix("example.org/test/c")?;
                let i = i.strip_suffix("@1.0.0")?.parse().ok()?;
                (i <= 60).then(|| link(i, last == Some(i)))
            };
            let root = load(&link(0, false), &resolve);
            PATHS.with(|n| n.set(0));
            let evaluated = root.evaluate_with(&BTreeMap::new(), &[], &resolve);
            (evaluated.err(), PATHS.with(Cell::get))
        };
        assert_eq!(run(Some(60)), (None, 0));
        let (failure, steps) = run(None);
        let Some(Failure::Slot { code, slot, .. }) = failure else {
            panic!("{failure:?}")
        };
        assert_eq!((code, steps), ("unresolved", 61));
        assert_eq!(slot, vec!["s"; 61].join("."));
    }

    /// A load reads a candidate's declarations once, also when 20 slot `default`s of the root and 20
    /// of a definition it uses name it.
    #[test]
    fn a_load_reads_a_candidate_of_many_defaults_once() {
        let zeros = "0".repeat(64);
        let pin = |name: &str| {
            format!(r#""definition": "example.org/test/{name}@1.0.0", "digest": "sha256-{zeros}""#)
        };
        let definition = |name: &str, slots: usize, ops: &str| {
            let plain = pin("plain");
            let inputs = (0..slots).map(|i| {
                format!(
                    r#""s{i}": {{"type": {{"slot": {{"class": "IfcWall", "requires": {{}}}}}}, "default": {{{plain}}}}}"#
                )
            });
            format!(
                r#"{{"form": "source", "kind": "definition", "id": "example.org/test/{name}",
                "version": "1.0.0", "language": "ifcx-param/1.0", "class": "IfcWall",
                "inputs": {{{}}},
                "representations": [{{"identifier": "Body", "ops": [{ops}]}}]}}"#,
                inputs.collect::<Vec<_>>().join(", ")
            )
        };
        let resolve = |name: &str, _: &str| match name {
            "example.org/test/plain@1.0.0" => Some(definition("plain", 0, "")),
            "example.org/test/used@1.0.0" => Some(definition("used", 20, "")),
            _ => None,
        };
        let using = format!(r#"{{"op": "use", "id": "u", "ref": {{{}}}}}"#, pin("used"));
        READ.with(|n| n.set(0));
        load(&definition("root", 20, &using), &resolve);
        assert_eq!(READ.with(Cell::get), 1);
    }
}
