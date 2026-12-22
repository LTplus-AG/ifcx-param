// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Step 4 for slots (`spec/evaluation.md`, Canonical order; `spec/limits.md`, The static
//! recurrence). A node is a definition with the slot values in effect for its slot inputs: the
//! instance's own at the root, a slot value's `values` for a candidate, and otherwise each slot
//! input's `default`. The walk reaches every node the expansion can reach, every branch
//! included, loads each candidate once per pin, and runs the carrier checks of every slot value
//! in effect. Then, over the nodes, `slotCycle` and the per-instance charges `limitUseDepth`,
//! `limitUseCount`, `limitCost` and `limitBooleanDepth`, counted with the candidates in effect.
//! Iterative throughout, since a chain of candidates can be as long as the resolver makes it.

use std::borrow::Cow;
use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Deref;
use std::rc::Rc;
use std::sync::Arc;

use super::boolean;
use super::cost::{self, Bounds};
use super::eval::{under, Failure, ValidationError};
use super::file::{self, FileMeter};
use super::nest::{self, NotLoaded, Pin, Resolve};
use super::slot::{self, Facts, SlotValue};
use super::{token, Definition, Meshes, OpKind, Target};
use crate::expr::NodeKind;
use crate::jcs::{canonical_string, Value};

/// A node's definition: the root, borrowed, or one a `use` or slot value reaches.
#[derive(Clone)]
enum Held<'d> {
    Root(&'d Definition),
    Shared(Arc<Definition>),
}

impl Deref for Held<'_> {
    type Target = Definition;

    fn deref(&self) -> &Definition {
        match self {
            Held::Root(d) => d,
            Held::Shared(d) => d,
        }
    }
}

/// Where a slot value in effect sits, when a diagnostic can name it.
#[derive(Clone)]
pub(super) enum Origin {
    /// Given to the instance: the slot input that holds it and the JSON Pointer to it within
    /// that input's value, empty for the value itself.
    Given { input: String, pointer: String },
    /// In a `default` of the definition evaluated: the field path of the member.
    Default { path: String },
}

impl Origin {
    /// The origin of member `k` of this slot value's `values`.
    pub(super) fn member(&self, k: &str) -> Origin {
        match self {
            Origin::Given { input, pointer } => Origin::Given {
                input: input.clone(),
                pointer: format!("{pointer}/values/{}", token(k)),
            },
            Origin::Default { path } => Origin::Default {
                path: format!("{path}/values/{}", token(k)),
            },
        }
    }

    /// The instance's slot key that holds the value.
    fn key(&self) -> Option<&str> {
        match self {
            Origin::Given { input, .. } => Some(input),
            Origin::Default { .. } => None,
        }
    }

    fn json(&self) -> Value {
        match self {
            Origin::Given { input, pointer } => Value::Array(vec![
                Value::String(input.clone()),
                Value::String(pointer.clone()),
            ]),
            Origin::Default { path } => Value::String(path.clone()),
        }
    }
}

/// A slot value set from above with its origin; `None` for a value that is not a slot value,
/// which its holder's checks report and which leaves the slot unset.
type Given = (Option<SlotValue>, Option<Origin>);

struct Node<'d> {
    def: Held<'d>,
    /// The slot path its own slot inputs extend (`spec/hashes-records.md`, H6): empty at the
    /// root, `frame.` for the candidate of slot `frame`, `leaf/` for a definition a `use`
    /// `leaf` reaches.
    prefix: String,
    /// The instance's slot key whose value selects this candidate, when one does.
    key: Option<String>,
    /// The slot values set from above, by slot input: none for a definition a `use` reaches by
    /// `ref`, which reads its defaults.
    given: BTreeMap<String, Given>,
    /// The node each `use` op reaches, by graph slot; a slot use whose slot is unset reaches
    /// none.
    uses: BTreeMap<usize, usize>,
    /// The slot value in effect for each slot input that is set, with its origin, which step 6
    /// reads when it expands a use of the slot, and its candidate's node.
    slots: BTreeMap<String, (SlotValue, Option<Origin>, usize)>,
}

