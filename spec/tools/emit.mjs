/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// Reference computation for spec/hashes-records.md: the procedural records of one evaluation,
// the material partition into baked children, and the body key preimage. It covers the ops the
// worked examples use (block, extrude, revolve, group, the profiles, block envelopes) and throws
// on any other, so a vector can never rest on a rule this file does not implement.

import { isDeepStrictEqual } from 'node:util';
import { evaluator, effectiveProfile, sourcePreimage, isName, evaluationDigest, own } from '../../docs/examples/tools/lib.mjs';
import { profileLoops, frame, leavesPlane } from './geometry.mjs';

const SOLID_RECORDS = { block: 'extrude', extrude: 'extrude', revolve: 'revolve' };
const PROFILES = {
  rectangle: ['x', 'y'], rectangleHollow: ['x', 'y', 'wall'], circle: ['radius'], circleHollow: ['radius', 'wall'],
};
const pointer = (s) => s.replaceAll('~', '~0').replaceAll('/', '~1');

// A frame's record form: origin always, [0, 0, 0] when absent (Annex C item 72); axis and
// refDirection together or not at all; one alone is a load error.
function frameRecord(at, ev) {
  const f = { origin: at.origin === undefined ? [0, 0, 0] : ev(at.origin) };
  if ((at.axis === undefined) !== (at.refDirection === undefined)) throw new Error('axis without refDirection');
  if (at.axis !== undefined) { f.axis = ev(at.axis); f.refDirection = ev(at.refDirection); }
  return f;
}
const withAt = (op, frames, ev) => (op.at === undefined ? frames : [frameRecord(op.at, ev), ...frames]);

// The outline order of ops.md Outlines for a polygon, with its failures: the mesh code's outline.
const polygonOutline = (points) => profileLoops({ op: 'polygon', points }).outer;

// A profile's own frame is a valid one that keeps the profile plane (transforms-identity.md).
function profileFrame(f) {
  frame(f);
  const m = leavesPlane(f);
  if (m) throw new Error(`a profile frame whose ${m} leaves the profile plane`);
  return f;
}

function profileRecord(p, ev) {
  // The profile's own `at` is the member `frame`, absent without one; the members beside it are
  // the unplaced ones (H1, Annex C item 54).
  const own = p.at === undefined ? {} : { frame: profileFrame(frameRecord(p.at, ev)) };
  if (p.op === 'polygon') return { profile: 'polygon', ...own, points: polygonOutline(ev(p.points)) };
  if (!Object.hasOwn(PROFILES, p.op)) throw new Error(`no record for profile ${p.op}`);
  const r = { profile: p.op, ...own, origin: p.origin === undefined ? [0, 0] : ev(p.origin) };
  for (const m of PROFILES[p.op]) r[m] = ev(p[m]);
  return r;
}

// The material member and the part the partition rule gives (spec sketch, Baked children).
function materialAndPart(op, values, doc) {
  const out = {};
  if (op.material !== undefined) {
    if (!isName(op.material) || doc.inputs?.[op.material.args[0]]?.type !== 'material') {
      throw new Error('the reference emitter reads only a bare material input reference');
    }
    const id = op.material.args[0];
    const fallback = doc.inputs[id].default?.uri;
    if (values[id] == null && fallback === undefined) throw new Error(`material input ${id} has no value and no default uri`);
    out.material = values[id] ?? { uri: fallback };
    out.part = id; // a bare material input reference names the part; the op's `part` does not apply
  } else if (op.part !== undefined) out.part = op.part;
  return out;
}

// Records of one solid op with the frames that enclose it, innermost first.
function solidRecord(op, path, frames, ev, values, doc) {
  const kind = SOLID_RECORDS[op.op];
  if (!kind) throw new Error(`no record for op ${op.op}`);
  const r = { record: kind, path, frames: withAt(op, frames, ev) };
  if (op.op === 'block') r.block = { x: ev(op.x), y: ev(op.y), z: ev(op.z) };
  else if (op.op === 'extrude') { r.profile = profileRecord(op.profile, ev); r.depth = ev(op.depth); }
  else { r.profile = profileRecord(op.profile, ev); r.angle = ev(op.angle); }
  return { ...r, ...materialAndPart(op, values, doc) };
}

