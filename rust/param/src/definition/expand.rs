// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Expanding the op graph of one instance (`spec/evaluation.md`, Expanded per instance): each
//! op's `when` first, then a solid emits its record and a `group`, `switch` or `repeat` expands
//! the ops it holds, placed in its frame. The records come out flat, in the assembly order of
//! `spec/ops.md`, each carrying the frames that enclose it, so bake sees no structure. The walk
//! is iterative, since ops nest as deep as the document does.

use std::collections::BTreeSet;

use super::eval::{Failure, Run};
use super::{Op, OpKind};
use crate::expr::Val;
use crate::jcs::Value;

/// `limitRecords`: the procedural records one instance emits.
const MAX_RECORDS: usize = 100_000;

/// What the walk does next.
enum Step {
    /// Evaluate the op in this graph slot.
    Op(usize),
    /// Leave the innermost enclosing frame.
    Leave,
    /// Run iteration `index` of the `repeat` in graph slot `op`, of `count`, after the
    /// iterations that gave `keys`.
    Iterate {
        op: usize,
        index: i64,
        count: i64,
        keys: BTreeSet<String>,
    },
}

impl Run<'_> {
    /// Appends the records of the ops in these graph slots, in order, to `out`.
    pub(super) fn ops(&mut self, ops: &[usize], out: &mut Vec<Value>) -> Result<(), Failure> {
        let mut steps: Vec<Step> = ops.iter().rev().map(|&i| Step::Op(i)).collect();
        while let Some(step) = steps.pop() {
            match step {
                Step::Op(slot) => self.op(slot, out, &mut steps)?,
                Step::Leave => {
                    self.frames.pop();
                }
                Step::Iterate {
                    op,
                    index,
                    count,
                    keys,
                } if index < count => self.iterate(op, index, count, keys, &mut steps)?,
                Step::Iterate { .. } => {}
            }
        }
        Ok(())
    }

    /// Evaluates one op: nothing when its `when` is false. A solid appends its record to `out`.
    /// A `group` evaluates its `at`, then queues its ops in its frame (members in name order). A
    /// `switch` evaluates its `at`, then `on`, then queues the case `on` selects, if any, in its
    /// frame. A `repeat` evaluates its `at`, then `count`, then queues its iterations in its
    /// frame. The `at` of a `switch` or `repeat` is evaluated whether or not anything follows
    /// (`spec/evaluation.md`, Canonical order, E4). `slot` is the op's graph slot.
    fn op(
        &mut self,
        slot: usize,
        out: &mut Vec<Value>,
        steps: &mut Vec<Step>,
    ) -> Result<(), Failure> {
        let op = &self.def.graph[slot];
        let p = |m: &str| format!("{}/{m}", op.path);
        if let Some(when) = &op.when {
            if !self.boolean(when, &p("when"))? {
                return Ok(());
            }
        }
        match &op.kind {
            OpKind::Solid { material, solid } => {
                if let Some(record) = self.record(op, material.as_ref(), solid)? {
                    self.records += 1;
                    if self.records > MAX_RECORDS {
                        return Err(Failure::Limit {
                            code: "limitRecords",
                        });
                    }
                    out.push(record);
                }
            }
            OpKind::Group(ops) => {
                let frame = self.at(op)?;
                self.enter(frame, ops, steps);
            }
            OpKind::Switch { on, cases } => {
                let frame = self.at(op)?;
                // Typed at load as a member of the enum whose members key the cases.
                if let Val::Enum(member) = self.eval(on, &p("on"))? {
                    if let Some(case) = cases.get(&member) {
                        self.enter(frame, case, steps);
                    }
                }
            }
            // `at`, then each binding in input id order; expanding the nested definition is
            // not implemented yet.
            OpKind::Use { values, .. } => {
                self.at(op)?;
                for (id, node) in values {
                    self.eval(node, &p(&format!("values/{id}")))?;
                }
                return Err(Failure::Unsupported {
                    path: op.path.clone(),
                    what: "expanding a use".into(),
                    at: None,
                    source: None,
                });
            }
            OpKind::Repeat { count, max, .. } => {
                let frame = self.at(op)?;
                let Val::Integer(count) = self.eval(count, &p("count"))? else {
                    unreachable!("count is typed an integer at load")
                };
                if !(0..=*max).contains(&count) {
                    return Err(Self::fail(p("count"), "repeatCount"));
                }
                self.enter(frame, &[], steps);
                steps.push(Step::Iterate {
                    op: slot,
                    index: 0,
                    count,
                    keys: BTreeSet::new(),
                });
            }
        }
        Ok(())
    }

    /// Iteration `index` of a `repeat`: binds the index, evaluates the key, which must be well
    /// formed and differ from the keys before it, then queues the body and the next iteration.
    fn iterate(
        &mut self,
        op: usize,
        index: i64,
        count: i64,
        mut keys: BTreeSet<String>,
        steps: &mut Vec<Step>,
    ) -> Result<(), Failure> {
        let repeat = &self.def.graph[op];
        let OpKind::Repeat {
            index: name,
            key,
            body,
            ..
        } = &repeat.kind
        else {
            unreachable!("an iteration of a repeat")
        };
        self.values.value(name, Val::Integer(index));
        if let Some(key) = key {
            let path = format!("{}/key", repeat.path);
            let Val::String(key) = self.eval(key, &path)? else {
                unreachable!("key is typed a string at load")
            };
            let well_formed = (1..=64).contains(&key.len())
                && key
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b));
            if !well_formed {
                return Err(Self::fail(path, "malformedKey"));
            }
            if !keys.insert(key) {
                return Err(Self::fail(path, "duplicateKey"));
            }
        }
        steps.push(Step::Iterate {
            op,
            index: index + 1,
            count,
            keys,
        });
        steps.extend(body.iter().rev().map(|&i| Step::Op(i)));
        Ok(())
    }

    /// The evaluated `at` of an op, if it has one.
    pub(super) fn at(&mut self, op: &Op) -> Result<Option<Value>, Failure> {
        match &op.at {
            Some(at) => Ok(Some(self.frame(at, &format!("{}/at", op.path))?)),
            None => Ok(None),
        }
    }

    /// Queues `ops` to evaluate next, in order, inside `frame` when there is one.
    fn enter(&mut self, frame: Option<Value>, ops: &[usize], steps: &mut Vec<Step>) {
        if let Some(frame) = frame {
            self.frames.push(frame);
            steps.push(Step::Leave);
        }
        steps.extend(ops.iter().rev().map(|&i| Step::Op(i)));
    }
}
