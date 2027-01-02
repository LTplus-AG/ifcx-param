// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Expanding the op graph of one instance (`spec/evaluation.md`, Expanded per instance): each
//! op's `when` first, then a solid emits its record, a `group`, `switch` or `repeat` expands
//! the ops it holds, placed in its frame, and a non-shared `use` expands its definition at its
//! use site. The records come out flat, in the assembly order of `spec/ops.md`, each carrying
//! the frames that enclose it, so bake sees no structure. The walk is iterative, since ops nest
//! as deep as the document does; a `use` recurses once per level, at most `limitUseDepth`.
//!
//! An op that the `of` of a boolean names is evaluated where it stands, like any other, and what it gives is
//! held until its scope ends: the entry, the `switch` case or the iteration (`spec/ops.md`, O2).
//! Then every operand is known, whichever side of its boolean it stands on, and the booleans of
//! the scope are put together, each after the ops it names, and take the places they stand in
//! (Annex C items 124 to 126).
//!
//! An op that only a `place` or `mirror` names (1.1) is evaluated where that draws it, in a scope of its
//! own, with the operands of the booleans in it.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use super::element::root_record;
use super::eval::{json, under, At, Failure, Reads, Run, Trace};
use super::record::{Frames, Prefix, Record, Size};
use super::row_index;
use super::step4::Origin;
use super::token;
use super::{Definition, Fate, Op, OpKind, Solid, Target};
use crate::expr::{Node, NodeKind, Type, Val, Values};
use crate::identity::{is_key, step_site};
use crate::jcs::{Length, Value};

/// `limitRecords`: the procedural records one instance emits or holds as operands.
const MAX_RECORDS: usize = 100_000;
/// `limitFrames`: the frames on one record or placed shared child.
const MAX_FRAMES: usize = 64;
/// `limitFrames`: the frames that the records of one instance and its placed shared children list.
const MAX_INSTANCE_FRAMES: usize = 250_000;
/// `limitRecordText`: the bytes of the paths, materials and parts of the records of one instance.
const MAX_RECORD_TEXT: u64 = 33_554_432;

/// Keys visible at a use site form a prefix. A placement changes only
/// its length. A keyed repeat inside it borrows the next slot and parks
/// the displaced key at the end until that repeat finishes.
#[derive(Default)]
pub(super) struct Keys {
    slots: Vec<String>,
    visible: usize,
}

impl Keys {
    fn enter(&mut self) {
        let end = self.slots.len();
        self.slots.push(String::new());
        self.slots.swap(self.visible, end);
        self.visible += 1;
    }

    fn leave(&mut self) {
        self.visible -= 1;
        let end = self.slots.len() - 1;
        self.slots.swap(self.visible, end);
        self.slots.pop();
    }

    pub(super) fn current(&self) -> &[String] {
        #[cfg(test)]
        tests::KEYS.with(|n| n.set(n.get() + self.visible));
        &self.slots[..self.visible]
    }
}

/// What the walk does next.
enum Step {
    /// Evaluate the op in this graph slot.
    Op(usize),
    /// Leave the frames of an op, for those around it.
    Leave(Frames),
    /// Leave the innermost sink, that of the op in this graph slot.
    Gather(usize),
    /// Leave the innermost `of` scope: a `switch` case or one iteration of a `repeat`.
    Close,
    /// Draw what the `place` or `mirror` in graph slot `op` names, from the one at `next` in its `of`
    /// on. `keys` are those around it.
    Draw { op: usize, next: usize, keys: usize },
    /// Run iteration `index` of the `repeat` in graph slot `op`, of `count`, after the
    /// iterations that gave `keys`.
    Iterate {
        op: usize,
        index: i64,
        count: i64,
        keys: BTreeSet<String>,
        restore: Option<i64>,
    },
}

/// An element of a list of records whose booleans are not all put together yet.
enum Item {
    Record(Record),
    /// The boolean in this graph slot, which stands here.
    Boolean(usize),
}

/// Where records go: the list of the run, or what an op that expands others gives when a boolean
/// names it or `emit: false` hides it.
struct Sink {
    fate: Fate,
    /// The graph slot of that op, none for the list of the run.
    slot: Option<usize>,
    items: Vec<Item>,
}

/// What an op that an `of` names gave.
enum Held {
    Record(Record),
    /// The records an op that expands others expanded, and the frames of the `union` that
    /// stands for two or more.
    Records(Vec<Item>, Frames),
}

/// A boolean whose scope is still open.
struct Waiting {
    /// Its record without `operands` and without its text, which it gets once it has counted.
    record: Record,
    /// What the record counts, its text included.
    own: Size,
}

/// An `of` scope: a representation entry, a `switch` case, one iteration of a `repeat`, or what a
/// `place` or `mirror` draws for one name in its `of`.
#[derive(Default)]
struct Scope {
    /// The op that a `place` or `mirror` draws in this scope, whatever its [`Fate`].
    root: Option<usize>,
    /// Where its records start in the sink it stands in.
    start: usize,
    /// What each op that an `of` names gave, by slot.
    held: BTreeMap<usize, Held>,
    /// The booleans whose result goes somewhere, by slot.
    booleans: BTreeMap<usize, Waiting>,
}

/// The state of the walk. The innermost sink and scope are last, and neither list is empty.
struct Walk {
    steps: Vec<Step>,
    sinks: Vec<Sink>,
    scopes: Vec<Scope>,
}

impl Walk {
    fn sink(&mut self) -> &mut Sink {
        self.sinks.last_mut().expect("the run's own sink")
    }

    fn scope(&mut self) -> &mut Scope {
        self.scopes.last_mut().expect("the entry's scope")
    }

