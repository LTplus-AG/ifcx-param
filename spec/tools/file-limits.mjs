/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// Builds spec/vectors/file-limits.json and checks it (limits.md, File vectors).
//   node tools/file-limits.mjs           check (CI)
//   node tools/file-limits.mjs --write   regenerate

import { readFileSync, writeFileSync } from 'node:fs';
import { isDeepStrictEqual } from 'node:util';
import { load } from './schemas.mjs';
import { bake as place, block as blockMesh, extrude, revolve } from './geometry.mjs';
import * as trig from './trig.mjs';
import { EvaluationError, evaluator, isAstNode, jcs, lower } from '../../docs/examples/tools/lib.mjs';

// ---- The numbers of limits.md ----

const MD = readFileSync(new URL('../limits.md', import.meta.url), 'utf8');
const ints = (s) => [...s.matchAll(/\d[\d,]*/g)].map((m) => Number(m[0].replaceAll(',', '')));
const column = (start, i) => {
  const line = MD.split('\n').find((l) => l.startsWith(start));
  if (!line) throw new Error(`limits.md has no row ${start}`);
  return ints(line.split('|')[i]);
};
const [instances, vertices] = column('| Per file | Instances evaluated, vertices baked |', 3);
const [each] = column('| Per file | Weighted cost and `lookup` units', 3);
const PER_FILE = { instances, vertices, cost: each, lookup: each };
// The instance limit a charge may also exceed, with its code.
const PER_INSTANCE = {
  vertices: ['limitOutput', column('| Baked output |', 4)[0]],
  bytes: ['limitOutput', column('| Baked output |', 4)[1]],
  cost: ['limitCost', column('| Weighted cost |', 4)[0]],
  lookup: ['limitLookup', column('| `lookup` units |', 4)[0]],
  listBytes: ['limitListBytes', column('| List bytes |', 4)[0]],
  records: ['limitRecords', column('| Emitted records |', 4)[0]],
};
const LIMIT_STRING = column('| String length |', 4)[0];

// ---- Definitions, each with the charges the cases below count on ----

const ZERO = 'sha256-' + '0'.repeat(64);
const pin = (name) => `example.org/file-limits/${name}@1.0.0`;
const definitions = {};
const define = (name, ops, members = {}) => {
  definitions[pin(name)] = {
    form: 'source', kind: 'definition', id: `example.org/file-limits/${name}`, version: '1.0.0',
    language: 'ifcx-param/1.0', class: 'IfcBuildingElementProxy', inputs: {}, ...members,
    representations: [{ identifier: 'Body', ops }],
  };
};
const block = (id) => ({ op: 'block', id, x: '= [0 m, 1 m]', y: '= [0 m, 1 m]', z: '= [0 m, 1 m]' });
const ref = (name) => ({ definition: pin(name), digest: ZERO });
const shared = (id, name, rest = {}) => ({ op: 'use', id, ref: ref(name), shared: true, ...rest });
const count = { n: { type: 'integer', scope: 'instance', default: 1 } };
// 8 vertices, cost 10.
define('one', [block('a')]);
// 16 vertices in two meshes, cost 20.
define('two', [block('a'), block('b')]);
// Two placements of one child, which read the same: 3 instances, 16 vertices, cost 22.
define('pair', [shared('a', 'one'), shared('b', 'one')]);
// n lookups of 100 × (1 + 99) = 10,000 units, and no record.
const PROBE = 'k'.repeat(99);
define('scan', [{ op: 'repeat', id: 'r', index: 'i', count: '= n', max: 1001,
  body: { op: 'group', id: 'g', when: `= lookup(t, ["${PROBE}"], "v", "exact") > 1`, ops: [] } }], {
  inputs: count,
  tables: { t: { keys: ['k'], columns: { k: { role: 'lookup', type: 'string' }, v: { role: 'lookup', type: 'integer' } },
    rows: Object.fromEntries(Array.from({ length: 100 }, (_, i) => [`r${i}`, { k: i === 99 ? PROBE : `k${i}`, v: 1 }])) } },
});
// Two placements of `scan`, which read the same: 2 × n lookups.
define('scans', [shared('a', 'scan', { values: { n: '= n' } }), shared('b', 'scan', { values: { n: '= n' } })], { inputs: count });
// A non-shared use of `scan`, then a shared one: 2 × n lookups, half of them after the first use.
define('nested', [{ ...shared('a', 'scan', { values: { n: '= n' } }), shared: false }, shared('b', 'scan', { values: { n: '= n' } })], { inputs: count });
// 81,000 blocks of one node, each number of a point 23 bytes. Each block has 8 vertices and
// 8 × (4 + 3 × 23) = 584 point bytes; its 36 indices grow with the points before them.
const far = '= [-1234567890123456800000000000000 m, -1134567890123456700000000000000 m]';
define('far', [{ op: 'repeat', id: 'r', index: 'i', count: 9, max: 9,
  body: { op: 'repeat', id: 's', index: 'j', count: 9000, max: 9000, body: { ...block('a'), x: far, y: far, z: far } } }]);
