/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// Runs the value resolution and evaluation order vectors (spec/evaluation.md, Vectors).
// Usage: node tools/check-resolution.mjs <examples dir> <vectors file>
// 1. Every definition passes the source schema, lowers with the example lowering, and the result
//    passes the canonical schema.
// 2. Every case id is unique, every `section` names a heading of a spec file, and every code in an
//    expected diagnostic is in error-codes.md.
// 3. Every case runs through a resolver written from value-resolution.md and evaluation.md, on top
//    of the example evaluator, and gives exactly its `expect`.
// It covers the ops the vectors use (block, extrude of a rectangle or circle, group, switch,
// repeat, use) and inline tables; anything else is reported as unsupported. Exits 1 on any failure.
import { readFileSync } from 'node:fs';
import { resolve, dirname } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { isDeepStrictEqual } from 'node:util';
import { load } from './schemas.mjs';

const [EX, VECTORS] = process.argv.slice(2);
if (!EX || !VECTORS) { console.error('usage: node tools/check-resolution.mjs <examples dir> <vectors file>'); process.exit(2); }
const lib = await import(pathToFileURL(resolve(EX, 'tools/lib.mjs')).href);
const { lower, definitionKey, evaluator, EvaluationError, si, decimalToDouble, rangeStepError, propExpr, isPlainObject, own, PARAM, VALUE_TYPES, jcs } = lib;
const { validate } = load();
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
const CODES = new Set([...readFileSync(resolve(SPEC, 'error-codes.md'), 'utf8').matchAll(/^\| `([a-z][A-Za-z0-9]*)` \|/gm)].map((m) => m[1]));

ok(bundle.format === 'ifcx-param-resolution-vectors/1', 'format is ifcx-param-resolution-vectors/1');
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
  for (const [id, m] of Object.entries(kept)) Object.assign(defs[pin].inputs[id], m);
  ok(validate(defs[pin]), `${pin} lowered: canonical schema: ${JSON.stringify(validate.errors?.slice(0, 2))}`);
}

// A diagnostic, a status outcome or an unsupported construct ends a case run.
class Failure { constructor(d) { this.diagnostic = d; } }
class Unsupported extends Error {}
const unsupported = (what) => { throw new Unsupported(what); };
const sorted = (o) => Object.keys(o || {}).sort();
const PROFILE = ['Body'];
// {"real": "<decimal>"} to its double, anywhere in a value.
const unwrap = (x) => {
  if (Array.isArray(x)) return x.map(unwrap);
  if (!isPlainObject(x)) return x;
  const k = Object.keys(x);
  if (k.length === 1 && k[0] === 'real' && typeof x.real === 'string') return decimalToDouble(x.real);
  return Object.fromEntries(Object.entries(x).map(([a, b]) => [a, unwrap(b)]));
};
const isSlot = (inp) => isPlainObject(inp.type) && inp.type.slot !== undefined;
const scopeOf = (inp) => inp.scope ?? 'type';

// Stored forms (value-resolution.md, Stored values): a diagnostic code or null.
const PIN = /^[a-z0-9.-]+(\/[a-z0-9][a-z0-9-]*)+@[^@\s]+$/; const DIGEST = /^sha256-[0-9a-f]{64}$/;
function storedError(doc, inp, v) {
  const t = inp.type;
  const vt = (good) => (good ? null : 'valueType');
  if (v === null) return 'valueType';
  if (typeof t === 'string' && own(VALUE_TYPES, t)?.dim) return vt(typeof v === 'number');
  if (t === 'integer') return vt(Number.isSafeInteger(v));
  if (t === 'boolean') return vt(typeof v === 'boolean');
  if (t === 'string') return vt(typeof v === 'string');
  if (t === 'material') return vt(isPlainObject(v) && isDeepStrictEqual(Object.keys(v), ['ref']) && typeof v.ref === 'string');
  if (isPlainObject(t) && t.enum !== undefined) {
    if (typeof v !== 'string') return 'valueType';
    return doc.enums[t.enum].some((m) => m.id === v) ? null : 'enumMember';
  }
  if (isSlot(inp)) {
    return vt(isPlainObject(v) && Object.keys(v).every((k) => ['definition', 'digest', 'values'].includes(k))
      && PIN.test(v.definition) && DIGEST.test(v.digest) && (v.values === undefined || isPlainObject(v.values)));
  }
  return unsupported(`input type ${JSON.stringify(t)}`);
}
// Range, step and allowed (value-resolution.md): a code or null.
const testValue = (inp, v) => (typeof v === 'number' ? rangeStepError(inp, v) : null);
const defOf = (pin) => own(defs, pin) || unsupported(`unresolved ${pin}`);
// A default or typed literal as an evaluation value.
const literal = (inp, lit) => {
  if (lit === undefined) return null;
  if (inp.type === 'material') return unsupported('material default without a key');
  if (isSlot(inp)) return { ...lit, values: Object.fromEntries(Object.entries(lit.values || {}).map(([k, v]) => [k, si(v)])) };
  return si(lit);
};
// The sourceHash `values` form of resolved values.
const hashValues = (doc, vals) => Object.fromEntries(Object.entries(doc.inputs).map(([id, inp]) => {
  const v = vals[id];
  if (v === null) return [id, null];
  if (inp.type === 'material') return [id, v.ref];
  if (isSlot(inp)) return [id, { definition: v.definition.split('@')[0], values: v.values || {} }];
  return [id, v];
}));

