/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// Reference computation for spec/hashes-records.md: the procedural records of one evaluation,
// the material partition into baked children, and the body key preimage. It covers the ops the
// worked examples use (block, extrude, revolve, mesh, difference, union, group, switch, repeat, place,
// mirror, element, the profiles, envelopes) and throws on any other, so a vector can never rest on a rule this file does not implement.
// A `use` it follows only for the list of supplied meshes.

import { isDeepStrictEqual } from 'node:util';
import { boundContext, evaluator, consumedIds, placedIds, placements, effectiveProfile, sourcePreimage, isName, evaluationDigest, jcs, own } from '../../docs/examples/tools/lib.mjs';
import { checkCurvePoints, checkRepeatKey } from '../../docs/examples/tools/curves.mjs';
import { isWritten, nameReads, propExpr } from '../../docs/examples/tools/lower.mjs';
import { cos, sin } from './trig.mjs';
import { profileLoops, profileFrame, round6, recordFrame, applyAll, sweepSegments, GeometryError } from './geometry.mjs';

const arcTolerance = 1e-12; // radians, spec/ops.md, Curves
const MAX_RECORDS = 100000;
const MAX_FRAMES = 64;
const MAX_INSTANCE_FRAMES = 250000;
const MAX_RECORD_TEXT = 33554432;
const LIMIT_VERTICES = 1000000;
const LIMIT_BYTES = 67108864;
const limitError = (code) => Object.assign(new Error(code), { code });
export const instanceBudget = ({ records = MAX_RECORDS, frames = MAX_INSTANCE_FRAMES, text = MAX_RECORD_TEXT, points = LIMIT_VERTICES, bytes = LIMIT_BYTES } = {}) => ({
  records: 0, frames: 0, text: 0, curvePoints: 0, bakedPoints: 0, bakedBytes: 0,
  maxRecords: records, maxFrames: frames, maxText: text, maxPoints: points, maxBytes: bytes,
});
function recordTextBytes(r) {
  let n = 0;
  for (const k of ['path', 'material', 'part', 'style', 'class']) {
    if (r[k] !== undefined) n += Buffer.byteLength(jcs(r[k]));
  }
  return n;
}
function curvePointCount(r) {
  if (r.record === 'line') return 2;
  if (r.record === 'polyline') return r.points.length + Number(r.closed);
  if (r.record === 'arc') return 1 + 8 * Math.max(1, Math.ceil((r.end - r.start - arcTolerance) / (Math.PI / 2)));
  return 0;
}
const zeroSize = () => ({ records: 0, frames: 0, text: 0, curvePoints: 0 });
const addSize = (a, b) => ({ records: a.records + b.records, frames: a.frames + b.frames, text: a.text + b.text, curvePoints: a.curvePoints + b.curvePoints });
function recordSize(r) {
  let s = { records: 1, frames: r.frames.length, text: recordTextBytes(r), curvePoints: curvePointCount(r) };
  for (const sub of r.operands ?? []) s = addSize(s, recordSize(sub));
  return s;
}
function charge(budget, more) {
  budget.records += more.records ?? 0;
  if (budget.records > budget.maxRecords) throw limitError('limitRecords');
  budget.frames += more.frames ?? 0;
  if (budget.frames > budget.maxFrames) throw limitError('limitFrames');
  budget.text += more.text ?? 0;
  if (budget.text > budget.maxText) throw limitError('limitRecordText');
  budget.curvePoints += more.curvePoints ?? 0;
  if (budget.curvePoints > budget.maxPoints) throw limitError('limitOutput');
}
function pushFrame(frame, frames) {
  if (frames.length >= MAX_FRAMES) throw limitError('limitFrames');
  return [frame, ...frames];
}
const SOLID_RECORDS = { block: 'extrude', extrude: 'extrude', revolve: 'revolve', mesh: 'mesh', difference: 'boolean', union: 'boolean' };
const PROFILES = {
  rectangle: ['x', 'y'], rectangleHollow: ['x', 'y', 'wall'], circle: ['radius'], circleHollow: ['radius', 'wall'],
};
const pointer = (s) => s.replaceAll('~', '~0').replaceAll('/', '~1');

