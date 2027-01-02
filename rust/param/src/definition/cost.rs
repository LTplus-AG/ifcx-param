// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The static recurrence of `spec/limits.md` that bounds a definition's expansion before anything
//! is evaluated: Uses(d) against `limitUseCount` and Cost(d) against `limitCost`. Depth(d) is
//! read off the pins ([`super::nest`]). The op weights come from the instruction counts of
//! `rust/op-bench` (Annex C item 22).

use std::collections::BTreeMap;

use super::body_key::Slots;
use super::{Fate, LoadError, Op, OpKind, Solid, Target};
use crate::expr::{Lit, Node, NodeKind, Type, Typed};
use crate::jcs::Value;

/// `limitCost`: the weighted cost of the root definition.
pub(super) const MAX_COST: u64 = 10_000_000;

/// The least that an op, an iteration of a `repeat`, a representation entry and a port count. An op
/// that failed to load counts it too, so the count is a lower bound.
pub(super) const LEAST: u64 = 1;

/// What a placed `use` pays for each input and package of its definition, for each inline table that
/// checks its values and each input such a table compares, and for each member of its slot value
/// (`spec/limits.md`, Op weights).
const INPUT: u64 = 1;
const PACKAGE: u64 = 11;
const CHECK: u64 = 1;
const COMPARED: u64 = 1;
const MEMBER: u64 = 3;

/// M(o) of `spec/limits.md` (The static recurrence) for the `values` of a slot value.
pub(super) fn members(values: &BTreeMap<String, Value>) -> u64 {
    MEMBER * values.len() as u64
}

/// w(o) of `spec/limits.md` (Op weights), the profile's added to an `extrude` or `revolve`.
/// Those of `difference` and `union` count no kernel.
fn op_weight(kind: &OpKind) -> u64 {
    match kind {
        OpKind::Group(_) => 1,
        OpKind::Switch { .. } => 1,
        OpKind::Repeat { .. } => 1,
        OpKind::Place { .. } => 1,
        OpKind::Use { .. } | OpKind::Element(_) => 13,
        OpKind::Solid { solid, .. } => match solid {
            Solid::Curve { kind: "arc", .. } => 669,
            Solid::Curve { kind: "line", .. } => 49,
            Solid::Curve { .. } => 55,
            Solid::Block(_) => 49,
            Solid::Mesh(_) => 69,
            Solid::Boolean(_) => 1,
            Solid::Extrude { profile, .. } => 1 + profile_weight(profile.op),
            Solid::Revolve { profile, .. } => 309 + profile_weight(profile.op),
        },
    }
}

fn profile_weight(op: &str) -> u64 {
    match op {
        "rectangle" => 68,
        "rectangleHollow" => 141,
        "circle" => 669,
        "circleHollow" => 1339,
        "polygon" => 55,
        _ => unreachable!("PROFILES has no other op"),
    }
}

/// The nodes Cost(d) counts in an expression: as `limitAstNodes` counts them, but a string `lit`
/// of n code points counts 1 + ⌊n / 64⌋.
pub(super) fn nodes(node: &Node) -> u64 {
    match &node.kind {
        NodeKind::Lit(Lit::String(s)) => 1 + s.chars().count() as u64 / 64,
        NodeKind::Lit(_) | NodeKind::Ref(_) => 1,
        NodeKind::Get(inner, _) | NodeKind::Lambda(_, inner) => 1 + nodes(inner),
        NodeKind::Call { args, .. } | NodeKind::List(args) => {
            1 + args.iter().map(nodes).sum::<u64>()
        }
    }
}

/// What Cost(d) counts in an expression beside its [`nodes`]: the elements that its `flatten` calls
/// give, those of an untaken branch too, since each evaluation may type the expression anew.
pub(super) fn flattened(typed: &Typed<'_>) -> u64 {
    let given = match (&typed.node.kind, &typed.ty) {
        (NodeKind::Call { op, .. }, Type::List(items)) if op.name == "flatten" => items.len(),
        _ => 0,
    };
    given as u64 + typed.args.iter().map(flattened).sum::<u64>()
}