/// A use of a node: its graph slot and the node it reaches.
type Edge = (usize, usize);

/// The nodes of one instance, the root first.
pub(super) struct Nodes<'d> {
    nodes: Vec<Node<'d>>,
}

/// Walks the nodes from `root`, whose instance gives `given`. Fails with the first candidate,
/// in walk order, that does not resolve, resolves to another definition or fails to load, or
/// with the first failed load check of a slot `default` found once its candidate loads (both
/// kind `load`), or with a candidate that is unsupported (`Failure::Unsupported` at its member
/// under the slot path). Otherwise returns the nodes and the validation errors of the carrier
/// checks of the instance's own slot values, `given` by slot input (`None` for a value that is
/// not a slot value, which resolution reports), each on the input that holds it.
pub(super) fn walk<'d>(
    root: &'d Definition,
    given: BTreeMap<String, Option<SlotValue>>,
    resolver: &dyn Resolve,
) -> Result<(Nodes<'d>, Vec<ValidationError>), Failure> {
    let given = given
        .into_iter()
        .map(|(id, value)| {
            let origin = Origin::Given {
                input: id.clone(),
                pointer: String::new(),
            };
            (id, (value, Some(origin)))
        })
        .collect();
    let mut w = Walker {
        resolver,
        meshes: &root.meshes,
        nodes: Vec::new(),
        index: BTreeMap::new(),
        candidates: BTreeMap::new(),
        errors: Vec::new(),
        found: BTreeMap::new(),
    };
    w.node(Held::Root(root), String::new(), None, given)?;
    let mut next = 0;
    while next < w.nodes.len() {
        w.expand(next)?;
        next += 1;
    }
    Ok((Nodes { nodes: w.nodes }, w.errors))
}

/// A loaded candidate and the facts its carrier checks read.
type Candidate = (Arc<Definition>, Rc<Facts>);

struct Walker<'d, 'r> {
    resolver: &'r dyn Resolve,
    /// The root's supplied meshes, which each candidate loads with.
    meshes: &'d Meshes,
    nodes: Vec<Node<'d>>,
    /// Each node by its definition's address, its key and the slot values set from above with
    /// their origins, so a node reached again is expanded once.
    index: BTreeMap<(usize, String), usize>,
    /// Each candidate loaded so far, with the facts its carrier checks read, or why it does not
    /// load.
    candidates: BTreeMap<Pin, Result<Candidate, NotLoaded>>,
    /// The validation errors, in the order found.
    errors: Vec<ValidationError>,
    /// The place in `errors` of each, by its input, its pointer and the length of the part of
    /// the pointer that names the given value whose check found it.
    found: BTreeMap<(String, Option<String>, usize), usize>,
}