function walk(ops, base, frames, ev, values, doc, out) {
  ops.forEach((op, i) => {
    const path = `${base}/${i}`;
    if (op.when !== undefined && ev(op.when) !== true) return;
    if (op.emit === false) return;
    if (op.op === 'group') {
      walk(op.ops, `${path}/ops`, withAt(op, frames, ev), ev, values, doc, out);
      return;
    }
    out.push(solidRecord(op, `#${path}`, frames, ev, values, doc));
  });
}

// The records of one evaluation: representation entries in the effective profile, merged by
// identifier and view in list order, then the envelopes when the profile includes Clearance.
export function emitRecords(doc, values, profile, packages = {}) {
  const { ev } = evaluator(doc, values, packages);
  const eff = effectiveProfile(doc, profile).representations;
  const representations = {};
  (doc.representations || []).forEach((entry, i) => {
    if (!eff.includes(entry.identifier)) return;
    if (entry.when !== undefined && ev(entry.when) !== true) return;
    const key = entry.targetView === undefined ? entry.identifier : `${entry.identifier}@${entry.targetView}`;
    const list = [];
    walk(entry.ops, `/representations/${i}/ops`, [], ev, values, doc, list);
    if (list.length) (representations[key] ??= []).push(...list);
  });
  const set = { representations };
  if (eff.includes('Clearance')) {
    const envelopes = {};
    for (const [id, e] of Object.entries(doc.interface?.envelopes || {})) {
      if (e.when !== undefined && ev(e.when) !== true) continue;
      if (e.op !== 'block') throw new Error('the reference emitter reads only block envelopes');
      envelopes[id] = solidRecord(e, `#/interface/envelopes/${pointer(id)}`, [], ev, values, doc);
    }
    if (Object.keys(envelopes).length) set.envelopes = envelopes;
  }
  return set;
}

// The material partition: each representation's records grouped by part; one part, or records that
// all lack one, is stored under the representation's own key, several under <key>.<part>. A child
// inherits its part's material node; one with no material, or with a `{uri}`, which names no node,
// has no material edge, and `report(child, uri)` is called for each `{uri}` (H7). Each envelope is
// a child Clearance.<id> with no material edge.
export function partition(set, report) {
  const children = {};
  for (const [key, list] of Object.entries(set.representations)) {
    const parts = new Map();
    list.forEach((r, i) => {
      if (!parts.has(r.part)) parts.set(r.part, { records: [], material: r.material });
      const p = parts.get(r.part);
      if (!isDeepStrictEqual(p.material, r.material)) throw new Error(`part ${r.part} holds two materials`);
      p.records.push(i);
    });
    if (parts.size > 1 && parts.has(undefined)) throw new Error(`${key} mixes records with and without a part (mixedPartition)`);
    for (const [part, { records, material }] of parts) {
      const name = parts.size === 1 ? key : `${key}.${part}`;
      children[name] = { representation: key, ...(part !== undefined && { part }), records, inherits: material?.ref === undefined ? {} : { material: material.ref } };
      if (material?.uri !== undefined) report(name, material.uri);
    }
  }
  for (const id of Object.keys(set.envelopes || {})) children[`Clearance.${id}`] = { envelope: id, inherits: {} };
  return children;
}

// Names an expression holds, every branch included.
function names(x, out) {
  if (Array.isArray(x)) { x.forEach((v) => names(v, out)); return out; }
  if (!x || typeof x !== 'object') return out;
  if (x.op === 'ref' && typeof x.args?.[0] === 'string') out.add(x.args[0]);
  for (const v of Object.values(x)) names(v, out);
  return out;
}

// The use ops in `x`, at any depth; an AST node's `op` is never `use`.
function useOps(x, out = []) {
  if (Array.isArray(x)) x.forEach((v) => useOps(v, out));
  else if (x && typeof x === 'object') {
    if (x.op === 'use') out.push(x);
    Object.values(x).forEach((v) => useOps(v, out));
  }
  return out;
}