// Cost 2 + 1,000 × (2 + 4,998) = 5,000,002.
define('heavy', [{ op: 'repeat', id: 'r', index: 'i', count: 1, max: 1000,
  body: { op: 'repeat', id: 's', index: 'j', count: 1, max: 4998, body: { op: 'group', id: 'g', ops: [] } } }]);
// With `heavy` in its slot, cost 2 × (1 + 5,000,002) = 10,000,006, over limitCost.
define('host', [{ op: 'use', id: 'a', slot: 's' }, { op: 'use', id: 'b', slot: 's' }], {
  inputs: { s: { type: { slot: { class: 'IfcBuildingElementProxy', requires: {} } }, optional: true } },
});
const counters = (...ids) => Object.fromEntries(ids.map((id) => [id, { type: 'integer', scope: 'instance', default: 0 }]));
// 128 × n lists of 128 elements, 1,024 bytes each, and m of one element, 8 bytes: the keys of lookups
// in tables of one row.
const table = (k) => {
  const keys = Array.from({ length: k }, (_, i) => `k${i}`);
  const each = (v) => Object.fromEntries([...keys, 'v'].map((c) => [c, v]));
  return { keys, columns: each({ role: 'lookup', type: 'integer' }), rows: { r0: each(0) } };
};
const listing = (id, name, k) => ({ op: 'group', id, when: `= lookup(${name}, [${Array(k).fill(0)}], "v", "exact") == 1`, ops: [] });
define('lists', [
  { op: 'repeat', id: 'r', index: 'i', count: '= n', max: 128,
    body: { op: 'repeat', id: 's', index: 'j', count: 128, max: 128, body: listing('g', 'wide', 128) } },
  { op: 'repeat', id: 't', index: 'i', count: '= m', max: 1, body: listing('h', 'narrow', 1) },
], { inputs: counters('n', 'm'), tables: { wide: table(128), narrow: table(1) } });
// 10 × n blocks and m more, a record each.
define('blocks', [
  { op: 'repeat', id: 'r', index: 'i', count: '= n', max: 10_000, body: { op: 'repeat', id: 's', index: 'j', count: 10, max: 10, body: block('a') } },
  { op: 'repeat', id: 't', index: 'i', count: '= m', max: 1, body: block('b') },
], { inputs: counters('n', 'm') });
// Two placements of each, only the second with m.
for (const name of ['lists', 'blocks']) {
  define(`${name}-twice`, [shared('a', name, { values: { n: '= n' } }), shared('b', name, { values: { n: '= n', m: '= m' } })], { inputs: counters('n', 'm') });
}
// 6,250 × n hollow extrudes of 16 vertices and m more; then, with `odd`, a triangle's extrude of 6
// vertices and its revolve of 9 rings of 3. The coordinates are short, so the bytes stay within
// their limit.
const triangle = (id) => ({ op: 'polygon', id, points: '= [[0 m, 0 m], [1 m, 0 m], [0 m, 1 m]]' });
const hollow = (id) => ({ op: 'extrude', id, depth: '= 1 m', profile: { op: 'rectangleHollow', id: `${id}p`, x: '= 4 m', y: '= 4 m', wall: '= 1 m' } });
define('hollows', [
  { op: 'repeat', id: 'r', index: 'i', count: '= n', max: 10, body: { op: 'repeat', id: 's', index: 'j', count: 6250, max: 6250, body: hollow('a') } },
  { op: 'repeat', id: 't', index: 'i', count: '= m', max: 6250, body: hollow('b') },
  { op: 'group', id: 'g', when: '= odd', ops: [
    { op: 'extrude', id: 'c', depth: '= 1 m', profile: triangle('cp') }, { op: 'revolve', id: 'd', angle: '= 45 deg', profile: triangle('dp') }] },
], { inputs: { ...counters('n', 'm'), odd: { type: 'boolean', scope: 'instance', default: false } } });
// Reads the string a slot value gives its input.
define('reads', [{ op: 'group', id: 'g', when: '= s == "x"', ops: [] }], { inputs: { s: { type: 'string', scope: 'instance', default: '' } } });
define('holder', [{ op: 'use', id: 'a', slot: 's' }], { inputs: definitions[pin('host')].inputs });
// Three checks: one that looks up 10,000 units, one that fails, and one that looks up again.
const found = { expr: `= lookup(t, ["${PROBE}"], "v", "exact") == 1`, severity: 'error', message: { en: 'found' } };
define('checked', [block('a')], {
  tables: definitions[pin('scan')].tables,
  checks: { a: found, b: { expr: '= 1 == 2', severity: 'error', message: { en: 'fails' } }, c: found },
});