    /// Opens an `of` scope whose records go to the innermost sink, in which a `place` draws `root`.
    fn open(&mut self, root: Option<usize>) {
        let start = self.sink().items.len();
        self.scopes.push(Scope {
            root,
            start,
            ..Scope::default()
        });
    }
}

impl<'d> Run<'d> {
    /// Appends the records of the ops in these graph slots, one `of` scope, in order, to `out`.
    pub(super) fn ops(&mut self, ops: &[usize], out: &mut Vec<Record>) -> Result<(), Failure> {
        let mut walk = Walk {
            steps: vec![Step::Close],
            sinks: vec![Sink {
                fate: self.fate,
                slot: None,
                items: Vec::new(),
            }],
            scopes: vec![Scope::default()],
        };
        walk.steps.extend(ops.iter().rev().map(|&i| Step::Op(i)));
        while let Some(step) = walk.steps.pop() {
            match step {
                Step::Op(slot) => self.op(slot, &mut walk)?,
                Step::Leave(around) => self.frames = around,
                Step::Gather(slot) => {
                    let sink = walk.sinks.pop().expect("opened by the op");
                    if sink.fate == Fate::Consumed {
                        // Its own frame, if it has one, is still the innermost.
                        let held = Held::Records(sink.items, self.frames.clone());
                        walk.scope().held.insert(slot, held);
                    }
                }
                Step::Close => {
                    let scope = walk.scopes.pop().expect("opened with the step");
                    self.close(scope, &mut walk.sink().items)?;
                }
                Step::Draw { op, next, keys } => self.draw(op, next, keys, &mut walk),
                Step::Iterate {
                    op,
                    index,
                    count,
                    keys,
                    restore,
                } if index < count => {
                    self.iterate(op, index, count, keys, restore, &mut walk.steps)?;
                    walk.open(None);
                }
                Step::Iterate { op, restore, .. } => {
                    let OpKind::Repeat { index, key, .. } = &self.def.graph[op].kind else {
                        unreachable!("only a repeat iterates")
                    };
                    if let Some(outer) = restore {
                        self.values.value(index, Val::Integer(outer));
                    }
                    if key.is_some() {
                        self.keys.leave();
                    }
                }
            }
        }
        let items = walk.sinks.pop().into_iter().flat_map(|sink| sink.items);
        out.extend(items.filter_map(|item| match item {
            Item::Record(record) => Some(record),
            Item::Boolean(_) => None,
        }));
        Ok(())
    }

    /// Counts more records towards `limitRecords`, then their frames towards `limitFrames`, then
    /// their text towards `limitRecordText`, before they are kept. A shared child about to be placed
    /// counts its frames alone.
    pub(super) fn count(&mut self, more: Size) -> Result<(), Failure> {
        self.made = self.made.and(more);
        within(self.made.records <= MAX_RECORDS, "limitRecords")?;
        within(self.made.frames <= MAX_INSTANCE_FRAMES, "limitFrames")?;
        within(self.made.text <= MAX_RECORD_TEXT, "limitRecordText")?;
        within(
            self.made.curve_points <= super::bake::LIMIT_VERTICES,
            "limitOutput",
        )
    }

