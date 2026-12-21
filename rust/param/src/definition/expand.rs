// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Expanding the op graph of one instance (`spec/evaluation.md`, Expanded per instance): each
//! op's `when` first, then a solid emits its record, a `group`, `switch` or `repeat` expands
//! the ops it holds, placed in its frame, and a non-shared `use` expands its definition at its
//! use site. The records come out flat, in the assembly order of `spec/ops.md`, each carrying
//! the frames that enclose it, so bake sees no structure. An op that an `of` names is evaluated
//! where it stands, like any other, and its record goes to its boolean instead of the list, in
//! which the boolean's record stands where the boolean does (provisional: the canonical order does
//! not name `of`). The walk is iterative, since ops nest
//! as deep as the document does; a `use` recurses once per level, at most `limitUseDepth`.

use std::collections::{BTreeMap, BTreeSet};

use super::eval::{json, under, Failure, Run, Trace};
use super::slot;
use super::step4::Origin;
use super::token;
use super::{Definition, Fate, Member, Op, OpKind, Solid, Target};
use crate::expr::{Node, NodeKind, Type, Val, Values};
use crate::identity::{is_key, step_site};
use crate::jcs::Value;

/// `limitRecords`: the procedural records one instance emits.
pub(super) const MAX_RECORDS: usize = 100_000;

/// What the walk does next.
enum Step {
    /// Evaluate the op in this graph slot.
    Op(usize),
    /// Leave the innermost enclosing frame.
    Leave,
    /// Leave the innermost `of` scope: a `switch` case or one iteration of a `repeat`.
    Close,
    /// Run iteration `index` of the `repeat` in graph slot `op`, of `count`, after the
    /// iterations that gave `keys`.
    Iterate {
        op: usize,
        index: i64,
        count: i64,
        keys: BTreeSet<String>,
    },
}

/// The booleans and operands of one `of` scope still to be put together.
#[derive(Default)]
struct Scope {
    /// The record of each operand evaluated so far that its boolean has not taken, by slot.
    held: BTreeMap<usize, Value>,
    /// The booleans with an operand that comes after them, which wait for the scope's end.
    late: Vec<Late>,
}

/// A boolean whose `when` holds, waiting for its operands.
struct Late {
    slot: usize,
    /// Its place in the list of records, held by a `null`, when its record is drawn.
    at: Option<usize>,
    /// Its record without `operands`.
    record: Value,
    /// The material its part held where it stands.
    held: Option<Value>,
}

impl<'d> Run<'d> {
    /// Appends the records of the ops in these graph slots, in order, to `out`.
    pub(super) fn ops(&mut self, ops: &[usize], out: &mut Vec<Value>) -> Result<(), Failure> {
        let mut steps: Vec<Step> = ops.iter().rev().map(|&i| Step::Op(i)).collect();
        let mut scopes = vec![Scope::default()];
        while let Some(step) = steps.pop() {
            match step {
                Step::Op(slot) => self.op(slot, out, &mut steps, &mut scopes)?,
                Step::Leave => {
                    self.frames.pop();
                }
                Step::Close => {
                    let scope = scopes.pop().unwrap_or_default();
                    self.close(scope, out)?;
                }
                Step::Iterate {
                    op,
                    index,
                    count,
                    keys,
                } if index < count => {
                    self.iterate(op, index, count, keys, &mut steps)?;
                    scopes.push(Scope::default());
                }
                // The last step of a keyed repeat leaves its key.
                Step::Iterate { op, .. } => {
                    if let OpKind::Repeat { key: Some(_), .. } = self.def.graph[op].kind {
                        self.keys.pop();
                    }
                }
            }
        }
        self.close(scopes.pop().unwrap_or_default(), out)
    }