// A frame's record form: origin always, [0, 0, 0] when absent (Annex C item 72); axis and
// refDirection together or not at all; one alone is a load error.
function frameRecord(at, ev) {
  if (at.op !== undefined) throw new Error('the reference emitter reads no frame written as an expression');
  const other = Object.keys(at).find((m) => !['origin', 'axis', 'refDirection'].includes(m));
  if (other !== undefined) throw new Error(`the reference emitter does not implement a frame with ${other}`);
  const f = { origin: at.origin === undefined ? [0, 0, 0] : ev(at.origin) };
  if (f.origin.length === 2) f.origin = [...f.origin, 0];
  if ((at.axis === undefined) !== (at.refDirection === undefined)) throw new Error('axis without refDirection');
  if (at.axis !== undefined) { f.axis = ev(at.axis); f.refDirection = ev(at.refDirection); }
  return f;
}
const withAt = (op, frames, ev) => (op.at === undefined ? frames : pushFrame(frameRecord(op.at, ev), frames));

// The outline order of ops.md Outlines for a polygon, with its failures: the mesh code's outline.
const polygonOutline = (points) => profileLoops({ op: 'polygon', points }).outer;

function profileRecord(p, ev) {
  if (p.when !== undefined && ev(p.when) !== true) return null;
  // The profile's own `at` is the member `frame`, absent without one; the members beside it are
  // the unplaced ones (H1, Annex C item 54).
  const placed = p.at === undefined ? {} : { frame: frameRecord(p.at, ev) };
  if (placed.frame) profileFrame(placed.frame); // the mesh code's tests
  if (p.op === 'polygon') return { profile: 'polygon', ...placed, points: polygonOutline(ev(p.points)) };
  if (!Object.hasOwn(PROFILES, p.op)) throw new Error(`no record for profile ${p.op}`);
  const r = { profile: p.op, ...placed, origin: p.origin === undefined ? [0, 0] : ev(p.origin) };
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
  } else if (op.part !== undefined) throw new Error('a part without a material is a load error');
  return out;
}

// The record of one solid op with the frames that enclose it, innermost first; a boolean's without
// its operands.
function solidRecord(op, path, frames, ev, values, doc) {
  if (['arc', 'line', 'polyline'].includes(op.op)) {
    const r = { record: op.op, path, frames: withAt(op, frames, ev), style: op.style, class: op.class };
    const error = (code, member) => { throw Object.assign(new Error(code), { code, path: path + '/' + member }); };
    const placement = r.frames.map(recordFrame);
    const key = (point) => {
      const p = applyAll(placement, [...point, 0]).map(round6);
      if (!p.every(Number.isFinite)) throw Object.assign(new Error('nonFinite'), { code: 'nonFinite', path });
      return p.join(',');
    };
    if (op.op === 'arc') {
      for (const k of ['center', 'end', 'radius', 'start']) r[k] = ev(op[k]);
      if (r.radius <= 0) error('nonPositiveSize', 'radius');
      if (!(r.end > r.start && r.end - r.start <= 2 * Math.PI + arcTolerance)) error('arcSweep', 'end');
    } else if (op.op === 'line') {
      r.from = ev(op.from); r.to = ev(op.to);
      if (key(r.from) === key(r.to)) error('curvePoints', 'to');
    } else {
      r.points = ev(op.points); r.closed = op.closed ?? false;
      if (r.points.length > 10000) error('limitPoints', 'points');
      checkCurvePoints(r.points, r.closed, key, () => error('curvePoints', 'points'));
    }
    return r;
  }
  const kind = SOLID_RECORDS[op.op];
  if (!kind) throw new Error(`no record for op ${op.op}`);
  const error = (code, member) => { throw Object.assign(new Error(code), { code, path: path + '/' + member }); };
  // For revolve, angle is evaluated before `at` and checked even when the profile's `when` is false (O1, O7).
  const angle = op.op === 'revolve' ? ev(op.angle) : undefined;
  const r = { record: kind, path, frames: withAt(op, frames, ev) };
  if (kind === 'boolean') r.operation = op.op;
  else if (kind === 'mesh') r.digest = ev(op.digest);
  else if (op.op === 'block') r.block = { x: ev(op.x), y: ev(op.y), z: ev(op.z) };
  else if (op.op === 'extrude') {
    const depth = ev(op.depth);
    if (!(depth > 0)) error('nonPositiveSize', 'depth');
    const mat = materialAndPart(op, values, doc);
    const profile = profileRecord(op.profile, ev);
    if (profile === null) return null;
    return { ...r, profile, depth, ...mat };
  } else {
    const mat = materialAndPart(op, values, doc);
    const profile = profileRecord(op.profile, ev);
    try { sweepSegments(angle); } catch (e) { if (e instanceof GeometryError) error('revolveAngle', 'angle'); throw e; }
    if (profile === null) return null;
    return { ...r, profile, angle, ...mat };
  }
  return { ...r, ...materialAndPart(op, values, doc) };
}

