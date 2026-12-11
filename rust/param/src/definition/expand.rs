// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Expanding the op graph of one instance (`spec/evaluation.md`, Expanded per instance): each
//! op's `when` first, then a solid emits its record and a `group` or `switch` expands the ops it
//! holds, placed in its frame. The records come out flat, in the assembly order of
//! `spec/ops.md`, each carrying the frames that enclose it, so bake sees no structure. The walk
//! is iterative, since ops nest as deep as the document does.

use super::eval::{Failure, Run};
use super::{Op, OpKind};
use crate::expr::Val;
use crate::jcs::Value;

/// What the walk does next.
enum Step {
    /// Evaluate the op in this graph slot.
    Op(usize),
    /// Leave the innermost enclosing frame.
    Leave,
}

impl Run<'_> {
    /// Appends the records of the ops in these graph slots, in order, to `out`.
    pub(super) fn ops(&mut self, ops: &[usize], out: &mut Vec<Value>) -> Result<(), Failure> {
        let graph = &self.def.graph;
        let mut steps: Vec<Step> = ops.iter().rev().map(|&i| Step::Op(i)).collect();
        while let Some(step) = steps.pop() {
            match step {
                Step::Op(i) => self.op(&graph[i], out, &mut steps)?,
                Step::Leave => {
                    self.frames.pop();
                }
            }
        }
        Ok(())
    }

    /// Evaluates one op: nothing when its `when` is false. A solid appends its record to `out`.
    /// A `group` evaluates its `at`, then queues its ops in its frame (members in name order). A
    /// `switch` evaluates its `at`, then `on`, then queues the case `on` selects, if any, in its
    /// frame; its `at` is evaluated whether or not a case is selected (`spec/evaluation.md`,
    /// Canonical order).
    fn op(&mut self, op: &Op, out: &mut Vec<Value>, steps: &mut Vec<Step>) -> Result<(), Failure> {
        let p = |m: &str| format!("{}/{m}", op.path);
        if let Some(when) = &op.when {
            if !self.boolean(when, &p("when"))? {
                return Ok(());
            }
        }
        match &op.kind {
            OpKind::Solid { material, solid } => {
                out.extend(self.record(op, material.as_ref(), solid)?);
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
        }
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