// ---- Cases ----

const at = (path, name, values) => ({ path, definition: pin(name), ...(values && { values }) });
const ok = (path, n) => ({ path, status: 'evaluated', vertices: n });
const failed = (path, code) => ({ path, status: 'failed', ...(code && { code }) });
const pending = (path) => ({ path, status: 'pending' });
const cases = [];
const add = (id, limits, list, expected, stopped) => cases.push({
  id, ...(limits && { limits }), instances: list, expect: { instances: expected, ...(stopped && { stopped }) },
});
const stop = (limit, path) => ({ limit, path });

// Instances evaluate by the UTF-16 code units of their paths: U+1F600 is D83D DE00, before U+E000.
const order = ['\ue000', 'b', '\u{1f600}', 'a', 'B'].map((p) => at(p, 'one'));
add('instances-at-limit', { instances: 5 }, order, ['B', 'a', 'b', '\u{1f600}', '\ue000'].map((p) => ok(p, 8)));
add('instances-past-limit', { instances: 3 }, order,
  [ok('B', 8), ok('a', 8), ok('b', 8), pending('\u{1f600}'), pending('\ue000')], stop('instances', '\u{1f600}'));
// The second mesh of `b` passes the limit: its first is lost and not given back, and `c`, whose 8
// vertices would fit without `b`, is pending too.
const partial = [at('a', 'one'), at('b', 'two'), at('c', 'one')];
add('vertices-at-limit', { vertices: 32 }, partial, [ok('a', 8), ok('b', 16), ok('c', 8)]);
add('vertices-partial-loss', { vertices: 23 }, partial, [ok('a', 8), pending('b'), pending('c')], stop('vertices', 'b'));
// Each placement of a shared child counts, though both read the same.
add('shared-instances-at-limit', { instances: 3 }, [at('a', 'pair')], [ok('a', 16)]);
add('shared-instances-past-limit', { instances: 2 }, [at('a', 'pair')], [pending('a')], stop('instances', 'a'));
add('shared-vertices-at-limit', { vertices: 16 }, [at('a', 'pair')], [ok('a', 16)]);
add('shared-vertices-past-limit', { vertices: 15 }, [at('a', 'pair')], [pending('a')], stop('vertices', 'a'));
const costs = [at('a', 'one'), at('b', 'pair'), at('c', 'two')];
add('cost-at-limit', { cost: 52 }, costs, [ok('a', 8), ok('b', 16), ok('c', 16)]);
add('cost-past-limit', { cost: 51 }, costs, [ok('a', 8), ok('b', 16), pending('c')], stop('cost', 'c'));
const lookups = [at('a', 'scan', { n: 2 }), at('b', 'scans', { n: 2 })];
add('lookup-at-limit', { lookup: 60_000 }, lookups, [ok('a', 0), ok('b', 0)]);
add('lookup-past-limit', { lookup: 59_999 }, lookups, [ok('a', 0), pending('b')], stop('lookup', 'b'));
// What follows a non-shared use still charges the file.
const nested = [at('a', 'nested', { n: 2 })];
add('lookup-after-nested-use-at-limit', { lookup: 40_000 }, nested, [ok('a', 0)]);
add('lookup-after-nested-use-past-limit', { lookup: 39_999 }, nested, [pending('a')], stop('lookup', 'a'));
// limitLookup meters each placement too, reused or not.
add('shared-lookup-at-instance-limit', null, [at('a', 'scans', { n: 500 })], [ok('a', 0)]);
add('shared-lookup-past-instance-limit', null, [at('a', 'scans', { n: 501 })], [failed('a', 'limitLookup')]);
// The last lookup of `a` exceeds limitLookup, and in the second case the per-file limit too, which
// then applies.
const lookupBoth = [at('a', 'scan', { n: 1001 }), at('b', 'one')];
add('lookup-instance-limit-alone', { lookup: 10_010_000 }, lookupBoth, [failed('a', 'limitLookup'), ok('b', 8)]);
add('lookup-both-limits', { lookup: 10_009_999 }, lookupBoth, [pending('a'), pending('b')], stop('lookup', 'a'));
// limitOutput counts bytes mesh by mesh: block FAR of `far` is the first past 64 MiB, so the file
// is charged the vertices of the blocks up to it and no more. One vertex less in the per-file
// limit, and that block exceeds both, so the per-file limit applies.
const FAR = 80_106;
add('bytes-instance-limit-alone', { vertices: 8 * FAR }, [at('a', 'far')], [failed('a', 'limitOutput')]);
add('bytes-both-limits', { vertices: 8 * FAR - 1 }, [at('a', 'far')], [pending('a')], stop('vertices', 'a'));
// The same for limitCost, which a slot value makes an evaluation error.
const costBoth = [at('a', 'host', { s: ref('heavy') }), at('b', 'one')];
add('cost-instance-limit-alone', { cost: 10_000_016 }, costBoth, [failed('a', 'limitCost'), ok('b', 8)]);
add('cost-both-limits', { cost: 10_000_005 }, costBoth, [pending('a'), pending('b')], stop('cost', 'a'));
// A failed check is the instance's failure: the lookup of the check after it charges nothing.
const checks = [at('a', 'checked'), at('b', 'one')];
add('failed-check-ends-charges', { lookup: 10_000 }, checks, [failed('a'), ok('b', 8)]);
add('lookup-before-failed-check', { lookup: 9_999 }, checks, [pending('a'), pending('b')], stop('lookup', 'a'));
// The per-instance limits with no per-file counterpart, and the vertices of limitOutput. The instance
// past a limit trips it at its last charge, by the least a charge can add: 8 bytes of a list, a
// record, a vertex. It alone fails. `COUNTS` holds what the instance of each case must count.
const COUNTS = {};
const boundary = (id, name, within, past, code, n = 0) => {
  add(`${id}-at-instance-limit`, null, [at('a', name, within)], [ok('a', n)]);
  add(`${id}-past-instance-limit`, null, [at('a', name, past), at('b', 'one')], [failed('a', code), ok('b', 8)]);
};
const metered = (limit, least, id, name, within, past, n) => {
  const [code, max] = PER_INSTANCE[limit];
  boundary(id, name, within, past, code, n);
  COUNTS[`${id}-at-instance-limit`] = [limit, max];
  COUNTS[`${id}-past-instance-limit`] = [limit, max + least];
};
metered('listBytes', 8, 'list-bytes', 'lists', { n: 128 }, { n: 128, m: 1 });
metered('listBytes', 8, 'shared-list-bytes', 'lists-twice', { n: 64 }, { n: 64, m: 1 });
metered('records', 1, 'records', 'blocks', { n: 10_000 }, { n: 10_000, m: 1 }, 800_000);
metered('records', 1, 'shared-records', 'blocks-twice', { n: 5000 }, { n: 5000, m: 1 }, 800_000);
metered('vertices', 1, 'vertices', 'hollows', { n: 10 }, { n: 9, m: 6248, odd: true }, 1_000_000);
// limitString on a string an expression reads from a slot value, which starts with a character
// outside the BMP: the length is in code points.
const held = (n) => ({ s: { ...ref('reads'), values: { s: '\u{1f600}' + 'a'.repeat(n - 1) } } });
boundary('slot-string', 'holder', held(LIMIT_STRING), held(LIMIT_STRING + 1), 'limitString');