// What evaluating `ops`, a list of [op, path], reaches, as a tree: for each op whose `when` holds,
// {op, scope} with its `record`, or for an op that expands others the `frames` it puts its ops in and
// their nodes `kids` (or already-settled `settled` items for inner scopes that closed as they ran).
// `scope` maps the ids an `of` there can name to their nodes: one map per entry,
// per `switch` case taken and per `repeat` iteration (O2). `use(op, ev)`, where given, gives what the
// node of a `use` holds as `nested`; without it a `use` throws. `placing` gives the ops that only a
// `place` or `mirror` names, `only`, which are not evaluated where they stand, and what each of those
// draws, `draws`: every name in its own scope, whose op is the `root` of its kids. `element(op, path, frames, mirrored, site)`
// takes each `element`, which is a child node and gives no record here.
function walk(ops, { frames, ev, withIndex, scope, use, placing, root, element, hidden = false, mirrored = false, budget, repeatKeys = [], repeatDepth = 0 }, doc, values) {
  const nodes = [];
  const evalError = (code, path) => { throw Object.assign(new Error(code), { code, path }); };
  for (const [op, path] of ops) {
    if (op !== root && placing.only.has(op.id)) continue;
    if (op.when !== undefined && ev(op.when) !== true) continue;
    const ownConsumed = op !== root && placing.consumed?.has(op.id);
    const opHidden = ownConsumed ? false : (op !== root && op.emit === false) ? true : hidden;
    const node = { op, path: `#${path}`, scope, root: op === root, hidden: opHidden };
    // The nodes of a member, one op or a list, inside this op's frame.
    const inside = (x, p, more = {}) => walk(Array.isArray(x) ? x.map((o, i) => [o, `${p}/${i}`]) : [[x, p]],
      { frames: node.frames, ev, withIndex, scope, use, placing, root, element, hidden: opHidden, mirrored, budget, repeatKeys, repeatDepth, ...more }, doc, values);
    const closeInner = (innerNodes) => (use ? innerNodes : settleScope(innerNodes, placing.consumed ?? new Set(), budget));
    if (['group', 'switch', 'repeat', 'place', 'mirror'].includes(op.op)) {
      node.frames = withAt(op, frames, ev); node.kids = [];
    }
    if (op.op === 'group') node.kids = inside(op.ops, `${path}/ops`);
    else if (op.op === 'switch') {
      const on = ev(op.on);
      if (Object.hasOwn(op.cases, on)) {
        const inner = inside(op.cases[on], `${path}/cases/${pointer(on)}`, { scope: new Map(), root: undefined });
        if (use) node.kids = inner;
        else node.settled = closeInner(inner);
      }
    } else if (op.op === 'repeat') {
      const count = ev(op.count);
      if (!Number.isInteger(count) || count < 0 || count > op.max) evalError('repeatCount', `${node.path}/count`);
      const seenKeys = new Set();
      if (!use) node.settled = [];
      for (let i = 0; i < count; i++) {
        withIndex(op.index, i, () => {
          let inner;
          if (op.key !== undefined) {
            const k = checkRepeatKey(ev(op.key), seenKeys, (code) => evalError(code, `${node.path}/key`));
            const saved = repeatKeys[repeatDepth];
            repeatKeys[repeatDepth] = k;
            try {
              inner = inside(op.body, `${path}/body`, { scope: new Map(), root: undefined, repeatDepth: repeatDepth + 1 });
            } finally {
              if (saved === undefined) repeatKeys.pop();
              else repeatKeys[repeatDepth] = saved;
            }
          } else {
            inner = inside(op.body, `${path}/body`, { scope: new Map(), root: undefined });
          }
          if (use) node.kids.push(...inner);
          else node.settled.push(...closeInner(inner));
        });
      }
    } else if (op.op === 'place' || op.op === 'mirror') {
      for (const [axis, at] of Object.entries(op.plane ?? {})) node.frames = pushFrame({ mirror: { [axis]: ev(at) } }, node.frames);
      const flipped = op.op === 'mirror' ? !mirrored : mirrored;
      if (!use) node.settled = [];
      for (const drawn of placing.draws.get(op)) {
        const inner = walk(drawn.with, { frames: node.frames, ev, withIndex, scope: new Map(), use, placing, root: drawn.op, element, hidden: opHidden, mirrored: flipped, budget, repeatKeys, repeatDepth: drawn.keys }, doc, values);
        if (use) node.kids.push(...inner);
        else node.settled.push(...closeInner(inner));
      }
    } else if (op.op === 'element') {
      node.kids = [];
      const ef = withAt(op, frames, ev);
      const site = [op.id, ...repeatKeys.slice(0, repeatDepth)].join(':');
      element(op, path, ef, mirrored, site, opHidden);
    } else if (op.op === 'use' && use) node.nested = use(op, ev, mirrored);
    else {
      const r = solidRecord(op, node.path, frames, ev, values, doc);
      if (r === null) continue;
      if (!opHidden && r.record !== 'boolean') charge(budget, recordSize(r));
      node.record = r;
    }
    if (op.id !== undefined) scope.set(op.id, node);
    nodes.push(node);
  }
  return nodes;
}