/// Uses(d), Cost(d), Slots(d, R), Placed(d) and Booleans(d) of one definition; Depth(d) is read off
/// its pins ([`super::nest`]).
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Bounds {
    pub(super) uses: u64,
    pub(super) cost: u64,
    /// Slots(d, R) for each identifier R, from [`super::body_key::paths`]; [`bounds`] leaves it at 0.
    pub(super) slots: Slots,
    /// Placed(d): the bytes of the slots by path in the body keys of the shared children it places,
    /// at any depth.
    pub(super) placed: u64,
    /// Set where a definition loads, from [`super::boolean::depth`]; [`bounds`] leaves it at 0.
    pub(super) booleans: u32,
}

impl Bounds {
    /// SlotBytes(d), which `limitSlotBytes` bounds: the greatest over the identifiers, and Placed(d).
    pub(super) fn slot_bytes(&self) -> u64 {
        let own = self.slots.iter().map(|s| s.bytes).max();
        own.unwrap_or(0).saturating_add(self.placed)
    }
}

/// The slots of the ops that `op` holds: a group's, those of every case, a repeat's body, those of the
/// entries of an element.
pub(super) fn held(op: &Op) -> Box<dyn Iterator<Item = &usize> + '_> {
    match &op.kind {
        OpKind::Group(ops) | OpKind::Repeat { body: ops, .. } => Box::new(ops.iter()),
        OpKind::Switch { cases, .. } => Box::new(cases.values().flatten()),
        OpKind::Element(element) => Box::new(element.ops()),
        _ => Box::new(std::iter::empty()),
    }
}

/// A use that failed to load: an empty slot that still adds one use and the bounds of its
/// definition as far as they are known, and the errors of its `ref`.
#[derive(Debug)]
pub(super) struct Past {
    pub(super) bounds: Bounds,
    pub(super) errors: Vec<LoadError>,
    /// Named only by a `place` or `mirror`, so counted where drawn, not where it stands.
    pub(super) placed: bool,
}

// A placement target contributes where drawn, not where it stands.
fn stands(op: &impl GraphSlot, past: Option<&Past>) -> bool {
    match op.op() {
        Some(op) => op.fate != Fate::Placed,
        None => past.is_none_or(|p| !p.placed),
    }
}

/// Slots whose Uses and Cost reach an entry. Follow the same edges as
/// `bounds`, including placements that draw an earlier op.
pub(super) fn counted(
    graph: &[Option<Op>],
    past: &BTreeMap<usize, Past>,
    entries: &[usize],
) -> Vec<bool> {
    let standing = |slot: usize| stands(&graph[slot], past.get(&slot));
    let mut counted = vec![false; graph.len()];
    let mut drawn = vec![false; graph.len()];
    let mut work = Vec::new();
    // Mark on push so `work` stays bounded by `graph.len()`.
    let push = |slot: usize, counted: &mut [bool], work: &mut Vec<usize>| {
        if !std::mem::replace(&mut counted[slot], true) {
            work.push(slot);
        }
    };
    for &slot in entries {
        if standing(slot) {
            push(slot, &mut counted, &mut work);
        }
    }
    while let Some(slot) = work.pop() {
        let Some(op) = &graph[slot] else { continue };
        match &op.kind {
            OpKind::Repeat { max: 0, .. } => {}
            OpKind::Place { of, .. } => {
                // Read each target list once, even when several placements
                // name it. A drawn member may itself have Fate::Placed.
                for d in of {
                    if !std::mem::replace(&mut drawn[d.op], true) {
                        for &member in d.with.iter() {
                            push(member, &mut counted, &mut work);
                        }
                    }
                }
            }
            _ => {
                for &child in held(op) {
                    if standing(child) {
                        push(child, &mut counted, &mut work);
                    }
                }
            }
        }
    }
    counted
}

