/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// Reference computation for spec/hashes-records.md: the procedural records of one evaluation,
// the material partition into baked children, and the body key preimage. It covers the ops the
// worked examples use (block, extrude, revolve, mesh, difference, union, group, switch, repeat, place,
// mirror, element, the profiles, envelopes) and throws on any other, so a vector can never rest on a rule this file does not implement.
// A `use` it follows only for the list of supplied meshes.

import { isDeepStrictEqual } from 'node:util';
import { boundContext, evaluator, consumedIds, placedIds, placements, effectiveProfile, sourcePreimage, isName, evaluationDigest, own } from '../../docs/examples/tools/lib.mjs';
import { isWritten, nameReads, propExpr } from '../../docs/examples/tools/lower.mjs';
import { cos, sin } from './trig.mjs';
import { profileLoops, profileFrame, round6, recordFrame, applyAll } from './geometry.mjs';

const arcTolerance = 1e-12; // radians, spec/ops.md, Curves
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
const withAt = (op, frames, ev) => (op.at === undefined ? frames : [frameRecord(op.at, ev), ...frames]);

// The outline order of ops.md Outlines for a polygon, with its failures: the mesh code's outline.
const polygonOutline = (points) => profileLoops({ op: 'polygon', points }).outer;

function profileRecord(p, ev) {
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
      if (r.points.length < (r.closed ? 3 : 2) || new Set(r.points.map(key)).size !== r.points.length) error('curvePoints', 'points');
    }
    return r;
  }
  const kind = SOLID_RECORDS[op.op];
  if (!kind) throw new Error(`no record for op ${op.op}`);
  const r = { record: kind, path, frames: withAt(op, frames, ev) };
  if (kind === 'boolean') r.operation = op.op;
  else if (kind === 'mesh') r.digest = ev(op.digest);
  else if (op.op === 'block') r.block = { x: ev(op.x), y: ev(op.y), z: ev(op.z) };
  else if (op.op === 'extrude') { r.profile = profileRecord(op.profile, ev); r.depth = ev(op.depth); }
  else { r.profile = profileRecord(op.profile, ev); r.angle = ev(op.angle); }
  return { ...r, ...materialAndPart(op, values, doc) };
}

// What evaluating `ops`, a list of [op, path], reaches, as a tree: for each op whose `when` holds,
// {op, scope} with its `record`, or for an op that expands others the `frames` it puts its ops in and
// their nodes `kids`. `scope` maps the ids an `of` there can name to their nodes: one map per entry,
// per `switch` case taken and per `repeat` iteration (O2). `use(op, ev)`, where given, gives what the
// node of a `use` holds as `nested`; without it a `use` throws. `placing` gives the ops that only a
// `place` or `mirror` names, `only`, which are not evaluated where they stand, and what each of those
// draws, `draws`: every name in its own scope, whose op is the `root` of its kids. `element(op, path, frames)`
// takes each `element`, which is a child node and gives no record here.
function walk(ops, { frames, ev, evWith, locals, scope, use, placing, root, element }, doc, values) {
  const nodes = [];
  for (const [op, path] of ops) {
    if (op !== root && placing.only.has(op.id)) continue;
    if (op.when !== undefined && ev(op.when) !== true) continue;
    const node = { op, path: `#${path}`, scope, root: op === root };
    // The nodes of a member, one op or a list, inside this op's frame.
    const inside = (x, p, more = {}) => walk(Array.isArray(x) ? x.map((o, i) => [o, `${p}/${i}`]) : [[x, p]],
      { frames: node.frames, ev, evWith, locals, scope, use, placing, root, element, ...more }, doc, values);
    if (['group', 'switch', 'repeat', 'place', 'mirror'].includes(op.op)) {
      node.frames = withAt(op, frames, ev); node.kids = [];
    }
    if (op.op === 'group') node.kids = inside(op.ops, `${path}/ops`);
    else if (op.op === 'switch') {
      const on = ev(op.on);
      if (Object.hasOwn(op.cases, on)) node.kids = inside(op.cases[on], `${path}/cases/${pointer(on)}`, { scope: new Map() });
    } else if (op.op === 'repeat') {
      const count = ev(op.count);
      if (!(count >= 0 && count <= op.max)) throw new Error('repeatCount');
      for (let i = 0; i < count; i++) {
        const bound = { ...locals, [op.index]: i };
        node.kids.push(...inside(op.body, `${path}/body`, { scope: new Map(), locals: bound, ev: (n) => evWith(bound, n) }));
      }
    } else if (op.op === 'place' || op.op === 'mirror') {
      for (const [axis, at] of Object.entries(op.plane ?? {})) node.frames = [{ mirror: { [axis]: ev(at) } }, ...node.frames];
      for (const drawn of placing.draws.get(op)) {
        node.kids.push(...walk(drawn.with, { frames: node.frames, ev, evWith, locals, scope: new Map(), use, placing, root: drawn.op, element }, doc, values));
      }
    } else if (op.op === 'element') {
      node.kids = [];
      element(op, path, withAt(op, frames, ev));
    } else if (op.op === 'use' && use) node.nested = use(op, ev);
    else node.record = solidRecord(op, node.path, frames, ev, values, doc);
    if (op.id !== undefined) scope.set(op.id, node);
    nodes.push(node);
  }
  return nodes;
}