// Settle one `of` scope as expand.rs::close does: each operand (expanded op or boolean) is assembled
// once with its total size; only the second and later non-empty booleans that take it charge a copy
// of that assembled size. Returns [{record, size}] for the drawn items of the scope.
function settleScope(nodes, consumed, budget) {
  const assembled = new Map();
  const takers = new Map();
  const drawnEntries = (list) => list.filter(({ op, root, hidden }) => !hidden && (root || (op.emit !== false && !consumed.has(op.id)))).flatMap(nodeEntries);
  function nodeEntries(node) {
    if (node.settled !== undefined) return node.settled;
    if (node.kids !== undefined) return drawnEntries(node.kids);
    if (node.record.record !== 'boolean') return [{ record: node.record, size: recordSize(node.record) }];
    const res = assembleBoolean(node);
    return res ? [res] : [];
  }
  function assembleOperand(node) {
    if (assembled.has(node)) return assembled.get(node);
    if (node.record?.record === 'boolean') return assembleBoolean(node);
    const given = nodeEntries(node);
    let res = null;
    if (given.length === 1) res = given[0];
    else if (given.length >= 2) {
      const own = { records: 1, frames: node.frames.length, text: Buffer.byteLength(jcs(node.path)), curvePoints: 0 };
      if (budget) charge(budget, own);
      const size = given.reduce((acc, g) => addSize(acc, g.size), own);
      res = { record: { record: 'boolean', path: node.path, frames: node.frames, operation: 'union', operands: given.map((g) => g.record) }, size };
    }
    assembled.set(node, res);
    return res;
  }
  function assembleBoolean(node) {
    if (assembled.has(node)) return assembled.get(node);
    const { op, record, scope } = node;
    const resolved = op.of.map((id) => (scope.has(id) ? [scope.get(id), assembleOperand(scope.get(id))] : [null, null]));
    if (op.op === 'difference' && resolved[0]?.[1] === null) { assembled.set(node, null); return null; }
    const operands = [];
    let total = zeroSize();
    for (const [oNode, entry] of resolved) {
      if (!entry) continue;
      const taken = takers.get(oNode) ?? 0;
      if (taken > 0 && budget) charge(budget, entry.size);
      takers.set(oNode, taken + 1);
      operands.push(entry.record);
      total = addSize(total, entry.size);
    }
    if (!operands.length) { assembled.set(node, null); return null; }
    const own = { records: 1, frames: record.frames.length, text: recordTextBytes(record), curvePoints: 0 };
    if (budget) charge(budget, own);
    const res = { record: { ...record, operands }, size: addSize(total, own) };
    assembled.set(node, res);
    return res;
  }
  // Settle any consumed expanding ops or booleans in document order before collecting drawn records.
  const visit = (list) => {
    for (const n of list) {
      if (n.kids !== undefined) visit(n.kids);
      if (n.hidden) continue;
      if (n.record?.record === 'boolean') assembleBoolean(n);
      else if ((n.kids !== undefined || n.settled !== undefined) && !n.root && consumed.has(n.op.id)) assembleOperand(n);
    }
  };
  visit(nodes);
  return drawnEntries(nodes);
}
const drawn = (nodes, consumed, budget) => settleScope(nodes, consumed, budget).map((e) => e.record);