// Composition (value-resolution.md): own attributes, inherited ones by supplying node, conflicts.
function compose(nodes, name, depth = 0) {
  const n = own(nodes, name);
  if (!n || depth > 8) unsupported(`node ${name}`);
  const ownAttrs = unwrap(n.attributes || {}); const inherited = {}; const from = {}; const conflicts = new Set();
  for (const target of Object.values(n.inherits || {})) {
    for (const [k, v] of Object.entries(compose(nodes, target, depth + 1).attrs)) {
      if (Object.hasOwn(inherited, k)) conflicts.add(k); else { inherited[k] = v; from[k] = target; }
    }
  }
  return { own: ownAttrs, inherited, from, conflicts, attrs: { ...inherited, ...ownAttrs } };
}

// Step 6 and the outputs, in the canonical order (evaluation.md). ctx: {doc, E, site, locals,
// repeatKeys, values, uses, holders}.
const STRUCTURAL = new Set(['id', 'op', 'of', 'emit', 'part', 'kind', 'when', 'label', 'description', 'ref', 'slot', 'shared', 'index', 'keyKind', 'max', 'class', 'style', 'closed']);
const fp = (ctx, ptr) => `${ctx.site}#${ptr}`;
function evalAt(ctx, node, ptr) {
  try { return ctx.E.evWith(Object.fromEntries(ctx.locals), node); } catch (e) {
    if (!(e instanceof EvaluationError)) throw e;
    if (!e.code) unsupported(`evaluation error without a code: ${e.message}`);
    const d = { kind: 'evaluation', code: e.code, path: fp(ctx, e.path ?? ptr) };
    if (e.path) d.at = fp(ctx, ptr);
    throw new Failure(d);
  }
}
const fail = (ctx, code, ptr) => { throw new Failure({ kind: 'evaluation', code, path: fp(ctx, ptr) }); };
function evalFrame(ctx, at, ptr) {
  if (!isPlainObject(at) || at.op !== undefined) return evalAt(ctx, at, ptr);
  const f = {};
  for (const m of sorted(at)) {
    f[m] = evalAt(ctx, at[m], `${ptr}/${m}`);
    if ((m === 'axis' || m === 'refDirection') && f[m].every((c) => c === 0)) fail(ctx, 'frameAxis', `${ptr}/${m}`);
  }
  if (f.axis && f.refDirection && f.axis.reduce((s, c, i) => s + c * f.refDirection[i], 0) !== 0) fail(ctx, 'frameAxis', `${ptr}/refDirection`);
  return f;
}
const walkBody = (ctx, body, ptr) => (Array.isArray(body) ? body.forEach((op, k) => walkOp(ctx, op, `${ptr}/${k}`)) : walkOp(ctx, body, ptr));
function walkOp(ctx, op, ptr) {
  if (op.when !== undefined && !evalAt(ctx, op.when, `${ptr}/when`)) return;
  if (op.op === 'repeat') {
    const count = evalAt(ctx, op.count, `${ptr}/count`);
    if (!Number.isSafeInteger(count) || count < 0 || count > op.max) fail(ctx, 'repeatCount', `${ptr}/count`);
    const keys = new Set();
    for (let i = 0; i < count; i++) {
      const sub = { ...ctx, locals: new Map(ctx.locals).set(op.index, i) };
      if (op.key !== undefined) {
        const k = evalAt(sub, op.key, `${ptr}/key`);
        if (typeof k !== 'string' || !/^[A-Za-z0-9_.-]{1,64}$/u.test(k)) fail(ctx, 'malformedKey', `${ptr}/key`);
        if (keys.has(k)) fail(ctx, 'duplicateKey', `${ptr}/key`);
        keys.add(k); sub.repeatKeys = [...ctx.repeatKeys, k];
      }
      walkBody(sub, op.body, `${ptr}/body`);
    }
    return;
  }
  if (op.op === 'switch') {
    const on = evalAt(ctx, op.on, `${ptr}/on`);
    if (Object.hasOwn(op.cases, on)) walkBody(ctx, op.cases[on], `${ptr}/cases/${on}`);
    return;
  }
  if (op.op === 'use') return expandUse(ctx, op, ptr);
  if (!['block', 'extrude', 'group', 'rectangle', 'rectangleHollow', 'circle', 'circleHollow', 'mesh'].includes(op.op)) unsupported(`op ${op.op}`);
  const v = {};
  for (const m of sorted(op).filter((k) => !STRUCTURAL.has(k))) {
    const p = `${ptr}/${m}`;
    if (m === 'material') unsupported('material member');
    else if (m === 'profile') walkOp(ctx, op.profile, p);
    else if (m === 'ops') op.ops.forEach((o, k) => walkOp(ctx, o, `${p}/${k}`));
    else if (m === 'at') evalFrame(ctx, op.at, p);
    else {
      v[m] = evalAt(ctx, op[m], p);
      if (op.op === 'block' && !(v[m][0] < v[m][1])) fail(ctx, 'interval', p);
      if (op.op !== 'block' && ['x', 'y', 'radius', 'depth'].includes(m) && !(v[m] > 0)) fail(ctx, 'nonPositiveSize', p);
      if (m === 'digest' && !(typeof v[m] === 'string' && DIGEST.test(v[m]))) fail(ctx, 'meshDigest', p);
    }
  }
  if (op.op === 'rectangleHollow' && !(v.wall < Math.min(v.x, v.y) / 2)) fail(ctx, 'hollowWall', `${ptr}/wall`);
  if (op.op === 'circleHollow' && !(v.wall < v.radius)) fail(ctx, 'hollowWall', `${ptr}/wall`);
}
// The first check of `doc` in id order that fails with severity error: a Failure. All are computed.
function runChecks(ctx) {
  const out = {}; let first = null;
  for (const id of sorted(ctx.doc.checks)) {
    const c = ctx.doc.checks[id]; let r;
    try { r = ctx.E.ev(c.expr); } catch (e) { if (!(e instanceof EvaluationError)) throw e; r = null; }
    out[id] = r === true ? 'pass' : 'fail';
    if (first === null && r !== true && (r === null || c.severity === 'error')) first = id;
  }
  return { checks: out, failure: first === null ? null : new Failure({ kind: 'evaluation', check: fp(ctx, `/checks/${first}`) }) };
}
function geometry(ctx) {
  ctx.doc.representations.forEach((rep, ri) => {
    if (!PROFILE.includes(rep.identifier)) return;
    const base = `/representations/${ri}`;
    if (rep.when !== undefined && !evalAt(ctx, rep.when, `${base}/when`)) return;
    rep.ops.forEach((op, j) => walkOp(ctx, op, `${base}/ops/${j}`));
  });
}
function outputs(ctx) {
  for (const id of sorted(ctx.doc.interface?.ports)) {
    const p = ctx.doc.interface.ports[id]; const base = `/interface/ports/${id}`;
    if (p.when !== undefined && !evalAt(ctx, p.when, `${base}/when`)) continue;
    for (const m of sorted(p).filter((k) => !['when', 'domain', 'flow', 'system', 'label', 'description'].includes(k))) {
      const v = m === 'frame' ? evalFrame(ctx, p.frame, `${base}/frame`) : evalAt(ctx, p[m], `${base}/${m}`);
      if (m === 'phases' && v < 1) fail(ctx, 'portPhases', `${base}/phases`);
    }
  }
  for (const k of sorted(ctx.doc.properties)) evalAt(ctx, propExpr(ctx.doc.properties[k]), `/properties/${k}`);
  for (const k of sorted(ctx.doc.ifc?.occurrence).filter((a) => a !== 'label' && a !== 'description')) evalAt(ctx, ctx.doc.ifc.occurrence[k], `/ifc/occurrence/${k}`);
}
// A use op: `at`, bindings in id order, nested value tests in id order, nested checks, nested geometry.
function expandUse(ctx, op, ptr) {
  if (op.at !== undefined) evalFrame(ctx, op.at, `${ptr}/at`);
  const site = `${ctx.site ? ctx.site + '/' : ''}${op.id}${ctx.repeatKeys.map((k) => ':' + k).join('')}`;
  let pin; let sv = null; let holder = null;
  if (op.ref) pin = op.ref.definition;
  else {
    sv = ctx.values[op.slot];
    if (sv === null) fail(ctx, 'unsetInput', `${ptr}/slot`);
    pin = sv.definition; holder = ctx.holders[op.slot];
  }
  const nd = defOf(pin);
  const bound = {};
  for (const k of sorted(op.values)) bound[k] = evalAt(ctx, op.values[k], `${ptr}/values/${k}`);
  const vals = {}; const tests = {};
  for (const [id, inp] of Object.entries(nd.inputs)) {
    if (Object.hasOwn(bound, id)) { vals[id] = bound[id]; tests[id] = { at: fp(ctx, `${ptr}/values/${id}`) }; }
    else if (sv && Object.hasOwn(sv.values || {}, id)) {
      if (holder) { vals[id] = sv.values[id]; tests[id] = { node: holder.node, attribute: holder.attribute, pointer: `/values/${id}` }; }
      else { vals[id] = literal(inp, sv.values[id]); tests[id] = { at: fp(ctx, `/inputs/${op.slot}/default/values/${id}`) }; }
    } else vals[id] = literal(inp, inp.default);
  }
  for (const id of sorted(tests)) {
    const code = testValue(nd.inputs[id], vals[id]);
    if (code) throw new Failure({ kind: 'evaluation', code, path: `${site}#/inputs/${id}`, ...tests[id] });
  }
  ctx.uses[site] = hashValues(nd, vals);
  const sub = { doc: nd, E: evaluator(nd, vals), site, locals: new Map(), repeatKeys: [], values: vals, uses: ctx.uses, holders: {} };
  const { failure } = runChecks(sub);
  if (failure) throw failure;
  geometry(sub);
}
// Steps 5, 6 and the outputs for resolved root values.
function evaluateRoot(doc, vals, holders, result) {
  const ctx = { doc, E: evaluator(doc, vals), site: '', locals: new Map(), repeatKeys: [], values: vals, uses: {}, holders };
  const { checks: c, failure } = runChecks(ctx);
  result.checks = c;
  if (failure) throw failure;
  geometry(ctx);
  outputs(ctx);
  result.uses = ctx.uses;
}