// The records `nodes` draw where they stand: none of an op that an `of` names or whose `emit` is
// false, nor of what it expands (Annex C items 4 and 126), but for one that a `place` draws there.
const drawn = (nodes, consumed) => nodes.filter(({ op, root }) => root || (op.emit !== false && !consumed.has(op.id))).flatMap((n) => records(n, consumed));

// The records an op gives, whatever its `emit`: those its ops draw, or its own. A boolean's `operands`
// are what the ops `of` names give, in that order, an empty one left out; a `difference` whose first
// operand is empty, and a `union` of none, give none (O6).
function records({ op, record, scope, kids }, consumed) {
  if (kids) return drawn(kids, consumed);
  if (record.record !== 'boolean') return [record];
  const operands = op.of.map((id) => (scope.has(id) ? operand(scope.get(id), consumed) : null));
  if (operands.every((r) => r === null) || (op.op === 'difference' && operands[0] === null)) return [];
  return [{ ...record, operands: operands.filter((r) => r !== null) }];
}

// The one record an op is as an operand, or null when it is empty: of two or more records, which only
// an op that expands others gives, their union, at that op and in its frames (Annex C item 124).
function operand(node, consumed) {
  const given = records(node, consumed);
  if (given.length < 2) return given[0] ?? null;
  return { record: 'boolean', path: node.path, frames: node.frames, operation: 'union', operands: given };
}

// What `walk` reads of the places of one entry.
const placingOf = (entry, ops) => ({ only: placedIds(entry), draws: placements(ops) });