// What `walk` reads of the places of one entry.
const placingOf = (entry, ops, consumed) => ({ only: placedIds(entry), draws: placements(ops), consumed });

// The records of one evaluation: representation entries in the effective profile, merged by
// identifier and view in list order, then the envelopes when the profile includes Clearance.
export function emitRecords(doc, values, profile, packages = {}, context = {}, budget = instanceBudget()) {
  return emitInstance(doc, values, profile, packages, context, budget).set;
}
// Those records as `set`, and the children that the `element` ops give as `elements`, by name: each with its
// `class`, `material`, the `frames` that place it, its own `set` and `elements`, `properties` and `ifc`. `context` is
// what the contexts of `doc` are bound to, in stored form, and `outputs` the interface outputs, where it declares some.
export function emitInstance(doc, values, profile, packages = {}, context = {}, budget = instanceBudget()) {
  const { ev, withIndex } = evaluator(doc, values, packages, boundContext(doc, context));
  const voids = Object.entries(doc.interface?.voids ?? {});
  const consumed = consumedIds([doc.representations, voids]);
  const eff = effectiveProfile(doc, profile).representations;
  // Those of a list of entries at `base`, of the definition or of an element, whose frames end in `around`.
  const entries = (list, base, around) => {
    const representations = {}; const elements = {};
    const element = (op, path, frames, _mirrored, site, opHidden) => {
      if (Object.hasOwn(elements, site)) throw Object.assign(new Error('duplicateKey'), { code: 'duplicateKey', path: `#${path}/id` });
      if (!opHidden) charge(budget, { frames: frames.length });
      const evaluated = (map) => Object.fromEntries(Object.entries(map ?? {}).filter(([, x]) => isWritten(x, ev)).map(([k, x]) => [k, ev(propExpr(x))]));
      const { material } = materialAndPart(op, values, doc);
      // Under an odd number of planes the child is placed as a mirrored one is (transforms-identity.md).
      const mirrored = frames.filter((f) => f.mirror).length % 2 === 1;
      const inner = entries(op.representations ?? [], `${path}/representations`, mirrored ? [{ mirror: { x: 0 } }] : []);
      elements[site] = { class: op.class, ...(material && { material }), frames, ...inner, properties: evaluated(op.properties), ifc: evaluated(op.ifc) };
    };
    (list || []).forEach((entry, i) => {
      if (!eff.includes(entry.identifier)) return;
      if (entry.when !== undefined && ev(entry.when) !== true) return;
      const key = entry.targetView === undefined ? entry.identifier : `${entry.identifier}@${entry.targetView}`;
      const ops = entry.ops.map((op, j) => [op, `${base}/${i}/ops/${j}`]);
      const nodes = walk(ops, { frames: around, ev, withIndex, scope: new Map(), placing: placingOf(entry, ops, consumed), element, budget }, doc, values);
      const given = drawn(nodes, consumed, budget);
      if (given.length) (representations[key] ??= []).push(...given);
    });
    return { set: { representations }, elements };
  };
  const outer = context.$mirrorX === true ? [{ mirror: { x: 0 } }] : [];
  const { set, elements } = entries(doc.representations, '/representations', outer);
  // The voids, in id order and whatever the profile (cuts.md, Voids): one is the child `Void`, several `Void.<id>`.
  for (const [id, v] of voids.sort(([a], [b]) => (a < b ? -1 : 1))) {
    const entry = { ops: [v].flat() }; const at = `/interface/voids/${pointer(id)}`;
    const ops = entry.ops.map((op, i) => [op, Array.isArray(v) ? `${at}/${i}` : at]);
    const given = drawn(walk(ops, { frames: outer, ev, withIndex, scope: new Map(), placing: placingOf(entry, ops, consumed), budget }, doc, values), consumed, budget);
    if (given.length) set.representations[voids.length === 1 ? 'Void' : `Void.${id}`] = given;
  }
  if (eff.includes('Clearance')) {
    const envelopes = {};
    for (const [id, e] of Object.entries(doc.interface?.envelopes || {})) {
      if (e.when !== undefined && ev(e.when) !== true) continue;
      const cutOut = e.op === 'extrude' && e.profile.op === 'circle';
      if (e.kind === 'cutOut' ? !cutOut : e.op !== 'block') throw new Error('a cutOut envelope is an extrude of a circle, any other a block');
      const r = solidRecord(e, `#/interface/envelopes/${pointer(id)}`, outer, ev, values, doc);
      if (r === null) continue;
      charge(budget, recordSize(r));
      envelopes[id] = r;
    }
    if (Object.keys(envelopes).length) set.envelopes = envelopes;
  }
  const { outputs } = doc.interface ?? {};
  return { set, elements, ...(outputs && { outputs: Object.fromEntries(Object.entries(outputs).map(([id, o]) => [id, ev(o.expr)])) }) };
}

