/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// Runs the value resolution and evaluation order vectors (spec/evaluation.md, Vectors).
// Usage: node tools/check-resolution.mjs <examples dir> <vectors file>
// 1. Every definition passes the source schema, lowers with the example lowering, and the result
//    passes the canonical schema. Every data package passes its schema and loads by itself, and one a
//    lookup table pins has the digest pinned.
// 2. Every case id is unique, every `section` names a heading of a spec file, and every code in an
//    expected diagnostic is in error-codes.md.
// 3. Every case runs through a resolver written from value-resolution.md and evaluation.md, on top
//    of the example evaluator, and gives exactly its `expect`.
// 4. For each `dependencies` case of the hashes.json beside the vectors file that lists supplied
//    meshes, the same resolver resolves exactly those (hashes-records.md, dependencies).
// It covers the ops the vectors use (block, extrude or revolve of a rectangle or circle, mesh,
// difference, union, group, switch, repeat, use), a solid's material and inline tables; anything else is reported as
// unsupported. A supplied mesh resolves from the file's `pins` and `meshes` only. Exits 1 on any failure.
import { readFileSync } from 'node:fs';
import { resolve, dirname } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { isDeepStrictEqual } from 'node:util';
import { load } from './schemas.mjs';
import { supplied } from './supplied-meshes.mjs';
import { everyEntry, firstNaming, placedIds, placements } from '../../docs/examples/tools/booleans.mjs';
import { checkCurvePoints, checkRepeatKey } from '../../docs/examples/tools/curves.mjs';
import { ifcAttributes, ifcValueError } from '../../docs/examples/tools/types.mjs';
import { portValueError } from '../../docs/examples/tools/ports.mjs';
import { normalAxis, orthogonal, leavesPlane, capEars, capExtent, profileOutlines, revolveFault, sweepSegments, recordFrame, applyAll, round6, GeometryError } from './geometry.mjs';
import * as trig from './trig.mjs';

const [EX, VECTORS] = process.argv.slice(2);
if (!EX || !VECTORS) { console.error('usage: node tools/check-resolution.mjs <examples dir> <vectors file>'); process.exit(2); }
const lib = await import(pathToFileURL(resolve(EX, 'tools/lib.mjs')).href);
const { lower, definitionKey, evaluator, EvaluationError, si, decimalToDouble, rangeStepError, consumedIds, isWritten, propExpr, isPlainObject, own, PARAM, VALUE_TYPES, literalError, slotBindings, slotCandidateError, slotDefaultErrors, jcs, sha, comparedInputs, leavesOpen, matchingRows, otherRowInputs, selectedAccessories, ROLE_FIELD } = lib;
const { validate, common } = load();
const SPEC = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const bundle = JSON.parse(readFileSync(VECTORS, 'utf8'));

let checks = 0; let failures = 0;
const ok = (cond, what) => { checks++; if (!cond) { failures++; console.log('FAIL ' + what); } return cond; };