// The records of one evaluation: representation entries in the effective profile, merged by
// identifier and view in list order, then the envelopes when the profile includes Clearance.
export function emitRecords(doc, values, profile, packages = {}, context = {}) {
  return emitInstance(doc, values, profile, packages, context).set;
}
// Those records as `set`, and the children that the `element` ops give as `elements`, by name: each with its
// `class`, `material`, the `frames` that place it, its own `set` and `elements`, `properties` and `ifc`. `context` is
// what the contexts of `doc` are bound to, in stored form, and `outputs` the interface outputs, where it declares some.
export function emitInstance(doc, values, profile, packages = {}, context = {}) {
  const { ev, evWith } = evaluator(doc, values, packages, boundContext(doc, context));
  const voids = Object.entries(doc.interface?.voids ?? {});
  const consumed = consumedIds([doc.representations, voids]);
  const eff = effectiveProfile(doc, profile).representations;
  // Those of a list of entries at `base`, of the definition or of an element, whose frames end in `around`.
  const entries = (list, base, around) => {
    const representations = {}; const elements = {};
    const element = (op, path, frames) => {
      const evaluated = (map) => Object.fromEntries(Object.entries(map ?? {}).filter(([, x]) => isWritten(x, ev)).map(([k, x]) => [k, ev(propExpr(x))]));
      const { material } = materialAndPart(op, values, doc);
      // Under an odd number of planes the child is placed as a mirrored one is (transforms-identity.md).
      const mirrored = frames.filter((f) => f.mirror).length % 2 === 1;
      const inner = entries(op.representations ?? [], `${path}/representations`, mirrored ? [{ mirror: { x: 0 } }] : []);
      elements[op.id] = { class: op.class, ...(material && { material }), frames, ...inner, properties: evaluated(op.properties), ifc: evaluated(op.ifc) };
    };
    (list || []).forEach((entry, i) => {
      if (!eff.includes(entry.identifier)) return;
      if (entry.when !== undefined && ev(entry.when) !== true) return;
      const key = entry.targetView === undefined ? entry.identifier : `${entry.identifier}@${entry.targetView}`;
      const ops = entry.ops.map((op, j) => [op, `${base}/${i}/ops/${j}`]);
      const nodes = walk(ops, { frames: around, ev, evWith, locals: {}, scope: new Map(), placing: placingOf(entry, ops), element }, doc, values);
      const given = drawn(nodes, consumed);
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
    const given = drawn(walk(ops, { frames: outer, ev, evWith, locals: {}, scope: new Map(), placing: placingOf(entry, ops) }, doc, values), consumed);
    if (given.length) set.representations[voids.length === 1 ? 'Void' : `Void.${id}`] = given;
  }
  if (eff.includes('Clearance')) {
    const envelopes = {};
    for (const [id, e] of Object.entries(doc.interface?.envelopes || {})) {
      if (e.when !== undefined && ev(e.when) !== true) continue;
      const cutOut = e.op === 'extrude' && e.profile.op === 'circle';
      if (e.kind === 'cutOut' ? !cutOut : e.op !== 'block') throw new Error('a cutOut envelope is an extrude of a circle, any other a block');
      envelopes[id] = solidRecord(e, `#/interface/envelopes/${pointer(id)}`, outer, ev, values, doc);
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
  const asked = (e) => effectiveProfile(doc, profile).representations.includes(e.identifier);
  // Those of `list`, entries of `d`, that `reads` takes. An element in them goes by the profile.
  const read = (d, list, given, reads) => {
    const { ev, evWith } = evaluator(d, given);
    const use = (op, at) => {
      const nested = op.ref && own(documents, op.ref.definition);
      if (!nested) throw new Error(`the list of supplied meshes needs the document of use ${op.id} through ref`);
      return { doc: nested, values: Object.fromEntries(Object.entries(op.values ?? {}).map(([k, v]) => [k, at(v)])) };
    };
    const element = (op) => read(d, op.representations, given, asked);
    for (const entry of list ?? []) {
      if (!reads(entry) || (entry.when !== undefined && ev(entry.when) !== true)) continue;
      const sameKey = (e) => e.identifier === entry.identifier && e.targetView === entry.targetView;
      const note = (nodes) => {
        for (const { op, record, kids, nested } of nodes) {
          if (kids) note(kids);
          else if (record?.record === 'mesh') found.add(record.digest);
          else if (nested && op.shared !== true) read(nested.doc, nested.doc.representations, nested.values, sameKey);
        }
      };
      const ops = entry.ops.map((op) => [op, '']);
      note(walk(ops, { frames: [], ev, evWith, locals: {}, scope: new Map(), use, placing: placingOf(entry, ops), element }, d, given));
    }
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
function names(x, out) {
  if (Array.isArray(x)) { x.forEach((v) => names(v, out)); return out; }
  if (!x || typeof x !== 'object') return out;
  if (x.op === 'ref' && typeof x.args?.[0] === 'string') { out.add(x.args[0]); if (x.args.length > 1) out.add(x.args.join('.')); }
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
// derived values and datums, with `representation` in place of `bakeProfile`. A non-shared `use` through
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
export function bakeCurves(set, limit = 1000000, bytes = 67108864) {
  let text = 33554432;
  const result = {};
  for (const [name, part] of Object.entries(partition(set))) {
    if (!/^(FootPrint|Annotation)@/.test(name)) continue;
    const points = []; const curveVertexCounts = [];
    result[name] = { points, curveVertexCounts, type: 'linear', wrap: 'nonperiodic' };
    for (const index of part.records) {
      const r = set.representations[part.representation][index];
      text -= [r.path, r.style, r.class].reduce((n, s) => n + Buffer.byteLength(JSON.stringify(s)), 0);
      if (text < 0) throw Object.assign(new Error('limitRecordText'), { code: 'limitRecordText' });
      const count = r.record === 'line' ? 2 : r.record === 'arc' ? 1 + 8 * Math.max(1, Math.ceil((r.end - r.start - arcTolerance) / (Math.PI / 2))) : r.points.length + Number(r.closed);
      limit -= count;
      if (limit < 0) throw Object.assign(new Error('limitOutput'), { code: 'limitOutput' });
      bytes -= (points.length ? 1 : JSON.stringify(result[name]).length) + String(count).length;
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
        bytes -= JSON.stringify(p).length + Number(points.length > 0);
        if (bytes < 0) throw Object.assign(new Error('limitOutput'), { code: 'limitOutput' });
        points.push(p);
      }
    }
  }
  return result;
}
