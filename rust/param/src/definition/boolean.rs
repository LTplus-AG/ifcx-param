// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Loading what the `of` of a `difference` or `union` names (`spec/ops.md`, Solids, O2; the
//! sketch's Supplied meshes, Union only), once every op of a representation entry has loaded, and
//! how deep booleans nest (`spec/limits.md`, The static recurrence). [`super::expand`] puts the
//! records together.
//!
//! Load errors, each at the `of` that breaks the rule: an id that names no op of the entry in the
//! boolean's scope, an id named twice, a cycle of op references, a supplied mesh in an operand of
//! a `difference`, and a shared `use` in an operand (Annex C item 128). At an `emit`:
//! one that hides a shared `use` (Annex C item 126).
//!
//! The `of` of a `place` or `mirror` (1.1) is resolved here too. It names ops of the lists that enclose
//! it, and what it draws brings the operands beside it along ([`Loader::placed`]).

use super::draw::{Edges, Full, Members, Scratch, Slots, Unions};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use super::cost::GraphSlot;
use super::{after, invalid, Drawn, Fate, Loader, Member, OpKind, Solid, Target};
use crate::expr::is_id;
use crate::jcs::Value;

/// `limitBooleanDepth`: how deep booleans nest. Each level nests its operands' records two JSON
/// levels deeper, so a record set stays within the 600 levels of `limitJsonDepth`, and every
/// recursive walk of a record is bounded (Annex C item 127).
pub(super) const MAX_BOOLEAN_DEPTH: u32 = 256;

/// A `difference` or `union`.
#[derive(Debug, Clone, Default)]
pub(super) struct Boolean {
    /// A `difference`; otherwise a `union`.
    pub(super) difference: bool,
    /// The graph slots of its operands, in `of` order.
    pub(super) of: Vec<usize>,
}

/// What the ops of one entry hold at any depth, a non-shared `use` by `ref` followed to the
/// entries it merges in: every case, every body and every op regardless of `when` and `emit`.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Holds {
    /// A `mesh` op.
    pub(super) mesh: bool,
    /// A shared `use` or an `element`.
    pub(super) shared: bool,
}

impl Holds {
    pub(super) fn add(&mut self, other: Holds) {
        self.mesh |= other.mesh;
        self.shared |= other.shared;
    }
}

/// Booleans(d) of the definition whose ops are `graph` (`spec/limits.md`, The static recurrence):
/// the most booleans one record nests, a composed operand counting as the `union` it stands for.
/// `order` lists the slots of each entry with a boolean, each op after those it holds and names,
/// `past` gives what a `use` that failed to load reached in the slot it left empty, and `reach`
/// what the `use` in a slot reaches.
pub(super) fn depth(
    graph: &[impl GraphSlot],
    order: &[usize],
    past: impl Fn(usize) -> Option<u32>,
    reach: impl Fn(usize, &Target) -> u32,
) -> u32 {
    let mut depth = vec![0u32; graph.len()];
    for (slot, op) in graph.iter().enumerate() {
        depth[slot] = match op.op().map(|op| &op.kind) {
            Some(OpKind::Use { target, .. }) => reach(slot, target),
            Some(_) => 0,
            None => past(slot).unwrap_or(0),
        };
    }
    for &slot in order {
        let Some(op) = graph[slot].op() else { continue };
        let most = |ops: &[usize]| ops.iter().map(|&o| depth[o]).max().unwrap_or(0);
        depth[slot] = match &op.kind {
            OpKind::Solid {
                solid: Solid::Boolean(boolean),
                ..
            } => {
                let operand = |&o: &usize| {
                    let composed = match graph[o].op() {
                        Some(op) => op.kind.expands(),
                        None => past(o).is_some(),
                    };
                    depth[o].saturating_add(composed.into())
                };
                let most = boolean.of.iter().map(operand).max();
                most.unwrap_or(0).saturating_add(1)
            }
            OpKind::Solid { .. } | OpKind::Use { .. } => continue,
            OpKind::Place { of, .. } => {
                let drawn: Vec<usize> = of.iter().map(|drawn| drawn.op).collect();
                most(&drawn)
            }
            OpKind::Group(ops) => most(ops),
            OpKind::Repeat { body, .. } => most(body),
            OpKind::Switch { cases, .. } => cases.values().map(|c| most(c)).max().unwrap_or(0),
            OpKind::Element(element) => {
                let ops: Vec<usize> = element.ops().copied().collect();
                most(&ops)
            }
        };
    }
    depth.into_iter().max().unwrap_or(0)
}

/// Depth of booleans a `use` reaches at load: its definition's by `ref`, and none through a slot,
/// whose candidate step 4 counts.
pub(super) fn at_load(target: &Target) -> u32 {
    match target {
        Target::Ref(d) => d.boolean_depth,
        Target::Slot(_) => 0,
    }
}

/// Where an op stands: the op that holds it, and its scope. A scope is the ops of one
/// representation entry, of one `repeat` body or of one `switch` case, those a `group` there
/// holds included. `entry` is the representation entry in [`Loader::arounds`], an element's own where
/// it stands in one.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Place {
    pub(super) holder: Option<usize>,
    pub(super) scope: usize,
    pub(super) entry: usize,
}