impl<'d> Walker<'d, '_> {
    /// The node of `def` with `given` set from above, added when it is new.
    fn node(
        &mut self,
        def: Held<'d>,
        prefix: String,
        key: Option<String>,
        given: BTreeMap<String, Given>,
    ) -> Result<usize, Failure> {
        self.stopped(&prefix)?;
        let address = &*def as *const Definition as usize;
        // Origins are part of the index, so each diagnostic finds its own holder. A slot value
        // too deep to write is never merged with another.
        let json = |o: &Option<Origin>| o.as_ref().map_or(Value::Null, Origin::json);
        let index = given
            .iter()
            .map(|(id, (v, origin))| {
                let v = match v {
                    Some(v) => v.key()?,
                    None => Value::Null,
                };
                Some((id.clone(), Value::Array(vec![v, json(origin)])))
            })
            .collect::<Option<_>>()
            .map(|given| {
                let key = key.clone().map_or(Value::Null, Value::String);
                Value::Array(vec![key, Value::Object(given)])
            })
            .and_then(|index| canonical_string(&index).ok())
            .map(|index| (address, index));
        if let Some(&i) = index.as_ref().and_then(|index| self.index.get(index)) {
            return Ok(i);
        }
        let i = self.nodes.len();
        if let Some(index) = index {
            self.index.insert(index, i);
        }
        self.nodes.push(Node {
            def,
            prefix,
            key,
            given,
            uses: BTreeMap::new(),
            slots: BTreeMap::new(),
        });
        Ok(i)
    }

    /// Pending, at the slot path or use site `prefix`, when a watchdog stops the evaluation.
    fn stopped(&self, prefix: &str) -> Result<(), Failure> {
        match self.resolver.exhausted() {
            true => Err(Failure::Pending {
                path: format!("{}#", prefix.trim_end_matches(['/', '.'])),
            }),
            false => Ok(()),
        }
    }

    /// The candidate `pin` names, loaded on first use.
    fn candidate(&mut self, pin: &Pin) -> Result<Candidate, NotLoaded> {
        let (resolver, meshes) = (self.resolver, self.meshes);
        self.candidates
            .entry(pin.clone())
            .or_insert_with(|| {
                let def = nest::load_candidate(resolver, meshes, pin)?;
                let facts = Rc::new(Facts::of(&def));
                Ok((def, facts))
            })
            .clone()
    }

    /// Resolves node `i`'s slot inputs, checks each slot value in effect against its
    /// candidate, and records the node each of its uses reaches.
    fn expand(&mut self, i: usize) -> Result<(), Failure> {
        let def = self.nodes[i].def.clone();
        let mut given = std::mem::take(&mut self.nodes[i].given);
        let prefix = self.nodes[i].prefix.clone();
        let mut in_effect = BTreeMap::new();
        for (id, input) in &def.inputs {
            let Some(spec) = &input.slot else { continue };
            let (value, origin) = match given.remove(id) {
                Some((Some(v), origin)) => (Cow::Owned(v), origin),
                Some((None, _)) => continue,
                None => match &input.slot_default {
                    Some(v) => {
                        let path = format!("/inputs/{}/default", token(id));
                        (
                            Cow::Borrowed(v),
                            (i == 0).then_some(Origin::Default { path }),
                        )
                    }
                    None => continue,
                },
            };
            let slot = format!("{prefix}{id}");
            let at = |code, pointer: Option<String>| {
                let pointer = pointer.unwrap_or_default();
                let (key, pointer, path) = match &origin {
                    Some(Origin::Given { input, pointer: to }) => {
                        let pointer = Some(format!("{to}{pointer}")).filter(|p| !p.is_empty());
                        (Some(input.clone()), pointer, None)
                    }
                    Some(Origin::Default { path }) => {
                        (None, None, Some(format!("{path}{pointer}")))
                    }
                    None => (None, None, None),
                };
                Failure::Slot {
                    code,
                    slot: slot.clone(),
                    key,
                    pointer,
                    path,
                }
            };
            // A candidate that uses what the crate does not implement yet is reported as a
            // nested definition is, its member under the slot path.
            let (candidate, facts) = self.candidate(&value.pin).map_err(|e| match e {
                NotLoaded::Code(code) => at(code, None),
                NotLoaded::Pending => Failure::Pending {
                    path: format!("{slot}#"),
                },
                NotLoaded::Unsupported { path, what } => Failure::Unsupported {
                    path: under(&slot, &format!("#{path}")),
                    what: format!("the slot candidate {}: {what}", value.pin.0),
                    at: None,
                    source: None,
                },
            })?;
            for (code, _, pointer) in slot::check(spec, &value, &facts, def.slot_bound.get(id)) {
                self.stopped(&slot)?;
                match &origin {
                    // A value the instance gives: a validation error on the input holding it. A
                    // `use` by `ref` that passes the value on checks it against another slot too;
                    // its key and each member still get one, the first in table order
                    // (`spec/value-resolution.md`, Slots and nested values).
                    Some(Origin::Given { input, pointer: to }) => {
                        let pointer = Some(format!("{to}{}", pointer.unwrap_or_default()))
                            .filter(|p| !p.is_empty());
                        match self.found.entry((input.clone(), pointer, to.len())) {
                            Entry::Occupied(at) => {
                                let e = &mut self.errors[*at.get()];
                                if slot::rank(code) < slot::rank(e.code) {
                                    e.code = code;
                                }
                            }
                            Entry::Vacant(at) => {
                                let (input, pointer, _) = at.key().clone();
                                at.insert(self.errors.len());
                                self.errors.push(ValidationError {
                                    code,
                                    input,
                                    pointer,
                                });
                            }
                        }
                    }
                    // A `default`, or a slot value inside one: a load check of the definition
                    // that declares it, found once its candidate loads.
                    _ => return Err(at(code, pointer)),
                }
            }
            // The slot values this one sets on its candidate's own slot inputs.
            let nested = value
                .values
                .iter()
                .filter(|(k, _)| candidate.inputs.get(*k).is_some_and(|c| c.slot.is_some()))
                .map(|(k, v)| {
                    let set = SlotValue::parse(v, value.form);
                    (k.clone(), (set, origin.as_ref().map(|o| o.member(k))))
                })
                .collect();
            let key = origin.as_ref().and_then(Origin::key).map(str::to_string);
            let child = self.node(Held::Shared(candidate), format!("{slot}."), key, nested)?;
            in_effect.insert(id.clone(), (value.into_owned(), origin, child));
        }
        let mut uses = BTreeMap::new();
        for (graph_slot, op) in def.graph.iter().enumerate() {
            let OpKind::Use {
                id, target, values, ..
            } = &op.kind
            else {
                continue;
            };
            let reached = match target {
                Target::Ref(d) => {
                    let prefix = format!("{prefix}{id}/");
                    // A binding of a nested slot input, a bare reference to a slot input here,
                    // passes that slot's value in effect with its origin; an unset one leaves
                    // the nested slot unset, its `default` out.
                    let passed = values
                        .iter()
                        .filter(|(k, _)| d.inputs.get(*k).is_some_and(|i| i.slot.is_some()))
                        .filter_map(|(k, node)| match &node.kind {
                            NodeKind::Ref(names) => Some((k, &names[0])),
                            _ => None,
                        })
                        .map(|(k, from)| {
                            let given = in_effect
                                .get(from)
                                .map_or((None, None), |(v, o, _)| (Some(v.clone()), o.clone()));
                            (k.clone(), given)
                        })
                        .collect();
                    let def = Held::Shared(Arc::clone(d));
                    Some(self.node(def, prefix, None, passed)?)
                }
                Target::Slot(s) => in_effect.get(s).map(|&(_, _, child)| child),
            };
            if let Some(n) = reached {
                uses.insert(graph_slot, n);
            }
        }
        self.nodes[i].uses = uses;
        self.nodes[i].slots = in_effect;
        Ok(())
    }
}

