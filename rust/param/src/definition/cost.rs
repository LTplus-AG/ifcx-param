// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Cost(d), the static recurrence of `spec/limits.md` that bounds a definition's work before
//! anything is evaluated, against `limitCost`. Every op weighs 1 for now: the kernel weights come
//! in M1a, and as each is at least 1 this never rejects a document the measured weights accept
//! (provisional, `spec/limits.md`, 2026-12-11).

use std::collections::BTreeMap;

use super::{Op, OpKind, Solid};

/// `limitCost`: the weighted cost of the root definition.
pub(super) const MAX_COST: u64 = 10_000_000;

/// The provisional weight w(o) of every op, a profile op included.
const WEIGHT: u64 = 1;

/// The cost of each op of `graph` by the recurrence, given each slot's own AST nodes N(o) and, for
/// a `repeat`, its key's: a `repeat` costs its `max` times its key and body, a `switch` its
/// greatest case. Saturates rather than overflow.
pub(super) fn op_costs(graph: &[Op], own: &BTreeMap<usize, (u64, u64)>) -> Vec<u64> {
    let mut cost = vec![0u64; graph.len()];
    let sum =
        |cost: &[u64], ops: &[usize]| ops.iter().fold(0u64, |s, &i| s.saturating_add(cost[i]));
    // An op's children sit in later slots than the op, so one pass from the end sees them first.
    for (slot, op) in graph.iter().enumerate().rev() {
        let (n, key) = own.get(&slot).copied().unwrap_or_default();
        let inner = match &op.kind {
            OpKind::Solid {
                solid: Solid::Extrude { .. },
                ..
            } => WEIGHT,
            OpKind::Solid { .. } => 0,
            OpKind::Group(ops) => sum(&cost, ops),
            OpKind::Switch { cases, .. } => {
                cases.values().map(|c| sum(&cost, c)).max().unwrap_or(0)
            }
            OpKind::Repeat { max, body, .. } => {
                (*max as u64).saturating_mul(key.saturating_add(sum(&cost, body)))
            }
        };
        cost[slot] = WEIGHT.saturating_add(n).saturating_add(inner);
    }
    cost
}