// The body key preimage of one representation: the sourceHash fields restricted to what the
// representation's entries (and, for Clearance, the envelopes) read, statically and through
// derived values, with `representation` in place of `bakeProfile`. A non-shared `use` through
// `slot` reads its use site and its slot input, and adds `slots`: the slot path of the slot and of
// every slot value nested in its `values`, at any depth, to that candidate's evaluation digest
// (H6). A slot the candidate reads and its slot value sets is keyed by its nested path
// (`frame.bracket`), not under the expanding use site; `<site>/` prefixes the slots of a definition
// a non-shared `use` pins by `ref` (ruled 2026-12-11). Every `uses` entry under such a site, and
// every nested package (`<site>/<table>`), is read too. `opts.documents` maps a candidate's pin to its document. A
// `use` through `ref` or a shared one throws, and so does a candidate that reads a slot its slot
// value does not set, whose path is open (Annex C item 120).
// A `use` the reference emitter does not read: through `ref`, or shared.
const unreadUse = (u) => u.slot === undefined || u.shared;

export function bodyKeyPreimage(doc, opts, representation) {
  const pre = sourcePreimage(doc, opts);
  const seen = new Set(); const todo = [];
  const parts = (doc.representations || []).filter((e) => e.identifier === representation);
  if (representation === 'Clearance') parts.push(...Object.values(doc.interface?.envelopes || {}));
  if (!parts.length) throw new Error(`no ${representation} in the definition`);
  const uses = useOps(parts);
  if (uses.some(unreadUse)) throw new Error('the reference emitter reads only a non-shared use through slot');
  todo.push(...names(parts, new Set()), ...uses.map((u) => u.slot));
  while (todo.length) {
    const n = todo.pop();
    if (seen.has(n)) continue;
    seen.add(n);
    if (Object.hasOwn(doc.derived || {}, n)) todo.push(...names(doc.derived[n].expr, new Set()));
  }
  const slots = {};
  const addSlot = (path, value) => {
    const candidate = opts.documents?.[value.definition];
    if (!candidate) throw new Error(`no document for the slot candidate ${value.definition}`);
    slots[path] = evaluationDigest(candidate);
    const candidateUses = useOps(candidate.representations);
    if (candidateUses.some(unreadUse)) throw new Error(`the candidate ${value.definition} has a use through ref or a shared use, which the reference emitter does not read`);
    const unset = candidateUses.find((u) => u.slot !== undefined && !Object.hasOwn(value.values || {}, u.slot));
    if (unset) throw new Error(`the candidate ${value.definition} reads slot ${unset.slot}, which its slot value does not set: its path is open (Annex C item 120)`);
    for (const [id, v] of Object.entries(value.values || {})) if (candidate.inputs?.[id]?.type?.slot) addSlot(`${path}.${id}`, v);
  };
  for (const u of uses) {
    const value = own(opts.values, u.slot) ?? doc.inputs[u.slot].default;
    if (!value) throw new Error(`slot ${u.slot} is unset`);
    addSlot(u.slot, value);
  }
  // A use site's first step is the op id, before `:<key>` inside a repeat and `/` before a nested site.
  const sites = new Set(uses.map((u) => u.id));
  const underSite = (k) => sites.has(k.split(/[:/]/)[0]);
  const pick = (o, f) => Object.fromEntries(Object.entries(o).filter(([k]) => f(k)));
  const read = (k) => seen.has(k);
  // A root table and a use op may share a name, so only a nested package key goes by its site.
  return {
    v: 'ifcx-param-body/1', language: pre.language, definition: pre.definition, uses: pick(pre.uses, underSite),
    packages: pick(pre.packages, (k) => read(k) || (k.includes('/') && underSite(k))), representation,
    values: pick(pre.values, read), context: pick(pre.context, read), cuts: pre.cuts,
    ...(Object.keys(slots).length && { slots }),
  };
}