/// Subtree intervals in document order. A list's siblings have disjoint
/// intervals, so a point query gives the sibling containing a named op.
struct Lists {
    first: Vec<usize>,
    last: Vec<usize>,
    siblings: BTreeMap<Place, Vec<usize>>,
}

impl Lists {
    fn new(base: usize, ops: &[Written<'_>], places: &[Place], holds: &[Vec<usize>]) -> Self {
        let mut first = vec![0; holds.len()];
        let mut last = vec![0; holds.len()];
        let mut siblings = BTreeMap::<Place, Vec<usize>>::new();
        for (i, op) in ops.iter().enumerate() {
            let n = op.slot - base;
            first[n] = i;
            siblings.entry(places[op.slot]).or_default().push(n);
        }
        for op in ops.iter().rev() {
            let n = op.slot - base;
            last[n] = holds[n].last().map_or(first[n], |&child| last[child]);
        }
        Self {
            first,
            last,
            siblings,
        }
    }

    fn covering(&self, list: Place, inner: usize) -> Option<usize> {
        let siblings = &self.siblings[&list];
        let i = self.first[inner];
        let end = siblings.partition_point(|&n| self.first[n] <= i);
        let &root = siblings.get(end.checked_sub(1)?)?;
        (i <= self.last[root]).then_some(root)
    }
}

/// A sibling's closure and the siblings it needs another root to supply.
/// A reference into a sibling does not draw that sibling on its own.
struct Plan {
    with: Slots,
    missing: Option<Slots>,
    outside: bool,
}

impl Plan {
    fn require(&mut self, other: &Slots, cache: &mut Unions) -> Result<(), Full> {
        self.missing = Some(match &self.missing {
            Some(needs) => needs.union(other, cache)?,
            None => other.clone(),
        });
        Ok(())
    }
}

/// References from a sibling or any of its descendants. The same
/// references determine the plan whichever storage is used.
struct Siblings<'a> {
    base: usize,
    places: &'a [Place],
    lists: &'a Lists,
    booleans: &'a BTreeMap<usize, usize>,
    of: &'a [Vec<usize>],
}

impl Siblings<'_> {
    fn plan(
        &self,
        root: usize,
        plans: &BTreeMap<usize, Plan>,
        unions: &mut Unions,
    ) -> Result<Plan, Full> {
        let (base, lists, booleans, of) = (self.base, self.lists, self.booleans, self.of);
        let list = self.places[base + root];
        let mut plan = Plan {
            with: Slots::one(base + root),
            missing: None,
            outside: false,
        };
        let range = lists.first[root]..=lists.last[root];
        for (_, &op) in booleans.range(range) {
            for &operand in &of[op] {
                #[cfg(test)]
                tests::EDGES.with(|v| v.set(v.get() + 1));
                if self.places[base + operand] == list {
                    let other = &plans[&operand];
                    plan.with = plan.with.union(&other.with, unions)?;
                    plan.outside |= other.outside;
                    if let Some(required) = &other.missing {
                        plan.require(required, unions)?;
                    }
                } else if let Some(holder) = lists.covering(list, operand) {
                    if holder != root {
                        plan.require(&Slots::one(base + holder), unions)?;
                    }
                } else {
                    plan.outside = true;
                }
            }
        }
        if let Some(needs) = plan.missing.take() {
            plan.missing = needs.without(&plan.with, unions)?;
        }
        Ok(plan)
    }

    /// Each written edge can add a sibling in just one list, the
    /// operand's. Keep that edge once, regardless of the number of roots.
    fn edges(&self) -> Edges {
        let mut next = vec![Vec::new(); self.of.len()];
        for &op in self.booleans.values() {
            for &operand in &self.of[op] {
                let list = self.places[self.base + operand];
                if let Some(sibling) = self.lists.covering(list, op) {
                    next[sibling].push(operand);
                }
            }
        }
        Edges {
            base: self.base,
            next,
        }
    }

    /// The collected siblings have disjoint intervals. Check that any
    /// operand inside a sibling is covered, without adding that sibling.
    fn covered(&self, root: usize, scratch: &Scratch) -> bool {
        let list = self.places[self.base + root];
        for &sibling in &scratch.slots {
            // A leaf with no operands has no requirements to check.
            if self.lists.first[sibling] == self.lists.last[sibling] && self.of[sibling].is_empty()
            {
                continue;
            }
            let range = self.lists.first[sibling]..=self.lists.last[sibling];
            for (_, &op) in self.booleans.range(range) {
                for &operand in &self.of[op] {
                    if self.places[self.base + operand] != list
                        && !self
                            .lists
                            .covering(list, operand)
                            .is_some_and(|i| scratch.seen[i])
                    {
                        return false;
                    }
                }
            }
        }
        true
    }
}

/// A lower bound on Cost while the placement plans are still being built.
/// A scope is an entry, a repeat body or one switch case. Cost sums the
/// standing placements within each scope but takes the greatest case,
/// so never add two scopes together. Count no placement under a placed-only
/// op: it might be drawn only inside a repeat of maximum zero.
struct DrawCost {
    // For each root, the scope and multiplicity of each standing placement naming it.
    charges: Vec<Vec<(usize, u64)>>,
    sums: BTreeMap<usize, u64>,
}