/// What the recurrence counts, kept so that step 4 can count it again with the slot candidates in
/// effect: each graph slot's own weight, the weight of every expression, the slots of the
/// envelopes and of the entries' ops, and the representation of each slot
/// ([`super::body_key::reps`]).
#[derive(Debug, Clone, Default)]
pub(super) struct Recurrence {
    pub(super) own: BTreeMap<usize, u64>,
    pub(super) weight: u64,
    pub(super) envelopes: Vec<usize>,
    pub(super) entries: Vec<usize>,
    pub(super) reps: Vec<Option<usize>>,
    /// What each placement pays for this definition, [`placed`].
    pub(super) placed: u64,
}

/// E(d) of `spec/limits.md` (The static recurrence): the `inputs` of a definition and its `packages`,
/// which each placement of it reads again, and its inline tables that compare inputs, given how many each does.
pub(super) fn placed(inputs: usize, packages: usize, compared: impl Iterator<Item = usize>) -> u64 {
    let checks: u64 = compared.map(|n| CHECK + COMPARED * n as u64).sum();
    INPUT * inputs as u64 + PACKAGE * packages as u64 + checks
}

/// A slot of an op graph: an op, or while loading, an op or the gap an error left.
pub(super) trait GraphSlot {
    fn op(&self) -> Option<&Op>;
}

impl GraphSlot for Op {
    fn op(&self) -> Option<&Op> {
        Some(self)
    }
}

impl GraphSlot for Option<Op> {
    fn op(&self) -> Option<&Op> {
        self.as_ref()
    }
}

/// What one `use` adds below its own nodes: Cost and Uses of what it reaches, the use itself
/// included in Uses, and in Cost what it pays to place it. At load a `ref` reaches its definition
/// and a `slot` nothing yet.
pub(super) fn at_load(target: &Target) -> Bounds {
    match target {
        Target::Ref(d) => Bounds {
            uses: d.uses.saturating_add(1),
            cost: d.cost.saturating_add(d.recurrence.placed),
            slots: d.slots,
            placed: d.placed,
            booleans: d.boolean_depth,
        },
        // Counted as its own nodes until step 4 knows its candidate (`spec/limits.md`).
        Target::Slot(_) => Bounds::default(),
    }
}