    /// The end of `scope`: gives each op that an `of` names and that expands others its one
    /// record, then puts together the booleans, each op after those it holds and names, and
    /// writes the drawn ones where they stand in `items`, the list the scope's records go to. An
    /// empty boolean leaves its place empty.
    ///
    /// Every size is known, and every record counted, before the first record is built or copied,
    /// so `limitRecords`, `limitFrames` and `limitRecordText` bound what is held (`spec/limits.md`,
    /// Counting records, Counting frames and Counting record text).
    fn close(&mut self, scope: Scope, items: &mut Vec<Item>) -> Result<(), Failure> {
        let def: &'d Definition = self.def;
        let prefix = self.prefix;
        let Scope {
            root,
            start,
            mut held,
            mut booleans,
        } = scope;
        let names = |slot: usize| match &def.graph[slot].kind {
            OpKind::Solid {
                solid: Solid::Boolean(boolean),
                ..
            } => boolean,
            _ => unreachable!("only a boolean waits for its operands"),
        };
        let expanded = held.iter().filter_map(|(&slot, held)| match held {
            Held::Record(_) => None,
            Held::Records(..) => Some(slot),
        });
        let mut order: Vec<usize> = expanded.chain(booleans.keys().copied()).collect();
        order.sort_by_key(|&slot| def.graph[slot].rank);

        // The records each op gives in all, those in `operands` included, their frames and their
        // text; an empty one has no entry.
        let mut sizes: BTreeMap<usize, Size> = BTreeMap::new();
        // The booleans that take each operand: those that are not empty, for one that is not.
        let mut takers: BTreeMap<usize, usize> = BTreeMap::new();
        // The records in the copies counted, and in those made.
        let (mut counted, mut copied) = (Size::default(), Size::default());
        let single = |(&slot, held): (&usize, &Held)| match held {
            Held::Record(record) => Some((slot, record.size(prefix))),
            Held::Records(..) => None,
        };
        sizes.extend(held.iter().filter_map(single));
        for &slot in &order {
            self.meter.exhausted(|| def.graph[slot].path.to_string())?;
            let mut size = Size::default();
            if let Some(Held::Records(items, frames)) = held.get(&slot) {
                let mut given = 0;
                for item in items {
                    let n = match item {
                        Item::Record(record) => record.size(prefix),
                        Item::Boolean(slot) => sizes.get(slot).copied().unwrap_or_default(),
                    };
                    size = size.and(n);
                    given += usize::from(n.records > 0);
                }
                // Two or more stand as their union.
                if given > 1 {
                    let own = Size::one(frames, prefix.quoted(&def.graph[slot].path));
                    self.count(own)?;
                    size = size.and(own);
                }
            } else {
                let boolean = names(slot);
                let first = boolean.of.first();
                // A `difference` with an empty first operand is empty and takes none of the
                // others.
                if !boolean.difference || first.is_some_and(|o| sizes.contains_key(o)) {
                    for o in &boolean.of {
                        let Some(&n) = sizes.get(o) else { continue };
                        let taken = takers.entry(*o).or_default();
                        // Each boolean after the first takes a copy.
                        if *taken > 0 {
                            self.count(n)?;
                            counted = counted.and(n);
                        }
                        *taken += 1;
                        size = size.and(n);
                    }
                }
                if size.records > 0 {
                    let own = booleans[&slot].own;
                    self.count(own)?;
                    size = size.and(own);
                }
            }
            if size.records > 0 {
                sizes.insert(slot, size);
            }
        }

        // The operands built and still to be taken, each while a boolean is left to take it, and
        // the result of each boolean that stands in a list.
        let mut ready: BTreeMap<usize, Record> = BTreeMap::new();
        let mut drawn: BTreeMap<usize, Record> = BTreeMap::new();
        let standing = !booleans.is_empty();
        let mut expanded = BTreeMap::new();
        for (slot, held) in std::mem::take(&mut held) {
            match held {
                Held::Record(record) if takers.contains_key(&slot) => {
                    ready.insert(slot, record);
                }
                Held::Record(_) => {}
                Held::Records(items, frames) => {
                    expanded.insert(slot, (items, frames));
                }
            }
        }
        for slot in order {
            self.meter.exhausted(|| def.graph[slot].path.to_string())?;
            let record = if let Some((items, frames)) = expanded.remove(&slot) {
                let mut records = settle(items, &mut drawn);
                if records.len() < 2 {
                    records.pop()
                } else {
                    self.composed.insert(def.graph[slot].path.to_string());
                    let text = |s: &str| Value::String(s.into());
                    Some(Record {
                        members: BTreeMap::from([
                            ("record".into(), text("boolean")),
                            ("path".into(), text(&def.graph[slot].path)),
                            ("operation".into(), text("union")),
                        ]),
                        frames,
                        operands: Some(records),
                        ears: None,
                    })
                }
            } else {
                let waiting = booleans.remove(&slot);
                // An empty one takes nothing, so it leaves its operands to the others.
                let Some(waiting) = waiting.filter(|_| sizes.contains_key(&slot)) else {
                    continue;
                };
                let mut record = waiting.record;
                let op = &def.graph[slot];
                let path = Value::String(op.path.to_string());
                record.members.insert("path".into(), path);
                if let OpKind::Solid { material, .. } = &op.kind {
                    self.material(op, material.as_ref(), &mut record.members)?;
                }
                debug_assert_eq!(record.own(prefix), waiting.own, "the text put back");
                let mut operands = Vec::new();
                for o in &names(slot).of {
                    let Some(left) = takers.get_mut(o) else {
                        continue;
                    };
                    *left -= 1;
                    operands.extend(match *left {
                        0 => ready.remove(o),
                        _ => {
                            let copy = ready.get(o).cloned();
                            if cfg!(debug_assertions) {
                                let sizes = copy.iter().map(|copy| copy.size(prefix));
                                copied = sizes.fold(copied, Size::and);
                            }
                            copy
                        }
                    });
                }
                record.operands = Some(operands);
                Some(record)
            };
            let Some(record) = record else { continue };
            if root == Some(slot) || def.graph[slot].fate != Fate::Consumed {
                drawn.insert(slot, record);
            } else if takers.contains_key(&slot) {
                ready.insert(slot, record);
            }
        }
        debug_assert_eq!(copied, counted, "the records copied and those counted");
        if standing {
            let settled = settle(items.split_off(start), &mut drawn);
            items.extend(settled.into_iter().map(Item::Record));
        }
        Ok(())
    }

