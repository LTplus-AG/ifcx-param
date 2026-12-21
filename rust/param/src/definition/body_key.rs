// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Cache key computation (`spec/hashes-records.md`, Body key): per representation identifier,
//! restricts the `sourceHash` preimage to the names and non-shared uses that representation
//! reads in any branch, closed over derived values, plus nested candidate digests in `slots`.

use std::collections::{BTreeMap, BTreeSet};

use super::eval::{Failure, Meter, Run};
use super::step4::Nodes;
use super::{Definition, Frame, Member, OpKind, Solid, Target};
use crate::hash::value_digest;
use crate::jcs::Value;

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
    let mut seen = BTreeSet::new();
    let mut read_sites = BTreeSet::new();
    let mut slots = BTreeMap::new();

    collect_definition(
        def,
        rep,
        "",
        true,
        true,
        root_node,
        &mut seen,
        &mut read_sites,
        &mut slots,
        meter,
    )?;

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

#[allow(clippy::too_many_arguments)]
fn collect_definition(
    def: &Definition,
    rep: &str,
    prefix: &str,
    is_root: bool,
    include_envelopes: bool,
    node: Option<(&Nodes<'_>, usize)>,
    seen: &mut BTreeSet<String>,
    read_sites: &mut BTreeSet<String>,
    slots: &mut BTreeMap<String, Value>,
    meter: &Meter<'_>,
) -> Result<(), Failure> {
    let mut local_reads = BTreeSet::new();
    let mut ops = Vec::new();
    for entry in &def.entries {
        if entry.identifier != rep {
            continue;
        }
        if let Some(when) = &entry.when {
            when.collect_reads(&mut local_reads);
        }
        ops.extend(entry.ops.iter().copied());
    }
    if include_envelopes && rep == "Clearance" {
        for (_, op_idx) in &def.envelopes {
            ops.push(*op_idx);
        }
    }

    while let Some(op_idx) = ops.pop() {
        let op = &def.graph[op_idx];
        if let OpKind::Use { shared: true, .. } = &op.kind {
            continue;
        }
        if let Some(when) = &op.when {
            when.collect_reads(&mut local_reads);
        }
        if let Some(frame) = &op.at {
            collect_frame(frame, &mut local_reads);
        }
        match &op.kind {
            OpKind::Solid { material, solid } => {
                if let Some(mat) = material {
                    local_reads.insert(mat.clone());
                }
                collect_solid(solid, &mut local_reads);
            }
            OpKind::Group(children) => ops.extend(children.iter().copied()),
            OpKind::Switch { on, cases } => {
                on.collect_reads(&mut local_reads);
                for branch in cases.values() {
                    ops.extend(branch.iter().copied());
                }
            }
            OpKind::Repeat {
                count, key, body, ..
            } => {
                count.collect_reads(&mut local_reads);
                if let Some(k) = key {
                    k.collect_reads(&mut local_reads);
                }
                ops.extend(body.iter().copied());
            }
            OpKind::Use {
                shared: false,
                id,
                target,
                values,
            } => {
                if is_root {
                    read_sites.insert(id.clone());
                }
                for expr in values.values() {
                    expr.collect_reads(&mut local_reads);
                }
                match target {
                    Target::Slot(slot_id) => {
                        local_reads.insert(slot_id.clone());
                        if let Some((nodes, n)) = node {
                            if let Some((slot_val, cand_idx)) = nodes.slot_node(n, slot_id) {
                                let path = format!("{prefix}{slot_id}");
                                collect_slot_tree(
                                    nodes,
                                    &path,
                                    slot_val,
                                    cand_idx,
                                    slots,
                                    &mut local_reads,
                                    meter,
                                )?;
                            }
                        }
                    }
                    Target::Ref(ref_def) => {
                        let next_node =
                            node.and_then(|(ns, n)| ns.reached(n, op_idx).map(|c| (ns, c)));
                        let next_prefix = format!("{prefix}{id}/");
                        collect_definition(
                            ref_def,
                            rep,
                            &next_prefix,
                            false,
                            false,
                            next_node,
                            seen,
                            read_sites,
                            slots,
                            meter,
                        )?;
                    }
                }
            }
            OpKind::Use { shared: true, .. } => unreachable!(),
        }
    }

    if is_root {
        seen.extend(local_reads);
    } else {
        // Nested definitions only propagate `handedness` (if read) back into the root context.
        let mut stack: Vec<String> = local_reads.iter().cloned().collect();
        let mut visited = BTreeSet::new();
        while let Some(name) = stack.pop() {
            if !visited.insert(name.clone()) {
                continue;
            }
            if name == "handedness" {
                seen.insert("handedness".into());
                break;
            }
            if let Some(d) = def.derived.get(&name) {
                let mut deps = BTreeSet::new();
                d.collect_reads(&mut deps);
                stack.extend(deps);
            }
        }
    }
    Ok(())
}

fn collect_slot_tree(
    nodes: &Nodes<'_>,
    path: &str,
    slot_val: &super::slot::SlotValue,
    cand_idx: usize,
    slots: &mut BTreeMap<String, Value>,
    root_reads: &mut BTreeSet<String>,
    meter: &Meter<'_>,
) -> Result<(), Failure> {
    // A definition expands at each of its sites, so the slot paths can outgrow the documents.
    meter.exhausted(|| "#".into())?;
    let cand_def = nodes.def(cand_idx);
    if cand_def.reads_handedness {
        root_reads.insert("handedness".into());
    }
    slots.insert(
        path.to_string(),
        Value::String(cand_def.evaluation_digest.clone()),
    );
    for nested_id in slot_val.values.keys() {
        if let Some((nested_val, nested_cand)) = nodes.slot_node(cand_idx, nested_id) {
            collect_slot_tree(
                nodes,
                &format!("{path}.{nested_id}"),
                nested_val,
                nested_cand,
                slots,
                root_reads,
                meter,
            )?;
        }
    }
    Ok(())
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