/// The bounds of a definition whose expressions weigh `weight` in all, given each graph slot's
/// own weight (a `repeat`'s key included), the slots of its envelopes and those of its entries'
/// ops, and what the `use` in each slot reaches. `order` lists the slots of each entry with an
/// `of`, each op after those it holds and names. A slot an error left empty weighs [`LEAST`] and
/// none of its nodes, which may be a key a `max` of 0 never charges, and reaches no use, so
/// each bound is a lower bound that can be reported next to that error; an empty slot in `past`
/// adds its bounds. A shared `use` places a child with body keys of its own. Saturates rather than
/// overflow.
pub(super) fn bounds(
    graph: &[impl GraphSlot],
    own: &BTreeMap<usize, u64>,
    past: &BTreeMap<usize, Past>,
    weight: u64,
    (envelopes, entries, order): (&[usize], &[usize], &[usize]),
    reach: impl Fn(usize, &Target) -> Bounds,
) -> Bounds {
    let mut cost = vec![0u64; graph.len()];
    let mut uses = vec![0u64; graph.len()];
    let mut placed = vec![0u64; graph.len()];
    // All members precede the first placement of a root. Sum each list
    // once per recurrence, then charge that sum for every occurrence.
    let mut sums = BTreeMap::new();
    let add = |a: [u64; 3], b: [u64; 3]| std::array::from_fn(|i| a[i].saturating_add(b[i]));
    let sum = |of: &[u64], ops: &[usize]| {
        let costs = ops
            .iter()
            .filter(|&&i| stands(&graph[i], past.get(&i)))
            .map(|&i| of[i]);
        costs.fold(0, u64::saturating_add)
    };
    let most = |of: &[u64], cases: &BTreeMap<String, Vec<usize>>| {
        cases.values().map(|c| sum(of, c)).max().unwrap_or(0)
    };
    // An op's children sit in later slots than the op, so one pass from the end sees them first.
    // What a `place` names may sit before it, and `order` has those entries.
    let mut ordered = vec![false; graph.len()];
    order.iter().for_each(|&slot| ordered[slot] = true);
    let others = (0..graph.len()).rev().filter(|&slot| !ordered[slot]);
    for slot in others.chain(order.iter().copied()) {
        let op = &graph[slot];
        let n = own.get(&slot).copied().unwrap_or_default();
        let (n, inner, reached, below) = match op.op().map(|op| &op.kind) {
            None => past.get(&slot).map_or((0, 0, 0, 0), |p| {
                let b = &p.bounds;
                (0, b.cost, b.uses.saturating_add(1), b.placed)
            }),
            // A name in an `of` counts as a node.
            Some(OpKind::Solid {
                solid: Solid::Boolean(boolean),
                ..
            }) => (n, boolean.of.len() as u64, 0, 0),
            Some(OpKind::Solid { .. }) => (n, 0, 0, 0),
            // Each op it draws, and a name in an `of` as a node.
            Some(OpKind::Place { of, .. }) => {
                let each = of.iter().map(|d| {
                    *sums.entry(d.op).or_insert_with(|| {
                        #[cfg(test)]
                        super::boolean::tests::SUMMED.with(|n| n.set(n.get() + d.with.len()));
                        d.with
                            .iter()
                            .fold([0; 3], |sum, &i| add(sum, [cost[i], uses[i], placed[i]]))
                    })
                });
                let [inner, reached, below] = each.fold([0; 3], add);
                (n, inner.saturating_add(of.len() as u64), reached, below)
            }
            Some(OpKind::Group(ops)) => (n, sum(&cost, ops), sum(&uses, ops), sum(&placed, ops)),
            Some(OpKind::Switch { cases, .. }) => {
                let [cost, uses, placed] = [&cost, &uses, &placed].map(|of| most(of, cases));
                (n, cost, uses, placed)
            }
            // The key is counted once per iteration, apart from the op's own nodes.
            Some(OpKind::Repeat {
                max,
                key_nodes,
                body,
                ..
            }) => {
                let (max, key) = (*max as u64, *key_nodes);
                let each = key.saturating_add(sum(&cost, body)).max(LEAST);
                let [reached, below] = [&uses, &placed].map(|of| max.saturating_mul(sum(of, body)));
                let n = n.saturating_sub(key);
                (n, max.saturating_mul(each), reached, below)
            }
            // A child of its own, counted as a use. Each of its entries counts as a node, so that one without
            // ops is not free.
            Some(OpKind::Element(element)) => {
                let ops: Vec<usize> = element.ops().copied().collect();
                let reached = sum(&uses, &ops).saturating_add(1);
                let inner = sum(&cost, &ops).saturating_add(element.entries.len() as u64);
                (n, inner, reached, sum(&placed, &ops))
            }
            Some(OpKind::Use { target, shared, .. }) => {
                let b = reach(slot, target);
                let below = match shared {
                    true => b.slot_bytes(),
                    false => b.placed,
                };
                (n, b.cost, b.uses, below)
            }
        };
        let w = op.op().map_or(LEAST, |op| op_weight(&op.kind));
        cost[slot] = w.saturating_add(n).saturating_add(inner);
        uses[slot] = reached;
        placed[slot] = below;
    }
    // The nodes outside the ops (derived values, checks, entries' `when`, ...) count once.
    let outside = weight - own.values().sum::<u64>();
    Bounds {
        uses: sum(&uses, entries),
        cost: sum(&cost, envelopes)
            .saturating_add(sum(&cost, entries))
            .saturating_add(outside),
        slots: Slots::default(),
        placed: sum(&placed, entries),
        booleans: 0,
    }
}