// Value resolution of an occurrence (value-resolution.md), then evaluation.
function runNodes(c) {
  const occ = compose(c.nodes, c.instance);
  const typeEdges = Object.entries(c.nodes[c.instance].inherits || {}).filter(([e]) => e.endsWith('Type'));
  if (typeEdges.length > 1) unsupported('two *Type edges');
  const typeName = typeEdges[0]?.[1];
  const tc = typeName ? compose(c.nodes, typeName) : null;
  // Inherited resolved keys come through the type node only; the node that holds each one.
  const inh = tc ? tc.attrs : {};
  const holderOf = (k) => (Object.hasOwn(tc.own, k) ? typeName : tc.from[k]);
  const ownRef = Object.hasOwn(occ.own, 'ifcxparam::ref'); const ref = ownRef ? occ.own['ifcxparam::ref'] : inh['ifcxparam::ref'];
  if (!(isPlainObject(ref) && isDeepStrictEqual(Object.keys(ref).sort(), ['definition', 'digest']) && PIN.test(ref.definition) && DIGEST.test(ref.digest))) {
    return { status: 'notEvaluable', diagnostics: [{ kind: 'validation', code: 'valueType', node: ownRef || !tc ? c.instance : holderOf('ifcxparam::ref'), attribute: 'ifcxparam::ref' }] };
  }
  const pin = ref.definition;
  const doc = defOf(pin);
  const dk = definitionKey(doc.id);
  const PV = `${PARAM}value::${dk}::`; const PS = `${PARAM}slot::${dk}::`;
  const resolvedKey = (k) => ['ref', 'row', 'catalog'].some((m) => k === PARAM + m) || k.startsWith(PV) || k.startsWith(PS);
  const keyOf = (id) => (isSlot(doc.inputs[id]) ? PS : PV) + id;
  const diags = [];
  const bad = new Set(); // `${node} ${key}` of keys with a diagnostic
  const diag = (node, attribute, code, extra = {}) => { diags.push({ kind: 'validation', code, node, attribute, ...extra }); bad.add(`${node} ${attribute}`); };
  // `keys`: the node's own keys, or for the type node its composed ones, each on `at(k)`, its holder.
  const checkNode = (name, comp, keys, at, override) => {
    for (const k of [...comp.conflicts].filter(resolvedKey)) diag(name, k, 'inheritsConflict');
    for (const [k, v] of Object.entries(keys)) {
      const holder = at(k);
      const prefix = [PV, PS].find((x) => k.startsWith(x));
      if (!prefix) continue;
      const inp = own(doc.inputs, k.slice(prefix.length));
      if (!inp || (prefix === PS) !== isSlot(inp)) diag(holder, k, 'undeclaredKey');
      else if (v === null) diag(holder, k, 'nullValue');
      else { const e = storedError(doc, inp, v); if (e) diag(holder, k, e); else if (override && scopeOf(inp) === 'type') diag(holder, k, 'typeOverride'); }
    }
  };
  if (tc) {
    checkNode(typeName, tc, tc.attrs, holderOf, false);
    // Rows: inline tables only.
    const row = tc.attrs['ifcxparam::row'];
    const catalog = tc.attrs['ifcxparam::catalog'];
    if (catalog !== undefined && !isPlainObject(catalog)) diag(holderOf('ifcxparam::catalog'), 'ifcxparam::catalog', 'valueType');
    if (row !== undefined && typeof row !== 'string') diag(holderOf('ifcxparam::row'), 'ifcxparam::row', 'valueType');
    else if (row !== undefined) {
      if (catalog?.package) unsupported('catalog package rows');
      const holdersOfRow = Object.values(doc.tables || {}).filter((t) => t.rows && Object.hasOwn(t.rows, row));
      if (!holdersOfRow.length) diag(typeName, 'ifcxparam::row', 'rowUnknown');
      else if (holdersOfRow.length > 1) diag(typeName, 'ifcxparam::row', 'rowAmbiguous');
      else if (holdersOfRow[0].mustMatchRow === true) {
        const t = holdersOfRow[0];
        for (const [col, spec] of Object.entries(t.columns)) {
          const inp = own(doc.inputs, col);
          if (spec.role !== 'input' || !inp || inp.type === 'material' || isSlot(inp) || bad.has(`${holderOf(PV + col)} ${PV + col}`)) continue;
          const cell = own(t.rows[row], col) ?? null; const key = PV + col; const has = Object.hasOwn(tc.attrs, key);
          if (cell === null ? has : !(has && si(cell) === tc.attrs[key])) diag(typeName, key, 'rowMismatch');
        }
      }
    }
    for (const id of sorted(doc.inputs)) {
      const key = PV + id;
      if (!Object.hasOwn(tc.attrs, key) || bad.has(`${holderOf(key)} ${key}`) || isSlot(doc.inputs[id])) continue;
      const code = testValue(doc.inputs[id], tc.attrs[key]);
      if (code) diag(holderOf(key), key, code);
    }
  }
  checkNode(c.instance, occ, occ.own, () => c.instance, !!tc);
  // Resolution table: own key, inherited key, default. Without a type node, own keys of every scope (V3).
  const vals = {}; const holders = {}; const ownTests = [];
  for (const id of sorted(doc.inputs)) {
    const inp = doc.inputs[id]; const key = keyOf(id);
    if (Object.hasOwn(occ.own, key) && (scopeOf(inp) === 'instance' || !tc)) {
      vals[id] = occ.own[key]; holders[id] = { node: c.instance, attribute: key }; ownTests.push(id);
    } else if (Object.hasOwn(inh, key)) { vals[id] = inh[key]; holders[id] = { node: holderOf(key), attribute: key }; }
    else if (inp.type === 'material') diag(scopeOf(inp) === 'type' && typeName ? typeName : c.instance, key, 'missingMaterial');
    else vals[id] = literal(inp, inp.default);
  }
  // Slot candidates, on the node that holds the slot value.
  const slotUses = [];
  const findUses = (x) => { if (Array.isArray(x)) x.forEach(findUses); else if (isPlainObject(x)) { if (x.op === 'use' && x.slot) slotUses.push(x); Object.values(x).forEach(findUses); } };
  findUses(doc.representations);
  for (const id of sorted(doc.inputs).filter((i) => isSlot(doc.inputs[i]) && holders[i] && !bad.has(`${holders[i].node} ${holders[i].attribute}`))) {
    const sv = vals[id]; const { node, attribute } = holders[id]; const slot = doc.inputs[id].type.slot;
    const cand = defOf(sv.definition);
    if (cand.class !== slot.class) diag(node, attribute, 'slotClass');
    const req = slot.requires || {};
    if (Object.entries(req.inputs || {}).some(([r, t]) => !isDeepStrictEqual(own(cand.inputs, r)?.type, t))
      || (req.ports || []).some((p) => !own(cand.interface?.ports, p))) diag(node, attribute, 'slotRequires');
    for (const k of sorted(sv.values)) {
      const cinp = own(cand.inputs, k);
      const code = !cinp ? 'undeclaredKey' : storedError(cand, cinp, sv.values[k]);
      if (code) diag(node, attribute, code, { pointer: `/values/${k}` });
      if (slotUses.some((u) => u.slot === id && Object.hasOwn(u.values || {}, k))) diag(node, attribute, 'slotBound', { pointer: `/values/${k}` });
    }
  }
  if (diags.length) return { status: 'notEvaluable', diagnostics: diags };
  return evaluateInstance(doc, vals, ownTests, holders);
}
// Step 4 value tests of `tested` in id order, then steps 5, 6 and the outputs: the case outcome.
function evaluateInstance(doc, vals, tested, holders) {
  const result = { values: hashValues(doc, vals) };
  try {
    for (const id of tested) {
      const code = testValue(doc.inputs[id], vals[id]);
      if (code) throw new Failure({ kind: 'evaluation', code, path: `#/inputs/${id}`, ...holders[id] });
    }
    evaluateRoot(doc, vals, holders, result);
  } catch (e) { if (e instanceof Failure) return { status: 'failed', diagnostic: e.diagnostic, ...result }; throw e; }
  return { status: 'current', ...result };
}
// A flex case: no carrier; values over defaults, each tested whatever its scope.
function runFlex(c) {
  const doc = defOf(c.definition);
  const vals = {};
  for (const k of Object.keys(c.flex.values)) if (!own(doc.inputs, k)) unsupported(`flex value ${k} names no input`);
  for (const [id, inp] of Object.entries(doc.inputs)) vals[id] = literal(inp, Object.hasOwn(c.flex.values, id) ? c.flex.values[id] : inp.default);
  return evaluateInstance(doc, vals, sorted(c.flex.values), {});
}

