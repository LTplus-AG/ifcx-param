/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// Reference computation for spec/hashes-records.md: the procedural records of one evaluation,
// the material partition into baked children, and the body key preimage. It covers the ops the
// worked examples use (block, extrude, revolve, group, the profiles, block envelopes) and throws
// on any other, so a vector can never rest on a rule this file does not implement.

import { isDeepStrictEqual } from 'node:util';
import { evaluator, effectiveProfile, sourcePreimage, isName } from '../../docs/examples/tools/lib.mjs';
import { signedArea2 } from './geometry.mjs';

const SOLID_RECORDS = { block: 'extrude', extrude: 'extrude', revolve: 'revolve' };
const PROFILES = {
  rectangle: ['x', 'y'], rectangleHollow: ['x', 'y', 'wall'], circle: ['radius'], circleHollow: ['radius', 'wall'],
};
const pointer = (s) => s.replaceAll('~', '~0').replaceAll('/', '~1');

// A frame's record form: origin always (Annex C item 72, provisionally [0, 0, 0]); axis and
// refDirection together or not at all.
function frameRecord(at, ev) {
  const f = { origin: at.origin === undefined ? [0, 0, 0] : ev(at.origin) };
  if ((at.axis === undefined) !== (at.refDirection === undefined)) throw new Error('axis without refDirection');
  if (at.axis !== undefined) { f.axis = ev(at.axis); f.refDirection = ev(at.refDirection); }
  return f;
}
const withAt = (op, frames, ev) => (op.at === undefined ? frames : [frameRecord(op.at, ev), ...frames]);

// The outline order of ops.md Outlines for a polygon: a last point equal to the first dropped,
// then counter-clockwise by the sign of the doubled area.
function polygonOutline(points) {
  let p = points;
  const [a, z] = [p[0], p[p.length - 1]];
  if (p.length > 1 && a[0] === z[0] && a[1] === z[1]) p = p.slice(0, -1);
  if (p.length < 3 || p.some((q, i) => p.some((r, j) => j > i && q[0] === r[0] && q[1] === r[1]))) {
    throw new Error('a polygon with fewer than three points or two equal points');
  }
  const s = signedArea2(p);
  if (!Number.isFinite(s) || s === 0) throw new Error('a polygon with zero or no finite area');
  return s < 0 ? [p[0], ...p.slice(1).reverse()] : p;
}

function profileRecord(p, ev) {
  if (p.op === 'polygon') return { profile: 'polygon', points: polygonOutline(ev(p.points)) };
  if (!Object.hasOwn(PROFILES, p.op)) throw new Error(`no record for profile ${p.op}`);
  const r = { profile: p.op, origin: p.origin === undefined ? [0, 0] : ev(p.origin) };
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

// The material partition: each representation's records grouped by part; one part is stored
// under the representation's own key, several under <key>.<part>. Each envelope is a child
// Clearance.<id> with no material edge.
export function partition(set) {
  const children = {};
  for (const [key, list] of Object.entries(set.representations)) {
    const parts = new Map();
    list.forEach((r, i) => {
      if (r.part === undefined) throw new Error('a record without a part (Annex C item 47)');
      if (!parts.has(r.part)) parts.set(r.part, { records: [], material: r.material });
      const p = parts.get(r.part);
      if (!isDeepStrictEqual(p.material, r.material)) throw new Error(`part ${r.part} holds two materials`);
      p.records.push(i);
    });
    for (const [part, p] of parts) {
      if (p.material?.ref === undefined) throw new Error(`part ${part} has no material node`);
      children[parts.size === 1 ? key : `${key}.${part}`] = { representation: key, part, records: p.records, inherits: { material: p.material.ref } };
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

// The body key preimage of one representation: the sourceHash fields restricted to what the
// representation's entries (and, for Clearance, the envelopes) read, statically and through
// derived values, with `representation` in place of `bakeProfile`.
export function bodyKeyPreimage(doc, opts, representation) {
  const hasUse = (x) => !!x && typeof x === 'object' && (x.op === 'use' || Object.values(x).some(hasUse));
  if (hasUse(doc.representations)) throw new Error('the reference emitter does not restrict use sites');
  const pre = sourcePreimage(doc, opts);
  const seen = new Set(); const todo = [];
  const parts = (doc.representations || []).filter((e) => e.identifier === representation);
  if (representation === 'Clearance') parts.push(...Object.values(doc.interface?.envelopes || {}));
  if (!parts.length) throw new Error(`no ${representation} in the definition`);
  todo.push(...names(parts, new Set()));
  while (todo.length) {
    const n = todo.pop();
    if (seen.has(n)) continue;
    seen.add(n);
    if (Object.hasOwn(doc.derived || {}, n)) todo.push(...names(doc.derived[n].expr, new Set()));
  }
  const keep = (o) => Object.fromEntries(Object.entries(o).filter(([k]) => seen.has(k)));
  return {
    v: 'ifcx-param-body/1', language: pre.language, definition: pre.definition, uses: {},
    packages: keep(pre.packages), representation, values: keep(pre.values), context: keep(pre.context), cuts: pre.cuts,
  };
}
