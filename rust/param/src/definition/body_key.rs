// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Cache key computation (`spec/hashes-records.md`, Body key): per representation identifier,
//! restricts the `sourceHash` preimage to the names and non-shared uses that representation
//! reads in any branch, closed over derived values, plus nested candidate digests in `slots`.
//!
//! A slot stands in the preimage under every path of uses to it, whatever a `max` or a branch. The
//! walk reads each definition once and follows a path again only to a slot. `limitSlotBytes` bounds
//! those paths, counted by [`paths`].

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use super::cost::{self, GraphSlot};
use super::eval::{Failure, Meter, Run};
use super::step4::Nodes;
use super::{Definition, Entry, Frame, Member, OpKind, Solid, Target};
use crate::hash::value_digest;
use crate::jcs::Value;

/// The representation identifiers an entry can have in v1.0. Each has a body key of its own.
pub(super) const REPS: [&str; 2] = ["Body", "Clearance"];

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

/// Computes `(preimage, digest)` for each entry of `effective_profile` declared in `def`.
pub(super) fn compute(
    def: &Definition,
    source_preimage: &Value,
    effective_profile: &[String],
    root_node: Option<(&Nodes<'_>, usize)>,
    meter: &Meter<'_>,
) -> Result<BTreeMap<String, (Value, String)>, Failure> {
    let mut out = BTreeMap::new();
    for rep in effective_profile {
        let has_entries = def.entries.iter().any(|e| e.identifier == *rep);
        let has_envelopes = rep == "Clearance" && !def.envelopes.is_empty();
        if !has_entries && !has_envelopes {
            continue;
        }
        let pre = preimage_for(def, source_preimage, rep, root_node, meter)?;
        let digest = value_digest(&pre).map_err(|_| Run::fail("#/inputs".into(), "nonFinite"))?;
        out.insert(rep.clone(), (pre, digest));
    }
    Ok(out)
}

fn preimage_for(
    def: &Definition,
    source_preimage: &Value,
    rep: &str,
    root_node: Option<(&Nodes<'_>, usize)>,
    meter: &Meter<'_>,
) -> Result<Value, Failure> {
    meter.exhausted(|| "#".into())?;
    let mut walk = Walk {
        rep,
        at: REPS.iter().position(|r| *r == rep),
        meter,
        seen: BTreeSet::new(),
        slots: BTreeMap::new(),
        read: BTreeMap::new(),
    };
    walk.definition(def, "", root_node)?;
    let read_sites = walk.sites(def, true).sites.clone();
    let Walk {
        mut seen, slots, ..
    } = walk;

    // Close `seen` transitively over root `derived` expressions.
    let mut stack: Vec<String> = seen.iter().cloned().collect();
    while let Some(name) = stack.pop() {
        if let Some(node) = def.derived.get(&name) {
            let mut deps = BTreeSet::new();
            node.collect_reads(&mut deps);
            for dep in deps {
                if seen.insert(dep.clone()) {
                    stack.push(dep);
                }
            }
        }
    }

    let member = |k: &str| {
        source_preimage
            .get_member(k)
            .cloned()
            .unwrap_or_else(|| Value::Object(BTreeMap::new()))
    };
    let under_site = |k: &str| {
        k.split([':', '/'])
            .next()
            .is_some_and(|site| read_sites.contains(site))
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
                seen.contains(k) || (k.contains('/') && under_site(k))
            }),
        ),
        ("representation".to_string(), Value::String(rep.to_string())),
        ("values".to_string(), pick("values", &|k| seen.contains(k))),
        (
            "context".to_string(),
            pick("context", &|k| seen.contains(k)),
        ),
        ("cuts".to_string(), member("cuts")),
    ]);
    if !slots.is_empty() {
        fields.insert("slots".to_string(), Value::Object(slots));
    }
    Ok(Value::Object(fields))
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
    for (i, op) in graph.iter().enumerate() {
        for &child in op.op().into_iter().flat_map(cost::held) {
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

/// Where the non-shared uses of one definition lead, in the entries of one representation.
#[derive(Default)]
struct Sites<'d> {
    /// The slots they read.
    slots: BTreeSet<&'d str>,
    /// The graph slot, the id and the definition of each `use` by `ref`.
    refs: Vec<(usize, &'d str, &'d Definition)>,
    /// Those of `refs` that lead to a slot in this representation, which each path follows.
    slotted: Vec<(usize, &'d str, &'d Definition)>,
    /// The ids of all of them, kept for the root only.
    sites: BTreeSet<&'d str>,
}

/// The walk of one body key preimage.
struct Walk<'w, 'd> {
    rep: &'w str,
    /// Its place in [`REPS`].
    at: Option<usize>,
    meter: &'w Meter<'w>,
    /// The names of the root the representation reads.
    seen: BTreeSet<String>,
    slots: BTreeMap<String, Value>,
    /// Each definition read so far, by its address.
    read: BTreeMap<*const Definition, Rc<Sites<'d>>>,
}

impl<'d> Walk<'_, 'd> {
    /// Follows the definition `def` at slot path prefix `prefix`, the root's empty.
    fn definition(
        &mut self,
        def: &'d Definition,
        prefix: &str,
        node: Option<(&Nodes<'_>, usize)>,
    ) -> Result<(), Failure> {
        self.meter.exhausted(|| "#".into())?;
        let first = !self.read.contains_key(&std::ptr::from_ref(def));
        let sites = self.sites(def, prefix.is_empty());
        if let Some((nodes, n)) = node {
            for slot in &sites.slots {
                if let Some(candidate) = nodes.slot_node(n, slot) {
                    self.slot(nodes, format!("{prefix}{slot}"), candidate)?;
                }
            }
        }
        // Reached again, a definition adds the slots under this path and nothing else, so only the
        // first visit goes over every use: the others cost no more than the slots they lead to.
        let refs = match first {
            true => &sites.refs,
            false => &sites.slotted,
        };
        for &(i, id, nested) in refs {
            if !self.slotted(nested) && self.read.contains_key(&std::ptr::from_ref(nested)) {
                continue;
            }
            let node = node.and_then(|(nodes, n)| Some((nodes, nodes.reached(n, i)?)));
            self.definition(nested, &format!("{prefix}{id}/"), node)?;
        }
        Ok(())
    }

    /// Whether a path to `def` leads to a slot in this representation.
    fn slotted(&self, def: &Definition) -> bool {
        self.at.is_some_and(|rep| def.slots[rep].count > 0)
    }

    /// What `def` holds, read on the first call: the names it reads go into `seen`, all of them for
    /// the root and `handedness` alone for a nested definition.
    fn sites(&mut self, def: &'d Definition, is_root: bool) -> Rc<Sites<'d>> {
        let address = std::ptr::from_ref(def);
        if let Some(sites) = self.read.get(&address) {
            return Rc::clone(sites);
        }
        let (mut sites, names) = read(def, self.rep, is_root);
        let refs = sites.refs.iter().copied();
        sites.slotted = refs.filter(|(.., d)| self.slotted(d)).collect();
        if is_root {
            self.seen.extend(names);
        } else if reads_handedness(def, names) {
            self.seen.insert("handedness".into());
        }
        let sites = Rc::new(sites);
        self.read.insert(address, Rc::clone(&sites));
        sites
    }

    /// The slot value at `path`, whose candidate is node `candidate`, and those nested in it.
    fn slot(&mut self, nodes: &Nodes<'_>, path: String, candidate: usize) -> Result<(), Failure> {
        // Asked at each slot path.
        self.meter.exhausted(|| "#".into())?;
        let def = nodes.def(candidate);
        if def.reads_handedness {
            self.seen.insert("handedness".into());
        }
        for (id, candidate) in nodes.set(candidate) {
            self.slot(nodes, format!("{path}.{id}"), candidate)?;
        }
        let digest = Value::String(def.evaluation_digest.clone());
        self.slots.insert(path, digest);
        Ok(())
    }
}

/// Whether a nested definition reads `handedness` through `names`, closed over its derived values:
/// the only name it shares with the root.
fn reads_handedness(def: &Definition, names: BTreeSet<String>) -> bool {
    let mut stack: Vec<String> = names.into_iter().collect();
    let mut visited = BTreeSet::new();
    while let Some(name) = stack.pop() {
        if name == "handedness" {
            return true;
        }
        let derived = def.derived.get(&name);
        if let (Some(node), true) = (derived, visited.insert(name)) {
            let mut deps = BTreeSet::new();
            node.collect_reads(&mut deps);
            stack.extend(deps);
        }
    }
    false
}

/// The non-shared uses in the entries of `def` for `rep`, and the names those entries read in any
/// branch. The root's envelopes are read as entries of `Clearance`.
fn read<'d>(def: &'d Definition, rep: &str, is_root: bool) -> (Sites<'d>, BTreeSet<String>) {
    let mut sites = Sites::default();
    let mut names = BTreeSet::new();
    let mut ops = Vec::new();
    for entry in &def.entries {
        if entry.identifier != rep {
            continue;
        }
        if let Some(when) = &entry.when {
            when.collect_reads(&mut names);
        }
        ops.extend(entry.ops.iter().copied());
    }
    if is_root && rep == "Clearance" {
        ops.extend(def.envelopes.iter().map(|(_, slot)| *slot));
    }

    while let Some(i) = ops.pop() {
        let op = &def.graph[i];
        if let OpKind::Use { shared: true, .. } = &op.kind {
            continue;
        }
        if let Some(when) = &op.when {
            when.collect_reads(&mut names);
        }
        if let Some(frame) = &op.at {
            collect_frame(frame, &mut names);
        }
        match &op.kind {
            OpKind::Solid { material, solid } => {
                if let Some(mat) = material {
                    names.insert(mat.clone());
                }
                collect_solid(solid, &mut names);
            }
            OpKind::Group(children) => ops.extend(children.iter().copied()),
            OpKind::Switch { on, cases } => {
                on.collect_reads(&mut names);
                for branch in cases.values() {
                    ops.extend(branch.iter().copied());
                }
            }
            OpKind::Repeat {
                count, key, body, ..
            } => {
                count.collect_reads(&mut names);
                if let Some(k) = key {
                    k.collect_reads(&mut names);
                }
                ops.extend(body.iter().copied());
            }
            OpKind::Use {
                id, target, values, ..
            } => {
                if is_root {
                    sites.sites.insert(id);
                }
                for expr in values.values() {
                    expr.collect_reads(&mut names);
                }
                match target {
                    Target::Slot(slot) => {
                        names.insert(slot.clone());
                        sites.slots.insert(slot);
                    }
                    Target::Ref(nested) => sites.refs.push((i, id, nested)),
                }
            }
        }
    }
    (sites, names)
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
