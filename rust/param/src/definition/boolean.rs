// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Loading what the `of` of a `difference` or `union` names (`spec/ops.md`, Solids, O2; the
//! sketch's Supplied meshes, Union only), once every op of a representation entry has loaded, and
//! putting the boolean's record together from the records of its operands (`spec/hashes-records.md`,
//! Procedural records, H2).
//!
//! Load errors, each at the `of` that breaks the rule: an id that names no op of the entry in the
//! boolean's scope, a cycle of op references, and a supplied mesh in an operand of a `difference`.
//! Unsupported, since the spec gives them no record or no rule: an operand that is a `group`,
//! `switch`, `repeat` or `use`, an op that two `of`s name or one names twice, and booleans nested
//! deeper than [`MAX_RANK`].

use std::collections::BTreeMap;

use super::{invalid, unsupported, Fate, Loader, Member, OpKind, Solid};
use crate::expr::is_id;
use crate::jcs::Value;

/// How deep booleans may name booleans. Each level nests its operands' records two JSON levels
/// deeper, so a record set stays within the 600 levels of `limitJsonDepth`, which every reader of
/// a document takes. The spec has no limit for it yet.
const MAX_RANK: usize = 256;

/// A `difference` or `union`.
#[derive(Debug, Clone, Default)]
pub(super) struct Boolean {
    /// A `difference`; otherwise a `union`.
    pub(super) difference: bool,
    /// The graph slots of its operands, in `of` order.
    pub(super) of: Vec<usize>,
    /// 1, or one more than the highest rank of a boolean it names.
    pub(super) rank: usize,
    /// An operand's record is not known where the boolean stands: the operand comes after it in
    /// document order, or is itself such a boolean.
    pub(super) late: bool,
}

impl Boolean {
    /// The boolean's record: `record` with the `operands` that `held` has a record for, in `of`
    /// order. An operand without one is empty (its `when`, or that of an op around it, is false),
    /// which leaves a `difference` with an empty first operand, or a `union` of none, empty: no
    /// record (O6).
    pub(super) fn assemble(
        &self,
        mut record: Value,
        held: &mut BTreeMap<usize, Value>,
    ) -> Option<Value> {
        let mut operands: Vec<Option<Value>> = self.of.iter().map(|o| held.remove(o)).collect();
        if self.difference && operands.first().is_none_or(Option::is_none) {
            return None;
        }
        let operands: Vec<Value> = operands.drain(..).flatten().collect();
        if operands.is_empty() {
            return None;
        }
        if let Value::Object(members) = &mut record {
            members.insert("operands".into(), Value::Array(operands));
        }
        Some(record)
    }
}

/// Where an op stands: the op that holds it, and its scope. A scope is the ops of one
/// representation entry, of one `repeat` body or of one `switch` case, those a `group` there
/// holds included.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Place {
    pub(super) holder: Option<usize>,
    pub(super) scope: usize,
}

/// An op of an entry as the document writes it, whether or not it loaded.
pub(super) struct Written<'v> {
    pub(super) slot: usize,
    pub(super) value: &'v Value,
    /// Its path, kept for a `difference` or `union` only.
    pub(super) path: Option<String>,
}

pub(super) fn is_boolean(op: &str) -> bool {
    matches!(op, "difference" | "union")
}

fn string<'v>(v: &'v Value, member: &str) -> Option<&'v str> {
    match v.get_member(member) {
        Some(Value::String(s)) => Some(s),
        _ => None,
    }
}