const FIELDS = {
  format: 'ifcx-param-file-limit-vectors/1',
  description: 'Per-file limit vectors for spec/limits.md, generated by spec/tools/file-limits.mjs; the File vectors section of limits.md defines this format.',
  limits: PER_FILE,
};
// One definition or case per line, so a diff names those it changes.
const lines = (open, items, close) => `${open}\n${items.map((i) => `    ${i}`).join(',\n')}\n  ${close}`;
const text = `{\n${Object.entries(FIELDS).map(([k, v]) => `  ${JSON.stringify(k)}: ${JSON.stringify(v)},\n`).join('')}`
  + `  "definitions": ${lines('{', Object.entries(definitions).map(([k, d]) => `${JSON.stringify(k)}: ${JSON.stringify(d)}`), '}')},\n`
  + `  "cases": ${lines('[', cases.map((c) => JSON.stringify(c)), ']')}\n}\n`;
const FILE = new URL('../vectors/file-limits.json', import.meta.url);

if (process.argv.includes('--write')) { writeFileSync(FILE, text); console.log(`wrote ${cases.length} cases`); process.exit(0); }

// ---- The count: each instance's charges in the canonical order, over the ops used above ----

const { validate } = load();
const docs = {};
let failures = 0;
const check = (cond, what) => { if (!cond) { failures++; console.log('FAIL ' + what); } };
for (const [key, d] of Object.entries(definitions)) {
  check(validate(d), `${key} fails the wire schema: ${JSON.stringify(validate.errors?.[0])}`);
  docs[key] = lower(d).doc;
}
const unknown = (what) => { throw new Error(`file-limits.mjs does not count ${what}`); };