impl<'d> Nodes<'d> {
    /// The definition of node `n`.
    pub(super) fn def(&self, n: usize) -> &Definition {
        &self.nodes[n].def
    }

    /// The node the `use` op in graph slot `op` of node `n` reaches; none for a slot use whose
    /// slot is unset.
    pub(super) fn reached(&self, n: usize, op: usize) -> Option<usize> {
        self.nodes[n].uses.get(&op).copied()
    }

    /// The slot value in effect for slot input `id` of node `n`, with its origin.
    pub(super) fn slot(&self, n: usize, id: &str) -> Option<(&SlotValue, Option<&Origin>)> {
        let (value, origin, _) = self.nodes[n].slots.get(id)?;
        Some((value, origin.as_ref()))
    }

    /// The slot value in effect for slot input `id` of node `n` and the node of its candidate.
    pub(super) fn slot_node(&self, n: usize, id: &str) -> Option<(&SlotValue, usize)> {
        let (value, _, candidate) = self.nodes[n].slots.get(id)?;
        Some((value, *candidate))
    }

    /// The `sourceHash` form of each slot value in effect on node `n`, by slot input, its
    /// `values` stored as its candidate declares them.
    pub(super) fn source_forms(&self, n: usize) -> impl Iterator<Item = (&str, Value)> + '_ {
        self.nodes[n]
            .slots
            .iter()
            .map(|(id, (value, _, candidate))| {
                (
                    id.as_str(),
                    value.source_form_of(&self.nodes[*candidate].def),
                )
            })
    }
}