    /// Evaluates one op: nothing when its `when` is false. A solid's record goes to the innermost
    /// sink, or when an `of` names the op, to its scope; with `emit: false`, or in a hidden sink,
    /// nowhere. A boolean waits for the end of its scope, and its place in the list is kept.
    /// A `group` evaluates its `at`, then queues its ops in its frame (members in name order). A
    /// `switch` evaluates its `at`, then `on`, then queues the case `on` selects, if any, in its
    /// frame. A `repeat` evaluates its `at`, then `count`, then queues its iterations in its
    /// frame. The `at` of a `switch` or `repeat` is evaluated whether or not anything follows
    /// (`spec/evaluation.md`, Canonical order, E4). A `place` evaluates its `at`, and a `mirror` then
    /// its `plane`, before what it draws. `slot` is the op's graph slot.
    fn op(&mut self, slot: usize, walk: &mut Walk) -> Result<(), Failure> {
        let def: &'d Definition = self.def;
        let op = &def.graph[slot];
        let own = match walk.scope().root == Some(slot) {
            true => Fate::Drawn,
            false => op.fate,
        };
        if own == Fate::Placed {
            return Ok(());
        }
        let p = |m: &'static str| At(&op.path, m);
        self.meter.exhausted(|| op.path.to_string())?;
        if let Some(when) = &op.when {
            if !self.boolean(when, &p("when"))? {
                return Ok(());
            }
        }
        // Where the op's records go: where it stands is itself hidden or part of an operand when
        // an op around it is.
        let fate = match own {
            Fate::Drawn => walk.sink().fate,
            fate => fate,
        };
        // The op of this definition that decides that: one an `of` names, or one with `emit: false`.
        let decides = match own {
            Fate::Drawn => walk.sink().slot,
            _ => Some(slot),
        };
        match &op.kind {
            OpKind::Solid { material, solid } => {
                let Some(record) = self.record(op, material.as_ref(), solid)? else {
                    return Ok(());
                };
                match fate {
                    Fate::Drawn => self.part(op, &record)?,
                    Fate::Hidden => return Ok(()),
                    Fate::Consumed | Fate::Placed => {}
                }
                let named = own == Fate::Consumed;
                if let Solid::Boolean(_) = solid {
                    let mut own = record.own(self.prefix);
                    own.text = own.text.saturating_add(self.prefix.quoted(&op.path));
                    let waiting = Waiting {
                        own,
                        record: record.without_text(),
                    };
                    walk.scope().booleans.insert(slot, waiting);
                    if !named {
                        walk.sink().items.push(Item::Boolean(slot));
                    }
                    return Ok(());
                }
                self.count(record.own(self.prefix))?;
                if named {
                    walk.scope().held.insert(slot, Held::Record(record));
                } else {
                    walk.sink().items.push(Item::Record(record));
                }
            }
            OpKind::Group(ops) => {
                let frames = self.at(op)?;
                self.enter(frames, (slot, own), walk);
                walk.steps.extend(ops.iter().rev().map(|&i| Step::Op(i)));
            }
            OpKind::Switch { on, cases } => {
                let frames = self.at(op)?;
                // Typed at load as a member of the enum whose members key the cases.
                if let Val::Enum(member) = self.eval(on, &p("on"))? {
                    if let Some(case) = cases.get(&member) {
                        self.enter(frames, (slot, own), walk);
                        walk.open(None);
                        walk.steps.push(Step::Close);
                        walk.steps.extend(case.iter().rev().map(|&i| Step::Op(i)));
                    }
                }
            }
            OpKind::Use {
                id, target, values, ..
            } => {
                let frames = self.at(op)?;
                let mut records = Vec::new();
                self.expand(
                    op,
                    slot,
                    id,
                    target,
                    values,
                    &frames,
                    (fate, decides),
                    &mut records,
                )?;
                let items = records.into_iter().map(Item::Record);
                match own {
                    Fate::Consumed => {
                        let held = Held::Records(items.collect(), frames);
                        walk.scope().held.insert(slot, held);
                    }
                    _ => walk.sink().items.extend(items),
                }
            }
            OpKind::Element(element) => self.element(op, element, (fate, decides))?,
            OpKind::Place { mirror, .. } => {
                let mut frames = self.at(op)?;
                if let Some((axis, at)) = mirror {
                    let plane = p("plane");
                    let at = self.eval(at, &At(&plane, ["x", "y", "z"][*axis]))?;
                    let Val::Number(at) = at else {
                        unreachable!("a plane is typed a length at load")
                    };
                    within(frames.len() < MAX_FRAMES, "limitFrames")?;
                    frames = frames.around_mirror(*axis, at);
                }
                self.enter(frames, (slot, own), walk);
                self.placing += 1;
                walk.steps.push(Step::Draw {
                    op: slot,
                    next: 0,
                    keys: self.keys.visible,
                });
            }
            OpKind::Repeat {
                count,
                max,
                key,
                index,
                ..
            } => {
                let frames = self.at(op)?;
                let Val::Integer(count) = self.eval(count, &p("count"))? else {
                    unreachable!("count is typed an integer at load")
                };
                if !(0..=*max).contains(&count) {
                    return Err(Self::fail(p("count"), "repeatCount"));
                }
                self.enter(frames, (slot, own), walk);
                // Only a placed repeat can shadow an enclosing index.
                let restore = if self.placing != 0 && count != 0 {
                    self.values.repeat_index(index)
                } else {
                    None
                };
                if key.is_some() {
                    self.keys.enter();
                }
                walk.steps.push(Step::Iterate {
                    op: slot,
                    index: 0,
                    count,
                    keys: BTreeSet::new(),
                    restore,
                });
            }
        }
        Ok(())
    }

    /// The op at `next` in the `of` of a `place` or `mirror`: queues it, drawn whatever its [`Fate`], with
    /// the operands beside it, in an `of` scope of their own, and then the one after it. Each is
    /// evaluated as where it stands: under the keys of the `repeat`s around it, and with their
    /// indices. A repeat restores any index it shadowed when it finishes.
    fn draw(&mut self, op: usize, next: usize, keys: usize, walk: &mut Walk) {
        let OpKind::Place { of, .. } = &self.def.graph[op].kind else {
            unreachable!("only a place draws")
        };
        let Some(drawn) = of.get(next) else {
            self.keys.visible = keys;
            self.placing -= 1;
            return;
        };
        self.keys.visible = drawn.keys;
        walk.steps.push(Step::Draw {
            op,
            next: next + 1,
            keys,
        });
        walk.open(Some(drawn.op));
        walk.steps.push(Step::Close);
        walk.steps
            .extend(drawn.with.iter().rev().copied().map(Step::Op));
    }