// The AST nodes of every expression in x; a string literal of n code points counts 1 + ⌊n / 64⌋.
const nodes = (x) => {
  if (x === null || typeof x !== 'object') return 0;
  if (!isAstNode(x)) return Object.values(x).reduce((s, v) => s + nodes(v), 0);
  if (x.op === 'lit') return 1 + (typeof x.args[0] === 'string' ? Math.floor([...x.args[0]].length / 64) : 0);
  return 1 + nodes(x.args);
};
// Cost(o) and Cost(d) of the static recurrence, every op weighing 1; `slots` maps a slot input to
// its candidate.
const costOf = (op, slots) => {
  const { ops, body, profile, ...own } = op;
  const [leaf, swept] = [() => 0, () => costOf(profile, slots)];
  const inner = { block: leaf, polygon: leaf, rectangleHollow: leaf, extrude: swept, revolve: swept,
    group: () => ops.reduce((s, o) => s + costOf(o, slots), 0), repeat: () => op.max * costOf(body, slots),
    use: () => costOfDefinition(docs[op.ref?.definition ?? slots[op.slot].definition], {}) }[op.op] ?? unknown(op.op);
  return 1 + nodes(own) + inner();
};
const costOfDefinition = (d, slots) => d.representations[0].ops.reduce((s, o) => s + costOf(o, slots), 0);

// The charges of evaluating an expression: 8 bytes for each element of a list, and the units of each
// lookup, R × (K + L).
function* chargesOf(n, d, ev) {
  if (!isAstNode(n) || n.op === 'lit') return;
  if (['if', '&&', '||'].includes(n.op)) unknown('a charge a branch may skip');
  if (n.op === 'list') yield ['listBytes', 8 * n.args.length];
  if (n.op === 'lookup') {
    const [table, keys] = n.args;
    yield* chargesOf(keys, d, ev);
    const t = d.tables[isAstNode(table) ? table.args[0] : table];
    const length = ev(keys).reduce((s, k) => s + (typeof k === 'string' ? [...k].length : 0), 0);
    yield ['lookup', Object.keys(t.rows).length * (t.keys.length + length)];
    return;
  }
  for (const a of n.args) yield* chargesOf(a, d, ev);
}