// The digests of the supplied meshes step 6 resolves for one evaluation, distinct and sorted, as
// `dependencies.meshes` lists them (hashes-records.md, dependencies): hidden or not, but none behind
// a false `when`. A non-shared `use` adds those of the nested entries of its own key, a shared one
// none, since its child lists them in its own record (Annex C item 131). `documents` maps the pin of a
// `ref` to its document.
export function suppliedMeshes(doc, values, profile, documents = {}) {
  const found = new Set();
  const budget = instanceBudget();
  const asked = (e) => effectiveProfile(doc, profile).representations.includes(e.identifier);
  // Those of `list`, entries of `d`, that `reads` takes. An element keeps `d`'s handedness and
  // carries the walk's mirror parity to any nested use inside it.
  const read = (d, list, given, reads, mirrored = false) => {
    const { ev, withIndex } = evaluator(d, given, {}, { handedness: mirrored ? 'mirrored' : 'normal' });
    const use = (op, at, flipped) => {
      const nested = op.ref && own(documents, op.ref.definition);
      if (!nested) throw new Error(`the list of supplied meshes needs the document of use ${op.id} through ref`);
      return { doc: nested, values: Object.fromEntries(Object.entries(op.values ?? {}).map(([k, v]) => [k, at(v)])), mirrored: flipped };
    };
    const entries = (items, take, parity) => {
      const element = (op, _path, _frames, flipped) => entries(op.representations, asked, flipped);
      for (const entry of items ?? []) {
        if (!take(entry) || (entry.when !== undefined && ev(entry.when) !== true)) continue;
        const sameKey = (e) => e.identifier === entry.identifier && e.targetView === entry.targetView;
        const note = (nodes) => {
          for (const { op, record, kids, nested } of nodes) {
            if (kids) note(kids);
            else if (record?.record === 'mesh') found.add(record.digest);
            else if (nested && op.shared !== true) read(nested.doc, nested.doc.representations, nested.values, sameKey, nested.mirrored);
          }
        };
        const ops = entry.ops.map((op) => [op, '']);
        note(walk(ops, { frames: [], ev, withIndex, scope: new Map(), use, placing: placingOf(entry, ops), element, mirrored: parity, budget }, d, given));
      }
    };
    entries(list, reads, mirrored);
  };
  read(doc, doc.representations, values, asked);
  return [...found].sort();
}

