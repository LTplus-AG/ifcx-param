// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The static recurrence of `spec/limits.md` that bounds a definition's expansion before anything
//! is evaluated: Uses(d) against `limitUseCount` and Cost(d) against `limitCost`. Depth(d) is
//! read off the pins ([`super::nest`]). Every op weighs 1 for now: the kernel weights come in M1a, and as each is
//! at least 1 this never rejects a document the measured weights accept (provisional,
//! `spec/limits.md`, 2026-12-11).

use std::collections::BTreeMap;

use super::{LoadError, Op, OpKind, Solid, Target};
use crate::expr::{Lit, Node, NodeKind};

/// `limitCost`: the weighted cost of the root definition.
pub(super) const MAX_COST: u64 = 10_000_000;

/// The provisional weight w(o) of every op, a profile op included.
const WEIGHT: u64 = 1;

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

/// Uses(d), Cost(d) and Booleans(d) of one definition; Depth(d) is read off its pins
/// ([`super::nest`]).
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Bounds {
    pub(super) uses: u64,
    pub(super) cost: u64,
    /// Set where a definition loads, from [`super::boolean::depth`]; [`bounds`] leaves it at 0.
    pub(super) booleans: u32,
}

/// A use that failed to load: an empty slot that still adds one use and the bounds of its
/// definition as far as they are known, and the errors of its `ref`.
#[derive(Debug)]
pub(super) struct Past {
    pub(super) bounds: Bounds,
    pub(super) errors: Vec<LoadError>,
}

/// Which slots Uses(d) and Cost(d) count through the ops above them: the entries' ops, and the
/// ops held by a counted op, unless an error left it empty or it is a `repeat` of `max` 0.
pub(super) fn counted(graph: &[Option<Op>], entries: &[usize]) -> Vec<bool> {
    let mut counted = vec![false; graph.len()];
    for &slot in entries {
        counted[slot] = true;
    }
    // An op's children sit in later slots than the op, so one pass from the start sees it first.
    for (slot, op) in graph.iter().enumerate() {
        let Some(op) = op.as_ref().filter(|_| counted[slot]) else {
            continue;
        };
        let held: &mut dyn Iterator<Item = &usize> = match &op.kind {
            OpKind::Group(ops) => &mut ops.iter(),
            OpKind::Switch { cases, .. } => &mut cases.values().flatten(),
            OpKind::Repeat { max, body, .. } if *max > 0 => &mut body.iter(),
            _ => continue,
        };
        for &child in held {
            counted[child] = true;
        }
    }
    counted
}

/// What Uses(d) and Cost(d) count, kept so that step 4 can count them again with the slot
/// candidates in effect: each graph slot's own weight, the weight of every expression, and the
/// slots of the envelopes and of the entries' ops.
#[derive(Debug, Clone, Default)]
pub(super) struct Recurrence {
    pub(super) own: BTreeMap<usize, u64>,
    pub(super) weight: u64,
    pub(super) envelopes: Vec<usize>,
    pub(super) entries: Vec<usize>,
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
/// included in Uses. At load a `ref` reaches its definition and a `slot` nothing yet.
pub(super) fn at_load(target: &Target) -> Bounds {
    match target {
        Target::Ref(d) => Bounds {
            uses: d.uses.saturating_add(1),
            cost: d.cost,
            booleans: d.boolean_depth,
        },
        // Counted as its own nodes until step 4 knows its candidate (`spec/limits.md`).
        Target::Slot(_) => Bounds::default(),
    }
}

/// The bounds of a definition whose expressions weigh `weight` in all, given each graph slot's
/// own weight (a `repeat`'s key included), the slots of its envelopes and those of its entries'
/// ops, and what the `use` in each slot reaches. A slot an error left empty weighs one op and
/// none of its nodes, which may be a key a `max` of 0 never charges, and reaches no use, so
/// each bound is a lower bound that can be reported next to that error; an empty slot in `past`
/// adds its bounds. Saturates rather than overflow.
pub(super) fn bounds(
    graph: &[impl GraphSlot],
    own: &BTreeMap<usize, u64>,
    past: &BTreeMap<usize, Past>,
    weight: u64,
    (envelopes, entries): (&[usize], &[usize]),
    reach: impl Fn(usize, &Target) -> Bounds,
) -> Bounds {
    let mut cost = vec![0u64; graph.len()];
    let mut uses = vec![0u64; graph.len()];
    let sum = |of: &[u64], ops: &[usize]| ops.iter().fold(0u64, |s, &i| s.saturating_add(of[i]));
    let most = |of: &[u64], cases: &BTreeMap<String, Vec<usize>>| {
        cases.values().map(|c| sum(of, c)).max().unwrap_or(0)
    };
    // An op's children sit in later slots than the op, so one pass from the end sees them first.
    for (slot, op) in graph.iter().enumerate().rev() {
        let n = own.get(&slot).copied().unwrap_or_default();
        let (n, inner, reached) = match op.op().map(|op| &op.kind) {
            None => past.get(&slot).map_or((0, 0, 0), |p| {
                (0, p.bounds.cost, p.bounds.uses.saturating_add(1))
            }),
            // An `extrude` or `revolve` adds its profile op's weight.
            Some(OpKind::Solid {
                solid: Solid::Extrude { .. } | Solid::Revolve { .. },
                ..
            }) => (n, WEIGHT, 0),
            Some(OpKind::Solid { .. }) => (n, 0, 0),
            Some(OpKind::Group(ops)) => (n, sum(&cost, ops), sum(&uses, ops)),
            Some(OpKind::Switch { cases, .. }) => (n, most(&cost, cases), most(&uses, cases)),
            // The key is counted once per iteration, apart from the op's own nodes.
            Some(OpKind::Repeat { max, key, body, .. }) => {
                let max = *max as u64;
                let key = key.as_ref().map_or(0, nodes);
                let each = key.saturating_add(sum(&cost, body));
                let reached = max.saturating_mul(sum(&uses, body));
                (n.saturating_sub(key), max.saturating_mul(each), reached)
            }
            Some(OpKind::Use { target, .. }) => {
                let b = reach(slot, target);
                (n, b.cost, b.uses)
            }
        };
        cost[slot] = WEIGHT.saturating_add(n).saturating_add(inner);
        uses[slot] = reached;
    }
    // The nodes outside the ops (derived values, checks, entries' `when`, ...) count once.
    let outside = weight - own.values().sum::<u64>();
    Bounds {
        uses: sum(&uses, entries),
        cost: sum(&cost, envelopes)
            .saturating_add(sum(&cost, entries))
            .saturating_add(outside),
        booleans: 0,
    }
}