// The mesh of each solid op, from its evaluated members.
const SOLIDS = { block: blockMesh, extrude, revolve };
// Steps 5 and 6 of a definition: the charges as they come, and into `out` each of its solids and,
// in `children`, the same of each shared child. A failed check ends them.
function* expand(d, values, out) {
  const { ev } = evaluator(d, values);
  const read = function* (n) { yield* chargesOf(n, d, ev); return ev(n); };
  // A solid or its profile with its expressions evaluated.
  const evaluated = function* (o) {
    const got = {};
    for (const [k, v] of Object.entries(o)) got[k] = isAstNode(v) ? yield* read(v) : k === 'profile' ? yield* evaluated(v) : v;
    return got;
  };
  for (const id of Object.keys(d.checks ?? {}).sort()) if (!(yield* read(d.checks[id].expr))) yield ['check', 1];
  const run = function* (op) {
    if (op.when !== undefined && !(yield* read(op.when))) return;
    if (Object.hasOwn(SOLIDS, op.op)) { out.solids.push(yield* evaluated(op)); yield ['records', 1]; }
    else if (op.op === 'group') for (const o of op.ops) yield* run(o);
    else if (op.op === 'repeat') { const n = yield* read(op.count); for (let i = 0; i < n; i++) yield* run(op.body); }
    else if (op.op === 'use') {
      const { definition, values: set } = op.ref ?? values[op.slot];
      const bound = { ...set };
      for (const [k, n] of Object.entries(op.values ?? {})) bound[k] = yield* read(n);
      if (!op.shared) { yield* expand(docs[definition], bound, out); return; }
      yield ['instances', 1];
      const child = { solids: [], children: [] };
      out.children.push(child);
      yield* expand(docs[definition], bound, child);
    } else unknown(op.op);
  };
  for (const op of d.representations[0].ops) yield* run(op);
}
// Step 7: the parent's meshes, then each shared child's. No op above has a material, so an
// instance has one baked node, whose stored mesh grows by each mesh in turn.
function* bake(out) {
  let before = 0;
  for (const solid of out.solids) {
    const mesh = place(SOLIDS[solid.op](solid, trig), []);
    yield ['vertices', mesh.points.length];
    const faceVertexIndices = mesh.faceVertexIndices.map((i) => i + before);
    // A list appended to another drops its brackets and gains a comma.
    yield ['bytes', before === 0 ? jcs({ faceVertexIndices, points: mesh.points }).length
      : jcs(faceVertexIndices).length - 1 + jcs(mesh.points).length - 1];
    before += mesh.points.length;
  }
  for (const c of out.children) yield* bake(c);
}
function* charges({ definition, values = {} }) {
  const d = docs[definition];
  const out = { solids: [], children: [] };
  yield ['instances', 1];
  yield ['cost', costOfDefinition(d, values)];
  yield* expand(d, values, out);
  yield* bake(out);
}

function outcome({ limits, instances: list }) {
  const most = { ...PER_FILE, ...limits };
  const file = { instances: 0, vertices: 0, cost: 0, lookup: 0 };
  let stopped;
  const counts = {};
  const results = list.toSorted((a, b) => (a.path < b.path ? -1 : 1)).map((instance) => {
    const { path } = instance;
    if (stopped) return pending(path);
    const own = counts[path] = Object.fromEntries(Object.keys(PER_INSTANCE).map((k) => [k, 0]));
    try {
      for (const [limit, units] of charges(instance)) {
        if (limit === 'check') return failed(path);
        if (limit in file) {
          file[limit] += units;
          if (file[limit] > most[limit]) { stopped = stop(limit, path); return pending(path); }
        }
        if (!(limit in own)) continue;
        own[limit] += units;
        const [code, max] = PER_INSTANCE[limit];
        if (own[limit] > max) return failed(path, code);
      }
    } catch (e) {
      if (!(e instanceof EvaluationError)) throw e;
      return failed(path, e.code);
    }
    return ok(path, own.vertices);
  });
  return { got: { instances: results, ...(stopped && { stopped }) }, counts };
}

let current = null;
try { current = readFileSync(FILE, 'utf8'); } catch (e) { if (e.code !== 'ENOENT') throw e; }
check(current === text, 'spec/vectors/file-limits.json is not what tools/file-limits.mjs gives; run it with --write');
check(new Set(cases.map((c) => c.id)).size === cases.length, 'duplicate case id');
for (const c of cases) {
  const { got, counts } = outcome(c);
  check(isDeepStrictEqual(got, c.expect), `case ${c.id}: counts to ${JSON.stringify(got)}`);
  const [limit, n] = COUNTS[c.id] ?? [];
  if (limit) check(counts.a[limit] === n, `case ${c.id}: ${counts.a[limit]} ${limit}, not ${n}`);
}
console.log(`${cases.length} file limit cases, ${failures} failures`);
process.exit(failures ? 1 : 0);