    /// Puts together the booleans that waited for the end of `scope`, those a boolean names
    /// before it, and emits their records in the order they stand.
    fn close(&mut self, mut scope: Scope, out: &mut Vec<Value>) -> Result<(), Failure> {
        let Some(first) = scope.late.iter().filter_map(|b| b.at).min() else {
            return Ok(());
        };
        let def: &'d Definition = self.def;
        let boolean = |slot: usize| match &def.graph[slot].kind {
            OpKind::Solid {
                solid: Solid::Boolean(b),
                ..
            } => b,
            _ => unreachable!("only a boolean waits for its operands"),
        };
        scope.late.sort_by_key(|b| boolean(b.slot).rank);
        let mut drawn = Vec::new();
        for late in scope.late {
            let Some(record) = boolean(late.slot).assemble(late.record, &mut scope.held) else {
                continue;
            };
            match (late.at, def.graph[late.slot].fate) {
                (Some(at), _) => drawn.push((at, late.slot, late.held, record)),
                (None, Fate::Consumed) => {
                    scope.held.insert(late.slot, record);
                }
                (None, _) => {}
            }
        }
        drawn.sort_by_key(|(at, ..)| *at);
        for (at, slot, held, record) in drawn {
            let op = &def.graph[slot];
            // A record between this boolean and the end of its scope that gave the part another
            // material comes second in the assembly order, but was evaluated first.
            let now = self.part_key(&record).and_then(|key| self.parts.get(&key));
            if held.is_none() && now.is_some() && now != record.get_member("material") {
                return Err(Failure::Unsupported {
                    path: op.path.clone(),
                    what: "a part with two materials, one a boolean's that names a later op".into(),
                    at: None,
                    source: None,
                });
            }
            self.part(op, &record)?;
            self.emit(&record)?;
            out[at] = record;
        }
        // The place of a boolean that turned out empty.
        let rest = out.split_off(first);
        out.extend(rest.into_iter().filter(|r| *r != Value::Null));
        Ok(())
    }