const ids = new Set();
const codesIn = (x) => (Array.isArray(x) ? x.flatMap(codesIn) : isPlainObject(x) ? [...(typeof x.code === 'string' ? [x.code] : []), ...Object.values(x).flatMap(codesIn)] : []);
const sameSet = (a, b) => isDeepStrictEqual(a.map(jcs).sort(), b.map(jcs).sort());
for (const c of bundle.cases) {
  const name = `case ${c.id}`;
  ok(!ids.has(c.id), `${name}: duplicate id`); ids.add(c.id);
  const [file, anchor] = String(c.section).split('#');
  ok(anchors(file).has(anchor), `${name}: section ${c.section} names no heading`);
  for (const code of codesIn(c.expect)) ok(CODES.has(code), `${name}: code ${code} is not in error-codes.md`);
  let got;
  try { got = c.nodes ? runNodes(c) : runFlex(c); } catch (e) {
    ok(false, `${name}: ${e instanceof Unsupported ? 'unsupported: ' : ''}${e.message}`); continue;
  }
  const want = unwrap(c.expect);
  if (!ok(got.status === want.status, `${name}: expected ${want.status}, got ${got.status} ${jcs(got.diagnostic ?? got.diagnostics ?? null)}`)) continue;
  if (want.status === 'notEvaluable') { ok(sameSet(got.diagnostics, want.diagnostics), `${name}: diagnostics ${jcs(got.diagnostics)}`); continue; }
  if (want.status === 'failed') ok(isDeepStrictEqual(got.diagnostic, want.diagnostic), `${name}: diagnostic ${jcs(got.diagnostic)}`);
  if (want.status === 'current' || want.values !== undefined) ok(isDeepStrictEqual(got.values, want.values), `${name}: values ${jcs(got.values)}`);
  if (want.status === 'current') ok(isDeepStrictEqual(got.uses, want.uses ?? {}), `${name}: uses ${jcs(got.uses)}`);
  if (want.checks !== undefined) ok(isDeepStrictEqual(got.checks, want.checks), `${name}: checks ${jcs(got.checks)}`);
}
console.log(`${checks} checks, ${failures} failures, ${bundle.cases.length} cases`);
process.exit(failures ? 1 : 0);