impl DrawCost {
    fn new(loader: &Loader<'_>, base: usize, of: &[Vec<usize>], only: &BTreeSet<usize>) -> Self {
        let mut charges = vec![Vec::new(); of.len()];
        let mut times = vec![0u64; of.len()];
        // A holder's slot precedes its children, as in cost::counted.
        for (n, targets) in of.iter().enumerate() {
            let slot = base + n;
            let place = loader.places[slot];
            let copies = if only.contains(&slot) {
                0
            } else {
                place.holder.map_or(1, |h| times[h - base])
            };
            let Some(op) = &loader.graph[slot] else {
                continue;
            };
            if matches!(op.kind, OpKind::Place { .. }) && copies > 0 {
                for &root in targets {
                    charges[root].push((place.scope, copies));
                }
            }
            times[n] = match &op.kind {
                OpKind::Repeat { max, .. } => copies.saturating_mul(*max as u64),
                _ => copies,
            };
        }
        Self {
            charges,
            sums: BTreeMap::new(),
        }
    }

    fn past_limit(&mut self, root: usize, members: usize) -> bool {
        // Every member weighs at least one. Each name pays for all its
        // members, including those already drawn by a different name.
        for &(scope, copies) in &self.charges[root] {
            let sum = self.sums.entry(scope).or_default();
            *sum = sum.saturating_add(copies.saturating_mul(members as u64));
            if *sum > super::cost::MAX_COST {
                return true;
            }
        }
        false
    }
}

/// An op of an entry as the document writes it, whether or not it loaded.
pub(super) struct Written<'v> {
    pub(super) slot: usize,
    pub(super) value: &'v Value,
    /// Its path, kept for an op with an `of`, and for one with `emit: false`.
    pub(super) path: Option<super::Position>,
}

impl Written<'_> {
    fn boolean(&self) -> bool {
        string(self.value, "op").is_some_and(is_boolean)
    }

    fn places(&self) -> bool {
        string(self.value, "op").is_some_and(is_placing)
    }
}

/// Whether [`Written::path`] is kept for `op`.
pub(super) fn keeps_path(op: &Value) -> bool {
    string(op, "op").is_some_and(|op| is_boolean(op) || is_placing(op)) || hides(op)
}

fn hides(op: &Value) -> bool {
    op.get_member("emit") == Some(&Value::Bool(false))
}

fn is_boolean(op: &str) -> bool {
    matches!(op, "difference" | "union")
}

fn is_placing(op: &str) -> bool {
    matches!(op, "place" | "mirror")
}

fn string<'v>(v: &'v Value, member: &str) -> Option<&'v str> {
    match v.get_member(member) {
        Some(Value::String(s)) => Some(s),
        _ => None,
    }
}

/// The ops with `seed`, and every op that holds or names one of them, found upwards.
fn above(mut seed: Vec<bool>, up: &[Vec<usize>]) -> Vec<bool> {
    let mut stack: Vec<usize> = (0..seed.len())
        .filter(|&n| {
            #[cfg(test)]
            tests::VISITS.with(|v| v.set(v.get() + 1));
            seed[n]
        })
        .collect();
    while let Some(n) = stack.pop() {
        for &over in &up[n] {
            if !std::mem::replace(&mut seed[over], true) {
                stack.push(over);
            }
        }
    }
    seed
}

