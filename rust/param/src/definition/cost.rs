// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Cost(d), the static recurrence of `spec/limits.md` that bounds a definition's work before
//! anything is evaluated, against `limitCost`. Every op weighs 1 for now: the kernel weights come
//! in M1a, and as each is at least 1 this never rejects a document the measured weights accept
//! (provisional, `spec/limits.md`, 2026-12-11).

use std::collections::BTreeMap;

use super::{Op, OpKind, Solid};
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

/// Cost(d) of a definition whose expressions weigh `weight` in all, given each graph slot's own
/// weight (a `repeat`'s key included) and the slots of its envelopes and entries' ops. A slot an
/// error left empty weighs its own nodes and one op, so the total is a lower bound that can be
/// reported next to that error. Saturates rather than overflow.
pub(super) fn total<'a>(
    graph: &[Option<Op>],
    own: &BTreeMap<usize, u64>,
    weight: u64,
    roots: impl IntoIterator<Item = &'a usize>,
) -> u64 {
    let mut cost = vec![0u64; graph.len()];
    let sum =
        |cost: &[u64], ops: &[usize]| ops.iter().fold(0u64, |s, &i| s.saturating_add(cost[i]));
    // An op's children sit in later slots than the op, so one pass from the end sees them first.
    for (slot, op) in graph.iter().enumerate().rev() {
        let n = own.get(&slot).copied().unwrap_or_default();
        let (n, inner) = match op.as_ref().map(|op| &op.kind) {
            None | Some(OpKind::Solid { .. }) => (n, 0),
            Some(OpKind::Group(ops)) => (n, sum(&cost, ops)),
            Some(OpKind::Switch { cases, .. }) => {
                (n, cases.values().map(|c| sum(&cost, c)).max().unwrap_or(0))
            }
            // The key is counted once per iteration, apart from the op's own nodes.
            Some(OpKind::Repeat { max, key, body, .. }) => {
                let key = key.as_ref().map_or(0, nodes);
                let each = key.saturating_add(sum(&cost, body));
                (n.saturating_sub(key), (*max as u64).saturating_mul(each))
            }
        };
        // An `extrude` adds its profile op's weight.
        let profile = match op.as_ref().map(|op| &op.kind) {
            Some(OpKind::Solid {
                solid: Solid::Extrude { .. },
                ..
            }) => WEIGHT,
            _ => 0,
        };
        cost[slot] = (WEIGHT + profile).saturating_add(n).saturating_add(inner);
    }
    // The nodes outside the ops (derived values, checks, entries' `when`, ...) count once.
    let outside = weight - own.values().sum::<u64>();
    roots
        .into_iter()
        .fold(outside, |s, &slot| s.saturating_add(cost[slot]))
}