// The material partition: each representation's records grouped by part; one part, or records that
// all lack one, is stored under the representation's own key, several under <key>.<part>. A child
// inherits its part's material node; one with no material, or with a `{uri}`, which names no node,
// has no material edge, and `report(child, uri)` is called for each `{uri}` (H7). Each envelope is
// a child Clearance.<id> with no material edge.
export function partition(set, report) {
  const children = {};
  for (const [key, list] of Object.entries(set.representations)) {
    if (/^(FootPrint|Annotation)@/.test(key)) {
      list.forEach((r, i) => {
        const name = [key, r.style, r.class].join('.');
        (children[name] ??= { representation: key, records: [], inherits: {} }).records.push(i);
      });
      continue;
    }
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

// Names an expression holds, every branch included, and `host.thickness` for a field of a context.
// Skips element ops and shared uses, whose geometry belongs to another node (hashes-records.md, Body key).
function names(x, out) {
  if (Array.isArray(x)) { x.forEach((v) => names(v, out)); return out; }
  if (!x || typeof x !== 'object') return out;
  if (x.op === 'element' || (x.op === 'use' && x.shared === true)) return out;
  if (x.op === 'ref' && typeof x.args?.[0] === 'string') { out.add(x.args[0]); if (x.args.length > 1) out.add(x.args.join('.')); }
  for (const v of Object.values(x)) names(v, out);
  return out;
}

// Whether any expression in `x` names `handedness`, outside a lambda that shadows it.
function namesHandedness(x) {
  if (Array.isArray(x)) return x.some(namesHandedness);
  if (!x || typeof x !== 'object') return false;
  if (x.op === 'ref' && Array.isArray(x.args) && x.args[0] === 'handedness') return true;
  if (x.op === 'lambda' && Array.isArray(x.args) && x.args[0] === 'handedness') return false;
  return Object.values(x).some(namesHandedness);
}

// The non-shared use ops in `x`, at any depth; an AST node's `op` is never `use`.
function useOps(x, out = []) {
  if (Array.isArray(x)) x.forEach((v) => useOps(v, out));
  else if (x && typeof x === 'object') {
    if (x.op === 'element') return out;
    if (x.op === 'use') { if (!x.shared) out.push(x); return out; }
    Object.values(x).forEach((v) => useOps(v, out));
  }
  return out;
}

// The body key preimage of one representation: the sourceHash fields restricted to what the
// representation's entries (and, for Clearance, the envelopes) read, statically and through
// derived values and datums, with `representation` in place of `bakeProfile`. A non-shared `use` through
// `slot` reads its use site and its slot input, and adds `slots`: the slot path of the slot and of
// every slot value nested in its `values`, at any depth, to that candidate's evaluation digest
// (H6). A slot the candidate reads and its slot value sets is keyed by its nested path
// (`frame.bracket`), not under the expanding use site; `<site>/` prefixes the slots of a definition
// a non-shared `use` pins by `ref` (ruled 2026-12-11). Every `uses` entry under such a site, and
// every nested package (`<site>/<table>`), is read too. `opts.documents` maps a candidate's pin to its document.
// A non-shared `use` through `ref` throws, and so does a candidate that reads a slot its slot
// value does not set, whose path is open (Annex C item 120). A shared `use` and an `element` are
// skipped, as spec/hashes-records.md (Body key) specifies.
const unreadUse = (u) => u.slot === undefined;

export function bodyKeyPreimage(doc, opts, representation) {
  const pre = sourcePreimage(doc, opts);
  const seen = new Set(); const todo = []; const graph = nameReads(doc);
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
    if (Object.hasOwn(graph, n)) todo.push(...graph[n], ...names(doc.derived?.[n] ?? doc.datums?.[n], new Set()));
  }
  // The body of a mirrored generated child is reflected, whether or not it reads the side it is on.
  const mirrored = opts.useSite !== undefined && opts.context?.$mirrorX === true;
  const slots = {};
  const addSlot = (path, value) => {
    const candidate = opts.documents?.[value.definition];
    if (!candidate) throw new Error(`no document for the slot candidate ${value.definition}`);
    slots[path] = evaluationDigest(candidate);
    // Keep `handedness` in `context` when a slot candidate reads it and `sourceHash` already holds it.
    if (namesHandedness(candidate)) seen.add('handedness');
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
  // Of each context that the representation names, the fields that it names.
  const context = Object.fromEntries(Object.entries(pick(pre.context, (k) => read(k) || ((k === 'handedness' || k === '$mirrorX') && mirrored)))
    .map(([k, v]) => [k, (k === 'handedness' || k === '$mirrorX') ? v : pick(v, (f) => read(`${k}.${f}`))]));
  // A root table and a use op may share a name, so only a nested package key goes by its site.
  return {
    v: 'ifcx-param-body/1', language: pre.language, definition: pre.definition, uses: pick(pre.uses, underSite),
    packages: pick(pre.packages, (k) => read(k) || (k.includes('/') && underSite(k))), representation,
    values: pick(pre.values, read), context, cuts: pre.cuts,
    ...(Object.keys(slots).length && { slots }),
  };
}

// Assemble the planar records in each partition, in record order. Count before sampling.
// Shares `budget` across an instance and its elements when called through `bakeInstanceCurves`.
export function bakeCurves(set, limit = LIMIT_VERTICES, bytes = LIMIT_BYTES, budget = instanceBudget({ points: limit, bytes })) {
  const result = {};
  for (const [name, part] of Object.entries(partition(set, () => {}))) {
    if (!/^(FootPrint|Annotation)@/.test(name)) continue;
    const points = []; const curveVertexCounts = [];
    result[name] = { points, curveVertexCounts, type: 'linear', wrap: 'nonperiodic' };
    for (const index of part.records) {
      const r = set.representations[part.representation][index];
      const count = curvePointCount(r);
      if ((budget.bakedPoints += count) > budget.maxPoints) throw limitError('limitOutput');
      budget.bakedBytes += (points.length ? 1 : JSON.stringify(result[name]).length) + String(count).length;
      if (budget.bakedBytes > budget.maxBytes) throw limitError('limitOutput');
      curveVertexCounts.push(count);
      const frames = r.frames.map(recordFrame);
      const reverse = frames.filter((f) => f.mirrors).length % 2;
      for (let k = 0; k < count; ++k) {
        let xy;
        if (r.record === 'line') xy = k ? r.to : r.from;
        else if (r.record === 'polyline') xy = r.points[k % r.points.length];
        else {
          const n = count - 1; const j = reverse ? n - k : k;
          const span = r.end - r.start; const turn = Math.PI * 2;
          let t = (j === n ? (Math.abs(span - turn) <= arcTolerance ? r.start : r.end) : r.start + span * j / n) % turn;
          if (t < 0) t += turn;
          xy = [r.center[0] + r.radius * cos(t), r.center[1] + r.radius * sin(t)];
        }
        const p = applyAll(frames, [...xy, 0]).map(round6);
        if (!p.every(Number.isFinite)) throw Object.assign(new Error('nonFinite'), { code: 'nonFinite', path: r.path });
        budget.bakedBytes += JSON.stringify(p).length + Number(points.length > 0);
        if (budget.bakedBytes > budget.maxBytes) throw limitError('limitOutput');
        points.push(p);
      }
    }
  }
  return result;
}

// Bake the curves of an instance and its elements under one output budget.
export function bakeInstanceCurves(instance, limit = LIMIT_VERTICES, bytes = LIMIT_BYTES, budget = instanceBudget({ points: limit, bytes })) {
  const own = bakeCurves(instance.set, limit, bytes, budget);
  const elements = Object.fromEntries(Object.entries(instance.elements ?? {})
    .map(([id, child]) => [id, bakeInstanceCurves(child, limit, bytes, budget)]));
  return { curves: own, elements };
}
