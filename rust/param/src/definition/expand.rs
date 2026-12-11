// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Expanding the op graph of one instance (`spec/evaluation.md`, Expanded per instance): each
//! op's `when` first, then a solid emits its record, a `group`, `switch` or `repeat` expands
//! the ops it holds, placed in its frame, and a non-shared `use` expands its definition at its
//! use site. The records come out flat, in the assembly order of `spec/ops.md`, each carrying
//! the frames that enclose it, so bake sees no structure. The walk is iterative, since ops nest
//! as deep as the document does; a `use` recurses once per level, at most `limitUseDepth`.

use std::collections::{BTreeMap, BTreeSet};

use super::eval::{json, under, Failure, Run};
use super::token;
use super::{Definition, Op, OpKind, Target};
use crate::expr::{Node, NodeKind, Type, Val, Values};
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

impl<'d> Run<'d> {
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
                // The last step of a keyed repeat leaves its key.
                Step::Iterate { op, .. } => {
                    if let OpKind::Repeat { key: Some(_), .. } = self.def.graph[op].kind {
                        self.keys.pop();
                    }
                }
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
        let def: &'d Definition = self.def;
        let op = &def.graph[slot];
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
            OpKind::Use { id, target, values } => match target {
                Target::Ref(definition) => self.expand(op, id, definition, values, out)?,
                // Not reached: a definition with a slot input does not evaluate yet.
                Target::Slot(_) => {
                    return Err(Failure::Unsupported {
                        path: op.path.clone(),
                        what: "a use through a slot".into(),
                        at: None,
                        source: None,
                    })
                }
            },
            OpKind::Repeat {
                count, max, key, ..
            } => {
                let frame = self.at(op)?;
                let Val::Integer(count) = self.eval(count, &p("count"))? else {
                    unreachable!("count is typed an integer at load")
                };
                if !(0..=*max).contains(&count) {
                    return Err(Self::fail(p("count"), "repeatCount"));
                }
                self.enter(frame, &[], steps);
                if key.is_some() {
                    self.keys.push(String::new());
                }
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
            if !keys.insert(key.clone()) {
                return Err(Self::fail(path, "duplicateKey"));
            }
            *self.keys.last_mut().expect("pushed by the repeat") = key;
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

    /// Expands a non-shared `use` where it stands (`spec/evaluation.md`, step 6): its `at`,
    /// then its bindings in input id order, then, at its use site, the nested definition's
    /// checks and the records of its entries with the key of the entry being expanded, each
    /// one's `when` first (`spec/hashes-records.md`, Procedural records, ruled 2026-12-11). The
    /// records carry the use's frame and those enclosing it, and `path` under the use site.
    fn expand(
        &mut self,
        op: &Op,
        id: &str,
        def: &'d Definition,
        bindings: &BTreeMap<String, Node>,
        out: &mut Vec<Value>,
    ) -> Result<(), Failure> {
        if def.slot_input.is_some() {
            return Err(Failure::Unsupported {
                path: op.path.clone(),
                what: "a use of a definition with a slot input".into(),
                at: None,
                source: None,
            });
        }
        let frame = self.at(op)?;
        // An input it does not bind reads the definition's defaults, shared by every use, so a
        // use costs its bindings, not its definition's inputs.
        let mut values = Values::over(&def.defaults);
        let mut materials = BTreeMap::new();
        let site: String = std::iter::once(id)
            .chain(self.keys.iter().map(String::as_str))
            .collect::<Vec<_>>()
            .join(":");
        // The first nested value test that fails, in input id order, reported once every
        // binding has evaluated (`spec/evaluation.md`, step 6: bindings, then value tests).
        let mut failed = None;
        // When traced, each binding's value in its `sourceHash` form.
        let mut bound = BTreeMap::new();
        for (input, node) in bindings {
            let path = format!("{}/values/{input}", op.path);
            let v = self.eval(node, &path)?;
            if self.sites.is_some() {
                bound.insert(input.as_str(), json(&v));
            }
            if let (None, Some(test)) = (&failed, &def.inputs[input].test) {
                let x = match v {
                    Val::Number(x) => Some(x),
                    Val::Integer(i) => Some(i as f64),
                    _ => None,
                };
                if let Some(code) = x.and_then(|x| test.test(x)) {
                    // At the nested input, under the site; read at the binding, in this run.
                    failed = Some(Failure::Evaluation {
                        code,
                        path: under(&site, &format!("#/inputs/{}", token(input))),
                        at: Some(path.clone()),
                        source: None,
                    });
                }
            }
            // A material binding is a bare reference to a material input, typed at load: it
            // passes that input's form, so a default URI stays `{uri}`.
            if let (Type::Material, NodeKind::Ref(names)) = (&def.inputs[input].ty, &node.kind) {
                let Some(form) = self.material_form(&names[0]) else {
                    return Err(Run::fail(path, "unsetInput"));
                };
                materials.insert(input.clone(), form);
            }
            values.input(input, Some(v));
        }
        // An unbound input reads its default, which passed its test at load.
        if let Some(failure) = failed {
            return Err(failure);
        }
        if let Some(sites) = &mut self.sites {
            sites.insert(site.clone(), def.site_values(bound, &materials));
        }
        let placed = frame.is_some();
        let mut frames = std::mem::take(&mut self.frames);
        frames.extend(frame);
        let mut nested = Run {
            def,
            values,
            stored: BTreeMap::new(),
            frames,
            records: self.records,
            steps: self.steps,
            keys: Vec::new(),
            key: std::mem::take(&mut self.key),
            uses: BTreeMap::new(),
            materials,
            parts: std::mem::take(&mut self.parts),
            sites: self.sites.as_ref().map(|_| BTreeMap::new()),
        };
        let mut records = Vec::new();
        let result = nested.entries(&mut records);
        self.records = nested.records;
        self.steps = nested.steps;
        self.key = nested.key;
        self.parts = nested.parts;
        self.frames = nested.frames;
        if placed {
            self.frames.pop();
        }
        result.map_err(|f| f.under(&site))?;
        for mut record in records {
            if let Value::Object(m) = &mut record {
                if let Some(Value::String(path)) = m.get_mut("path") {
                    *path = under(&site, path);
                }
            }
            out.push(record);
        }
        for (inner, d) in nested.uses {
            self.uses.insert(format!("{site}/{inner}"), d);
        }
        if let (Some(sites), Some(inner)) = (&mut self.sites, nested.sites) {
            sites.extend(inner.into_iter().map(|(s, v)| (format!("{site}/{s}"), v)));
        }
        self.uses.insert(site, def);
        Ok(())
    }

    /// A nested definition's steps 5 and 6: its derived values, its checks, then the ops of its
    /// entries with the key being expanded, each entry's `when` first.
    fn entries(&mut self, out: &mut Vec<Value>) -> Result<(), Failure> {
        self.derive(&mut BTreeMap::new());
        self.checks(&mut BTreeMap::new())?;
        let def = self.def;
        for entry in &def.entries {
            if entry.key != self.key {
                continue;
            }
            if let Some(when) = &entry.when {
                if !self.boolean(when, &format!("{}/when", entry.path))? {
                    continue;
                }
            }
            self.ops(&entry.ops, out)?;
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