impl Nodes<'_> {
    /// `slotCycle`, then the per-instance charges in the order step 4 reports them:
    /// `limitUseDepth`, `limitUseCount`, `limitCost`, `limitBooleanDepth` (`spec/limits.md`, The
    /// walks). The cost also charges `file`, whose limit comes first where both are exceeded.
    pub(super) fn charge(&self, file: Option<&FileMeter>) -> Result<(), Failure> {
        let order = self.acyclic()?;
        // The root's charge, counting a use only when `kept` keeps the node it reaches, each
        // node measured after every node it reaches.
        let charge = |kept: &dyn Fn(usize) -> bool| {
            let mut depth = vec![0u32; self.nodes.len()];
            let mut bounds = vec![Bounds::default(); self.nodes.len()];
            let mut booleans = vec![0u32; self.nodes.len()];
            for &n in &order {
                (depth[n], bounds[n]) = self.measure(n, &depth, &bounds, kept);
                let node = &self.nodes[n];
                let reach = |slot, _: &Target| {
                    let reached = node.uses.get(&slot).filter(|&&c| kept(c));
                    reached.map_or(0, |&c| booleans[c])
                };
                let nested = boolean::depth(&node.def.graph, &node.def.ranked, |_| None, reach);
                booleans[n] = nested;
            }
            (depth[0], bounds[0], booleans[0])
        };
        let root = charge(&|_| true);
        let code = failed(root);
        let (_, bounds, _) = root;
        if matches!(code, None | Some("limitCost" | "limitBooleanDepth")) {
            file::charge_cost(file, bounds.cost)?;
        }
        let Some(code) = code else {
            return Ok(());
        };
        // The instance's slot key whose candidates the charge fails through: the one key such
        // that, with that slot's uses counted as at load, a charge with `code` would pass
        // (`spec/evaluation.md`, Diagnostics). A later charge may still fail then, and names
        // its own key where exactly one qualifies for it. A key's candidate can sit below a
        // `use` by `ref` that passes it on, so every node is measured again without it.
        let keys: BTreeSet<&str> = self.nodes.iter().filter_map(|n| n.key.as_deref()).collect();
        let mut passing = keys.into_iter().filter(|&k| {
            failed(charge(&|c: usize| self.nodes[c].key.as_deref() != Some(k))) != Some(code)
        });
        let key = match (passing.next(), passing.next()) {
            (Some(k), None) => Some(k.to_string()),
            _ => None,
        };
        Err(Failure::Charge { code, key })
    }

    /// Depth and bounds of node `n` from those of the nodes it reaches, counting a use only
    /// when `kept` keeps the node it reaches.
    fn measure(
        &self,
        n: usize,
        depth: &[u32],
        bounds: &[Bounds],
        kept: impl Fn(usize) -> bool,
    ) -> (u32, Bounds) {
        let node = &self.nodes[n];
        let d = node
            .uses
            .values()
            .filter(|&&c| kept(c))
            .map(|&c| depth[c].saturating_add(1))
            .max()
            .unwrap_or(0);
        let r = &node.def.recurrence;
        let b = cost::bounds(
            &node.def.graph,
            &r.own,
            &BTreeMap::new(),
            r.weight,
            (&r.envelopes, &r.entries),
            |slot, _| match node.uses.get(&slot).copied().filter(|&c| kept(c)) {
                Some(c) => Bounds {
                    uses: bounds[c].uses.saturating_add(1),
                    cost: bounds[c].cost,
                    booleans: 0,
                },
                None => Bounds::default(),
            },
        );
        (d, b)
    }

    /// The nodes in an order that puts each after every node it reaches, or `slotCycle` when a
    /// chain of uses from the root reaches a definition already on it, whatever the slot
    /// values in effect at each. A finished node keeps the definitions it reaches, which are
    /// tested against any chain that reaches it again. A cycle of `ref` uses alone fails to
    /// load, so a cycle here closes through a slot.
    fn acyclic(&self) -> Result<Vec<usize>, Failure> {
        let pin = |n: usize| self.nodes[n].def.pin.as_str();
        let mut reach: Vec<Option<BTreeSet<&str>>> = vec![None; self.nodes.len()];
        let mut order = Vec::new();
        let mut on: BTreeMap<&str, usize> = BTreeMap::from([(pin(0), 1)]);
        // Each node on the chain, the graph slot of the use that reaches it, and the uses it
        // has still to follow.
        let mut stack: Vec<(usize, usize, Vec<Edge>)> = vec![(0, 0, self.children(0))];
        // A cycle found on following the use at graph slot `slot` of the node on top of the
        // stack to `c`. Its slot path is the chain's own, since a node is shared by every chain
        // that reaches it, and the chain's first node with a slot key names the key that
        // selects it, when one does: the first after the root, or one a `use` by `ref` passes
        // the instance's value to.
        let cycle = |stack: &[(usize, usize, Vec<Edge>)], (slot, c): Edge| {
            let hops = stack.windows(2).map(|w| (w[0].0, w[1].1));
            let last = stack.last().map(|&(n, ..)| (n, slot));
            let path: String = hops.chain(last).map(|(n, s)| self.step(n, s)).collect();
            let mut chain = stack.iter().skip(1).map(|&(n, ..)| n).chain([c]);
            Failure::SlotCycle {
                slot: path.trim_end_matches(['.', '/']).to_string(),
                key: chain.find_map(|n| self.nodes[n].key.clone()),
            }
        };
        while let Some((n, _, children)) = stack.last_mut() {
            let n = *n;
            let next = children.pop();
            let Some((slot, c)) = next else {
                stack.pop();
                let mut reached = BTreeSet::from([pin(n)]);
                for &c in self.nodes[n].uses.values() {
                    reached.extend(reach[c].iter().flatten().copied());
                }
                reach[n] = Some(reached);
                order.push(n);
                if let Some(count) = on.get_mut(pin(n)) {
                    *count -= 1;
                    if *count == 0 {
                        on.remove(pin(n));
                    }
                }
                continue;
            };
            match &reach[c] {
                Some(reached) if reached.iter().any(|p| on.contains_key(p)) => {
                    return Err(cycle(&stack, (slot, c)))
                }
                Some(_) => {}
                None if on.contains_key(pin(c)) => return Err(cycle(&stack, (slot, c))),
                None => {
                    *on.entry(pin(c)).or_default() += 1;
                    stack.push((c, slot, self.children(c)));
                }
            }
        }
        Ok(order)
    }

    /// The uses of node `n` that reach distinct nodes, by graph slot, last first so they pop
    /// in order.
    fn children(&self, n: usize) -> Vec<Edge> {
        let mut seen = BTreeSet::new();
        let mut out: Vec<Edge> = self.nodes[n]
            .uses
            .iter()
            .map(|(&slot, &c)| (slot, c))
            .filter(|&(_, c)| seen.insert(c))
            .collect();
        out.reverse();
        out
    }

    /// The step of the slot path that node `n`'s use at graph slot `slot` takes: `leaf/` for a
    /// use by `ref`, `frame.` through slot `frame` (`spec/hashes-records.md`, H6).
    fn step(&self, n: usize, slot: usize) -> String {
        match &self.nodes[n].def.graph[slot].kind {
            OpKind::Use {
                target: Target::Slot(s),
                ..
            } => format!("{s}."),
            OpKind::Use { id, .. } => format!("{id}/"),
            _ => String::new(),
        }
    }
}

/// The per-instance charge that a node of this depth, these bounds and this depth of booleans
/// fails, in the order step 4 reports them (`spec/limits.md`, The walks).
fn failed((depth, bounds, booleans): (u32, Bounds, u32)) -> Option<&'static str> {
    if depth > nest::MAX_USE_DEPTH {
        Some("limitUseDepth")
    } else if bounds.uses > nest::MAX_USE_COUNT {
        Some("limitUseCount")
    } else if bounds.cost > cost::MAX_COST {
        Some("limitCost")
    } else if booleans > boolean::MAX_BOOLEAN_DEPTH {
        Some("limitBooleanDepth")
    } else {
        None
    }
}