impl Loader<'_> {
    /// What the op `written` holds itself: a `mesh`, a shared `use`, an `element`, or what a
    /// non-shared `use` by `ref` merges in.
    fn holds(&self, written: &Written<'_>) -> Holds {
        let key = self.arounds[self.places[written.slot].entry].key.as_deref();
        let shared = written.value.get_member("shared") == Some(&Value::Bool(true));
        match string(written.value, "op") {
            Some("mesh") => Holds {
                mesh: true,
                shared: false,
            },
            Some("element") => Holds {
                mesh: false,
                shared: true,
            },
            Some("use") if shared => Holds {
                mesh: false,
                shared: true,
            },
            Some("use") => match self.graph[written.slot].as_ref().map(|op| &op.kind) {
                Some(OpKind::Use {
                    target: Target::Ref(def),
                    ..
                }) => key.and_then(|k| def.holds.get(k)).copied(),
                _ => None,
            }
            .unwrap_or_default(),
            _ => Holds::default(),
        }
    }

    /// Resolves the `of` of every boolean, `place` and `mirror` among `ops`, the ops of one entry of the
    /// definition in document order, those of its elements included, whose graph slots start at `base`, marks
    /// the ops they name consumed or placed, and ranks every op. An `emit: false` that hides a shared `use` is found here too,
    /// since an op that an `of` names is not hidden.
    pub(super) fn booleans(&mut self, base: usize, ops: &[Written<'_>]) {
        let own: Vec<Holds> = ops.iter().map(|op| self.holds(op)).collect();
        if let Some(first) = ops.first() {
            // What an element holds is its own, so the entry holds the element alone.
            let entry = self.places[first.slot].entry;
            let mut all = Holds::default();
            for (op, &own) in ops.iter().zip(&own) {
                if self.places[op.slot].entry == entry {
                    all.add(own);
                }
            }
            if let Some(key) = self.arounds[entry].key.clone() {
                self.holds.entry(key).or_default().add(all);
            }
        }
        if ops.iter().all(|op| op.path.is_none()) {
            return;
        }
        let count = self.graph.len() - base;
        // By slot from `base`: whether an op is a `difference`, the ops it holds, those its `of`
        // names, and the ops that hold or name it.
        let mut difference = vec![false; count];
        let mut holds: Vec<Vec<usize>> = vec![Vec::new(); count];
        let mut of: Vec<Vec<usize>> = vec![Vec::new(); count];
        let mut up: Vec<Vec<usize>> = vec![Vec::new(); count];
        let (mut mesh, mut shared) = (vec![false; count], vec![false; count]);
        let mut paths: BTreeMap<usize, &super::Position> = BTreeMap::new();
        let mut hidden: BTreeMap<usize, &super::Position> = BTreeMap::new();
        let mut ids: BTreeMap<(usize, &str), usize> = BTreeMap::new();
        // For a `place`, which may name an op of a scope around its own.
        let mut anywhere: BTreeMap<&str, usize> = BTreeMap::new();
        let mut placing = vec![false; count];
        // In an earlier release the op itself is the error.
        let places = !after("1.1", self.release);
        for (op, own) in ops.iter().zip(own) {
            let n = op.slot - base;
            (mesh[n], shared[n]) = (own.mesh, own.shared);
            difference[n] = string(op.value, "op") == Some("difference");
            let place = self.places[op.slot];
            if let Some(holder) = place.holder {
                holds[holder - base].push(n);
                // What an element holds does not merge into what is around it.
                if self.places[holder].entry == place.entry {
                    up[n].push(holder - base);
                }
            }
            if let Some(id) = string(op.value, "id") {
                // A second op with one id is an error of its own.
                ids.entry((place.scope, id)).or_insert(n);
                anywhere.entry(id).or_insert(n);
            }
            if let Some(path) = &op.path {
                placing[n] = places && op.places();
                if op.boolean() || placing[n] {
                    paths.insert(n, path);
                }
                if hides(op.value) {
                    hidden.insert(n, path);
                }
            }
        }
        let lists = placing
            .contains(&true)
            .then(|| Lists::new(base, ops, &self.places, &holds));
        for op in ops {
            let n = op.slot - base;
            let (Some(path), Some(Value::Array(list))) = (paths.get(&n), op.value.get_member("of"))
            else {
                continue;
            };
            let scope = self.places[op.slot].scope;
            let mut unknown = None;
            let mut seen = BTreeSet::new();
            let mut twice = None;
            for id in list {
                // An item that is not an id is reported where the op loads.
                let Value::String(id) = id else { continue };
                let named = match placing[n] {
                    true => {
                        let named = anywhere.get(id.as_str());
                        named.filter(|&&named| {
                            let list = self.places[base + named];
                            list.entry == self.places[op.slot].entry
                                && lists
                                    .as_ref()
                                    .is_some_and(|index| index.covering(list, n).is_some())
                        })
                    }
                    false => ids.get(&(scope, id.as_str())),
                };
                match named {
                    Some(_) if !seen.insert(id.as_str()) => {
                        twice.get_or_insert(id);
                    }
                    Some(&operand) => {
                        of[n].push(operand);
                        if placing[n] {
                            up[operand].push(n);
                        }
                    }
                    None => {
                        unknown.get_or_insert(id);
                    }
                }
            }
            // One error for each `of`, however many of its ids break a rule.
            let message = match (unknown, twice) {
                (Some(id), _) if placing[n] => {
                    format!("{id:?} names no op of a list that encloses this op")
                }
                (Some(id), _) => format!("{id:?} names no op of this entry in the boolean's scope"),
                (None, Some(id)) => format!("{id:?} is named twice"),
                (None, None) => continue,
            };
            self.report(invalid(&format!("{path}/of"), message));
        }
        // Only placements draw their targets. Boolean operands contribute
        // to the checks below, but never to a hidden shared use.
        if !hidden.is_empty() {
            let concealed = above(shared.clone(), &up);
            let named: BTreeSet<usize> = of.iter().flatten().copied().collect();
            for (n, path) in hidden {
                if concealed[n] && !named.contains(&n) && (!paths.contains_key(&n) || placing[n]) {
                    let what = "emit false on a shared use, or on an op that holds one, that no place or mirror draws";
                    self.report(invalid(&format!("{path}/emit"), what));
                }
            }
        }
        for (&n, _) in paths.iter().filter(|(&n, _)| !placing[n]) {
            for &operand in &of[n] {
                up[operand].push(n);
            }
        }
        let (meshed, shares) = (above(mesh, &up), above(shared, &up));
        for (&n, path) in paths.iter().filter(|(&n, _)| !placing[n]) {
            let any = |held: &[bool]| of[n].iter().any(|&o| held[o]);
            if difference[n] && any(&meshed) {
                let what = "a supplied mesh in an operand of a difference";
                self.report(invalid(&format!("{path}/of"), what));
            }
            if any(&shares) {
                let what = "a shared use in an operand (Annex C item 128)";
                self.report(invalid(&format!("{path}/of"), what));
            }
        }
        // Depth first in document order, each op after those it holds and names. A reference that
        // returns to an op of the chain closes a cycle, reported at the last `of` on it.
        let mut cycle = false;
        let mut state = vec![0u8; count];
        for root in ops.iter().map(|op| op.slot - base) {
            if state[root] != 0 {
                continue;
            }
            state[root] = 1;
            let mut chain = vec![(root, 0)];
            while let Some((n, next)) = chain.last_mut() {
                let n = *n;
                let edge = match holds[n].get(*next) {
                    Some(&held) => Some(held),
                    None => of[n].get(*next - holds[n].len()).copied(),
                };
                *next += 1;
                match edge {
                    Some(to) if state[to] == 0 => {
                        state[to] = 1;
                        chain.push((to, 0));
                    }
                    Some(to) if state[to] == 1 => {
                        cycle = true;
                        // An op stands in one place, so a cycle takes at least one `of`.
                        let last = chain.iter().rev().map(|(n, _)| *n);
                        if let Some(n) = last.into_iter().find(|n| paths.contains_key(n)) {
                            let path = format!("{}/of", paths[&n]);
                            self.report(invalid(&path, "a cycle of op references"));
                        }
                    }
                    Some(_) => {}
                    None => {
                        state[n] = 2;
                        if let Some(op) = &mut self.graph[base + n] {
                            op.rank = self.ranked.len();
                        }
                        self.ranked.push(base + n);
                        chain.pop();
                    }
                }
            }
        }
        if let Some(lists) = lists.filter(|_| !cycle) {
            self.placed(base, ops, &paths, &placing, (&holds, &of), &lists);
        }
        for (n, operands) in of.into_iter().enumerate().filter(|(n, _)| !placing[*n]) {
            for &o in &operands {
                if let Some(op) = &mut self.graph[base + o] {
                    op.fate = Fate::Consumed;
                }
            }
            if let Some(OpKind::Solid {
                solid: Solid::Boolean(boolean),
                ..
            }) = self.graph[base + n].as_mut().map(|op| &mut op.kind)
            {
                boolean.of = operands.into_iter().map(|o| base + o).collect();
            }
        }
    }

    /// What each `place` and `mirror` of an entry draws ([`Loader::booleans`], whose lists by slot from
    /// `base` these are). A boolean in an op that it draws brings its operands along, each of which
    /// stands in the list of the op drawn or in an op so drawn, so that the frame of every op stays
    /// what it is; any other is a load error at the `of`. An op that only a `place` or `mirror` names is
    /// not evaluated where it stands, so a boolean outside it that names an op in it is one too.
    fn placed(
        &mut self,
        base: usize,
        ops: &[Written<'_>],
        paths: &BTreeMap<usize, &super::Position>,
        placing: &[bool],
        (holds, of): (&[Vec<usize>], &[Vec<usize>]),
        lists: &Lists,
    ) {
        let boolean = |n: usize| paths.contains_key(&n) && !placing[n];
        // Document order visits a holder before its children. Count its
        // keys once, however many placements name those children.
        let mut keys = vec![0; holds.len()];
        for op in ops {
            let n = op.slot - base;
            let keyed =
                string(op.value, "op") == Some("repeat") && op.value.get_member("key").is_some();
            let depth = keys[n] + usize::from(keyed);
            for &child in &holds[n] {
                keys[child] = if self.places[base + child].entry == self.places[op.slot].entry {
                    depth
                } else {
                    0
                };
            }
        }
        // Only booleans can add siblings. Index their positions so a
        // reference to a group never walks all its descendants again.
        let mut consumed = BTreeSet::new();
        let mut booleans = BTreeMap::new();
        for n in (0..of.len()).filter(|&n| boolean(n)) {
            consumed.extend(of[n].iter().copied());
            booleans.insert(lists.first[n], n);
        }
        let mut roots = vec![false; of.len()];
        for n in (0..of.len()).filter(|&n| placing[n]) {
            for &root in &of[n] {
                roots[root] = true;
            }
        }
        let only: BTreeSet<usize> = (0..of.len())
            .filter(|n| roots[*n] && !consumed.contains(n))
            .map(|n| base + n)
            .collect();
        let mut cost = DrawCost::new(self, base, of, &only);
        let siblings = Siblings {
            base,
            places: &self.places,
            lists,
            booleans: &booleans,
            of,
        };
        let edges = Arc::new(siblings.edges());
        // Mark only dependencies of placements. Every sibling precedes
        // the roots drawing it, so one pass in reverse rank suffices.
        let order = self.ranked.iter().rev().take(ops.len());
        let mut needed = roots.clone();
        for &slot in order.clone() {
            let root = slot - base;
            if needed[root] {
                for &operand in &edges.next[root] {
                    needed[operand] = true;
                }
            }
        }
        let mut plans = BTreeMap::new();
        let mut drawn = BTreeMap::new();
        let mut scratch = Scratch::default();
        let mut unions = Unions::new(self.draw_work);
        let mut full = false;
        for &slot in order.rev() {
            let root = slot - base;
            if !needed[root] {
                continue;
            }
            if !full {
                match siblings.plan(root, &plans, &mut unions) {
                    Ok(plan) => {
                        plans.insert(root, plan);
                    }
                    Err(Full) => {
                        full = true;
                        plans.clear();
                    }
                }
            }
            if !roots[root] {
                continue;
            }
            let members = if full {
                scratch.collect(&edges, root);
                siblings.covered(root, &scratch).then(|| Members::Walk {
                    edges: Arc::clone(&edges),
                    root,
                    len: scratch.slots.len(),
                })
            } else {
                let plan = &plans[&root];
                (!plan.outside && plan.missing.is_none()).then(|| Members::Tree(plan.with.clone()))
            };
            let past = members
                .as_ref()
                .is_some_and(|set| cost.past_limit(root, set.len()));
            drawn.insert(root, members);
            // Keep the crossing plan. The ordinary recurrence over this
            // prefix already exceeds limitCost and reports it in order.
            if past {
                break;
            }
        }
        self.draw_work = unions.work;
        for (&n, path) in paths.iter().filter(|(&n, _)| placing[n]) {
            if of[n]
                .iter()
                .any(|root| drawn.get(root).is_some_and(Option::is_none))
            {
                let what =
                    "a boolean it draws names an operand that stands elsewhere than the op named";
                self.report(invalid(&format!("{path}/of"), what));
            }
        }
        // A boolean must stand inside the nearest placed-only holder of
        // its operand. If so, it is also inside every outer one. In document
        // order each subtree is a contiguous interval, unlike its slots.
        let mut nearest = vec![None; holds.len()];
        let Lists { first, last, .. } = lists;
        for op in ops {
            #[cfg(test)]
            tests::HOLDERS.with(|v| v.set(v.get() + 1));
            let n = op.slot - base;
            let holder = if only.contains(&op.slot) {
                Some(n)
            } else {
                nearest[n]
            };
            for &child in &holds[n] {
                nearest[child] = holder;
            }
        }
        for (&n, path) in paths.iter().filter(|(&n, _)| boolean(n)) {
            let lost =
                |&o: &usize| nearest[o].is_some_and(|h| first[n] <= first[h] || first[n] > last[h]);
            if of[n].iter().any(lost) {
                let what = "an operand in an op that only a place or mirror draws";
                self.report(invalid(&format!("{path}/of"), what));
            }
        }
        for &slot in &only {
            if let Some(op) = &mut self.graph[slot] {
                op.fate = Fate::Placed;
            }
        }
        for n in (0..of.len()).filter(|&n| placing[n]) {
            let draws = of[n].iter().filter_map(|root| {
                Some(Drawn {
                    op: base + root,
                    with: drawn.get(root)?.clone()?,
                    keys: keys[*root],
                })
            });
            let draws: Vec<Drawn> = draws.collect();
            if let Some(OpKind::Place { of, .. }) =
                self.graph[base + n].as_mut().map(|op| &mut op.kind)
            {
                *of = draws;
            }
        }
    }

    /// The `of` of a `difference` or `union` as written. The ids are resolved by
    /// [`Loader::booleans`] once the entry has loaded.
    pub(super) fn boolean(
        &mut self,
        name: &str,
        of: Option<&Value>,
        path: &str,
    ) -> Option<Boolean> {
        self.op_ids(of, path).then(|| Boolean {
            difference: name == "difference",
            ..Boolean::default()
        })
    }

    /// Whether `of` is a list of op ids, not empty.
    pub(super) fn op_ids(&mut self, of: Option<&Value>, path: &str) -> bool {
        match of {
            Some(Value::Array(ids)) if ids.is_empty() => {
                self.report(invalid(&format!("{path}/of"), "an empty of (O2)"));
                false
            }
            Some(Value::Array(ids)) => {
                let mut ok = true;
                for (i, id) in ids.iter().enumerate() {
                    if !matches!(id, Value::String(id) if is_id(id)) {
                        self.report(invalid(&format!("{path}/of/{i}"), "not an op id"));
                        ok = false;
                    }
                }
                ok
            }
            _ => {
                self.report(invalid(&format!("{path}/of"), "missing or not an array"));
                false
            }
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use crate::document::Document;
    use std::cell::Cell;

    thread_local! {
        pub(super) static VISITS: Cell<usize> = const { Cell::new(0) };
        pub(in crate::definition) static TREE_LIMIT: Cell<usize> = const { Cell::new(crate::definition::draw::MAX_WORK) };
        pub(super) static EDGES: Cell<usize> = const { Cell::new(0) };
        pub(in crate::definition) static BRANCHES: Cell<usize> = const { Cell::new(0) };
        pub(in crate::definition) static PREFIXES: Cell<usize> = const { Cell::new(0) };
        pub(super) static HOLDERS: Cell<usize> = const { Cell::new(0) };
    }

    // load_source_in loads the source, then loads its canonical form for
    // schema validation and digests. Each form builds its own op graph.
    const LOADS: usize = 2;

    fn document(ops: &str) -> String {
        format!(
            r#"{{"form":"source","kind":"definition","id":"example.org/placed",
            "version":"1.0.0","language":"ifcx-param/1.1","class":"IfcBuildingElementProxy",
            "inputs":{{}},"representations":[{{"identifier":"Body","ops":[{ops}]}}]}}"#
        )
    }

    fn load(ops: &str) {
        Document::load(&document(ops)).unwrap();
    }

    // #170. Every other group belongs to the same operand. Adding one
    // extra group to the even side changes a path but leaves the rest shared.
    fn interleaved(size: usize, roots: usize, max: usize, vary: bool) -> String {
        let mut ops = Vec::new();
        let mut sides = [Vec::new(), Vec::new()];
        for i in 0..size {
            ops.push(format!(r#"{{"op":"group","id":"g{i}","ops":[]}}"#));
            sides[i % 2].push(format!(r#""g{i}""#));
        }
        for (id, names) in ["even", "odd"].into_iter().zip(sides) {
            ops.push(format!(
                r#"{{"op":"union","id":"{id}","of":[{}]}}"#,
                names.join(",")
            ));
        }
        let mut names = Vec::new();
        for i in 0..roots {
            let left = if vary {
                let extra = (2 * i + 1) % size;
                ops.push(format!(
                    r#"{{"op":"union","id":"v{i}","of":["even","g{extra}"]}}"#
                ));
                format!("v{i}")
            } else {
                "even".into()
            };
            ops.push(format!(
                r#"{{"op":"union","id":"u{i}","of":["{left}","odd"]}}"#
            ));
            names.push(format!(r#""u{i}""#));
        }
        ops.push(format!(
            r#"{{"op":"repeat","id":"r","index":"i","max":{max},"count":0,
            "body":{{"op":"place","of":[{}]}}}}"#,
            names.join(",")
        ));
        document(&ops.join(","))
    }

    #[test]
    fn interleaved_draws_share_unchanged_branches() {
        for size in [128, 256] {
            for vary in [false, true] {
                let text = interleaved(size, size, 1, vary);
                BRANCHES.with(|v| v.set(0));
                Document::load(&text).unwrap();
                let branches = BRANCHES.with(Cell::get);
                assert!(branches <= LOADS * 50 * size, "{size} {vary}: {branches}");
            }
        }
    }

    #[test]
    fn drawn_members_stop_planning_only_past_limit_cost() {
        for size in [64, 128] {
            let text = interleaved(size, size, 10_000, false);
            EDGES.with(|v| v.set(0));
            let errs = Document::load(&text).unwrap_err();
            assert!(errs
                .into_iter()
                .any(|d| d.code == Some("limitCost") && d.path.as_deref() == Some("#")));
            // One edge per group, then two per complete root. Each root
            // draws both sides, all the groups and itself in every iteration.
            let stop = 1000 / (size + 3) + 1;
            assert_eq!(EDGES.with(Cell::get), size + 2 * stop);
        }
        // Groups and both sides cost 2n+2, repeat and count 2. Each
        // iteration costs 1 for the place and 2n+6 per named root.
        let text = interleaved(178, 33, 837, false);
        assert_eq!(
            Document::load(&text).unwrap().definition().cost,
            super::super::cost::MAX_COST - 1
        );
    }

    #[test]
    fn a_full_tree_budget_keeps_cost_and_the_draw_order() {
        use super::super::{draw, OpKind};
        let text = interleaved(64, 64, 1, true);
        let inspect = |doc: &Document| {
            let def = doc.definition();
            let mut order = Vec::new();
            let mut scratch = draw::Scratch::default();
            for op in &def.graph {
                if let OpKind::Place { of, .. } = &op.kind {
                    for drawn in of {
                        let mut got = Vec::new();
                        drawn.with.reverse(&mut scratch, &mut |slot| got.push(slot));
                        assert_eq!(drawn.with.len(), got.len());
                        order.push(got);
                    }
                }
            }
            (def.cost, order)
        };
        let expected = inspect(&Document::load(&text).unwrap());
        assert_eq!(expected.1.len(), 64);
        BRANCHES.with(|n| n.set(0));
        TREE_LIMIT.with(|n| n.set(100));
        let small = Document::load(&text);
        TREE_LIMIT.with(|n| n.set(draw::MAX_WORK));
        assert!(BRANCHES.with(Cell::get) <= LOADS * 100);
        assert_eq!(inspect(&small.unwrap()), expected);
    }

    #[test]
    fn walking_shared_edges_checks_the_same_sibling_requirements() {
        let source = |names| {
            document(&format!(
                r#"
            {{"op":"group","id":"a","ops":[{{"op":"group","id":"inner","ops":[]}}]}},
            {{"op":"group","id":"b","ops":[{{"op":"union","of":["inner"]}}]}},
            {{"op":"union","id":"u","of":[{names}]}},
            {{"op":"place","of":["u"]}}"#
            ))
        };
        let valid = source(r#""a","b""#);
        let invalid = source(r#""b""#);
        let diagnostic = |text: &str| {
            Document::load(text)
                .unwrap_err()
                .into_iter()
                .map(|d| (d.path, d.code, d.message))
                .collect::<Vec<_>>()
        };
        let expected = Document::load(&valid).unwrap().definition().cost;
        let error = diagnostic(&invalid);
        assert!(error.iter().any(|(_, _, m)| m.contains("stands elsewhere")));
        TREE_LIMIT.with(|n| n.set(0));
        assert_eq!(Document::load(&valid).unwrap().definition().cost, expected);
        assert_eq!(diagnostic(&invalid), error);
        TREE_LIMIT.with(|n| n.set(super::super::draw::MAX_WORK));
    }

    #[test]
    fn drawn_members_do_not_add_cases_or_count_a_placed_only_holder() {
        // Each case costs three per iteration. Together the cases would
        // draw over ten million members. Only one case counts. The other
        // large repeat is only drawn by a repeat of maximum zero.
        let ops = r#"{"op":"group","id":"g","ops":[]},
            {"op":"repeat","id":"a","index":"i","count":0,"max":190,
             "body":{"op":"repeat","id":"b","index":"j","count":0,"max":10000,
             "body":{"op":"switch","id":"s","on":"= E.a","cases":{
                "a":{"op":"place","of":["g"]},"b":{"op":"place","of":["g"]},
                "c":{"op":"place","of":["g"]},"d":{"op":"place","of":["g"]},
                "e":{"op":"place","of":["g"]},"f":{"op":"place","of":["g"]}}}}},
            {"op":"repeat","id":"p","index":"k","count":0,"max":10000,
             "body":{"op":"repeat","id":"q","index":"l","count":0,"max":10000,
             "body":{"op":"place","of":["g"]}}},
            {"op":"repeat","id":"z","index":"m","count":0,"max":0,
             "body":{"op":"place","of":["p"]}},
            {"op":"group","id":"last","ops":[]},{"op":"place","of":["last"]}"#;
        let text = document(ops).replace(
            r#""inputs":{}"#,
            r#""inputs":{},"enums":{"E":["a","b","c","d","e","f"]}"#,
        );
        let doc = Document::load(&text).unwrap();
        assert_eq!(
            doc.definition().cost,
            2 + 190 * (2 + 10000 * (2 + 3)) + 2 + 3
        );
    }

    #[test]
    fn placed_roots_reuse_operands_and_their_descendants() {
        for size in [32, 64] {
            for chain in [true, false] {
                let children = vec![r#"{"op":"group","ops":[]}"#; size].join(",");
                let mut ops = format!(r#"{{"op":"group","id":"g","ops":[{children}]}}"#);
                let mut names = Vec::new();
                for i in 0..size {
                    let target = if chain && i > 0 {
                        format!("u{}", i - 1)
                    } else {
                        "g".into()
                    };
                    ops.push_str(&format!(
                        r#",{{"op":"union","id":"u{i}","of":["{target}"]}}"#
                    ));
                    names.push(format!(r#""u{i}""#));
                }
                ops.push_str(&format!(r#",{{"op":"place","of":[{}]}}"#, names.join(",")));
                EDGES.with(|v| v.set(0));
                BRANCHES.with(|v| v.set(0));
                load(&ops);
                assert_eq!(EDGES.with(Cell::get), LOADS * size);
                // A new sibling copies at most one branch per bit of the slot.
                let branches = BRANCHES.with(Cell::get);
                assert!(branches >= LOADS * size && branches <= LOADS * size * 8);
            }
        }
    }

    #[test]
    fn hidden_placements_share_one_pass() {
        for size in [8, 16] {
            // Grow both the target and the number of placements that draw it.
            let children = vec![r#"{"op":"group","ops":[]}"#; size - 1].join(",");
            let mut ops = format!(r#"{{"op":"group","id":"g","ops":[{children}]}}"#);
            for _ in 0..size {
                ops.push_str(r#",{"op":"group","emit":false,"ops":[{"op":"place","of":["g"]}]}"#);
            }
            VISITS.with(|v| v.set(0));
            load(&ops);
            // Hidden children, operand meshes and operand children.
            let slots = size + 2 * size;
            assert_eq!(VISITS.with(Cell::get), LOADS * 3 * slots);
        }
    }

    #[test]
    fn siblings_share_their_pointer_prefix() {
        for size in [16, 32] {
            let mut body = String::from(r#"{"op":"group","id":"a","ops":[]}"#);
            for _ in 0..size {
                body.push_str(r#",{"op":"union","of":["a"]}"#);
            }
            PREFIXES.with(|v| v.set(0));
            load(&format!(r#"{{"op":"group","ops":[{body}]}}"#));
            // The representation list and the group list, in both forms.
            assert_eq!(PREFIXES.with(Cell::get), 2 * LOADS);
        }
    }

    #[test]
    fn boolean_operands_share_their_holder_index() {
        for size in [8, 16] {
            let mut body = String::from(
                r#"{"op":"group","id":"a","ops":[]},{"op":"group","id":"b","ops":[]}"#,
            );
            for _ in 0..size {
                body.push_str(r#",{"op":"union","of":["a","b"]}"#);
            }
            // Half the slots are unions. The other half include the two
            // operands, their extra holders, the named group and its place.
            for _ in 4..size {
                body = format!(r#"{{"op":"group","ops":[{body}]}}"#);
            }
            HOLDERS.with(|v| v.set(0));
            load(&format!(
                r#"{{"op":"group","id":"g","ops":[{body}]}},{{"op":"place","of":["g"]}}"#
            ));
            assert_eq!(HOLDERS.with(Cell::get), LOADS * 2 * size);
        }
    }
}