    /// Iteration `index` of a `repeat`: binds the index, evaluates the key, which must be well
    /// formed and differ from the keys before it, then queues the body and the next iteration.
    fn iterate(
        &mut self,
        op: usize,
        index: i64,
        count: i64,
        mut keys: BTreeSet<String>,
        restore: Option<i64>,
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
            let path = At(&repeat.path, "key");
            let Val::String(key) = self.eval(key, &path)? else {
                unreachable!("key is typed a string at load")
            };
            if !is_key(&key) {
                return Err(Self::fail(path, "malformedKey"));
            }
            if !keys.insert(key.clone()) {
                return Err(Self::fail(path, "duplicateKey"));
            }
            #[cfg(test)]
            tests::KEYS.with(|n| n.set(n.get() + 1));
            self.keys.slots[self.keys.visible - 1] = key;
        }
        steps.push(Step::Iterate {
            op,
            index: index + 1,
            count,
            keys,
            restore,
        });
        steps.push(Step::Close);
        steps.extend(body.iter().rev().map(|&i| Step::Op(i)));
        Ok(())
    }

    /// Expands a `use` where it stands (`spec/evaluation.md`, step 6), in `frames`, its evaluated
    /// `at` and those of the ops enclosing it: for a use through a slot the slot, `unsetInput` at `slot` when it is unset, then its
    /// bindings in input id order, then the value tests of the nested inputs in input id order,
    /// then the full evaluation of a shared child, or the nested checks and records of entries with
    /// the key of the entry being expanded, each one's `when` first (`spec/hashes-records.md`,
    /// Procedural records, ruled 2026-12-11). A nested input takes its binding, else the slot
    /// value's `values` member, else its default (`spec/value-resolution.md`, Resolution table,
    /// Use site). The records carry the use's frame and those enclosing it, and `path` under the
    /// use site. `slot` is the op's graph slot, and `fate` says where the records go: a hidden use
    /// evaluates all the same and gives none. A shared one is only ever drawn. `decides` is the op
    /// of this definition that gives `fate` when it is not drawn, none when a definition further up
    /// holds that op.
    #[allow(clippy::too_many_arguments)]
    fn expand(
        &mut self,
        op: &Op,
        slot: usize,
        id: &str,
        target: &'d Target,
        bindings: &'d BTreeMap<String, Node>,
        frames: &Frames,
        (fate, decides): (Fate, Option<usize>),
        out: &mut Vec<Record>,
    ) -> Result<(), Failure> {
        let shared = matches!(op.kind, OpKind::Use { shared: true, .. });
        // Load refuses the ones it sees, so a slot brought this one.
        if shared && fate != Fate::Drawn {
            return Err(self.shared_undrawn(fate, decides));
        }
        // Two places of one use, or one and an operand of it, give one address (1.1).
        // `own` is the site in the node around it, `site` that in the instance: the same outside an element.
        let own = step_site(id, self.keys.current());
        let site = format!("{}{own}", self.within);
        if self.uses.contains_key(&site) {
            return Err(Self::fail(At(&op.path, "id"), "duplicateKey"));
        }
        // An odd number of mirror planes in this run passes the other side.
        let handedness = match frames.mirrored() == self.mirrored {
            true => self.handedness,
            false => self.handedness.other(),
        };
        // The node the use reaches, and through a slot the slot value in effect with the slot
        // input that holds it.
        let reached = self
            .node
            .and_then(|(nodes, n)| Some((nodes, nodes.reached(n, slot)?)));
        let (def, set): (&'d Definition, _) = match (target, self.node) {
            (Target::Ref(def), _) => (def, None),
            (Target::Slot(input), Some((nodes, from))) => match reached {
                Some((_, n)) => {
                    let read = nodes.read(from, input, self.meter.host());
                    if read.is_some_and(|read| read.cut) {
                        return Err(Failure::Pending {
                            path: op.path.to_string(),
                        });
                    }
                    let set = nodes.slot(from, input).zip(read);
                    (nodes.def(n), set.map(|(s, read)| (input, s, read)))
                }
                None => return Err(Run::fail(At(&op.path, "slot"), "unsetInput")),
            },
            (Target::Slot(_), None) => unreachable!("a definition with a slot input has nodes"),
        };
        // An input it does not bind reads the definition's defaults, shared by every use, so a
        // use costs its bindings and slot value, not its definition's inputs.
        let mut values = Values::over(&def.defaults);
        values.value("handedness", Val::String(handedness.as_str().into()));
        let passed_on = match &op.kind {
            OpKind::Use { context, .. } => context.as_slice(),
            _ => &[],
        };
        let bound_to = self
            .def
            .pass(def, passed_on, &self.bound, &mut self.meter, &op.path)?;
        def.read_contexts(&mut values, &bound_to);
        let mut materials = BTreeMap::new();
        let nested = |input: &str| under(&site, &format!("#/inputs/{}", token(input)));
        let default = |input: &str| format!("#/inputs/{}/default", token(input));
        // The nested value tests that fail, by input, the first in input id order reported once
        // every binding has evaluated (`spec/evaluation.md`, step 6: bindings, then value tests),
        // each with the `at` it lifts to a run further up.
        let mut failed = BTreeMap::new();
        // The values set, for the inline tables of the definition.
        let mut set_keys = BTreeMap::new();
        // The nested slot inputs bound to a slot here whose value is a `default`, here or
        // further up, so a test of its member is reported `at` that `default` member.
        let mut passed = BTreeMap::new();
        // When traced, each value set on the use site in its `sourceHash` form.
        let mut bound = BTreeMap::new();
        let at_values = At(&op.path, "values");
        for (input, node) in bindings {
            let path = At(&at_values, input);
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
                            at: Some(path.to_string()),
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
                    let form = self.material_form(&names[0], &path)?;
                    materials.insert(input.clone(), Arc::new(form));
                }
                _ => {}
            }
            if !def.rows.is_empty() {
                let key = row_index::key(Some(&json(&v))).map(Cow::Owned);
                set_keys.extend(key.map(|k| (input.as_str(), k)));
            }
            values.input(input, Some(v));
        }
        // The slot value's `values`, which its carrier checks passed in step 4 and no binding
        // overlaps (`slotBound`), read once for every use that places it.
        if let Some((holder, (_, origin), read)) = set {
            for (input, code) in &read.failed {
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
                    // A `default`: `at` its member, in this run's definition or, passed down by
                    // bindings, further up.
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
            if shared || self.sites.is_some() {
                let stored = read.stored.iter();
                bound.extend(stored.map(|(input, v)| (input.as_str(), v.clone())));
            }
            materials.extend(read.materials.iter().cloned());
            let keys = read.keys.iter();
            set_keys.extend(keys.map(|(input, k)| (input.as_str(), Cow::Borrowed(k))));
            values = values.with_set(&read.inputs);
        }
        // An input set by neither reads its default, which passed its test at load.
        if let Some((failure, lifted)) = failed.into_values().next() {
            self.lifted = lifted;
            return Err(failure);
        }
        // Then each inline table checks the values (`spec/value-resolution.md`, Tables that check
        // themselves). A catalog table has no package here, since a `use` pins none.
        let mut tables = def.comparing.iter().map(|at| &def.rows[*at]);
        if let Some(table) = tables.find(|t| !t.index.holds(&set_keys)) {
            return Err(Run::fail(
                under(&site, &format!("#/tables/{}", token(&table.name))),
                "rowNoMatch",
            ));
        }
        // Its key in `uses`, before anything is written under it.
        let key = self.prefix.quoted(&site);
        self.meter.values(&op.path, |_| key)?;
        let mut stored = BTreeMap::new();
        if let (true, Some((nodes, n))) = (shared || self.sites.is_some(), reached) {
            if !nodes.read_defaults(n, self.meter.host()) {
                return Err(Failure::Pending {
                    path: op.path.to_string(),
                });
            }
        }
        if shared {
            // Before they are written and hashed for the child.
            let slot = |id: &str, out: &mut Length| {
                reached.is_some_and(|(nodes, n)| nodes.count_source_form(n, id, out))
            };
            let count = |most| def.site_bytes(&bound, &materials, slot, most);
            self.meter.values(&op.path, count)?;
        }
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
            self.count(Size {
                frames: frames.len(),
                ..Size::default()
            })?;
            // Every placement counts, whatever the sites before it evaluated.
            if !self.meter.child() {
                return Err(Failure::Pending {
                    path: op.path.to_string(),
                });
            }
            let mut trace = Trace::default();
            let mut child = Run {
                def,
                values,
                stored,
                materials,
                node: reached,
                passed,
                requested: self.requested.clone(),
                profile: Vec::new(),
                within: String::new(),
                handedness,
                bound: bound_to,
                mirrored: frames.mirrored(),
                placing: 0,
                child_order: Vec::new(),
                children: BTreeMap::new(),
                frames: match frames.mirrored() {
                    true => Frames::mirrored_child(),
                    false => Frames::default(),
                },
                made: self.made,
                steps: self.steps,
                meter: std::mem::replace(&mut self.meter, super::eval::Meter::new(None, None)),
                deferred: BTreeMap::new(),
                keys: Keys::default(),
                key: String::new(),
                reads: Reads::new(def, Prefix::default()),
                prefix: Prefix::default(),
                packages: BTreeMap::new(),
                uses: BTreeMap::new(),
                parts: BTreeMap::new(),
                sites: self.sites.as_ref().map(|_| BTreeMap::new()),
                lifted: None,
                fate: Fate::Drawn,
                unplaced: false,
                meshes: BTreeMap::new(),
                composed: BTreeSet::new(),
            };
            let child_context = super::context::Context {
                // A view cut is not passed on.
                cut_height: None,
                handedness,
                generated: true,
                bound: BTreeMap::new(),
                mirror_x: frames.mirrored(),
                base: None,
                cuts: Vec::new(),
            };
            let evaluation = def
                .finish(&mut child, &mut trace, &child_context)
                .map_err(|e| e.under(&site))?;
            // Generated geometry has its own records and stamps, but draws from the
            // same instance limits as the use site and its following siblings.
            self.made = child.made;
            self.steps = child.steps;
            self.meter = child.meter;
            if let (Some(sites), Some(inner)) = (&mut self.sites, trace.uses) {
                sites.extend(inner.into_iter().map(|(s, v)| (format!("{site}/{s}"), v)));
            }
            self.child_order.push(own.clone());
            self.children.insert(own, (frames.clone(), evaluation));
            self.uses.insert(site, def);
            return Ok(());
        }
        let prefix = self.prefix.within(&site);
        let mut nested = Run {
            def,
            requested: self.requested.clone(),
            profile: self.profile.clone(),
            within: String::new(),
            handedness,
            bound: bound_to,
            mirrored: frames.mirrored(),
            placing: 0,
            child_order: Vec::new(),
            children: BTreeMap::new(),
            values,
            stored: BTreeMap::new(),
            frames: frames.clone(),
            made: self.made,
            steps: self.steps,
            meter: std::mem::replace(&mut self.meter, super::eval::Meter::new(None, None)),
            deferred: BTreeMap::new(),
            keys: Keys::default(),
            key: std::mem::take(&mut self.key),
            reads: Reads::new(def, prefix),
            prefix,
            packages: BTreeMap::new(),
            uses: BTreeMap::new(),
            materials,
            parts: std::mem::take(&mut self.parts),
            sites: self.sites.as_ref().map(|_| BTreeMap::new()),
            node: reached,
            passed,
            lifted: None,
            fate,
            unplaced: false,
            meshes: std::mem::take(&mut self.meshes),
            composed: BTreeSet::new(),
        };
        let mut records = Vec::new();
        let result = nested.entries(&mut records);
        nested.finish_packages();
        self.made = nested.made;
        self.steps = nested.steps;
        self.meter = nested.meter;
        self.key = nested.key;
        self.parts = nested.parts;
        self.meshes = nested.meshes;
        if let Err(f) = result {
            if nested.unplaced {
                return Err(self.shared_undrawn(fate, decides));
            }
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
        let asked = || meter.exhausted(|| op.path.to_string());
        let rooted = |s: &str| {
            asked()?;
            Ok(format!("{site}/{s}"))
        };
        for (name, pair) in nested.packages {
            self.packages.insert(rooted(&name)?, pair);
        }
        for mut record in records {
            root_record(&mut record, &site, &asked)?;
            out.push(record);
        }
        for path in nested.composed {
            meter.exhausted(|| op.path.to_string())?;
            self.composed.insert(under(&site, &path));
        }
        for s in nested.child_order {
            asked()?;
            self.child_order.push(format!("{own}/{s}"));
        }
        for (s, (frames, mut child)) in nested.children {
            asked()?;
            child.root(&site, &asked)?;
            self.children.insert(format!("{own}/{s}"), (frames, child));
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
    fn entries(&mut self, out: &mut Vec<Record>) -> Result<(), Failure> {
        self.derive(&mut Trace::default())?;
        self.required_contexts()?;
        self.checks(&mut BTreeMap::new())?;
        let def = self.def;
        for entry in &def.entries {
            if entry.key != self.key {
                continue;
            }
            if let Some(when) = &entry.when {
                if !self.boolean(when, &At(&entry.path, "when"))? {
                    continue;
                }
            }
            self.ops(&entry.ops, out)?;
        }
        Ok(())
    }

    /// A shared `use` that a slot value brings where it is not drawn, which `op` decides: into an
    /// operand, `sharedOperand` at the `of` that names `op`, the first in document order (Annex C
    /// item 128), or under an `emit: false`, `sharedHidden` at that member (item 126). When
    /// `op` is none, a definition further up holds it, and its run places the failure.
    pub(super) fn shared_undrawn(&mut self, fate: Fate, op: Option<usize>) -> Failure {
        self.unplaced = op.is_none();
        let graph = &self.def.graph;
        if fate == Fate::Hidden {
            let path = op.map_or_else(String::new, |op| format!("{}/emit", graph[op].path));
            return Self::fail(path, "sharedHidden");
        }
        let naming = op.and_then(|named| {
            let naming = graph.iter().filter(|op| match &op.kind {
                OpKind::Solid {
                    solid: Solid::Boolean(boolean),
                    ..
                } => boolean.of.contains(&named),
                _ => false,
            });
            // They stand in one scope, so their paths differ in list indices alone.
            let place =
                |op: &&Op| -> Vec<usize> { op.path.split('/').flat_map(str::parse).collect() };
            naming.min_by_key(place)
        });
        let path = naming.map_or_else(String::new, |op| format!("{}/of", op.path));
        Self::fail(path, "sharedOperand")
    }

    /// The frames an op places what it gives in: its `at`, evaluated here, if it has one, then those
    /// of the ops enclosing it. `limitFrames` when these are 64 already.
    pub(super) fn at(&mut self, op: &Op) -> Result<Frames, Failure> {
        let Some(at) = &op.at else {
            return Ok(self.frames.clone());
        };
        let at = self.frame(at, &At(&op.path, "at"))?;
        within(self.frames.len() < MAX_FRAMES, "limitFrames")?;
        Ok(self.frames.around(at))
    }

    /// Enters the op in `slot`, which expands others: its `frames`, and a sink of its own when a
    /// boolean names it or it is hidden.
    fn enter(&mut self, frames: Frames, (slot, fate): (usize, Fate), walk: &mut Walk) {
        let left = std::mem::replace(&mut self.frames, frames);
        walk.steps.push(Step::Leave(left));
        if fate != Fate::Drawn {
            walk.sinks.push(Sink {
                fate,
                slot: Some(slot),
                items: Vec::new(),
            });
            walk.steps.push(Step::Gather(slot));
        }
    }
}

/// `code`, a limit metered per instance, unless `fits`.
fn within(fits: bool, code: &'static str) -> Result<(), Failure> {
    match fits {
        true => Ok(()),
        false => Err(Failure::Limit { code }),
    }
}

/// The records of `items`, each boolean replaced by its result in `drawn`, if it is not empty.
fn settle(items: Vec<Item>, drawn: &mut BTreeMap<usize, Record>) -> Vec<Record> {
    let record = |item| match item {
        Item::Record(record) => Some(record),
        Item::Boolean(slot) => drawn.remove(&slot),
    };
    items.into_iter().filter_map(record).collect()
}

#[cfg(test)]
mod tests {
    use crate::document::Document;
    use crate::expr::Values;
    use std::cell::Cell;
    use std::collections::BTreeMap;

    thread_local! {
        /// Keys written or read as a prefix by the walk.
        pub(super) static KEYS: Cell<usize> = const { Cell::new(0) };
    }

    /// #173: an element stands outside the repeats that place it. Its
    /// children start fresh, and a use after both placements sees every key.
    #[test]
    fn placed_elements_keep_local_names_and_share_the_outer_repeats() {
        use crate::definition::Member;
        const DEPTH: usize = 12;
        const COUNT: usize = 24;
        let leaf = r#"{"form":"source","kind":"definition","id":"example.org/test/leaf",
            "version":"1.0.0","language":"ifcx-param/1.1","class":"IfcMember","inputs":{}}"#;
        let resolve = |_: &str, _: &str| Some(leaf.to_string());
        let child = |id: &str| {
            format!(
                r#"{{"op":"use","id":"{id}","shared":true,
            "ref":{{"definition":"example.org/test/leaf@1.0.0","digest":"sha256-{}"}}}}"#,
                "0".repeat(64)
            )
        };
        let elements: String = (0..COUNT)
            .map(|i| {
                format!(
                    r#"{{"op":"element","id":"flight{i}",
            "class":"IfcStairFlight","representations":[{{"identifier":"Body","ops":[{}]}}]}},"#,
                    child(&format!("rail{i}"))
                )
            })
            .collect();
        let names: Vec<_> = (0..COUNT).map(|i| format!(r#""flight{i}""#)).collect();
        let mut body = format!(
            r#"{{"op":"group","id":"g","ops":[
            {{"op":"place","id":"p","of":[{}]}},
            {{"op":"mirror","id":"m","plane":{{"x":"= 0 m"}},"of":[{}]}},{}]}}"#,
            names[..COUNT / 2].join(","),
            names[COUNT / 2..].join(","),
            child("last")
        );
        for i in (0..DEPTH).rev() {
            body = format!(
                r#"{{"op":"repeat","id":"r{i}","index":"i{i}","count":1,"max":1,
                "key":"= \"k{i}\"","body":{body}}}"#
            );
        }
        let source = format!(
            r#"{{"form":"source","kind":"definition","id":"example.org/test/stair",
            "version":"1.0.0","language":"ifcx-param/1.1","class":"IfcStair","inputs":{{}},
            "representations":[{{"identifier":"Body","ops":[{elements}{body}]}}]}}"#
        );
        let doc = Document::load_with(&source, &resolve).unwrap();
        Values::take_integer_writes();
        KEYS.with(|n| n.set(0));
        let result = doc
            .definition()
            .evaluate_with(&BTreeMap::new(), &[], &resolve)
            .unwrap();
        assert_eq!(Values::take_integer_writes(), DEPTH);
        assert_eq!(KEYS.with(Cell::get), 2 * DEPTH);
        let uses = result.source_preimage().get_member("uses").unwrap();
        assert_eq!(result.shared_children().len(), COUNT + 1);
        for i in 0..COUNT {
            let id = format!("flight{i}");
            let flight = &result.shared_children()[&id].1;
            assert_eq!(flight.element().unwrap().site, id);
            assert!(flight.shared_children().contains_key(&format!("rail{i}")));
            assert!(uses.get_member(&format!("{id}/rail{i}")).is_some());
        }
        let suffix: String = (0..DEPTH).map(|i| format!(":k{i}")).collect();
        assert!(result
            .shared_children()
            .contains_key(&format!("last{suffix}")));
    }

    /// #170: placing more siblings leaves the surrounding repeats alone.
    #[test]
    fn sibling_placements_share_the_enclosing_repeats() {
        for (op, plane) in [("place", ""), ("mirror", r#", "plane":{"x":"= 0 m"}"#)] {
            let mut body = format!(
                r#"{{"op":"group","id":"g","ops":[
                {{"op":"group","id":"a","ops":[]}}, {{"op":"group","id":"b","ops":[]}},
                {{"op":"{op}","id":"p","of":["a","b"]{plane}}}]}}"#
            );
            for i in 0..4 {
                body = format!(
                    r#"{{"op":"repeat","id":"r{i}","index":"i{i}","count":1,"max":1,
                    "key":"= \"blue\"","body":{body}}}"#
                );
            }
            let text = format!(
                r#"{{"form":"source","kind":"definition","id":"example.org/placed",
                "version":"1.0.0","language":"ifcx-param/1.1","class":"IfcBuildingElementProxy",
                "inputs":{{}},"representations":[{{"identifier":"Body","ops":[{body}]}}]}}"#
            );
            let doc = Document::load(&text).unwrap();
            Values::take_integer_writes();
            KEYS.with(|n| n.set(0));
            doc.definition().evaluate(&BTreeMap::new(), &[]).unwrap();
            assert_eq!(Values::take_integer_writes(), 4, "{op}");
            assert_eq!(KEYS.with(Cell::get), 4, "{op}");
        }
    }

    /// A void takes the same walk: each has the keys of its own repeats alone, and what it places shares them.
    #[test]
    fn voids_share_the_keys_of_the_repeats_around_a_placement() {
        use crate::definition::Member;
        const VOIDS: usize = 3;
        const DEPTH: usize = 4;
        const PLACED: usize = 8;
        let side = r#"["= 0 m","= 1 m"]"#;
        let void = |v: usize| {
            let blocks: String = (0..PLACED)
                .map(|i| {
                    format!(r#"{{"op":"block","id":"b{v}_{i}","x":{side},"y":{side},"z":{side}}},"#)
                })
                .collect();
            let names: Vec<_> = (0..PLACED).map(|i| format!(r#""b{v}_{i}""#)).collect();
            let mut body = format!(
                r#"{{"op":"group","id":"g{v}","ops":[{blocks}
                {{"op":"place","id":"p{v}","of":[{}]}}]}}"#,
                names.join(",")
            );
            for i in 0..DEPTH {
                body = format!(
                    r#"{{"op":"repeat","id":"r{v}_{i}","index":"i{i}","count":1,"max":1,
                    "key":"= \"blue\"","body":{body}}}"#
                );
            }
            format!(r#""v{v}":{body}"#)
        };
        let voids: Vec<_> = (0..VOIDS).map(void).collect();
        let text = format!(
            r#"{{"form":"source","kind":"definition","id":"example.org/test/opening",
            "version":"1.0.0","language":"ifcx-param/1.1","class":"IfcWindow",
            "inputs":{{}},"interface":{{"voids":{{{}}}}}}}"#,
            voids.join(",")
        );
        let doc = Document::load(&text).unwrap();
        Values::take_integer_writes();
        KEYS.with(|n| n.set(0));
        let result = doc.definition().evaluate(&BTreeMap::new(), &[]).unwrap();
        assert_eq!(Values::take_integer_writes(), VOIDS * DEPTH);
        assert_eq!(KEYS.with(Cell::get), VOIDS * DEPTH);
        let records = result.records();
        let sets = records.get_member("representations").unwrap();
        for v in 0..VOIDS {
            let drawn = sets.get_member(&format!("Void.v{v}"));
            assert!(
                matches!(drawn, Some(crate::jcs::Value::Array(list)) if list.len() == PLACED),
                "v{v}"
            );
        }
    }
}