// GitHub heading anchors of a spec file, read once per file.
const slug = (h) => h.trim().toLowerCase().replace(/[^\p{L}\p{N} _-]/gu, '').replace(/ /g, '-');
const anchorCache = new Map();
const anchors = (file) => {
  if (!anchorCache.has(file)) {
    let text = '';
    try { text = readFileSync(resolve(SPEC, file), 'utf8'); } catch (e) { if (e.code !== 'ENOENT') throw e; }
    anchorCache.set(file, new Set(text.split('\n').filter((l) => /^#+ /.test(l)).map((l) => slug(l.replace(/^#+ /, '')))));
  }
  return anchorCache.get(file);
};
const REGISTRY = readFileSync(resolve(SPEC, 'error-codes.md'), 'utf8');
const codesIn = (text) => new Set([...text.matchAll(/^\| `([a-z][A-Za-z0-9]*)` \|/gm)].map((m) => m[1]));
// Marker reasons (`stale`, `checkFailed`) are registry codes that no diagnostic carries, so neither
// a flex `error` nor an expected diagnostic may name one (Annex C item 41).
const MARKER_REASONS = codesIn(REGISTRY.split(/^### Marker reasons$/m)[1]?.split(/^#/m)[0] ?? '');
const CODES = new Set([...codesIn(REGISTRY)].filter((c) => !MARKER_REASONS.has(c)));

ok(['stale', 'checkFailed'].every((c) => MARKER_REASONS.has(c)) && CODES.has('range'), 'error-codes.md: the marker reasons are read apart from the diagnostic codes');
ok(bundle.format === 'ifcx-param-resolution-vectors/1', 'format is ifcx-param-resolution-vectors/1');
// The data packages, and by table name those the lookup tables of a definition pin.
const packages = bundle.packages ?? {};
for (const [pin, d] of Object.entries(packages)) {
  if (ok(d?.kind === 'package' && validate(d) && pin === `${d.id}@${d.version}`, `${pin}: a data package keyed by its id@version: ${JSON.stringify(validate.errors?.slice(0, 2))}`)) ok(!lib.packageErrors(d).length, `${pin}: loads by itself`);
}
const packagesOf = (doc) => Object.fromEntries(Object.entries(doc.tables ?? {}).filter(([, t]) => t.package).map(([name, t]) => [name, own(packages, t.package)]));
const defs = {};
for (const [pin, src] of Object.entries(bundle.definitions)) {
  ok(pin === `${src.id}@${src.version}`, `${pin}: key is the definition's id@version`);
  if (!ok(validate(src), `${pin}: source schema: ${JSON.stringify(validate.errors?.slice(0, 2))}`)) continue;
  // The example lowering predates `allowed` and `steps` and rejects them. Both are literal-only, so
  // the canonical form keeps them as written: lower without them and copy them back.
  const stripped = structuredClone(src); const kept = {};
  for (const [id, inp] of Object.entries(stripped.inputs || {})) {
    for (const m of ['allowed', 'steps']) if (Object.hasOwn(inp, m)) { (kept[id] ??= {})[m] = inp[m]; delete inp[m]; }
  }
  try { defs[pin] = lower(stripped).doc; } catch (e) { ok(false, `${pin} lowers: ${e.message}`); continue; }
  for (const [id, m] of Object.entries(kept)) {
    const inp = Object.assign(defs[pin].inputs[id], m);
    // The load checks the lowering skipped: distinct `allowed` values, ordered segments that share
    // at most an endpoint, and a default that passes the step test.
    if (inp.allowed) ok(new Set(inp.allowed.map(si)).size === inp.allowed.length, `${pin} ${id}: allowed values are distinct`);
    if (inp.steps) ok(inp.steps.every((g, i) => si(g.range[0]) < si(g.range[1]) && (i === 0 || si(inp.steps[i - 1].range[1]) <= si(g.range[0]))), `${pin} ${id}: steps are ordered and do not overlap`);
    if (inp.default !== undefined) ok(rangeStepError(inp, si(inp.default)) === null, `${pin} ${id}: default passes the step test`);
  }
  ok(validate(defs[pin]), `${pin} lowered: canonical schema: ${JSON.stringify(validate.errors?.slice(0, 2))}`);
  for (const [name, pkg] of Object.entries(packagesOf(defs[pin]))) ok(pkg && lib.digestOf(pkg) === defs[pin].tables[name].digest, `${pin}: the package of table ${name} has the digest pinned`);
}

const PIN = new RegExp(common.pin.pattern, 'u'); const DIGEST = new RegExp(common.digest.pattern, 'u');
// The fixed pin list and the file bundle's supplied meshes (spec-sketch.md, Supplied meshes). Every
// `meshes` value, pinned or not, passes the intake limits (evaluation.md, Vectors): one that does
// not fails the file, as in the crate's runner.
const { pins: PINS, meshes: MESHES } = supplied(bundle, ok, DIGEST);
// Whether the mesh under `d` resolves: on the pin list, bytes of that digest that are the RFC 8785
// form of the object {faceVertexIndices, points} and nothing else, with finite [x, y, z] points and
// integer indices within them, three per triangle, at least one triangle. A `meshes` value is the
// bytes as a string, or an object standing for its RFC 8785 bytes.
const canonicalOrNull = (x) => { try { return jcs(x); } catch { return null; } };
const resolves = (d) => {
  const held = PINS.has(d) ? own(MESHES, d) : undefined;
  const bytes = typeof held === 'string' ? held : held === undefined ? null : canonicalOrNull(held);
  if (bytes === null || sha(bytes) !== d) return false;
  let m; try { m = JSON.parse(bytes); } catch { return false; }
  if (canonicalOrNull(m) !== bytes) return false;
  if (!isPlainObject(m) || !isDeepStrictEqual(Object.keys(m).sort(), ['faceVertexIndices', 'points'])) return false;
  const { points: P, faceVertexIndices: F } = m;
  return Array.isArray(P) && P.every((p) => Array.isArray(p) && p.length === 3 && p.every(Number.isFinite))
    && Array.isArray(F) && F.length > 0 && F.length % 3 === 0 && F.every((i) => Number.isInteger(i) && i >= 0 && i < P.length);
};
// A literal mesh digest off the pin list is `notPinned`: such a definition never loads.
// Lower first so expression text and plain strings use the same literal form.
const literalDigests = (x) => {
  if (Array.isArray(x)) return x.flatMap(literalDigests);
  if (!isPlainObject(x)) return [];
  const d = x.op === 'mesh' && x.digest?.op === 'lit' ? x.digest.args?.[0] : undefined;
  return [...(typeof d === 'string' && DIGEST.test(d) ? [d] : []), ...Object.values(x).flatMap(literalDigests)];
};
for (const [pin, doc] of Object.entries(defs)) ok(literalDigests(doc.representations).every((d) => PINS.has(d)), `${pin}: every literal mesh digest is pinned`);

// A diagnostic, a status outcome or an unsupported construct ends a case run. A NotEvaluable
// carries the load error step 6 finds, `meshUnresolved`.
class Failure { constructor(d) { this.diagnostic = d; } }
class NotEvaluable extends Failure {}
class Unsupported extends Error {}
const unsupported = (what) => { throw new Unsupported(what); };
const sorted = (o) => Object.keys(o || {}).sort();
let PROFILE = ['Body'];
// {"real": "<decimal>"} to its double, anywhere in a value. A bare number must be a safe integer.
const unwrap = (x) => {
  if (typeof x === 'number' && !Number.isSafeInteger(x)) throw new Error(`bare number ${x}: write {"real": "<decimal>"}`);
  if (Array.isArray(x)) return x.map(unwrap);
  if (!isPlainObject(x)) return x;
  const k = Object.keys(x);
  if (k.length === 1 && k[0] === 'real') {
    if (typeof x.real !== 'string') throw new Error(`a real that is not a string: ${JSON.stringify(x.real)}`);
    return decimalToDouble(x.real);
  }
  return Object.fromEntries(Object.entries(x).map(([a, b]) => [a, unwrap(b)]));
};
const isSlot = (inp) => isPlainObject(inp.type) && inp.type.slot !== undefined;
const scopeOf = (inp) => inp.scope ?? 'type';

// Stored forms (value-resolution.md, Stored values): a diagnostic code or null.
// A pin and digest pair, as in `ifcxparam::ref` and a slot value.
const pinned = (v) => isPlainObject(v) && typeof v.definition === 'string' && typeof v.digest === 'string'
  && PIN.test(v.definition) && DIGEST.test(v.digest);
function storedError(doc, inp, v) {
  const t = inp.type;
  const vt = (good) => (good ? null : 'valueType');
  if (v === null) return 'valueType';
  if (typeof t === 'string' && own(VALUE_TYPES, t)?.dim) return vt(typeof v === 'number');
  if (t === 'integer') return vt(Number.isSafeInteger(v));
  if (t === 'boolean') return vt(typeof v === 'boolean');
  if (t === 'string') return typeof v !== 'string' ? 'valueType' : v === v.normalize('NFC') ? null : 'notNfc';
  if (t === 'material') return vt(isPlainObject(v) && isDeepStrictEqual(Object.keys(v), ['ref']) && typeof v.ref === 'string');
  if (isPlainObject(t) && t.enum !== undefined) {
    if (typeof v !== 'string') return 'valueType';
    return doc.enums[t.enum].some((m) => m.id === v) ? null : 'enumMember';
  }
  if (isSlot(inp)) {
    return vt(isPlainObject(v) && Object.keys(v).every((k) => ['definition', 'digest', 'values'].includes(k))
      && pinned(v) && (v.values === undefined || isPlainObject(v.values)));
  }
  return unsupported(`input type ${JSON.stringify(t)}`);
}
// Range, step and allowed (value-resolution.md): a code or null.
const testValue = (inp, v) => (typeof v === 'number' ? rangeStepError(inp, v) : null);
const defOf = (pin) => own(defs, pin) || unsupported(`unresolved ${pin}`);
// A default or typed literal as an evaluation value.
const literal = (inp, lit) => {
  if (lit === undefined) return null;
  if (inp.type === 'material') return typeof lit === 'string' ? { uri: lit } : lit; // {uri}: a material a flex case does not set, or a use site neither binds nor sets (V5)
  if (isSlot(inp)) return { ...lit, values: Object.fromEntries(Object.entries(lit.values || {}).map(([k, v]) => [k, si(v)])) };
  return si(lit);
};
// The sourceHash `values` form of resolved values.
// A slot value with its pin reduced to the id, and those within it (hashes-records.md, sourceHash `values`).
const reduced = (v) => (!isPlainObject(v) || v.definition === undefined ? v
  : { definition: v.definition.split('@')[0], values: Object.fromEntries(Object.entries(v.values ?? {}).map(([k, x]) => [k, reduced(x)])) });
const hashValues = (doc, vals) => Object.fromEntries(Object.entries(doc.inputs).map(([id, inp]) => {
  const v = vals[id];
  if (v === null) return [id, null];
  if (inp.type === 'material') return [id, v.ref ?? v.uri];
  if (isSlot(inp)) return [id, reduced(v)];
  return [id, v];
}));

// Composition (value-resolution.md): own and composed attributes, the node that holds each one as
// an own attribute, and the [node, key] conflicts anywhere below. A conflicted key is read from
// neither edge. `broken` takes each node with an edge to a node that is not there. A walk deeper than
// eight edges ends with TooDeep.
class TooDeep extends Error {}
function compose(nodes, name, depth = 0, broken = new Set()) {
  if (depth > 8) throw new TooDeep();
  const n = own(nodes, name);
  if (n === undefined) {
    if (depth === 0) throw new Error(`no node ${name}`);
    return { own: {}, holder: {}, conflicts: [], attrs: {} };
  }
  // A reached node, its attributes and inherits are objects; an edge names a node.
  if (!isPlainObject(n)) throw new Error(`node ${name}: not an object`);
  for (const m of ['attributes', 'inherits']) if (n[m] != null && !isPlainObject(n[m])) throw new Error(`node ${name}: ${m} that are not an object`);
  for (const [e, t] of Object.entries(n.inherits || {})) if (typeof t !== 'string') throw new Error(`node ${name}: an edge ${e} that names no node`);
  const ownAttrs = Object.fromEntries(Object.entries(n.attributes || {}).map(([k, v]) => [k, unwrap(v)])); const inherited = {}; const holder = {}; const here = new Set();
  const conflicts = new Map(); // JSON [node, key] to the pair, so a diamond reports each once
  for (const target of Object.values(n.inherits || {})) {
    if (!Object.hasOwn(nodes, target)) broken.add(name);
    const sub = compose(nodes, target, depth + 1, broken);
    for (const x of sub.conflicts) conflicts.set(JSON.stringify(x), x);
    for (const [k, v] of Object.entries(sub.attrs)) {
      if (Object.hasOwn(inherited, k) || here.has(k)) { here.add(k); delete inherited[k]; delete holder[k]; }
      else { inherited[k] = v; holder[k] = sub.holder[k]; }
    }
  }
  for (const k of here) conflicts.set(JSON.stringify([name, k]), [name, k]);
  for (const k of Object.keys(ownAttrs)) holder[k] = name;
  return { own: ownAttrs, holder, conflicts: [...conflicts.values()], attrs: { ...inherited, ...ownAttrs } };
}

// Step 6 and the outputs, in the canonical order (evaluation.md). ctx: {doc, E, site, repeatDepth,
// repeatKeys, values, uses, holders, fate, nodes, meshes}. `meshes` takes the digest of each supplied
// mesh resolved for the record of the instance, or of the shared child, that lists it.
const STRUCTURAL = new Set(['id', 'op', 'of', 'emit', 'part', 'kind', 'when', 'label', 'description', 'ref', 'slot', 'shared', 'index', 'keyKind', 'max', 'class', 'style', 'closed']);
const fp = (ctx, ptr) => `${ctx.site}#${ptr}`;
function evalAt(ctx, node, ptr) {
  try { return ctx.E.ev(node); } catch (e) {
    if (!(e instanceof EvaluationError)) throw e;
    if (!e.code) unsupported(`evaluation error without a code: ${e.message}`);
    const d = { kind: 'evaluation', code: e.code, path: fp(ctx, e.path ?? ptr) };
    if (e.path) d.at = fp(ctx, ptr);
    throw new Failure(d);
  }
}
const fail = (ctx, code, ptr) => { throw new Failure({ kind: 'evaluation', code, path: fp(ctx, ptr) }); };
const loadError = (ctx, ptr) => { throw new Failure({ kind: 'load', code: 'load', path: fp(ctx, ptr) }); };
function evalFrame(ctx, at, ptr) {
  // A frame written as one expression is a load error before 1.2 (Annex C item 149).
  if (!isPlainObject(at) || at.op !== undefined) loadError(ctx, ptr);
  const f = {};
  for (const m of sorted(at)) {
    f[m] = evalAt(ctx, at[m], `${ptr}/${m}`);
    if ((m === 'axis' || m === 'refDirection') && !normalAxis(f[m])) fail(ctx, 'frameAxis', `${ptr}/${m}`);
  }
  if (f.axis && f.refDirection && !orthogonal(f.axis, f.refDirection)) fail(ctx, 'frameAxis', `${ptr}/refDirection`);
  return f;
}
// A material, a bare reference to a material input (ops.md), as the input holds it: `{ref}`, or
// `{uri}` at its default (V5). An unset one is `unsetInput` at `ptr`.
function materialOf(ctx, node, ptr) {
  const id = node?.op === 'ref' && node.args.length === 1 ? node.args[0] : unsupported('a material that is not a bare input reference');
  const v = ctx.values[id];
  if (v === null || v === undefined) fail(ctx, 'unsetInput', ptr);
  return { part: id, material: v };
}
// A nested slot input's binding, a bare reference to a slot input of the parent, passes the slot
// value in effect with its holder: the node and key, or `{at}` the `default` that holds it. An
// unset one is `unsetInput` at `ptr` (value-resolution.md, Slots and nested values).
function slotOf(ctx, node, ptr, nd, nestedId) {
  const id = node?.op === 'ref' && node.args.length === 1 && isSlot(own(ctx.doc.inputs, node.args[0]) ?? {}) ? node.args[0] : unsupported('a slot binding that is not a bare slot input reference');
  const v = ctx.values[id];
  if (v === null || v === undefined) fail(ctx, 'unsetInput', ptr);
  // Of the carrier checks against the nested slot input, those of the candidate as a whole run here. The
  // Rust runner has them all, for a `use` that step 6 does not expand and a `default` too.
  const code = slotCandidateError(nd, nestedId, defOf(v.definition)); const holder = holderOf(ctx, id);
  if (code && !holder.attribute) unsupported('a passed slot default that does not fit the nested slot');
  if (code) throw new NotEvaluable({ kind: 'validation', code, ...holder });
  return { value: v, holder };
}
// The node and key that hold a slot input's value, else `{at}` its `default`.
const holderOf = (ctx, id) => ctx.holders[id] ?? { at: fp(ctx, `/inputs/${id}/default`) };
// The records of one part name one material: a record whose part already holds another is
// `partMaterial` at its path (hashes-records.md, Material partition, ruled 2026-12-11).
function notePart(ctx, { part, material }, ptr) {
  const k = JSON.stringify([ctx.key, part]);
  if (!ctx.parts.has(k)) ctx.parts.set(k, material);
  else if (!isDeepStrictEqual(ctx.parts.get(k), material)) fail(ctx, 'partMaterial', ptr);
}
// An `of` names ops of its own scope: an entry's, one `switch` case's or one iteration's (ops.md, O2).
// `ctx.scope` maps the id of each op evaluated there to its node, `ctx.nodes` takes the nodes of the
// ops in list order: {op, named, scope, split, empty, kids}, `kids` those of what an op expands, a
// non-shared use included. `ctx.fate` says where records go: 'drawn', 'hidden' or 'operand', and in
// the last two `ctx.undrawnShared` fails for a shared `use`: at the `of` that names the operand, or at the
// `emit` that hides it, in whichever definition that is.
const consumedBy = new Map();
const consumed = (doc, id) => {
  if (!consumedBy.has(doc)) consumedBy.set(doc, consumedIds(doc.representations));
  return consumedBy.get(doc).has(id);
};
// What the `place` and `mirror` ops of a document draw, and the ops that only they name.
const placingBy = new Map();
const placing = (doc) => {
  if (!placingBy.has(doc)) {
    const draws = everyEntry(doc).map(({ entry, path }) => placements(entry.ops.map((op, j) => [op, `${path}/ops/${j}`])));
    placingBy.set(doc, { only: placedIds(doc.representations), draws: new Map(draws.flatMap((m) => [...m])) });
  }
  return placingBy.get(doc);
};
// The records these nodes draw where they stand, each as {split, mesh, cut}: whether it has a part,
// whether it places a supplied mesh and the path of the first `of` that takes one into a `difference`.
const drawnOf = (nodes) => nodes.filter(({ op, named, root }) => root || (op.emit !== false && !named)).flatMap(given);
// Those one op gives, whatever its `emit`. A `difference` whose first operand is empty and a `union`
// of empty ones give none (O6).
function given({ op, scope, split, empty, kids, at }) {
  if (kids) return drawnOf(kids);
  if (op.of === undefined) return empty ? [] : [{ split, mesh: op.op === 'mesh' }];
  const operands = op.of.map((id) => (scope.has(id) ? given(scope.get(id)) : []));
  if (operands.every((o) => !o.length) || (op.op === 'difference' && !operands[0].length)) return [];
  const mesh = operands.flat().some((r) => r.mesh);
  const cut = operands.flat().find((r) => r.cut)?.cut ?? (mesh && op.op === 'difference' ? `${at}/of` : undefined);
  return [{ split, mesh, cut }];
}
const walkBody = (ctx, body, ptr) => (Array.isArray(body) ? body.forEach((op, k) => walkOp(ctx, op, `${ptr}/${k}`)) : walkOp(ctx, body, ptr));
const EXPANDS = new Set(['repeat', 'switch', 'use', 'element', 'place', 'mirror']);
const SOLIDS = new Set(['line', 'arc', 'polyline', 'block', 'extrude', 'revolve', 'mesh', 'difference', 'union']);
const PROFILES = new Set(['rectangle', 'rectangleHollow', 'circle', 'circleHollow']);
// The result of `f`, a geometry error in it being the failure `code` at `path`.
function geometryTest(ctx, code, path, f) {
  try { return f(); } catch (e) { if (!(e instanceof GeometryError)) throw e; return fail(ctx, code, path); }
}
// The cap of a polygonal outline (ops.md, Cap triangulation): its extent, then its ears and, placed, its outline.
function testCap(ctx, loops, path) {
  geometryTest(ctx, 'nonFinite', path, () => capExtent(loops));
  geometryTest(ctx, 'capTriangulation', path, () => capEars(loops));
}
const ARC_TOLERANCE = 1e-12; // radians, spec/ops.md, Curves
const MAX_FRAMES = 64;
const frameOf = (f) => recordFrame({
  origin: f.origin === undefined ? [0, 0, 0] : f.origin.length === 2 ? [...f.origin, 0] : f.origin,
  ...(f.axis !== undefined && { axis: f.axis, refDirection: f.refDirection }),
});
const mirrorFrame = (axis, at) => recordFrame({ mirror: { [axis]: at } });
function pushFrame(frames, frame) {
  if (frames.length >= MAX_FRAMES) throw new Failure({ kind: 'evaluation', code: 'limitFrames' });
  return [frame, ...frames];
}
// False when the op's `when` is false; else a solid's or profile's evaluated members.
// An op that only a `place` or `mirror` names is not evaluated where it stands, and as the `root` of
// what one draws it is drawn whatever its `emit`.
function walkOp(ctx, op, ptr) {
  const root = op === ctx.root;
  if (!root && op.id !== undefined && placing(ctx.doc).only.has(op.id)) return false;
  if (op.when !== undefined && !evalAt(ctx, op.when, `${ptr}/when`)) return false;
  const named = !root && consumed(ctx.doc, op.id); const hides = !root && op.emit === false;
  const fate = named ? 'operand' : hides ? 'hidden' : ctx.fate;
  const node = { op, named, root, scope: ctx.scope, split: false, empty: false, at: fp(ctx, ptr), ...(!SOLIDS.has(op.op) && { kids: [] }) };
  if (!PROFILES.has(op.op)) {
    ctx.nodes.push(node);
    if (op.id !== undefined) ctx.scope.set(op.id, node);
    const outer = ctx;
    ctx = { ...ctx, fate, nodes: node.kids,
      ...(named ? { undrawnShared: () => fail(outer, 'sharedOperand', `${firstNaming(outer.doc, op.id)}/of`) }
        : hides && { undrawnShared: () => fail(outer, 'sharedHidden', `${ptr}/emit`) }) };
  }
  // An op that expands others evaluates its own `at` right after `when`, before `count`, `on`
  // or the slot, even when nothing follows (spec/evaluation.md, E4). Other ops take `at` in name order.
  if (EXPANDS.has(op.op) && op.at !== undefined) {
    ctx = { ...ctx, frames: pushFrame(ctx.frames, frameOf(evalFrame(ctx, op.at, `${ptr}/at`))) };
  }
  if (op.op === 'place' || op.op === 'mirror') {
    let frames = ctx.frames;
    for (const [axis, at] of Object.entries(op.plane ?? {})) {
      frames = pushFrame(frames, mirrorFrame(axis, evalAt(ctx, at, `${ptr}/plane/${axis}`)));
    }
    for (const drawn of placing(ctx.doc).draws.get(op)) {
      const sub = { ...ctx, frames, mirrored: op.op === 'mirror' ? !ctx.mirrored : ctx.mirrored, root: drawn.op, scope: new Map(), repeatDepth: drawn.keys };
      for (const [o, path] of drawn.with) walkOp(sub, o, path);
    }
    return;
  }
  if (op.op === 'repeat') {
    const count = evalAt(ctx, op.count, `${ptr}/count`);
    // A count or key of the wrong type is a load error (Annex C item 58), which no case expects.
    if (!Number.isInteger(count)) loadError(ctx, `${ptr}/count`);
    if (count < 0 || count > op.max) fail(ctx, 'repeatCount', `${ptr}/count`);
    const keys = new Set();
    for (let i = 0; i < count; i++) {
      ctx.E.withIndex(op.index, i, () => {
        const sub = { ...ctx, scope: new Map() };
        if (op.key === undefined) return walkBody(sub, op.body, `${ptr}/body`);
        const k = checkRepeatKey(evalAt(sub, op.key, `${ptr}/key`), keys, (code) => (code === 'load' ? loadError(ctx, `${ptr}/key`) : fail(ctx, code, `${ptr}/key`)));
        // A placement selects a prefix. Restore the first hidden key after
        // a repeat inside the placement borrows its slot.
        const at = ctx.repeatDepth; const saved = ctx.repeatKeys[at];
        ctx.repeatKeys[at] = k; sub.repeatDepth++;
        try { walkBody(sub, op.body, `${ptr}/body`); } finally {
          if (saved === undefined) ctx.repeatKeys.pop();
          else ctx.repeatKeys[at] = saved;
        }
      });
    }
    return;
  }
  if (op.op === 'switch') {
    const on = evalAt(ctx, op.on, `${ptr}/on`);
    if (Object.hasOwn(op.cases, on)) walkBody({ ...ctx, scope: new Map() }, op.cases[on], `${ptr}/cases/${on}`);
    return;
  }
  if (op.op === 'use') return expandUse(ctx, op, ptr);
  if (op.op === 'element') return element(ctx, op, ptr);
  if (op.op !== 'group' && !SOLIDS.has(op.op) && !PROFILES.has(op.op)) unsupported(`op ${op.op}`);
  // `emits`: false for a solid whose profile's `when` is false. Whether a boolean is empty is known
  // once its entry has been walked (`given`).
  const v = {}; let part = null; let emits = true; let profile = null;
  for (const m of sorted(op).filter((k) => !STRUCTURAL.has(k))) {
    const p = `${ptr}/${m}`;
    if (m === 'material') part = materialOf(ctx, op.material, p);
    else if (m === 'profile') { profile = walkOp(ctx, op.profile, p); emits = profile !== false && emits; }
    else if (m === 'ops') op.ops.forEach((o, k) => walkOp(ctx, o, `${p}/${k}`));
    else if (m === 'at') {
      const f = evalFrame(ctx, op.at, p);
      if (!PROFILES.has(op.op)) { ctx = { ...ctx, frames: pushFrame(ctx.frames, frameOf(f)) }; continue; }
      // A profile's own frame keeps the profile plane; its outline tests read it.
      const out = leavesPlane(f);
      if (out) fail(ctx, 'profileFrame', `${p}/${out}`);
      v.at = f;
    }
    else {
      v[m] = evalAt(ctx, op[m], p);
      if (op.op === 'block' && !(v[m][0] < v[m][1])) fail(ctx, 'interval', p);
      if (op.op !== 'block' && op.op !== 'arc' && ['x', 'y', 'radius', 'depth'].includes(m) && !(v[m] > 0)) fail(ctx, 'nonPositiveSize', p);
      if (m === 'digest' && !(typeof v[m] === 'string' && DIGEST.test(v[m]))) fail(ctx, 'meshDigest', p);
      // Then the pin list and the bytes, at `digest` (evaluation.md, Canonical order).
      if (m === 'digest' && !resolves(v[m])) throw new NotEvaluable({ kind: 'load', code: 'meshUnresolved', path: fp(ctx, p) });
      if (m === 'digest') ctx.meshes.add(v[m]);
    }
  }
  const curveKey = (p) => {
    const q = applyAll(ctx.frames, [p[0], p[1], 0]).map(round6);
    if (!q.every(Number.isFinite)) fail(ctx, 'nonFinite', ptr);
    return q.join(',');
  };
  if (op.op === 'line' && curveKey(v.from) === curveKey(v.to)) fail(ctx, 'curvePoints', ptr + '/to');
  if (op.op === 'polyline') checkCurvePoints(v.points, op.closed === true, curveKey, () => fail(ctx, 'curvePoints', ptr + '/points'));
  if (op.op === 'arc') {
    if (!(v.radius > 0)) fail(ctx, 'nonPositiveSize', ptr + '/radius');
    if (!(v.end > v.start && v.end - v.start <= 2 * Math.PI + ARC_TOLERANCE)) fail(ctx, 'arcSweep', ptr + '/end');
  }
  if (op.op === 'rectangleHollow' && !(v.wall > 0 && v.wall < Math.min(v.x, v.y) / 2)) fail(ctx, 'hollowWall', `${ptr}/wall`);
  if (op.op === 'circleHollow' && !(v.wall > 0 && v.wall < v.radius)) fail(ctx, 'hollowWall', `${ptr}/wall`);
  if (op.op === 'block') {
    const [[x0, x1], [y0, y1]] = [v.x, v.y];
    testCap(ctx, { outer: [[x0, y0], [x1, y0], [x1, y1], [x0, y1]] }, ptr);
  }
  // After every member, O7's revolve tests: the profile's outline points finite, the angle,
  // then the profile against the axis; the angle even when the profile's `when` is false (O1, and evaluation.md,
  // ruled 2026-12-11).
  if (op.op === 'revolve' || op.op === 'extrude') {
    // A full turn checks its outline but has no caps (#57).
    const lp = profile === false ? null
      : geometryTest(ctx, 'nonFinite', `${ptr}/profile`, () => profileOutlines({ op: op.profile.op, ...profile }, trig));
    if (op.op === 'revolve') {
      geometryTest(ctx, 'revolveAngle', `${ptr}/angle`, () => sweepSegments(v.angle));
      if (lp && revolveFault(lp)) fail(ctx, 'revolveProfile', `${ptr}/profile`);
    }
    if (lp?.capped && v.angle !== 2 * Math.PI) testCap(ctx, lp, `${ptr}/profile`);
  }
  // Only a drawn solid's part is tested, a boolean's where it stands, empty or not (Annex C item 129).
  if (part && emits && fate === 'drawn') notePart(ctx, part, ptr);
  Object.assign(node, { split: part !== null, empty: !emits });
  return v;
}
// Whether a key holds split records (with a part) and unsplit ones (a solid with neither
// `material` nor `part`). A definition's own solids cannot mix (a load error), so a mix comes from
// a non-shared use: `mixedPartition` (hashes-records.md, Material partition).
function noteMix(ctx, split) {
  if (!ctx.mixes.has(ctx.key)) ctx.mixes.set(ctx.key, { split: false, unsplit: false, at: null });
  ctx.mixes.get(ctx.key)[split ? 'split' : 'unsplit'] = true;
}
// The first check of `doc` in id order that fails with severity error: a Failure. All are computed.
function runChecks(ctx) {
  const out = {}; let failure = null;
  // A required context that is unbound comes before the checks (evaluation.md, Canonical order).
  const unbound = lib.unboundContext(ctx.doc, ctx.context ?? {});
  if (unbound !== undefined) return { checks: out, failure: new Failure({ kind: 'evaluation', code: 'contextUnbound', path: fp(ctx, `/context/${unbound}`) }) };
  for (const id of sorted(ctx.doc.checks)) {
    const c = ctx.doc.checks[id]; const ptr = `/checks/${id}`; let holds = false; let error = null;
    try { holds = evalAt(ctx, c.expr, ptr) === true; } catch (e) { if (!(e instanceof Failure)) throw e; error = e.diagnostic; }
    out[id] = holds ? 'pass' : 'fail';
    // The error that reached the check is reported beside it (Annex C item 185).
    if (!failure && !holds && (error || c.severity === 'error')) failure = new Failure({ kind: 'evaluation', ...error, check: fp(ctx, ptr) });
  }
  return { checks: out, failure };
}
// Step 6. At a use site only the nested entries with the key of the entry holding the `use` (ruled 2026-12-11).
// An instance's own geometry (`only` undefined) tests `mixedPartition` for a key right after the last
// entry sharing it, at the `ops` of the first entry whose records made it mixed (evaluation.md).
function geometry(ctx, only, list = ctx.doc.representations, at = '/representations') {
  const keyOf = (rep) => (rep.targetView === undefined ? rep.identifier : `${rep.identifier}@${rep.targetView}`);
  const reps = list.map((rep, ri) => ({ rep, ri, key: keyOf(rep) }))
    .filter(({ rep, key }) => PROFILE.includes(rep.identifier) && (only === undefined || key === only));
  reps.forEach(({ rep, ri, key }, i) => {
    const sub = { ...ctx, key, scope: new Map(), nodes: only === undefined ? [] : ctx.nodes };
    const base = `${at}/${ri}`;
    const holds = rep.when === undefined || evalAt(sub, rep.when, `${base}/when`);
    if (holds) rep.ops.forEach((op, j) => walkOp(sub, op, `${base}/ops/${j}`));
    if (only !== undefined) return;
    drawnOf(sub.nodes).forEach(({ split, cut }) => { noteMix(sub, split); ctx.baked.cut ??= cut; });
    const m = ctx.mixes.get(key);
    if (holds && m?.split && m.unsplit && m.at === null) m.at = `${base}/ops`;
    if (m?.at && reps.findLastIndex((r) => r.key === key) === i) fail(ctx, 'mixedPartition', m.at);
  });
}
// Only a generated address needs the visible keys. Write them straight
// into the site, leaving any keys hidden by a placement where they are.
function childSite(ctx, id) {
  let site = `${ctx.site ? ctx.site + '/' : ''}${ctx.within}${id}`;
  for (let i = 0; i < ctx.repeatDepth; i++) site += ':' + ctx.repeatKeys[i];
  return site;
}
// An element, after its `at` (walkOp): its `material`, its entries as an instance's own, its properties and
// its attributes, all in the names of the definition that holds it (ops.md, Child elements).
function element(ctx, op, ptr) {
  if (ctx.fate !== 'drawn') ctx.undrawnShared();
  const site = childSite(ctx, op.id);
  if (ctx.placedElements.has(site)) fail(ctx, 'duplicateKey', `${ptr}/id`);
  ctx.placedElements.add(site);
  if (op.material !== undefined) materialOf(ctx, op.material, `${ptr}/material`);
  const sub = { ...ctx, frames: ctx.mirrored === true ? [mirrorFrame('x', 0)] : [], within: site.slice(ctx.site ? ctx.site.length + 1 : 0) + '/', repeatDepth: 0, repeatKeys: [], scope: new Map(), root: undefined, parts: new Map(), mixes: new Map(), baked: { children: [] }, generated: [] };
  ctx.baked.children.push(sub.baked);
  // Its children are named from it, and it has no keys of its own to check.
  const name = site.slice(ctx.instanceSite === undefined ? 0 : ctx.instanceSite.length + 1);
  sub.path = lib.uuidv5(lib.ID_NS, `${ctx.path}/${name}`); sub.instanceSite = site;
  ctx.generated.push({ path: sub.path, children: sub.generated });
  geometry(sub, undefined, op.representations ?? [], `${ptr}/representations`);
  nodeOutputs(sub, op.properties, `${ptr}/properties`, [['occurrence', op.ifc, `${ptr}/ifc`]], op.class);
}
// The first `meshDifference` of step 7, which needs no kernel: the instance's own, then each generated
// child's in the order of their use sites (evaluation.md, Canonical order item 5).
const meshDifference = ({ cut, children }) => cut ?? children.map(meshDifference).find(Boolean);
// Whether the property or port member `v` at `at` is written: its own `when` comes first.
const written = (ctx, v, at) => isWritten(v, (when) => evalAt(ctx, when, `${at}/when`));
// The outputs: `ifc.occurrence`, then, for a shared child, its own `ifc.type` (Annex C item 33).
function outputs(ctx, shared = false) {
  const published = ctx.doc.interface?.outputs;
  for (const id of sorted(published)) evalAt(ctx, published[id].expr, `/interface/outputs/${id}/expr`);
  for (const id of sorted(ctx.doc.interface?.ports)) {
    const p = ctx.doc.interface.ports[id]; const base = `/interface/ports/${id}`;
    if (p.when !== undefined && !evalAt(ctx, p.when, `${base}/when`)) continue;
    for (const m of sorted(p).filter((k) => !['when', 'domain', 'flow', 'system', 'label', 'description'].includes(k))) {
      if (m !== 'frame' && !written(ctx, p[m], `${base}/${m}`)) continue;
      const v = m === 'frame' ? evalFrame(ctx, p.frame, `${base}/frame`) : evalAt(ctx, propExpr(p[m]), `${base}/${m}`);
      const code = portValueError(m, v);
      if (code) fail(ctx, code, `${base}/${m}`);
    }
  }
  nodeOutputs(ctx, ctx.doc.properties, '/properties', (shared ? ['occurrence', 'type'] : ['occurrence']).map((node) => [node, ctx.doc.ifc?.[node], `/ifc/${node}`]), ctx.doc.class);
}
// The properties of a node, then its attributes, `ifc` a list of [occurrence or type, map, pointer].
function nodeOutputs(ctx, properties, at, ifc, cls) {
  for (const k of sorted(properties)) {
    const p = properties[k];
    if (written(ctx, p, `${at}/${k}`)) evalAt(ctx, propExpr(p), `${at}/${k}`);
  }
  for (const [node, attributes, base] of ifc) {
    for (const k of ifcAttributes(attributes).map(([a]) => a).sort()) {
      const code = ifcValueError(cls, node, k, evalAt(ctx, attributes[k], `${base}/${k}`));
      if (code) fail(ctx, code, `${base}/${k}`);
    }
  }
}
// A use op, after its `at` (walkOp): the slot, bindings in id order, nested value tests in id order, nested checks, nested geometry.
function expandUse(ctx, op, ptr) {
  const site = childSite(ctx, op.id);
  // Load refuses the ones it sees, so a slot brought this one (Annex C items 126 and 128).
  if (op.shared === true && ctx.fate !== 'drawn') ctx.undrawnShared();
  // Two places of one `use` give one address (transforms-identity.md, What adds to identity).
  if (Object.hasOwn(ctx.uses, site)) fail(ctx, 'duplicateKey', `${ptr}/id`);
  let pin; let sv = null; let holder = null;
  if (op.ref) pin = op.ref.definition;
  else {
    sv = ctx.values[op.slot];
    if (sv === null) fail(ctx, 'unsetInput', `${ptr}/slot`);
    pin = sv.definition; holder = holderOf(ctx, op.slot);
  }
  const nd = defOf(pin);
  const bound = {}; const holders = {};
  // A material binding passes the form of the input it names, so a default URI stays `{uri}`.
  for (const k of sorted(op.values)) {
    const p = `${ptr}/values/${k}`; const inp = own(nd.inputs, k);
    if (inp && isSlot(inp)) ({ value: bound[k], holder: holders[k] } = slotOf(ctx, op.values[k], p, nd, k));
    else bound[k] = inp?.type === 'material' ? materialOf(ctx, op.values[k], p).material : evalAt(ctx, op.values[k], p);
  }
  const vals = {}; const tests = {};
  for (const [id, inp] of Object.entries(nd.inputs)) {
    if (Object.hasOwn(bound, id)) { vals[id] = bound[id]; tests[id] = { at: fp(ctx, `${ptr}/values/${id}`) }; }
    else if (sv && Object.hasOwn(sv.values || {}, id)) {
      if (holder.attribute) { vals[id] = sv.values[id]; tests[id] = { ...holder, pointer: `/values/${id}` }; }
      else { vals[id] = literal(inp, sv.values[id]); tests[id] = { at: `${holder.at}/values/${id}` }; }
    } else vals[id] = literal(inp, inp.default);
  }
  for (const id of sorted(tests)) {
    const code = testValue(nd.inputs[id], vals[id]);
    if (code) throw new Failure({ kind: 'evaluation', code, path: `${site}#/inputs/${id}`, ...tests[id] });
  }
  // Each inline table of the nested definition; its catalog table has no package, since a `use` pins none.
  for (const t of inlineTables(nd)) if (comparedInputs(nd, t).length && !matchingRows(nd, t, vals).length) throw new Failure({ kind: 'evaluation', code: 'rowNoMatch', path: `${site}#/tables/${t.name}` });
  ctx.uses[site] = hashValues(nd, vals);
  // An odd number of `mirror`s from the root to here passes the other side.
  const mirrored = ctx.mirrored === true;
  const passed = Object.fromEntries((op.context ?? []).filter((n) => own(ctx.context, n) != null).map((n) => [n, ctx.context[n]]));
  const sub = { doc: nd, mirrored, frames: op.shared === true ? (mirrored ? [mirrorFrame('x', 0)] : []) : ctx.frames, context: passed, E: evaluator(nd, vals, packagesOf(nd), { ...passed, handedness: mirrored ? 'mirrored' : 'normal' }), site, repeatDepth: 0, repeatKeys: [], values: vals, uses: ctx.uses, holders, parts: op.shared === true ? new Map() : ctx.parts, mixes: op.shared === true ? new Map() : ctx.mixes, fate: op.shared === true ? 'drawn' : ctx.fate, undrawnShared: ctx.undrawnShared, nodes: ctx.nodes, meshes: op.shared === true ? new Set() : ctx.meshes, baked: { children: op.shared === true ? [] : ctx.baked.children }, path: ctx.path, instanceSite: ctx.instanceSite, generated: ctx.generated, within: '', placedElements: ctx.placedElements };
  if (op.shared === true) ctx.baked.children.push(sub.baked);
  // Its node and those of its own children (transforms-identity.md, Generated identity): the use site is the
  // one within the instance that places it.
  if (op.shared === true) {
    const name = site.slice(ctx.instanceSite === undefined ? 0 : ctx.instanceSite.length + 1);
    sub.path = lib.uuidv5(lib.ID_NS, `${ctx.path}/${name}`); sub.instanceSite = site; sub.generated = [];
    ctx.generated.push({ path: sub.path, doc: nd, pin: op.ref ?? { definition: sv.definition, digest: sv.digest }, vals, children: sub.generated });
  }
  const { failure } = runChecks(sub);
  if (failure) throw failure;
  // A shared child is evaluated as its own instance, every entry of the profile, then its outputs
  // at its use site (E1); a non-shared use merges the nested entries of its own key only.
  if (op.shared === true) {
    geometry(sub);
    outputs(sub, true);
  } else geometry(sub, ctx.key);
}
// Steps 5 and 6, the outputs and `meshDifference` of step 7 for resolved root values.
function evaluateRoot(doc, vals, holders, result, path, context) {
  const generated = [];
  const mirrored = context?.$mirrorX === true;
  const ctx = { path, generated, doc, context, mirrored, frames: mirrored ? [mirrorFrame('x', 0)] : [], E: evaluator(doc, vals, packagesOf(doc), context), site: '', repeatDepth: 0, repeatKeys: [], values: vals, uses: {}, holders, parts: new Map(), mixes: new Map(), fate: 'drawn', meshes: new Set(), baked: { children: [] }, within: '', placedElements: new Set() };
  const { checks: c, failure } = runChecks(ctx);
  result.checks = c;
  if (failure) throw failure;
  geometry(ctx);
  outputs(ctx);
  const cut = meshDifference(ctx.baked);
  if (cut) throw new Failure({ kind: 'evaluation', code: 'meshDifference', path: cut });
  result.uses = ctx.uses;
  result.children = ctx.generated;
  result.meshes = [...ctx.meshes].sort();
}

// `childValue` (value-resolution.md, Generated children): what each generated child in the file stores,
// against the values its use site gives.
function childValues(nodes, children) {
  const uriOf = (path) => own(own(nodes, path)?.attributes ?? {}, 'bsi::ifc::material')?.uri;
  // A slot value with the `values` it leaves out, at any depth.
  const whole = (v) => (!isPlainObject(v) || v.definition === undefined ? v
    : { ...v, values: isPlainObject(v.values ?? {}) ? Object.fromEntries(Object.entries(v.values ?? {}).map(([k, x]) => [k, whole(x)])) : v.values });
  const same = (stored, v) => {
    if (stored === undefined || v === undefined || v === null) return false;
    if (isPlainObject(v) && v.uri !== undefined) return isPlainObject(stored) && Object.keys(stored).join() === 'ref' && uriOf(stored.ref) === v.uri;
    if (!isPlainObject(v) || v.definition === undefined) return jcs(stored) === jcs(v);
    if (!isPlainObject(stored) || !Object.keys(stored).every((k) => ['definition', 'digest', 'values'].includes(k))) return false;
    return jcs(whole(stored)) === jcs(whole(v));
  };
  return children.flatMap(({ path, doc, pin, vals, children: below }) => {
    const n = own(nodes, path);
    if (n === undefined) return [];
    if (doc === undefined) return childValues(nodes, below); // an element, which stores no values
    const held = unwrap(n.attributes ?? {}); const dk = definitionKey(doc.id); const REF = `${PARAM}ref`;
    const keyOf = (id) => `${PARAM}${isSlot(doc.inputs[id]) ? 'slot' : 'value'}::${dk}::${id}`;
    const resolved = Object.fromEntries(Object.keys(doc.inputs).filter((id) => vals[id] !== null && vals[id] !== undefined).map((id) => [keyOf(id), vals[id]]));
    const ours = Object.keys(held).filter((k) => [`${PARAM}slot::${dk}::`, `${PARAM}value::${dk}::`].some((p) => k.startsWith(p)));
    const wrong = isDeepStrictEqual(held[REF], pin) ? [...new Set([...ours, ...Object.keys(resolved)])].filter((k) => !same(own(held, k), own(resolved, k))) : [REF];
    return [...wrong.map((attribute) => ({ kind: 'validation', code: 'childValue', node: path, attribute })), ...childValues(nodes, below)];
  });
}

// The inline tables that hold rows, by name.
const inlineTables = (doc) => sorted(doc.tables).filter((name) => doc.tables[name].rows).map((name) => ({ name, ...doc.tables[name] }));

// Value resolution of an occurrence (value-resolution.md), then evaluation.
const refOk = (r) => pinned(r) && Object.keys(r).length === 2;
// `ifcxparam::catalog` pins a package with both members, or with neither pins none.
const catalogOk = (v) => isPlainObject(v) && (Object.hasOwn(v, 'package') || Object.hasOwn(v, 'digest') ? PIN.test(v.package) && DIGEST.test(v.digest) : true);
// The load errors of the package a type node of `doc` pins (evaluation.md, Data packages).
const catalogLoad = (doc, { package: pin, digest }) => {
  const pkg = own(packages, pin);
  if (!pkg) return [{ code: 'unresolved' }];
  if (lib.digestOf(pkg) !== digest) return [{ code: 'pinMismatch' }];
  const alone = lib.packageErrors(pkg);
  return alone.length ? alone : lib.catalogErrors(pkg, doc);
};
// Whether a node within eight edges of the instance holds a key of ours: the edges of any other object are
// outside value resolution.
function oursNear(nodes, instance) {
  let level = new Set([instance]);
  for (let depth = 0; depth <= 8; depth++) {
    const found = [...level].map((name) => own(nodes, name)).filter(Boolean);
    if (found.some((n) => Object.keys(n.attributes || {}).some((k) => k.startsWith(PARAM)))) return true;
    level = new Set(found.flatMap((n) => Object.values(n.inherits || {})));
  }
  return false;
}
function runNodes(c) {
  const invalid = (code, node) => ({ kind: 'validation', code, node });
  const broken = new Set(); let occ;
  try { occ = compose(c.nodes, c.instance, 0, broken); } catch (e) {
    if (!(e instanceof TooDeep)) throw e;
    if (!oursNear(c.nodes, c.instance)) throw new Error('outside value resolution', { cause: e });
    return { status: 'notEvaluable', diagnostics: [invalid('limitInherits', c.instance)] };
  }
  const typeEdges = Object.entries(c.nodes[c.instance].inherits || {}).filter(([e]) => e.endsWith('Type'));
  const edges = [...[...broken].map((n) => invalid('inheritsMissing', n)), ...(typeEdges.length > 1 ? [invalid('typeAmbiguous', c.instance)] : [])];
  if (edges.length && (broken.size ? oursNear(c.nodes, c.instance) : Object.hasOwn(occ.attrs, `${PARAM}ref`) || occ.conflicts.some(([, k]) => k === `${PARAM}ref`))) return { status: 'notEvaluable', diagnostics: edges };
  const typeName = typeEdges[0]?.[1];
  const tc = typeName ? compose(c.nodes, typeName) : null;
  // Value, slot, row and catalog keys are inherited through the type node only; `ref` is read from
  // the occurrence's composed node.
  const REF = `${PARAM}ref`; const ROW = `${PARAM}row`; const CAT = `${PARAM}catalog`; const TYPE_NAME = 'bsi::ifc::prop::TypeName';
  const ref = occ.attrs[REF];
  const refConflicts = occ.conflicts.filter(([, k]) => k === REF);
  // Without a well-formed pin nothing else resolves: the `ref` conflicts, then valueType on the
  // holder unless a `ref` conflict names it or left no ref at all.
  if (ref === undefined && !refConflicts.length) unsupported('an occurrence with no ref anywhere in its composition is outside value resolution');
  if (!refOk(ref)) {
    const holder = occ.holder[REF];
    const covered = ref === undefined || refConflicts.some(([node]) => node === holder);
    return { status: 'notEvaluable', diagnostics: [...refConflicts.map(([node, attribute]) => ({ kind: 'validation', code: 'inheritsConflict', node, attribute })), ...(covered ? [] : [{ kind: 'validation', code: 'valueType', node: holder, attribute: REF }])] };
  }
  const pin = ref.definition;
  const doc = defOf(pin);
  const dk = definitionKey(doc.id);
  const PV = `${PARAM}value::${dk}::`; const PS = `${PARAM}slot::${dk}::`;
  const resolvedKey = (k) => [REF, ROW, CAT].includes(k) || k.startsWith(PV) || k.startsWith(PS);
  const keyOf = (id) => (isSlot(doc.inputs[id]) ? PS : PV) + id;
  const diags = [];
  const bad = new Set(); // JSON [node, attribute, pointer or path] of each diagnostic: at most one of each
  const diag = (node, attribute, code, extra = {}) => {
    const at = JSON.stringify([node, attribute, extra.pointer ?? extra.path ?? null]);
    if (!bad.has(at)) { diags.push({ kind: 'validation', code, node, attribute, ...extra }); bad.add(at); }
  };
  const conflicts = occ.conflicts.filter(([, k]) => resolvedKey(k));
  for (const [n, k] of conflicts) diag(n, k, 'inheritsConflict');
  // A key the type edge and another edge of the occurrence both supply: the occurrence reads it from
  // neither, while the type node is still checked on its own composed node.
  const unread = new Set(conflicts.filter(([n, k]) => n === c.instance && tc && Object.hasOwn(tc.attrs, k)).map(([, k]) => k));
  // Keys a conflict removed from the type node's composed node: not compared, no missingMaterial.
  const tcRemoved = new Set(tc ? tc.conflicts.map(([, k]) => k) : []);
  // Slot candidates (value-resolution.md, Slots and nested values) of a stored slot value.
  const checkSlot = (node, attribute, sv) => {
    const id = attribute.slice(PS.length); const cand = defOf(sv.definition);
    const whole = slotCandidateError(doc, id, cand); const bound = new Set(slotBindings(doc, id).map(([k]) => k));
    if (whole) diag(node, attribute, whole);
    for (const k of sorted(sv.values)) {
      const cinp = own(cand.inputs, k);
      if (bound.has(k)) diag(node, attribute, 'slotBound', { pointer: `/values/${k}` });
      const code = !cinp ? 'undeclaredKey' : storedError(cand, cinp, sv.values[k]);
      if (code) diag(node, attribute, code, { pointer: `/values/${k}` });
    }
  };
  // Stored values of `keys`, each reported on `at(k)`, the node that holds it; slot values that pass
  // also get their candidate checks.
  const checkKeys = (keys, at, override) => {
    for (const [k, v] of Object.entries(keys)) {
      const holder = at(k);
      if ((k === ROW && typeof v !== 'string') || (k === CAT && !catalogOk(v)) || (k === REF && !refOk(v))) { diag(holder, k, 'valueType'); continue; }
      if (override && (k === ROW || k === CAT)) { diag(holder, k, 'typeOverride'); continue; }
      const prefix = [PV, PS].find((x) => k.startsWith(x));
      if (!prefix) continue;
      const inp = own(doc.inputs, k.slice(prefix.length));
      if (!inp || (prefix === PS) !== isSlot(inp)) diag(holder, k, 'undeclaredKey');
      else if (v === null) diag(holder, k, 'nullValue');
      else {
        const e = storedError(doc, inp, v);
        if (e) diag(holder, k, e);
        else if (override && scopeOf(inp) === 'type') diag(holder, k, 'typeOverride');
        else if (prefix === PS) checkSlot(holder, k, v);
      }
    }
  };
  const tHolder = (k) => tc.holder[k];
  // The tables whose rows are known here, and the one that holds the type node's row.
  let tables = inlineTables(doc); let named = null; const open = new Set();
  const catalogTable = sorted(doc.tables).find((name) => doc.tables[name].catalog);
  // Checks the values a node resolves to against each table, but for one that compares a key with
  // another diagnostic, and none of them after a row code. An own value that fails its value test is for step 4.
  // A table in `open` checks the occurrence in place of the type node.
  const checkTables = (node, keys, vals) => {
    if (diags.some((d) => ['rowUnknown', 'rowAmbiguous', 'rowMismatch'].includes(d.code))) return;
    const firstOf = (t) => comparedInputs(doc, t).find((id) => Object.hasOwn(keys, PV + id));
    const checking = tables.filter((t) => {
      const by = comparedInputs(doc, t); const onType = node !== c.instance;
      if (!by.length || (onType ? open.has(t.name) : tc && firstOf(t) === undefined && !open.has(t.name))) return false;
      return !by.some((id) => testValue(doc.inputs[id], vals[id]) || diags.some((d) => d.attribute === PV + id && d.code !== 'rowNoMatch'));
    });
    // The values of another row than the named one, but for an input the type node leaves open.
    if (named && checking.includes(named.t)) {
      const onType = Object.fromEntries(Object.keys(doc.inputs).map((id) => [id, own(tc.attrs, PV + id)]));
      const differ = otherRowInputs(doc, named.t, named.row, vals, onType);
      for (const id of differ) diag(Object.hasOwn(keys, PV + id) ? node : tHolder(PV + id) ?? typeName, PV + id, 'rowMismatch');
      if (differ.length) return;
    }
    for (const t of checking) {
      const first = firstOf(t);
      if (!matchingRows(doc, t, vals).length) diag(node, first === undefined ? REF : PV + first, 'rowNoMatch', { path: `#/tables/${t.name}` });
    }
  };
  // Compares what a row writes on a type node, but for its values, with what the type node holds: its
  // name, the properties of its columns and its members of `ifcxparam::catalog`.
  const checkFields = (given) => {
    const wrong = new Set(diags.map((d) => d.attribute));
    if ([ROW, CAT].some((k) => wrong.has(k)) || diags.some((d) => d.code === 'rowMismatch')) return;
    const { columns = {}, accessories = {}, rows } = named?.t ?? {};
    const cells = named ? rows[named.row] : {}; const stored = tc.attrs[CAT] ?? {};
    if (named) {
      const compare = (k, v) => { const held = own(tc.attrs, k); if (held !== v && !isDeepStrictEqual(held, v)) diag(tHolder(k) ?? typeName, k, 'catalogField'); };
      compare(TYPE_NAME, named.row);
      // One of the two names is wrong, so nothing says that this is the row to compare with.
      if (Object.hasOwn(tc.attrs, TYPE_NAME) && tc.attrs[TYPE_NAME] !== named.row) return;
      for (const [id, s] of Object.entries(columns)) if (s.role === 'property') compare(s.property, si(own(cells, id)) ?? undefined);
    }
    const expected = Object.fromEntries(Object.entries(columns).filter(([id, s]) => ROLE_FIELD[s.role] && s.accessory === undefined && (own(cells, id) ?? null) !== null)
      .map(([id, s]) => [ROLE_FIELD[s.role], cells[id]]));
    const members = Object.values(ROLE_FIELD);
    // Which accessories are selected is known once the values are those of a product.
    if (!diags.some((d) => d.code === 'rowNoMatch') && !Object.values(accessories).some(({ input }) => wrong.has(PV + input))) {
      const { accessories: selected, missing } = selectedAccessories(doc, { accessories, columns }, cells, given, ROLE_FIELD);
      for (const input of missing) diag(tHolder(PV + input) ?? typeName, PV + input, 'accessoryNotOffered');
      if (!missing.length) members.push('accessories');
      if (Object.keys(selected).length) expected.accessories = selected;
    }
    for (const m of members) if (!isDeepStrictEqual(own(stored, m), own(expected, m))) diag(tHolder(CAT) ?? typeName, CAT, 'catalogField', { pointer: `/${m}` });
  };
  if (!tc && catalogTable) diag(c.instance, CAT, 'catalogMissing');
  if (tc) {
    checkKeys(tc.attrs, tHolder, false);
    // A pinned package that does not load is reported alone, as a slot's candidate is.
    const catalog = catalogOk(tc.attrs[CAT]) && Object.hasOwn(tc.attrs[CAT], 'package') ? tc.attrs[CAT] : null;
    const failing = catalog ? catalogLoad(doc, catalog) : [];
    if (failing.length) return { status: 'notEvaluable', diagnostics: failing.map(({ code, path }) => ({ kind: 'load', code, node: tHolder(CAT), attribute: CAT, ...(path === undefined ? {} : { path }) })) };
    // The tables a row is looked up in: the package the type node pins, or else the inline tables.
    // Row codes name the node that holds the key they report on.
    const products = catalog && { name: catalogTable, ...packages[catalog.package], mustMatchRow: doc.tables[catalogTable].mustMatchRow };
    const rowTables = products ? [products] : tables;
    if (products) tables = [...tables, products].sort((a, b) => (a.name < b.name ? -1 : 1));
    // With a catalog table the row is one of the package, which a type node without a pin leaves open.
    const unpinned = catalogTable && !products;
    if (unpinned && !tcRemoved.has(CAT)) diag(tHolder(CAT) ?? typeName, CAT, 'catalogMissing');
    const row = tc.attrs[ROW];
    if (typeof row === 'string' && !unpinned) {
      const holdersOfRow = rowTables.filter((t) => Object.hasOwn(t.rows, row));
      if (holdersOfRow.length === 1) named = { t: holdersOfRow[0], row };
      if (!holdersOfRow.length) diag(tHolder(ROW), ROW, 'rowUnknown');
      else if (holdersOfRow.length > 1) diag(tHolder(ROW), ROW, 'rowAmbiguous');
      else if (holdersOfRow[0].mustMatchRow === true) {
        const t = holdersOfRow[0];
        for (const [col, spec] of Object.entries(t.columns)) {
          const inp = own(doc.inputs, col); const key = PV + col;
          const has = Object.hasOwn(tc.attrs, key);
          if (spec.role !== 'input' || !inp || inp.type === 'material' || isSlot(inp) || (!has && tcRemoved.has(key))) continue;
          const cell = own(t.rows[row], col) ?? null;
          if (cell === null ? has : !(has && si(cell) === tc.attrs[key])) diag(tHolder(key) ?? typeName, key, 'rowMismatch');
        }
      }
    }
    for (const id of sorted(doc.inputs)) {
      const key = PV + id;
      if (!Object.hasOwn(tc.attrs, key) || isSlot(doc.inputs[id])) continue;
      const code = testValue(doc.inputs[id], tc.attrs[key]);
      if (code) diag(tHolder(key), key, code);
    }
    const typeValues = Object.fromEntries(Object.keys(doc.inputs).map((id) => [id, own(tc.attrs, PV + id)]));
    for (const t of tables) if (leavesOpen(doc, t, typeValues)) open.add(t.name);
    checkTables(typeName, tc.own, Object.fromEntries(Object.entries(doc.inputs).map(([id, inp]) => [id, own(tc.attrs, keyOf(id)) ?? literal(inp, inp.default)])));
    checkFields(typeValues);
  }
  checkKeys(occ.own, () => c.instance, !!tc);
  // A name of another edge that differs from the type node's conflicts with it, and an own one is an
  // override, unless the type node's is the wrong one.
  if (tc && Object.hasOwn(tc.attrs, TYPE_NAME) && !diags.some((d) => d.attribute === TYPE_NAME)) {
    const differs = (attrs) => Object.hasOwn(attrs, TYPE_NAME) && !isDeepStrictEqual(attrs[TYPE_NAME], tc.attrs[TYPE_NAME]);
    if (Object.values(c.nodes[c.instance].inherits).some((n) => differs(compose(c.nodes, n).attrs))) diag(c.instance, TYPE_NAME, 'inheritsConflict');
    if (differs(occ.own)) diag(c.instance, TYPE_NAME, 'typeOverride');
  }
  // An own `ref` that differs from the type node's is an override (V4).
  if (tc && Object.hasOwn(occ.own, REF) && refOk(tc.attrs[REF]) && !isDeepStrictEqual(occ.own[REF], tc.attrs[REF])) diag(c.instance, REF, 'typeOverride');
  // Resolution table: own key, key inherited from the type node, default. Without a type node, own
  // keys of every scope (V3).
  const vals = {}; const holders = {}; const ownTests = [];
  for (const id of sorted(doc.inputs)) {
    const inp = doc.inputs[id]; const key = keyOf(id);
    if (Object.hasOwn(occ.own, key) && (scopeOf(inp) === 'instance' || !tc)) {
      vals[id] = occ.own[key]; holders[id] = { node: c.instance, attribute: key }; ownTests.push(id);
    } else if (unread.has(key)) continue;
    else if (tc && Object.hasOwn(tc.attrs, key)) { vals[id] = tc.attrs[key]; holders[id] = { node: tHolder(key), attribute: key }; }
    else if (tcRemoved.has(key)) continue;
    else if (inp.type === 'material') diag(scopeOf(inp) === 'type' && typeName ? typeName : c.instance, key, 'missingMaterial');
    else vals[id] = literal(inp, inp.default);
  }
  checkTables(c.instance, occ.own, vals);
  if (diags.length) return { status: 'notEvaluable', diagnostics: diags };
  const result = evaluateInstance(doc, vals, ownTests, holders, c.instance);
  if (result.status === 'current') result.childValues = childValues(c.nodes, result.children);
  // The warning on an occurrence whose values make it another row than its type node's.
  if (named && result.status === 'current') {
    const rows = matchingRows(doc, named.t, vals);
    if (!rows.includes(named.row)) result.otherRow = { path: `#/tables/${named.t.name}`, row: rows[0] };
  }
  return result;
}
// Step 4 value tests of `tested` in id order, then steps 5, 6 and the outputs: the case outcome.
function evaluateInstance(doc, vals, tested, holders, path, context = {}) {
  const result = { values: hashValues(doc, vals) };
  try {
    for (const id of tested) {
      const code = testValue(doc.inputs[id], vals[id]);
      if (code) throw new Failure({ kind: 'evaluation', code, path: `#/inputs/${id}`, ...holders[id] });
    }
    evaluateRoot(doc, vals, holders, result, path, context);
  } catch (e) {
    if (e instanceof NotEvaluable) return { status: 'notEvaluable', diagnostics: [e.diagnostic] };
    if (e instanceof Failure) return { status: 'failed', diagnostic: e.diagnostic, ...result };
    throw e;
  }
  return { status: 'current', ...result };
}
// Why a flex case's value is no typed literal of its input: a list of {code, pointer?}, the pointer
// to a member of a slot value's `values`, each a literal of the candidate's input.
function refusals(doc, id, lit) {
  const inp = doc.inputs[id];
  const code = literalError(doc, inp.type, lit);
  if (code) return [{ code }];
  if (!isSlot(inp)) return [];
  if (storedError(doc, inp, lit)) return [{ code: 'valueType' }];
  return slotDefaultErrors(doc, id, defOf(lit.definition), lit);
}
// A flex case: no carrier; values over defaults, each tested whatever its scope. No node holds a
// value, so a diagnostic names its input id as `attribute` alone.
function runFlex(c) {
  const doc = defOf(c.definition);
  const vals = {}; const holders = {};
  const diagnostics = Object.entries(c.flex.values).flatMap(([k, lit]) => {
    const inp = own(doc.inputs, k);
    if (!inp) return [{ kind: 'validation', code: 'undeclaredKey', attribute: k }];
    if (isSlot(inp)) holders[k] = { attribute: k };
    return refusals(doc, k, lit).map((e) => ({ kind: 'validation', attribute: k, ...e }));
  });
  if (diagnostics.length) return { status: 'notEvaluable', diagnostics };
  for (const [id, inp] of Object.entries(doc.inputs)) vals[id] = literal(inp, Object.hasOwn(c.flex.values, id) ? c.flex.values[id] : inp.default);
  const bad = lib.contextErrors(doc, c.flex.context);
  if (bad.length) throw new Error(`the context ${bad} binds nothing`);
  return evaluateInstance(doc, vals, sorted(c.flex.values), holders, undefined, lib.flexContext(c.flex.context));
}

// A row case: the type node a writer writes from the row (spec-sketch.md, Expanding a type node). The digest
// of its definition is written as the zeros every pin of one has here.
function runRow(c) {
  const doc = defOf(c.definition); const { id, package: pin, values = {} } = c.row;
  const refused = Object.entries(values).flatMap(([k, lit]) => (own(doc.inputs, k) ? refusals(doc, k, lit) : [{ code: 'undeclaredKey' }]).map((e) => ({ kind: 'validation', attribute: k, ...e })));
  const pkg = pin && { doc: own(packages, pin), digest: c.row.digest };
  const failing = pin ? catalogLoad(doc, { package: pin, digest: c.row.digest }) : [];
  if (failing.length) return { status: 'notEvaluable', diagnostics: failing.map((e) => ({ kind: 'load', code: e.code, attribute: `${PARAM}catalog`, ...(e.path && { path: e.path }) })) };
  if (refused.length) return { status: 'notEvaluable', diagnostics: refused };
  const given = Object.fromEntries(Object.entries(values).map(([k, lit]) => [k, literal(doc.inputs[k], lit)]));
  const { diagnostics, attributes, values: all } = lib.expandRow({ doc, digest: `sha256-${'0'.repeat(64)}` }, id, given, pkg, (d) => own(defs, d));
  return diagnostics ? { status: 'notEvaluable', diagnostics } : { status: 'written', attributes, values: all };
}

// A slot `default` passes the carrier checks, which are load checks of its definition: its candidate fits
// the slot, and its `values` are literals of the candidate's inputs, held to the units of those inputs'
// own literals (types-numerics.md, Units of an input's literals).
for (const [pin, doc] of Object.entries(defs)) for (const [id, inp] of Object.entries(doc.inputs)) {
  const candidate = isSlot(inp) && inp.default && own(defs, inp.default.definition);
  if (candidate) ok(!refusals(doc, id, inp.default).length, `${pin} ${id}: the slot default passes the carrier checks`);
}

const ids = new Set();
// The members a case and its `expect` may have (evaluation.md, Vectors).
const CASE = { nodes: ['id', 'section', 'note', 'nodes', 'instance', 'expect'], flex: ['id', 'section', 'note', 'definition', 'flex', 'expect'], row: ['id', 'section', 'note', 'definition', 'row', 'expect'] };
const EXPECT = { current: ['status', 'values', 'uses', 'checks', 'otherRow', 'childValues', 'missingMaterials'], failed: ['status', 'diagnostic', 'values', 'checks'], notEvaluable: ['status', 'diagnostics'], written: ['status', 'attributes', 'values'] };
const REQUIRED = { current: (e) => e.values !== undefined, failed: (e) => isPlainObject(e.diagnostic), notEvaluable: (e) => Array.isArray(e.diagnostics), written: (e) => isPlainObject(e.attributes) };
const DIAG = ['kind', 'code', 'path', 'at', 'check', 'node', 'attribute', 'pointer'];
const only = (o, allowed) => isPlainObject(o) && Object.keys(o).every((k) => allowed.includes(k));
const sameSet = (a, b) => isDeepStrictEqual(a.map(jcs).sort(), b.map(jcs).sort());
for (const c of bundle.cases) {
  const name = `case ${c.id}`;
  ok(!ids.has(c.id), `${name}: duplicate id`); ids.add(c.id);
  const [file, anchor] = String(c.section).split('#');
  ok(anchors(file).has(anchor), `${name}: section ${c.section} names no heading`);
  const shape = c.nodes !== undefined ? 'nodes' : c.row !== undefined ? 'row' : 'flex';
  const formed = {
    nodes: () => c.instance !== undefined,
    flex: () => c.definition !== undefined && only(c.flex, ['values', 'context']),
    row: () => c.definition !== undefined && only(c.row, ['id', 'package', 'digest', 'values']) && typeof c.row.id === 'string' && (c.row.package === undefined) === (c.row.digest === undefined),
  };
  if (!ok(only(c, CASE[shape]) && formed[shape](), `${name}: members ${Object.keys(c)} do not form one subject`)) continue;
  const ds = c.expect?.diagnostic ? [c.expect.diagnostic] : Array.isArray(c.expect?.diagnostics) ? c.expect.diagnostics : c.expect?.childValues ?? [];
  const wellFormed = (shape === 'row' ? ['written', 'notEvaluable'] : ['current', 'failed', 'notEvaluable']).includes(c.expect?.status) && typeof c.expect?.status === 'string' && only(c.expect, Object.hasOwn(EXPECT, c.expect.status) ? EXPECT[c.expect.status] : []) && (Object.hasOwn(REQUIRED, c.expect.status) && REQUIRED[c.expect.status](c.expect)) && ds.every((d) => only(d, DIAG));
  if (!ok(wellFormed, `${name}: expect has unknown or missing members`)) continue;
  // `unsupported` is in the registry but is no expected outcome: a case that meets it does not pass.
  for (const d of ds) if (d.code !== undefined) ok(CODES.has(d.code) && d.code !== 'unsupported', `${name}: code ${d.code} is ${MARKER_REASONS.has(d.code) ? 'a marker reason, which no diagnostic carries' : 'not an expected code of error-codes.md'}`);
  let got; let want;
  try { want = unwrap(c.expect); got = { nodes: runNodes, flex: runFlex, row: runRow }[shape](c); } catch (e) {
    ok(false, `${name}: ${e instanceof Unsupported ? 'unsupported: ' : ''}${e.message}`); continue;
  }
  if (!ok(got.status === want.status, `${name}: expected ${want.status}, got ${got.status} ${jcs(got.diagnostic ?? got.diagnostics ?? null)}`)) continue;
  if (want.status === 'notEvaluable') { ok(sameSet(got.diagnostics, want.diagnostics), `${name}: diagnostics ${jcs(got.diagnostics)}`); continue; }
  if (want.status === 'written') ok(isDeepStrictEqual(got.attributes, want.attributes), `${name}: attributes ${jcs(got.attributes)}`);
  if (want.status === 'failed') ok(isDeepStrictEqual(got.diagnostic, want.diagnostic), `${name}: diagnostic ${jcs(got.diagnostic)}`);
  if (want.status === 'current' || want.values !== undefined) ok(isDeepStrictEqual(got.values, want.values), `${name}: values ${jcs(got.values)}`);
  if (want.status === 'current') ok(isDeepStrictEqual(got.uses, want.uses ?? {}), `${name}: uses ${jcs(got.uses)}`);
  if (want.status === 'current') ok(isDeepStrictEqual(got.otherRow, want.otherRow), `${name}: otherRow ${jcs(got.otherRow ?? null)}`);
  if (want.status === 'current') ok(sameSet(got.childValues ?? [], want.childValues ?? []), `${name}: childValues ${jcs(got.childValues ?? [])}`);
  if (want.missingMaterials !== undefined) ok(shape === 'nodes' && sameSet(lib.missingMaterials(c.nodes), want.missingMaterials), `${name}: missingMaterials ${jcs(lib.missingMaterials(c.nodes ?? {}))}`);
  if (want.checks !== undefined) ok(isDeepStrictEqual(got.checks, want.checks), `${name}: checks ${jcs(got.checks)}`);
}

// What a writer gives from a row passes the checks of value resolution: each row that the `row` cases can
// expand, with the values of the case, and with the inputs that select an accessory all true and all false.
const wrap = (x) => (typeof x === 'number' && !Number.isSafeInteger(x) ? { real: String(x) } : Array.isArray(x) ? x.map(wrap)
  : isPlainObject(x) ? Object.fromEntries(Object.entries(x).map(([k, v]) => [k, wrap(v)])) : x);
// What the occurrence leaves at a default that no row has is no fault of the type node.
const OF_ROW = new Set(['catalogField', 'accessoryNotOffered', 'rowUnknown', 'rowAmbiguous', 'rowMismatch', 'rowNoMatch', 'valueType', 'undeclaredKey', 'typeOverride']);
let expanded = 0;
for (const { definition, row: { id: _, values: given = {}, ...pin } } of bundle.cases.filter((c) => c.row)) {
  const doc = defOf(definition); const pkg = own(packages, pin.package);
  const selecting = Object.values(pkg?.accessories ?? {}).map(({ input }) => input);
  for (const id of new Set(pkg ? Object.keys(pkg.rows) : inlineTables(doc).flatMap((t) => Object.keys(t.rows)))) {
    for (const values of [given, ...(selecting.length ? [true, false].map((v) => Object.fromEntries(selecting.map((k) => [k, v]))) : [])]) {
      const { status, attributes } = runRow({ definition, row: { id, ...pin, values } });
      if (status !== 'written') continue;
      let got; try { got = runNodes({ instance: 'occ', nodes: { type: { attributes: wrap(attributes) }, occ: { attributes: {}, inherits: { aType: 'type' } } } }); } catch (e) {
        // A slot value whose candidate is not in the file.
        if (e instanceof Unsupported) continue;
        throw e;
      }
      expanded++;
      const wrong = (got.diagnostics ?? []).filter((d) => d.node === 'type' && OF_ROW.has(d.code));
      ok(!wrong.length, `row ${id} of ${pin.package ?? definition}: the type node written from it passes: ${jcs(wrong)}`);
    }
  }
}
ok(expanded > 40, `the rows of the vectors give type nodes to check: ${expanded}`);

// The lists of supplied meshes in hashes.json. Its documents are canonical and name each other by
// digest; those a case reads, and its meshes, stand in for the ones of this file.
const hashes = JSON.parse(readFileSync(resolve(dirname(VECTORS), 'hashes.json'), 'utf8'));
for (const { digest, bytes } of hashes.meshes) if (bytes !== undefined) { PINS.add(digest); MESHES[digest] = bytes; }
const listing = hashes.dependencies.filter((c) => c.dependencies.meshes);
ok(listing.some((c) => Object.keys(c.dependencies.uses).length), 'hashes.json: a dependencies case lists supplied meshes and has a use');
// The document of `digest`, with every definition a pin in it names, at any depth, put in `defs`.
const withPins = (digest) => {
  const doc = JSON.parse(hashes.documents.find((c) => c.digest === digest).text);
  defs[`${doc.id}@${doc.version}`] = doc;
  JSON.stringify(doc, (_, x) => { if (typeof x?.definition === 'string' && x.digest) withPins(x.digest); return x; });
  return doc;
};
for (const { name, source, dependencies: { definition, meshes } } of listing) {
  const root = withPins(definition);
  const { given, preimage, bakeProfile = preimage.bakeProfile } = hashes.sourceHash.find((c) => c.name === source);
  PROFILE = ['Body', ...bakeProfile.representations];
  const vals = Object.fromEntries(Object.entries(root.inputs).map(([id, inp]) => [id, own(given, id) ?? literal(inp, inp.default)]));
  const got = evaluateInstance(root, vals, [], {});
  ok(got.status === 'current' && isDeepStrictEqual(got.meshes, meshes), `hashes.json dependencies "${name}": meshes ${jcs(got.meshes ?? got)}`);
}
// Curve cases from records.json: sweep tolerance, placed and rounded point comparisons.
const records = JSON.parse(readFileSync(resolve(dirname(VECTORS), 'records.json'), 'utf8'));
PROFILE = ['FootPrint', 'Annotation'];
for (const c of records.curves ?? []) {
  if (c.load) continue;
  const doc = lower(c.document).doc;
  const got = evaluateInstance(doc, {}, [], {});
  if (c.code) {
    ok(got.status === 'failed' && got.diagnostic?.code === c.code && got.diagnostic?.path === c.path,
      `records.json curve "${c.id}": expected ${c.code} at ${c.path}, got ${jcs(got)}`);
  } else {
    ok(got.status === 'current', `records.json curve "${c.id}": expected current, got ${jcs(got)}`);
  }
}
// Frame depth boundary (64 accepted, 65 refused with limitFrames) on groups and mirror planes.
{
  const nestAt = (n, inner) => {
    let op = inner;
    for (let i = 0; i < n; i++) op = { op: 'group', at: { origin: ['= 0 m', '= 0 m'] }, ops: [op] };
    return op;
  };
  const lineOp = { id: 'edge', op: 'line', style: 'frame', class: 'cut', from: ['= 0 m', '= 0 m'], to: ['= 1 m', '= 0 m'] };
  const planDoc = (ops) => lower({
    form: 'source', kind: 'definition', id: 'example.org/test/frames', version: '1.0.0',
    language: 'ifcx-param/1.1', class: 'IfcDoor', inputs: {},
    representations: [{ identifier: 'FootPrint', targetView: 'PLAN_VIEW', ops }],
  }).doc;
  const g64 = evaluateInstance(planDoc([nestAt(64, lineOp)]), {}, [], {});
  const g65 = evaluateInstance(planDoc([nestAt(65, lineOp)]), {}, [], {});
  const m64 = evaluateInstance(planDoc([lineOp, nestAt(63, { op: 'mirror', plane: { x: '= 1 m' }, of: ['edge'] })]), {}, [], {});
  const m65 = evaluateInstance(planDoc([lineOp, nestAt(64, { op: 'mirror', plane: { x: '= 1 m' }, of: ['edge'] })]), {}, [], {});
  ok(g64.status === 'current', `64 frames accepted, got ${jcs(g64)}`);
  ok(g65.status === 'failed' && isDeepStrictEqual(g65.diagnostic, { kind: 'evaluation', code: 'limitFrames' }), `65 frames refused, got ${jcs(g65)}`);
  ok(m64.status === 'current', `63 groups + mirror accepted, got ${jcs(m64)}`);
  ok(m65.status === 'failed' && isDeepStrictEqual(m65.diagnostic, { kind: 'evaluation', code: 'limitFrames' }), `64 groups + mirror refused, got ${jcs(m65)}`);
}
console.log(`${checks} checks, ${failures} failures, ${bundle.cases.length} cases`);
process.exit(failures ? 1 : 0);
