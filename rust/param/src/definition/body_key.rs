// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Cache key computation (`spec/hashes-records.md`, Body key): per representation identifier,
//! restricts the `sourceHash` preimage to the names and non-shared uses that representation
//! reads in any branch, closed over derived values, plus nested candidate digests in `slots`.
//!
//! A slot stands in the preimage under every path of uses to it, whatever a `max` or a branch. What a
//! representation reads of a definition is found once, where that loads ([`reads`]), and the walk
//! follows a path only to a slot. `limitSlotBytes` bounds those paths, counted by [`paths`].

use std::collections::{BTreeMap, BTreeSet};

use super::cost::{self, GraphSlot};
use super::eval::{Failure, Meter, Run};
use super::step4::Nodes;
use super::{Definition, Entry, Frame, Member, Op, OpKind, Solid, Target};
use crate::expr::{field_name, Node};
use crate::hash::value_digest;
use crate::jcs::Value;

/// The representation identifiers an entry can have in v1.0. Each has a body key of its own.
pub(super) const REPS: [&str; 4] = ["Body", "Clearance", "FootPrint", "Annotation"];

/// What each of [`REPS`] counts.
pub(super) type Slots = [Paths; REPS.len()];

/// The bytes a slot takes in a preimage besides its path: `"<path>":"<digest>",`, the digest 71.
const MEMBER: u64 = 77;

/// Slots by path: how many, and the bytes of their members in a preimage, which are those of the
/// paths and [`MEMBER`] for each. Saturates.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Paths {
    pub(super) count: u64,
    pub(super) bytes: u64,
}

impl Paths {
    /// The slot whose path is `id`.
    fn slot(id: &str) -> Self {
        Self {
            count: 1,
            bytes: MEMBER.saturating_add(id.len() as u64),
        }
    }

    /// These with `by` bytes in front of each path.
    fn under(self, by: usize) -> Self {
        let more = self.count.saturating_mul(by as u64);
        Self {
            count: self.count,
            bytes: self.bytes.saturating_add(more),
        }
    }

    pub(super) fn and(self, other: Self) -> Self {
        Self {
            count: self.count.saturating_add(other.count),
            bytes: self.bytes.saturating_add(other.bytes),
        }
    }

    /// The slot `id` nested in a slot value, and `nested`, those below it: `.<id>` goes on from
    /// the path of the outer slot.
    pub(super) fn member(id: &str, nested: Self) -> Self {
        Self::slot(id).and(nested.under(id.len())).under(1)
    }
}