    /// Evaluates one op: nothing when its `when` is false. A solid appends its record to `out`, or
    /// when an `of` names it keeps it in the innermost of `scopes` for the boolean, and with
    /// `emit: false` drops it. A boolean takes the records of its operands from there.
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
        scopes: &mut Vec<Scope>,
    ) -> Result<(), Failure> {
        let def: &'d Definition = self.def;
        let op = &def.graph[slot];
        let p = |m: &str| format!("{}/{m}", op.path);
        self.meter.exhausted(|| op.path.clone())?;
        if let Some(when) = &op.when {
            if !self.boolean(when, &p("when"))? {
                return Ok(());
            }
        }
        match &op.kind {
            OpKind::Solid { material, solid } => {
                let scope = scopes.last_mut().expect("the scope the op stands in");
                let Some(mut record) = self.record(op, material.as_ref(), solid)? else {
                    return Ok(());
                };
                if let Solid::Boolean(boolean) = solid {
                    if boolean.late {
                        let at = (op.fate == Fate::Drawn).then_some(out.len());
                        if at.is_some() {
                            out.push(Value::Null);
                        }
                        let key = self.part_key(&record);
                        scope.late.push(Late {
                            slot,
                            at,
                            record,
                            held: key.and_then(|key| self.parts.get(&key).cloned()),
                        });
                        return Ok(());
                    }
                    record = match boolean.assemble(record, &mut scope.held) {
                        Some(record) => record,
                        None => return Ok(()),
                    };
                }
                match op.fate {
                    Fate::Drawn => {
                        self.part(op, &record)?;
                        self.emit(&record)?;
                        out.push(record);
                    }
                    Fate::Consumed => {
                        scope.held.insert(slot, record);
                    }
                    Fate::Hidden => {}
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
                        self.enter(frame, &[], steps);
                        scopes.push(Scope::default());
                        steps.push(Step::Close);
                        steps.extend(case.iter().rev().map(|&i| Step::Op(i)));
                    }
                }
            }
            OpKind::Use {
                id, target, values, ..
            } => {
                self.expand(op, slot, id, target, values, out)?;
            }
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
            if !is_key(&key) {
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
        steps.push(Step::Close);
        steps.extend(body.iter().rev().map(|&i| Step::Op(i)));
        Ok(())
    }

    /// Expands a `use` where it stands (`spec/evaluation.md`, step 6): its `at`, then
    /// for a use through a slot the slot, `unsetInput` at `slot` when it is unset, then its
    /// bindings in input id order, then the value tests of the nested inputs in input id order,
    /// then the full evaluation of a shared child, or the nested checks and records of entries with
    /// the key of the entry being expanded, each one's `when` first (`spec/hashes-records.md`,
    /// Procedural records, ruled 2026-12-11). A nested input takes its binding, else the slot
    /// value's `values` member, else its default (`spec/value-resolution.md`, Resolution table,
    /// Use site). The records carry the use's frame and those enclosing it, and `path` under the
    /// use site. `slot` is the op's graph slot.
    fn expand(
        &mut self,
        op: &Op,
        slot: usize,
        id: &str,
        target: &'d Target,
        bindings: &'d BTreeMap<String, Node>,
        out: &mut Vec<Value>,
    ) -> Result<(), Failure> {
        let shared = matches!(op.kind, OpKind::Use { shared: true, .. });
        let frame = self.at(op)?;
        // The node the use reaches, and through a slot the slot value in effect with the slot
        // input that holds it.
        let reached = self
            .node
            .and_then(|(nodes, n)| Some((nodes, nodes.reached(n, slot)?)));
        let (def, set): (&'d Definition, _) = match (target, self.node) {
            (Target::Ref(def), _) => (def, None),
            (Target::Slot(input), Some((nodes, from))) => match reached {
                Some((_, n)) => (nodes.def(n), nodes.slot(from, input).map(|s| (input, s))),
                None => return Err(Run::fail(format!("{}/slot", op.path), "unsetInput")),
            },
            (Target::Slot(_), None) => unreachable!("a definition with a slot input has nodes"),
        };
        // An input it does not bind reads the definition's defaults, shared by every use, so a
        // use costs its bindings and slot value, not its definition's inputs.
        let mut values = Values::over(&def.defaults);
        values.value("handedness", Val::String(self.handedness.as_str().into()));
        let mut materials = BTreeMap::new();
        let site = step_site(id, &self.keys);
        let nested = |input: &str| under(&site, &format!("#/inputs/{}", token(input)));
        let default = |input: &str| format!("#/inputs/{}/default", token(input));
        // The nested value tests that fail, by input, the first in input id order reported once
        // every binding has evaluated (`spec/evaluation.md`, step 6: bindings, then value tests),
        // each with the `at` it lifts to a run further up.
        let mut failed = BTreeMap::new();
        // The nested slot inputs bound to a slot here whose value is a `default`, here or
        // further up, so a test of its member is reported `at` that `default` member.
        let mut passed = BTreeMap::new();
        // When traced, each value set on the use site in its `sourceHash` form.
        let mut bound = BTreeMap::new();
        for (input, node) in bindings {
            let path = format!("{}/values/{input}", op.path);
            let v = self.eval(node, &path)?;
            let declared = &def.inputs[input];
            // A slot's `sourceHash` form is its slot value's, from the node below.
            if (shared || self.sites.is_some()) && declared.ty != Type::Slot {
                bound.insert(input.as_str(), json(&v));
            }
            if let Some(code) = declared.test.as_ref().and_then(|t| t.test_val(&v)) {
                // At the nested input, under the site; read at the binding, in this run.
                failed.insert(
                    input.as_str(),
                    (
                        Failure::Evaluation {
                            code,
                            path: nested(input),
                            at: Some(path.clone()),
                            source: None,
                        },
                        None,
                    ),
                );
            }
            match (&declared.ty, &node.kind) {
                // A slot binding is a bare reference to a slot input, typed at load. When the
                // value it passes is a `default`, here or further up, a test of its member is
                // reported `at` that `default` member.
                (Type::Slot, NodeKind::Ref(names)) => {
                    let from = names[0].as_str();
                    let held = match self.passed.get(from) {
                        Some(&(up, holder)) => Some((up + 1, holder)),
                        None => self
                            .node
                            .and_then(|(nodes, n)| nodes.slot(n, from))
                            .filter(|(_, o)| !matches!(o, Some(Origin::Given { .. })))
                            .map(|_| (1, from)),
                    };
                    if let Some(h) = held {
                        passed.insert(input.as_str(), h);
                    }
                }
                // A material binding is a bare reference to a material input, typed at load: it
                // passes that input's form, so a default URI stays `{uri}`.
                (Type::Material, NodeKind::Ref(names)) => {
                    let Some(form) = self.material_form(&names[0]) else {
                        return Err(Run::fail(path, "unsetInput"));
                    };
                    materials.insert(input.clone(), form);
                }
                _ => {}
            }
            values.input(input, Some(v));
        }
        // The slot value's `values`, which its carrier checks passed in step 4 and no binding
        // overlaps (`slotBound`).
        if let Some((holder, (value, origin))) = set {
            for (input, member) in &value.values {
                let Some(declared) = def.inputs.get(input) else {
                    continue;
                };
                let Ok(v) = slot::read(member, &declared.ty, value.form, &def.enums) else {
                    continue;
                };
                if let Some(code) = declared.test.as_ref().and_then(|t| t.test_val(&v)) {
                    let path = nested(input);
                    let member = |at: &str| format!("{at}/values/{}", token(input));
                    let failure = match origin.map(|o| o.member(input)) {
                        // Given to the instance: on its slot key, at the member.
                        Some(Origin::Given {
                            input: key,
                            pointer,
                        }) => (
                            Failure::SlotMember {
                                code,
                                path,
                                key,
                                pointer,
                            },
                            None,
                        ),
                        // A `default`: `at` its member, in this run's definition or, passed
                        // down by bindings, further up.
                        _ => {
                            let (at, lifted) = match self.passed.get(holder.as_str()) {
                                Some(&(up, id)) => (None, Some((up, member(&default(id))))),
                                None => (Some(member(&default(holder))), None),
                            };
                            (
                                Failure::Evaluation {
                                    code,
                                    path,
                                    at,
                                    source: None,
                                },
                                lifted,
                            )
                        }
                    };
                    failed.insert(input.as_str(), failure);
                }
                if (shared || self.sites.is_some()) && declared.ty != Type::Slot {
                    bound.insert(input.as_str(), json(&v));
                }
                if declared.ty == Type::Material {
                    materials.insert(input.clone(), member.clone());
                }
                values.input(input, Some(v));
            }
        }
        // An input set by neither reads its default, which passed its test at load.
        if let Some((failure, lifted)) = failed.into_values().next() {
            self.lifted = lifted;
            return Err(failure);
        }
        let mut stored = BTreeMap::new();
        if shared || self.sites.is_some() {
            // Each slot input with a slot value in effect, stored as its candidate declares.
            if let Some((nodes, n)) = reached {
                bound.extend(nodes.source_forms(n));
            }
            stored = def.site_values(bound, &materials);
            if let Some(sites) = &mut self.sites {
                sites.insert(site.clone(), stored.clone());
            }
        }
        if shared {
            // Every placement counts, whatever the sites before it evaluated.
            if !self.meter.child() {
                return Err(Failure::Pending {
                    path: op.path.clone(),
                });
            }
            let frames = frame
                .into_iter()
                .chain(self.frames.iter().rev().cloned())
                .collect();
            let mut trace = Trace::default();
            let mut child = Run {
                def,
                values,
                stored,
                materials,
                node: reached,
                passed,
                requested: self.requested.clone(),
                handedness: self.handedness,
                child_order: Vec::new(),
                children: BTreeMap::new(),
                frames: Vec::new(),
                records: self.records,
                steps: self.steps,
                meter: std::mem::replace(&mut self.meter, super::eval::Meter::new(None, None)),
                deferred: BTreeMap::new(),
                keys: Vec::new(),
                key: String::new(),
                reads: BTreeSet::new(),
                packages: BTreeMap::new(),
                uses: BTreeMap::new(),
                parts: BTreeMap::new(),
                sites: self.sites.as_ref().map(|_| BTreeMap::new()),
                lifted: None,
                meshes: BTreeMap::new(),
            };
            let child_context = super::context::Context {
                handedness: self.handedness,
                generated: true,
                base: None,
                cuts: Vec::new(),
            };
            let evaluation = def
                .finish(&mut child, &mut trace, &child_context)
                .map_err(|e| e.under(&site))?;
            // Generated geometry has its own records and stamps, but draws from the
            // same instance limits as the use site and its following siblings.
            self.records = child.records;
            self.steps = child.steps;
            self.meter = child.meter;
            if let (Some(sites), Some(inner)) = (&mut self.sites, trace.uses) {
                sites.extend(inner.into_iter().map(|(s, v)| (format!("{site}/{s}"), v)));
            }
            self.child_order.push(site.clone());
            self.children.insert(site.clone(), (frames, evaluation));
            self.uses.insert(site, def);
            return Ok(());
        }
        let placed = frame.is_some();
        let mut frames = std::mem::take(&mut self.frames);
        frames.extend(frame);
        let mut nested = Run {
            def,
            requested: self.requested.clone(),
            handedness: self.handedness,
            child_order: Vec::new(),
            children: BTreeMap::new(),
            values,
            stored: BTreeMap::new(),
            frames,
            records: self.records,
            steps: self.steps,
            meter: std::mem::replace(&mut self.meter, super::eval::Meter::new(None, None)),
            deferred: BTreeMap::new(),
            keys: Vec::new(),
            key: std::mem::take(&mut self.key),
            reads: BTreeSet::new(),
            packages: BTreeMap::new(),
            uses: BTreeMap::new(),
            materials,
            parts: std::mem::take(&mut self.parts),
            sites: self.sites.as_ref().map(|_| BTreeMap::new()),
            node: reached,
            passed,
            lifted: None,
            meshes: std::mem::take(&mut self.meshes),
        };
        let mut records = Vec::new();
        let result = nested.entries(&mut records);
        nested.finish_packages();
        self.records = nested.records;
        self.steps = nested.steps;
        self.meter = nested.meter;
        self.key = nested.key;
        self.parts = nested.parts;
        self.meshes = nested.meshes;
        self.frames = nested.frames;
        if placed {
            self.frames.pop();
        }
        if let Err(f) = result {
            let mut f = f.under(&site);
            match nested.lifted {
                // The member is this run's `default`: its `at` is set here.
                Some((1, member)) => {
                    if let Failure::Evaluation { at, .. } = &mut f {
                        *at = Some(member);
                    }
                }
                Some((up, member)) => self.lifted = Some((up - 1, member)),
                None => {}
            }
            return Err(f);
        }
        // A site can be long and each of these holds it, so the watchdog is asked at each.
        let meter = &self.meter;
        let rooted = |s: &str| {
            meter.exhausted(|| op.path.clone())?;
            Ok(format!("{site}/{s}"))
        };
        for (name, pair) in nested.packages {
            self.packages.insert(rooted(&name)?, pair);
        }
        for mut record in records {
            // The record's own path and those of its operands, at any depth.
            let mut stack = vec![&mut record];
            while let Some(record) = stack.pop() {
                meter.exhausted(|| op.path.clone())?;
                let Value::Object(m) = record else { continue };
                for (name, member) in m {
                    match (name.as_str(), member) {
                        ("path", Value::String(path)) => *path = under(&site, path),
                        ("operands", Value::Array(operands)) => stack.extend(operands),
                        _ => {}
                    }
                }
            }
            out.push(record);
        }
        for s in nested.child_order {
            self.child_order.push(rooted(&s)?);
        }
        for (s, child) in nested.children {
            self.children.insert(rooted(&s)?, child);
        }
        for (s, d) in nested.uses {
            self.uses.insert(rooted(&s)?, d);
        }
        if let (Some(sites), Some(inner)) = (&mut self.sites, nested.sites) {
            for (s, values) in inner {
                sites.insert(rooted(&s)?, values);
            }
        }
        self.uses.insert(site, def);
        Ok(())
    }

    /// A nested definition's steps 5 and 6: its derived values, its checks, then the ops of its
    /// entries with the key being expanded, each entry's `when` first.
    fn entries(&mut self, out: &mut Vec<Value>) -> Result<(), Failure> {
        self.derive(&mut BTreeMap::new())?;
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