impl Loader<'_> {
    /// Resolves the `of` of every boolean among `ops`, the ops of one entry in document order,
    /// whose graph slots start at `base`, and marks the ops they name consumed.
    pub(super) fn booleans(&mut self, base: usize, ops: &[Written<'_>]) {
        if ops.iter().all(|op| op.path.is_none()) {
            return;
        }
        let count = self.graph.len() - base;
        // By slot from `base`: each op's place in document order, its name, and the ops it holds,
        // then those its `of` names.
        let mut order = vec![usize::MAX; count];
        let mut names = vec![""; count];
        let mut holds: Vec<Vec<usize>> = vec![Vec::new(); count];
        let mut of: Vec<Vec<usize>> = vec![Vec::new(); count];
        let mut paths: BTreeMap<usize, &str> = BTreeMap::new();
        let mut ids: BTreeMap<(usize, &str), usize> = BTreeMap::new();
        for (i, op) in ops.iter().enumerate() {
            let n = op.slot - base;
            order[n] = i;
            names[n] = string(op.value, "op").unwrap_or_default();
            let place = self.places[op.slot];
            if let Some(holder) = place.holder {
                holds[holder - base].push(n);
            }
            if let Some(id) = string(op.value, "id") {
                // A second op with one id is an error of its own.
                ids.entry((place.scope, id)).or_insert(n);
            }
            if let Some(path) = &op.path {
                paths.insert(n, path);
            }
        }
        // Booleans with an error or an unsupported `of`, each reported once per rule.
        let mut failed = vec![false; count];
        let mut consumed = vec![false; count];
        let mut again = Vec::new();
        for op in ops {
            let n = op.slot - base;
            let (Some(path), Some(Value::Array(list))) = (paths.get(&n), op.value.get_member("of"))
            else {
                continue;
            };
            let scope = self.places[op.slot].scope;
            let mut twice = false;
            for id in list {
                // An item that is not an id is reported where the op loads.
                let Value::String(id) = id else { continue };
                match ids.get(&(scope, id.as_str())) {
                    Some(&operand) => {
                        twice |= std::mem::replace(&mut consumed[operand], true);
                        of[n].push(operand);
                    }
                    None => {
                        failed[n] = true;
                        self.report(invalid(
                            &format!("{path}/of"),
                            format!("{id:?} names no op of this entry in the boolean's scope"),
                        ));
                    }
                }
            }
            if twice {
                again.push(n);
            }
        }
        // Every op that is, holds or names a supplied mesh, found upwards from each `mesh`.
        let mut above: Vec<Vec<usize>> = vec![Vec::new(); count];
        for n in 0..count {
            for &below in holds[n].iter().chain(&of[n]) {
                above[below].push(n);
            }
        }
        let mut meshed: Vec<bool> = names.iter().map(|op| *op == "mesh").collect();
        let mut stack: Vec<usize> = (0..count).filter(|&n| meshed[n]).collect();
        while let Some(n) = stack.pop() {
            for &up in &above[n] {
                if !std::mem::replace(&mut meshed[up], true) {
                    stack.push(up);
                }
            }
        }
        for (&n, path) in &paths {
            if names[n] == "difference" && of[n].iter().any(|&o| meshed[o]) {
                failed[n] = true;
                self.report(invalid(
                    &format!("{path}/of"),
                    "a supplied mesh in an operand of a difference",
                ));
            }
        }
        // Depth first in document order, each op after those it holds and names. A reference that
        // returns to an op of the chain closes a cycle, reported at the last `of` on it.
        let mut state = vec![0u8; count];
        let mut done = Vec::with_capacity(count);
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
                        // An op stands in one place, so a cycle takes at least one `of`.
                        let last = chain.iter().rev().map(|(n, _)| *n);
                        if let Some(n) = last.into_iter().find(|n| paths.contains_key(n)) {
                            failed[n] = true;
                            let path = format!("{}/of", paths[&n]);
                            self.report(invalid(&path, "a cycle of op references"));
                        }
                    }
                    Some(_) => {}
                    None => {
                        state[n] = 2;
                        done.push(n);
                        chain.pop();
                    }
                }
            }
        }
        for n in again {
            if !failed[n] {
                failed[n] = true;
                self.report(unsupported(
                    &format!("{}/of", paths[&n]),
                    "an op that an `of` names more than once",
                ));
            }
        }
        for (n, _) in consumed.iter().enumerate().filter(|(_, c)| **c) {
            if let Some(op) = &mut self.graph[base + n] {
                op.fate = Fate::Consumed;
            }
        }
        // Each boolean after those it names, so their ranks are known.
        let mut ranks = vec![(0usize, false); count];
        for n in done {
            let Some(path) = paths.get(&n).filter(|_| !failed[n]) else {
                continue;
            };
            let path = format!("{path}/of");
            let composed = |o: &&usize| matches!(names[**o], "group" | "switch" | "repeat" | "use");
            if let Some(&o) = of[n].iter().find(composed) {
                self.report(unsupported(&path, format!("a {} as an operand", names[o])));
                continue;
            }
            let rank = 1 + of[n].iter().map(|&o| ranks[o].0).max().unwrap_or(0);
            let late = of[n].iter().any(|&o| order[o] > order[n] || ranks[o].1);
            // Reported once along a chain, which starts again above it.
            if rank > MAX_RANK {
                self.report(unsupported(
                    &path,
                    format!("booleans nested deeper than {MAX_RANK}"),
                ));
                continue;
            }
            ranks[n] = (rank, late);
            let op = self.graph[base + n].as_mut();
            if let Some(OpKind::Solid {
                solid: Solid::Boolean(boolean),
                ..
            }) = op.map(|op| &mut op.kind)
            {
                boolean.of = of[n].iter().map(|o| base + o).collect();
                boolean.rank = rank;
                boolean.late = late;
            }
        }
    }

    /// The `of` of a `difference` or `union` as written: a list of op ids, not empty. The ids are
    /// resolved by [`Loader::booleans`] once the entry has loaded.
    pub(super) fn boolean(
        &mut self,
        name: &str,
        of: Option<&Value>,
        path: &str,
    ) -> Option<Boolean> {
        match of {
            Some(Value::Array(ids)) if ids.is_empty() => {
                self.report(invalid(path, "an empty of (O2)"));
                None
            }
            Some(Value::Array(ids)) => {
                let mut ok = true;
                for (i, id) in ids.iter().enumerate() {
                    if !matches!(id, Value::String(id) if is_id(id)) {
                        self.report(invalid(&format!("{path}/{i}"), "not an op id"));
                        ok = false;
                    }
                }
                ok.then(|| Boolean {
                    difference: name == "difference",
                    ..Boolean::default()
                })
            }
            _ => {
                self.report(invalid(path, "missing or not an array"));
                None
            }
        }
    }
}