/// Computes `(preimage, digest)` for each entry of `effective_profile` declared in `def`. The body
/// of a `mirrored` generated child depends on `handedness`, whether or not it reads it.
pub(super) fn compute(
    def: &Definition,
    source_preimage: &Value,
    effective_profile: &[String],
    (root_node, mirrored): (Option<(&Nodes<'_>, usize)>, bool),
    meter: &Meter<'_>,
) -> Result<BTreeMap<String, (Value, String)>, Failure> {
    let mut out = BTreeMap::new();
    for rep in effective_profile {
        let has_entries = def.entries.iter().any(|e| e.identifier == *rep);
        let has_envelopes = rep == "Clearance" && !def.envelopes.is_empty();
        if !has_entries && !has_envelopes {
            continue;
        }
        let pre = preimage_for(def, source_preimage, rep, (root_node, mirrored), meter)?;
        let digest = value_digest(&pre).map_err(|_| Run::fail("#/inputs", "nonFinite"))?;
        out.insert(rep.clone(), (pre, digest));
    }
    Ok(out)
}

fn preimage_for(
    def: &Definition,
    source_preimage: &Value,
    rep: &str,
    (root_node, mirrored): (Option<(&Nodes<'_>, usize)>, bool),
    meter: &Meter<'_>,
) -> Result<Value, Failure> {
    meter.exhausted(|| "#".into())?;
    let Some(at) = REPS.iter().position(|r| *r == rep) else {
        unreachable!("load takes no other identifier")
    };
    let reads = &def.reads[at];
    let mut walk = Walk {
        at,
        meter,
        handed: false,
        slots: BTreeMap::new(),
    };
    if let Some((nodes, n)) = root_node {
        walk.definition(def, "", nodes, n)?;
    }
    let Walk { handed, slots, .. } = walk;
    let seen = |k: &str| reads.names.contains(k) || (handed && k == "handedness");

    let member = |k: &str| {
        source_preimage
            .get_member(k)
            .cloned()
            .unwrap_or_else(|| Value::Object(BTreeMap::new()))
    };
    let under_site = |k: &str| {
        k.split([':', '/'])
            .next()
            .is_some_and(|site| reads.sites.contains(site))
    };
    let pick = |k: &str, keep: &dyn Fn(&str) -> bool| -> Value {
        let Some(Value::Object(map)) = source_preimage.get_member(k) else {
            return Value::Object(BTreeMap::new());
        };
        Value::Object(
            map.iter()
                .filter(|(key, _)| keep(key))
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
        )
    };

    let mut fields = BTreeMap::from([
        ("v".to_string(), Value::String("ifcx-param-body/1".into())),
        ("language".to_string(), member("language")),
        ("definition".to_string(), member("definition")),
        ("uses".to_string(), pick("uses", &|k| under_site(k))),
        (
            "packages".to_string(),
            pick("packages", &|k| {
                seen(k) || (k.contains('/') && under_site(k))
            }),
        ),
        ("representation".to_string(), Value::String(rep.to_string())),
        ("values".to_string(), pick("values", &seen)),
        (
            "context".to_string(),
            context_read(
                source_preimage,
                &|k| seen(k) || (mirrored && matches!(k, "handedness" | "$mirrorX")),
                &reads.names,
            ),
        ),
        ("cuts".to_string(), member("cuts")),
    ]);
    if !slots.is_empty() {
        fields.insert("slots".to_string(), Value::Object(slots));
    }
    Ok(Value::Object(fields))
}

/// The `context` of a `sourceHash` preimage restricted to what `names` has: `handedness` when `keep` holds it,
/// and of a declared context the fields in `names`, which hold `host.thickness`. One that only `isBound`
/// names has none, and one that a `use` passes on has all.
fn context_read(source: &Value, keep: &dyn Fn(&str) -> bool, names: &BTreeSet<String>) -> Value {
    let Some(Value::Object(map)) = source.get_member("context") else {
        return Value::Object(BTreeMap::new());
    };
    let read = map.iter().filter_map(|(name, v)| match v {
        Value::Object(fields) => {
            let whole = names.contains(&field_name(name, "*"));
            let fields: BTreeMap<String, Value> = (fields.iter())
                .filter(|(f, _)| whole || names.contains(&field_name(name, f)))
                .map(|(f, v)| (f.clone(), v.clone()))
                .collect();
            let any = whole || names.contains(name) || !fields.is_empty();
            any.then(|| (name.clone(), Value::Object(fields)))
        }
        v => keep(name).then(|| (name.clone(), v.clone())),
    });
    Value::Object(read.collect())
}

/// Which of [`REPS`] each op of `graph` is drawn for: that of the entry it stands in, at any
/// depth. None for an envelope's op, and for one whose entry or holder an error left out.
pub(super) fn reps(graph: &[impl GraphSlot], entries: &[Entry]) -> Vec<Option<usize>> {
    let mut reps = vec![None; graph.len()];
    for entry in entries {
        let rep = REPS.iter().position(|r| *r == entry.identifier);
        for &op in &entry.ops {
            reps[op] = rep;
        }
    }
    // An op's children sit in later slots than the op, so one pass from the start sees it first.
    // What an element holds is in no body key of the definition.
    for (i, op) in graph.iter().enumerate() {
        let element = |op: &&Op| !matches!(op.kind, OpKind::Element(_));
        for &child in op.op().filter(element).into_iter().flat_map(cost::held) {
            reps[child] = reps[i];
        }
    }
    reps
}

/// Slots(d, R) (`spec/limits.md`, The static recurrence) for each identifier R: the slots by path
/// that the body key preimage for R of the definition whose ops are `graph` can hold, over every
/// branch, whatever a `max`. `reps` is from [`reps`]. Each slot a non-shared `use` reads counts
/// itself and what `nested` gives for the slot values set in it, and each non-shared `use` by `ref`
/// counts what `reach` gives for the graph slot and its definition, under the id of the `use`. A
/// slot an error left empty counts what `past` gives, less than the `use` there would.
pub(super) fn paths(
    graph: &[impl GraphSlot],
    reps: &[Option<usize>],
    past: impl Fn(usize) -> Slots,
    nested: impl Fn(&str) -> Paths,
    reach: impl Fn(usize, &Definition) -> Slots,
) -> Slots {
    let mut slots = BTreeSet::new();
    let mut count = Slots::default();
    for (i, op) in graph.iter().enumerate() {
        let Some(rep) = reps[i] else { continue };
        count[rep] = count[rep].and(match op.op().map(|op| &op.kind) {
            None => past(i)[rep],
            Some(OpKind::Use {
                shared: false,
                id,
                target,
                ..
            }) => match target {
                Target::Ref(d) => reach(i, d)[rep].under(id.len() + 1),
                Target::Slot(s) if slots.insert((rep, s.as_str())) => {
                    Paths::slot(s).and(nested(s).under(s.len()))
                }
                Target::Slot(_) => Paths::default(),
            },
            Some(_) => Paths::default(),
        });
    }
    count
}

/// What one representation reads of a definition, in any branch: found once, where it loads, since
/// each shared placement has a body key of its own.
#[derive(Debug, Clone, Default)]
pub(super) struct Reads {
    /// The names it reads as a root, closed over derived values, its envelopes read as entries of
    /// `Clearance`. `handedness` also when a definition reads it that a non-shared `use` by `ref`
    /// reaches, at any depth: the only name it shares with them.
    names: BTreeSet<String>,
    /// Whether `handedness` is one of them without the envelopes.
    handed: bool,
    /// The ids of its non-shared uses.
    sites: BTreeSet<String>,
    /// The slots these read.
    slots: BTreeSet<String>,
    /// The graph slots of those by `ref` that lead to a slot in this representation, which each path
    /// follows.
    slotted: Vec<usize>,
}

/// [`Reads`] of a definition for each of [`REPS`].
pub(super) fn reads(
    graph: &[Op],
    entries: &[Entry],
    envelopes: &[(String, usize)],
    derived: &BTreeMap<String, Node>,
) -> [Reads; REPS.len()] {
    std::array::from_fn(|at| {
        let mut reads = Reads::default();
        let mut ops = Vec::new();
        for entry in entries.iter().filter(|e| e.identifier == REPS[at]) {
            if let Some(when) = &entry.when {
                when.collect_reads(&mut reads.names);
            }
            ops.extend(entry.ops.iter().copied());
        }
        reads.ops(at, graph, ops);
        close(&mut reads.names, derived);
        reads.handed |= reads.names.contains("handedness");
        if REPS[at] == "Clearance" && !envelopes.is_empty() {
            reads.ops(at, graph, envelopes.iter().map(|(_, slot)| *slot).collect());
            close(&mut reads.names, derived);
        }
        if reads.handed {
            reads.names.insert("handedness".into());
        }
        reads
    })
}

/// Adds to `names` those that the derived values in it read, at any depth.
fn close(names: &mut BTreeSet<String>, derived: &BTreeMap<String, Node>) {
    let mut stack: Vec<String> = names.iter().cloned().collect();
    while let Some(name) = stack.pop() {
        if let Some(node) = derived.get(&name) {
            let mut deps = BTreeSet::new();
            node.collect_reads(&mut deps);
            for dep in deps {
                if names.insert(dep.clone()) {
                    stack.push(dep);
                }
            }
        }
    }
}

/// The walk of one body key preimage to its slots.
struct Walk<'w> {
    /// The place of its representation in [`REPS`].
    at: usize,
    meter: &'w Meter<'w>,
    /// Whether a candidate reads `handedness`.
    handed: bool,
    slots: BTreeMap<String, Value>,
}

impl Walk<'_> {
    /// Follows the definition `def`, node `n`, at slot path prefix `prefix`, the root's empty.
    fn definition(
        &mut self,
        def: &Definition,
        prefix: &str,
        nodes: &Nodes<'_>,
        n: usize,
    ) -> Result<(), Failure> {
        self.meter.exhausted(|| "#".into())?;
        let reads = &def.reads[self.at];
        for slot in &reads.slots {
            if let Some(candidate) = nodes.slot_node(n, slot) {
                self.slot(nodes, format!("{prefix}{slot}"), candidate)?;
            }
        }
        for &i in &reads.slotted {
            let OpKind::Use {
                id,
                target: Target::Ref(nested),
                ..
            } = &def.graph[i].kind
            else {
                continue;
            };
            if let Some(n) = nodes.reached(n, i) {
                self.definition(nested, &format!("{prefix}{id}/"), nodes, n)?;
            }
        }
        Ok(())
    }

    /// The slot value at `path`, whose candidate is node `candidate`, and those nested in it.
    fn slot(&mut self, nodes: &Nodes<'_>, path: String, candidate: usize) -> Result<(), Failure> {
        // Asked at each slot path.
        self.meter.exhausted(|| "#".into())?;
        let def = nodes.def(candidate);
        self.handed |= def.reads_handedness;
        for (id, candidate) in nodes.set(candidate) {
            self.slot(nodes, format!("{path}.{id}"), candidate)?;
        }
        let digest = Value::String(def.evaluation_digest.clone());
        self.slots.insert(path, digest);
        Ok(())
    }
}

impl Reads {
    /// Adds what the ops at `ops` and those they hold read, for the representation at `at`.
    fn ops(&mut self, at: usize, graph: &[Op], mut ops: Vec<usize>) {
        let names = &mut self.names;
        while let Some(i) = ops.pop() {
            let op = &graph[i];
            if let OpKind::Use { shared: true, .. } | OpKind::Element(_) = &op.kind {
                continue;
            }
            if let Some(when) = &op.when {
                when.collect_reads(names);
            }
            if let Some(frame) = &op.at {
                collect_frame(frame, names);
            }
            match &op.kind {
                OpKind::Solid { material, solid } => {
                    names.extend(material.clone());
                    collect_solid(solid, names);
                }
                OpKind::Element(_) => {}
                OpKind::Group(children) => ops.extend(children.iter().copied()),
                // What it draws is read where that stands, in the same entry.
                OpKind::Place { mirror, .. } => {
                    if let Some((_, at)) = mirror {
                        at.collect_reads(names);
                    }
                }
                OpKind::Switch { on, cases } => {
                    on.collect_reads(names);
                    ops.extend(cases.values().flatten().copied());
                }
                OpKind::Repeat {
                    count, key, body, ..
                } => {
                    count.collect_reads(names);
                    if let Some(k) = key {
                        k.collect_reads(names);
                    }
                    ops.extend(body.iter().copied());
                }
                OpKind::Use {
                    id,
                    target,
                    values,
                    context,
                    ..
                } => {
                    self.sites.insert(id.clone());
                    // What it passes on is read whole.
                    names.extend(context.iter().map(|name| field_name(name, "*")));
                    for expr in values.values() {
                        expr.collect_reads(names);
                    }
                    match target {
                        Target::Slot(slot) => {
                            names.insert(slot.clone());
                            self.slots.insert(slot.clone());
                        }
                        Target::Ref(nested) => {
                            self.handed |= nested.reads[at].handed;
                            if nested.slots[at].count > 0 {
                                self.slotted.push(i);
                            }
                        }
                    }
                }
            }
        }
    }
}

fn collect_frame(frame: &Frame, out: &mut BTreeSet<String>) {
    if let Some(origin) = &frame.origin {
        origin.collect_reads(out);
    }
    if let Some((axis, ref_dir)) = &frame.axes {
        axis.collect_reads(out);
        ref_dir.collect_reads(out);
    }
}

fn collect_solid(solid: &Solid, out: &mut BTreeSet<String>) {
    match solid {
        Solid::Curve { members, .. } => {
            for (_, node) in members {
                node.collect_reads(out);
            }
        }
        Solid::Block(axes) => {
            for node in axes {
                node.collect_reads(out);
            }
        }
        Solid::Extrude { profile, depth } => {
            collect_profile(profile, out);
            depth.collect_reads(out);
        }
        Solid::Revolve { profile, angle } => {
            collect_profile(profile, out);
            angle.collect_reads(out);
        }
        Solid::Mesh(digest) => digest.collect_reads(out),
        // Its operands are read where they stand, in the same entry.
        Solid::Boolean(_) => {}
    }
}

fn collect_profile(profile: &super::Profile, out: &mut BTreeSet<String>) {
    if let Some(when) = &profile.when {
        when.collect_reads(out);
    }
    if let Some(frame) = &profile.at {
        collect_frame(frame, out);
    }
    if let Some(origin) = &profile.origin {
        origin.collect_reads(out);
    }
    for (_, node) in &profile.members {
        node.collect_reads(out);
    }
}
