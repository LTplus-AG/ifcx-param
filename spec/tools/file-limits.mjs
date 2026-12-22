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
import { consumedIds, EvaluationError, evaluator, isAstNode, jcs, lower } from '../../docs/examples/tools/lib.mjs';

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
  depth: ['limitUseDepth', column('| `use` depth |', 4)[0]],
  uses: ['limitUseCount', column('| `use` occurrences |', 4)[0]],
  nodes: ['limitUseCount', column('| `use` occurrences |', 4)[0]],
  ops: ['limitNodeOps', column('| Ops in step 4 |', 4)[0]],
  slots: ['limitSlotBytes', column('| Slots by path |', 4)[0]],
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
const docs = {};
// Adds a definition and returns its canonical form.
const define = (name, ops, members = {}) => {
  const d = definitions[pin(name)] = {
    form: 'source', kind: 'definition', id: `example.org/file-limits/${name}`, version: '1.0.0',
    language: 'ifcx-param/1.0', class: 'IfcBuildingElementProxy', inputs: {}, ...members,
    representations: [{ identifier: 'Body', ops }],
  };
  return docs[pin(name)] = lower(d).doc;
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
// 80,104 of the same blocks and one of shorter numbers, then a triangle's extrude whose digits make up
// the rest of the bytes: `width` stands in two of its points and `depth` in three, so one digit less
// in the first and one more in the second make one byte more.
const near = '= [-1234567890123450000000000000000 m, -1134567890123450000000000000000 m]';
define('brim', [
  { op: 'repeat', id: 'r', index: 'i', count: 19, max: 19,
    body: { op: 'repeat', id: 's', index: 'j', count: 4216, max: 4216, body: { ...block('a'), x: far, y: far, z: far } } },
  { ...block('b'), x: near, y: far, z: far },
  { op: 'extrude', id: 'c', depth: '= depth * 1 m', profile: { op: 'polygon', id: 'cp', points: '= [[0 m, 0 m], [width * 1 m, 0 m], [0 m, 1 m]]' } },
], { inputs: { width: count.n, depth: count.n } });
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
const LISTS = { inputs: counters('n', 'm'), tables: { wide: table(128), narrow: table(1) } };
const wide = (max) => ({ op: 'repeat', id: 'r', index: 'i', count: '= n', max,
  body: { op: 'repeat', id: 's', index: 'j', count: 128, max: 128, body: listing('g', 'wide', 128) } });
const narrow = { op: 'repeat', id: 't', index: 'i', count: '= m', max: 1, body: listing('h', 'narrow', 1) };
define('lists', [wide(128), narrow], LISTS);
// 10 × n blocks and m more, a record each.
const tens = (max) => ({ op: 'repeat', id: 'r', index: 'i', count: '= n', max, body: { op: 'repeat', id: 's', index: 'j', count: 10, max: 10, body: block('a') } });
const more = { op: 'repeat', id: 't', index: 'i', count: '= m', max: 1, body: block('c') };
define('blocks', [tens(10_000), more], { inputs: counters('n', 'm') });
// Two placements that read the same, then m more in the parent, so what passes the limit is a charge
// no placement makes: a tool that reuses the second without charging it misses the limit.
define('half-lists', [wide(64)], { inputs: counters('n'), tables: { wide: LISTS.tables.wide } });
define('half-blocks', [tens(5000)], { inputs: counters('n') });
const twice = (name, rest) => [shared('a', name, { values: { n: '= n' } }), shared('b', name, { values: { n: '= n' } }), rest];
define('lists-twice', twice('half-lists', narrow), { inputs: counters('n', 'm'), tables: { narrow: LISTS.tables.narrow } });
define('blocks-twice', twice('half-blocks', more), { inputs: counters('n', 'm') });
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
// Candidates for the slot of `holder`, whose use of one adds 1 to its depth and its uses: a chain of
// n uses down to `one`; at most n uses of `one`, of which one is made; and a cost of n, which two
// nested repeats over an empty group and a derived value of k nodes make up, at any op weights.
const unshared = (id, name) => ({ op: 'use', id, ref: ref(name) });
for (let i = 1; i <= PER_INSTANCE.depth[1]; i++) define(`chain-${i}`, [unshared('a', i === 1 ? 'one' : `chain-${i - 1}`)]);
const many = (n) => define(`uses-${n}`, [{ op: 'repeat', id: 'r', index: 'i', count: 1, max: n, key: '= format(i, "0")', keyKind: 'ordinal', body: unshared('a', 'one') }]);
const costing = (n) => {
  const filled = (b, k) => define(`cost-${n}`, [{ op: 'repeat', id: 'r', index: 'i', count: 1, max: 1000,
    body: { op: 'repeat', id: 's', index: 'j', count: 1, max: b, body: { op: 'group', id: 'g', ops: [] } } }],
  { derived: { a: { type: 'integer', expr: `= max(${Array(k - 1).fill(0).join(', ')})` } } });
  const cost = (b) => costOfDefinition(filled(b, 3), {}) - 3;
  const each = cost(2) - cost(1);
  const b = Math.floor((n - 3 - cost(1)) / each) + 1;
  filled(b, n - cost(b));
};
// Uses that pass slot `s` down to `reader`, in a repeat of no iteration, by 64 × 64 = 4,096 paths:
// `spread` itself, and `twice-spread` in two shared children. Each also reads slot `t`. A slot by path
// takes its path and 77 bytes: `u00/u00/s` 86. The slot values that `s` and `t` take fill up the rest:
// those of `deep` make each path 4,095 bytes, and those of `sockets` add the 4,096 left with `t`. One
// more socket has an id one byte longer than the last.
const SLOT = definitions[pin('host')].inputs.s;
const MEMBER = 77;
// Ids of slots whose paths, `before` bytes and the id, take `bytes` bytes in all.
const fill = (bytes, before) => {
  const n = Math.ceil(bytes / (MEMBER + before + 240));
  const each = Math.floor(bytes / n);
  return Array.from({ length: n }, (_, i) => `s${i}_`.padEnd(each - MEMBER - before + (i < bytes - n * each ? 1 : 0), 'x'));
};
const none = (body) => ({ op: 'repeat', id: 'r', index: 'i', count: 0, max: 0, key: '= format(i, "0")', keyKind: 'ordinal', body });
const passing = (k, name) => Array.from({ length: k }, (_, i) => ({ ...unshared(`u${String(i).padStart(2, '0')}`, name), values: { s: '= s' } }));
const last = { op: 'use', id: 'v', slot: 't' };
define('reader', [{ op: 'use', id: 'a', slot: 's' }], { inputs: { s: SLOT } });
define('passer', [none(passing(64, 'reader'))], { inputs: { s: SLOT } });
define('spread', [none([...passing(64, 'passer'), last])], { inputs: { s: SLOT, t: SLOT } });
define('half-passer', [none(passing(32, 'reader'))], { inputs: { s: SLOT } });
define('half-spread', [none(passing(64, 'half-passer'))], { inputs: { s: SLOT } });
define('twice-spread', [...['a', 'b'].map((id) => shared(id, 'half-spread', { values: { s: '= s' } })), none(last)], { inputs: { s: SLOT, t: SLOT } });
const DEEP = fill(PER_INSTANCE.slots[1] / 64 ** 2 - 1 - 86, 'u00/u00/s.'.length);
const SOCKETS = fill(64 ** 2 - 78, 't.'.length);
const holding = (ids) => ({ inputs: Object.fromEntries(ids.map((id) => [id, SLOT])) });
define('deep', [], holding(DEEP));
define('sockets', [], holding([...SOCKETS, `${SOCKETS.at(-1)}x`]));
// 46 uses of `fan`, each passing it one of 46 slot values, which it passes on with one of its own 88: 46
// nodes of `fan`, 46 × 88 of `pair-of-slots`, and one for each of the two candidates the defaults name,
// 4,096 below the root. Slot `t` adds one more.
const preset = (k, name, values) => Object.fromEntries(Array.from({ length: k }, (_, i) => [`c${i}`, {
  type: SLOT.type, default: { ...ref(name), ...(values && { values: values(i) }) } }]));
const fanned = (k, name, values) => none(Array.from({ length: k }, (_, i) => ({ ...unshared(`u${i}`, name), values: values(i) })));
define('pair-of-slots', [], { inputs: { p: SLOT, q: SLOT } });
define('fan', [fanned(88, 'pair-of-slots', (i) => ({ p: '= p', q: `= c${i}` }))], { inputs: { ...preset(88, 'reads', (i) => ({ s: `${i}` })), p: SLOT } });
define('fans', [fanned(46, 'fan', (i) => ({ p: `= c${i}` }))], { inputs: { ...preset(46, 'one'), t: SLOT } });
// Two candidates and the root that use one definition, `trunk`, whose nodes they share: `trunk`, 45 nodes
// of `fan`, 45 × 88 + 87 of `pair-of-slots` and one of `reads`, and the two that use it, 4,096.
define('trunk', [
  fanned(45, 'fan', (i) => ({ p: `= c${i}` })),
  { ...none(Array.from({ length: 87 }, (_, i) => ({ ...unshared(`v${i}`, 'pair-of-slots'), values: { [i < 45 ? 'p' : 'q']: `= c${i % 45}` } }))), id: 's' },
], { inputs: preset(45, 'reads', (i) => ({ s: `${i}` })) });
for (const name of ['branch-a', 'branch-b']) define(name, [none(unshared('x', 'trunk'))]);
const branch = (name) => ({ type: SLOT.type, default: ref(name) });
define('branches', [none([{ op: 'use', id: 'a', slot: 'a' }, { op: 'use', id: 'b', slot: 'b' }, unshared('x', 'trunk')])],
  { inputs: { a: branch('branch-a'), b: branch('branch-b'), t: SLOT } });
// As `fans`, with 46 × 45 nodes of 474 empty groups. What `limitNodeOps` counts of each definition is its
// ops, the entries of `values` in its uses, its inputs, and the entries of `values` in the slot values in
// effect: 47 + 46 + 47 + 0 for the root and 2,025 groups, 46 + 90 + 46 + 45 for each of 46 nodes of
// `heavy-fan`, 474 + 0 + 2 + 1 for each of 2,070 of `groups`, and 1 and 2 for the two candidates,
// 1,000,000. Slot `t` adds the one op of its candidate.
const empty = (k) => Array.from({ length: k }, (_, i) => ({ op: 'group', id: `g${i}`, ops: [] }));
define('groups', empty(474), { inputs: { p: SLOT, q: SLOT } });
define('heavy-fan', [fanned(45, 'groups', (i) => ({ p: '= p', q: `= c${i}` }))], { inputs: { ...preset(45, 'reads', (i) => ({ s: `${i}` })), p: SLOT } });
define('heavy-fans', [fanned(46, 'heavy-fan', (i) => ({ p: `= c${i}` })), ...empty(2025)], { inputs: { ...preset(46, 'one'), t: SLOT } });
define('keyed', [{ op: 'use', id: 'a', slot: 'c0' }], { inputs: { ...Object.fromEntries(Array.from({ length: 62 }, (_, i) => [`c${i}`, SLOT])), t: SLOT } });
// n iterations that hold 10 records each and draw none: three blocks, the union that stands for their
// group, a union that takes it, a second that takes a copy of its 4, and no record for the empty
// difference that names both. Then m blocks.
define('held', [
  { op: 'repeat', id: 'r', index: 'i', count: '= n', max: 10_000, body: [
    { op: 'difference', id: 'd', of: ['none', 'u', 'v'] }, { ...block('none'), when: '= false' },
    { op: 'union', id: 'u', of: ['g'] }, { op: 'union', id: 'v', of: ['g'] }, { op: 'group', id: 'g', ops: [block('a'), block('b'), block('c')] },
  ] },
  { op: 'repeat', id: 't', index: 'i', count: '= m', max: 1, body: block('e') },
], { inputs: counters('n', 'm') });
// Three checks: one that looks up 10,000 units, one that fails, and one that looks up again.
const found = { expr: `= lookup(t, ["${PROBE}"], "v", "exact") == 1`, severity: 'error', message: { en: 'found' } };
define('checked', [block('a')], {
  tables: definitions[pin('scan')].tables,
  checks: { a: found, b: { expr: '= 1 == 2', severity: 'error', message: { en: 'fails' } }, c: found },
});

// ---- Cases ----

const at = (path, name, values) => ({ path, definition: pin(name), ...(values && { values }) });
const ok = (path, n) => ({ path, status: 'evaluated', vertices: n });
const failed = (path, code, slot) => ({ path, status: 'failed', ...(code && { code }), ...(slot && { slot }) });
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
add('cost-instance-limit-alone', { cost: 10_000_016 }, costBoth, [failed('a', 'limitCost', 's'), ok('b', 8)]);
add('cost-both-limits', { cost: 10_000_005 }, costBoth, [pending('a'), pending('b')], stop('cost', 'a'));
// A failed check is the instance's failure: the lookup of the check after it charges nothing.
const checks = [at('a', 'checked'), at('b', 'one')];
add('failed-check-ends-charges', { lookup: 10_000 }, checks, [failed('a'), ok('b', 8)]);
add('lookup-before-failed-check', { lookup: 9_999 }, checks, [pending('a'), pending('b')], stop('lookup', 'a'));
// The per-instance limits, each at its number and past it (File vectors). The instance
// past a limit trips it at its last charge, by the least a charge can add: 8 bytes of a list, one of
// anything else. It alone fails. `COUNTS` holds what the instance of each case must count.
const COUNTS = {};
const boundary = (id, name, within, past, code, n = 0, slot) => {
  add(`${id}-at-instance-limit`, null, [at('a', name, within)], [ok('a', n)]);
  add(`${id}-past-instance-limit`, null, [at('a', name, past), at('b', 'one')], [failed('a', code, slot), ok('b', 8)]);
};
const metered = (limit, least, id, name, within, past, n, slot) => {
  const [code, max] = PER_INSTANCE[limit];
  boundary(id, name, within, past, code, n, slot);
  COUNTS[`${id}-at-instance-limit`] = [limit, max];
  COUNTS[`${id}-past-instance-limit`] = [limit, max + least];
};
metered('listBytes', 8, 'list-bytes', 'lists', { n: 128 }, { n: 128, m: 1 });
metered('listBytes', 8, 'shared-list-bytes', 'lists-twice', { n: 64 }, { n: 64, m: 1 });
metered('records', 1, 'records', 'blocks', { n: 10_000 }, { n: 10_000, m: 1 }, 800_000);
metered('records', 1, 'shared-records', 'blocks-twice', { n: 5000 }, { n: 5000, m: 1 }, 800_000);
metered('bytes', 1, 'bytes', 'brim', { width: 10, depth: 10 }, { width: 1, depth: 100 }, 640_846);
metered('vertices', 1, 'vertices', 'hollows', { n: 10 }, { n: 9, m: 6248, odd: true }, 1_000_000);
// The charges of step 4, which count the candidate in the slot. Each candidate loads on its own: its
// use makes the difference.
const [DEPTH, USES, COST] = ['depth', 'uses', 'cost'].map((k) => PER_INSTANCE[k][1]);
for (const n of [USES - 1, USES]) many(n);
metered('depth', 1, 'slot-use-depth', 'holder', { s: ref(`chain-${DEPTH - 1}`) }, { s: ref(`chain-${DEPTH}`) }, 8, 's');
metered('uses', 1, 'slot-use-count', 'holder', { s: ref(`uses-${USES - 1}`) }, { s: ref(`uses-${USES}`) }, 8, 's');
// The candidates and definitions that the slot values lead to, counted before any other charge.
metered('nodes', 1, 'slot-nodes', 'fans', undefined, { t: ref('one') });
metered('nodes', 1, 'slot-nodes-shared', 'branches', undefined, { t: ref('one') });
metered('ops', 1, 'slot-node-ops', 'heavy-fans', undefined, { t: ref('one') });
const setting = (name, ids) => ({ ...ref(name), values: Object.fromEntries(ids.map((id) => [id, ref('one')])) });
const spread = (more) => ({ s: setting('deep', DEEP), t: setting('sockets', SOCKETS.with(-1, SOCKETS.at(-1) + more)) });
metered('slots', 1, 'slot-bytes', 'spread', spread(''), spread('x'));
metered('slots', 1, 'slot-bytes-shared', 'twice-spread', spread(''), spread('x'));
const left = COST - costOfDefinition(docs[pin('holder')], {});
for (const n of [left, left + 1]) costing(n);
metered('cost', 1, 'slot-cost', 'holder', { s: ref(`cost-${left}`) }, { s: ref(`cost-${left + 1}`) }, 0, 's');
// The slot key a failed charge names, with 64 slot values given and with 65: 62 of them in `c0` to `c61`,
// of which the first is too deep, one in `t`, and one or two nested in that.
const keys = (nested) => ({
  ...Object.fromEntries(Array.from({ length: 62 }, (_, i) => [`c${i}`, ref(i ? 'one' : `chain-${DEPTH}`)])),
  t: setting('pair-of-slots', nested),
});
add('slot-key-at-64', null, [at('a', 'keyed', keys(['p']))], [failed('a', 'limitUseDepth', 'c0')]);
add('slot-key-past-64', null, [at('a', 'keyed', keys(['p', 'q']))], [failed('a', 'limitUseDepth')]);
// limitString on a string an expression reads from a slot value, which starts with a character
// outside the BMP: the length is in code points.
const held = (n) => ({ s: { ...ref('reads'), values: { s: '\u{1f600}' + 'a'.repeat(n - 1) } } });
boundary('slot-string', 'holder', held(LIMIT_STRING), held(LIMIT_STRING + 1), 'limitString');
// The same for records that only booleans hold.
metered('records', 1, 'held-records', 'held', { n: 10_000 }, { n: 10_000, m: 1 });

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
let failures = 0;
const check = (cond, what) => { if (!cond) { failures++; console.log('FAIL ' + what); } };
for (const [key, d] of Object.entries(definitions)) {
  check(validate(d), `${key} fails the wire schema: ${JSON.stringify(validate.errors?.[0])}`);
}
function unknown(what) { throw new Error(`file-limits.mjs does not count ${what}`); }

// The AST nodes of every expression in x; a string literal of n code points counts 1 + ⌊n / 64⌋.
function nodes(x) {
  if (x === null || typeof x !== 'object') return 0;
  if (!isAstNode(x)) return Object.values(x).reduce((s, v) => s + nodes(v), 0);
  if (x.op === 'lit') return 1 + (typeof x.args[0] === 'string' ? Math.floor([...x.args[0]].length / 64) : 0);
  return 1 + nodes(x.args);
}
// Cost(o) and Cost(d) of the static recurrence, every op weighing 1; `slots` maps a slot input to
// its candidate, and a slot without one counts as at load.
function costOf(op, slots) {
  const { ops, body, profile, key, of, ...own } = op;
  const [leaf, swept] = [() => 0, () => costOf(profile, slots)];
  const inner = { block: leaf, polygon: leaf, rectangleHollow: leaf, difference: leaf, union: leaf, extrude: swept, revolve: swept,
    group: () => ops.reduce((s, o) => s + costOf(o, slots), 0), repeat: () => op.max * (nodes(key ?? null) + [].concat(body).reduce((s, o) => s + costOf(o, slots), 0)),
    use: () => { const d = reached(op, slots); return d ? costOfDefinition(d, {}) : 0; } }[op.op] ?? unknown(op.op);
  return 1 + nodes(own) + inner();
}
function costOfDefinition({ representations, ...rest }, slots) {
  return nodes(rest) + representations[0].ops.reduce((s, o) => s + costOf(o, slots), 0);
}
// The definition a use reaches, if any.
function reached(op, slots) { return docs[op.ref?.definition ?? slots[op.slot]?.definition]; }
// Uses(d) and Depth(d) over the same ops.
const usesOf = (op, slots) => {
  if (op.op === 'use') { const d = reached(op, slots); return d ? 1 + usesOfDefinition(d, {}) : 0; }
  return (op.max ?? 1) * [...(op.ops ?? []), ...[].concat(op.body ?? [])].reduce((s, o) => s + usesOf(o, slots), 0);
};
const usesOfDefinition = (d, slots) => d.representations[0].ops.reduce((s, o) => s + usesOf(o, slots), 0);
const depthOf = (op, slots) => {
  if (op.op === 'use') { const d = reached(op, slots); return d ? 1 + depthOfDefinition(d, {}) : 0; }
  return Math.max(0, ...[...(op.ops ?? []), ...[].concat(op.body ?? [])].map((o) => depthOf(o, slots)));
};
const depthOfDefinition = (d, slots) => Math.max(0, ...d.representations[0].ops.map((o) => depthOf(o, slots)));
// The slot values among `values` that a definition's slot inputs take.
const taken = (definition, values) => {
  const { inputs } = docs[definition];
  return Object.entries(values ?? {}).filter(([k]) => inputs?.[k]?.type.slot);
};
// The slot values a use by `ref` passes on: a bare reference each.
const passed = (op, slots) => Object.fromEntries(taken(op.ref.definition, op.values).map(([k, n]) => [k, slots[n.args[0]]]));
// SlotBytes(d): the bytes of its slot paths, written out, each with 77 for its digest and quoting, and
// those of each shared child it places. `slots` maps a
// slot input to its slot value; an unset one has a path too.
const slotBytesOf = (d, slots) => {
  const paths = new Set(); let placed = 0;
  const add = (path, value) => { paths.add(path); if (value) for (const [k, v] of taken(value.definition, value.values)) add(`${path}.${k}`, v); };
  const follow = (d, slots, prefix, times) => {
    const each = (o, times) => {
      if (o.op !== 'use') { [].concat(o.ops ?? [], o.body ?? []).forEach((x) => each(x, times * (o.max ?? 1))); return; }
      const value = o.slot ? slots[o.slot] : o.ref;
      const below = () => (o.slot ? Object.fromEntries(taken(value.definition, value.values)) : passed(o, slots));
      if (o.slot && !o.shared) add(prefix + o.slot, value);
      if (o.ref && !o.shared) follow(docs[value.definition], below(), `${prefix}${o.id}/`, times);
      else if (value) {
        const child = slotBytesOf(docs[value.definition], below());
        placed += times * (child.placed + (o.shared ? child.own : 0));
      }
    };
    d.representations[0].ops.forEach((o) => each(o, times));
  };
  follow(d, slots, '', 1);
  return { own: [...paths].reduce((n, path) => n + Buffer.byteLength(path) + MEMBER, 0), placed };
};
// Whether a definition, or one it uses by `ref` at any depth, has a slot input: step 4 walks no other.
const opsOf = (ops) => ops.flatMap((o) => [o, ...opsOf([].concat(o.ops ?? [], o.body ?? [], ...Object.values(o.cases ?? {})))]);
const reaches = (d) => Object.values(d.inputs ?? {}).some((i) => i.type.slot)
  || opsOf(d.representations[0].ops).some((o) => o.ref && reaches(docs[o.ref.definition]));
const size = (o) => Object.keys(o ?? {}).length;
const sum = (list, f) => list.reduce((n, v) => n + f(v), 0);
// What `limitNodeOps` counts of a definition whatever its slot values (limits.md, Nodes in step 4): its
// ops, a profile being part of its solid, each with its cases, its operands and the `values` a `use`
// sets, and its inputs, each with what a slot requires.
const sizeOf = (d) => sum([...opsOf(d.representations.flatMap((r) => r.ops)), ...Object.values(d.interface?.envelopes ?? {})], (o) => 1 + size(o.cases) + size(o.of) + size(o.values))
  + sum(Object.values(d.inputs ?? {}), (i) => 1 + size(i.type.slot?.requires.inputs) + size(i.type.slot?.requires.ports));
// The nodes step 4 reaches below the root, and what `limitNodeOps` counts on them and on the root.
const nodesOf = (d, values) => {
  if (!reaches(d)) return { nodes: 0, ops: 0 };
  let ops = 0;
  const seen = new Set(), queue = [];
  // An absent `values` counts as `{}`.
  const node = (definition, by, given) => {
    const id = jcs([definition, by ?? null, Object.fromEntries(Object.entries(given).map(([k, g]) => [k, g ? [{ values: {}, ...g.value }, g.holder ?? null] : null]))]);
    if (!seen.has(id)) { seen.add(id); queue.push([docs[definition], given]); }
  };
  const visit = (d, given, root) => {
    const slots = {};
    const defaults = Object.entries(d.inputs ?? {}).filter(([, i]) => i.type.slot);
    for (const [k, input] of defaults) {
      const holder = root ? [k, 'default'] : undefined;
      const slot = k in given ? given[k] : input.default && { value: input.default, holder };
      if (!slot) continue;
      slots[k] = slot;
      const { definition, values } = slot.value;
      const inner = taken(definition, values).map(([m, value]) => [m, { value, by: slot.by, holder: slot.holder && [...slot.holder, m] }]);
      node(definition, slot.by, Object.fromEntries(inner));
    }
    const all = opsOf(d.representations[0].ops);
    ops += sizeOf(d) + sum(Object.values(slots), (slot) => size(slot.value.values));
    for (const o of all) if (o.ref) node(o.ref.definition, null, passed(o, slots));
  };
  visit(d, Object.fromEntries(taken(`${d.id}@${d.version}`, values).map(([k, value]) => [k, { value, by: k, holder: [k] }])), true);
  while (queue.length) visit(...queue.pop(), false);
  return { nodes: seen.size, ops };
};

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
// The records the booleans of one `of` scope add once its ops have evaluated (limits.md, Counting
// records). `nodes` holds {op, named, kids} by id for each op of the scope whose `when` holds; `size`
// is the records an op gives in all, those it holds included, and `taken` whether a boolean has it.
function* assemble(nodes) {
  const settle = function* (node) {
    if (node.size !== undefined) return node.size;
    const { op, named, kids } = node;
    node.size = 1;
    if (op.op === 'group') {
      let [records, size] = [0, 0];
      for (const kid of kids) if (!kid.named) { const n = yield* settle(kid); size += n; records += n ? (kid.op.op === 'group' ? kid.records : 1) : 0; }
      node.records = records;
      if (named && records > 1) { yield ['records', 1]; size += 1; }
      node.size = size;
    } else if (op.of) {
      const operands = [];
      for (const id of op.of) operands.push(nodes.has(id) && (yield* settle(nodes.get(id))) ? nodes.get(id) : null);
      const full = operands.filter(Boolean);
      if (!full.length || (op.op === 'difference' && !operands[0])) { node.size = 0; return 0; }
      if (!named) unknown('a drawn boolean, whose points its kernel decides');
      for (const o of full) { if (o.taken) yield ['records', o.size]; o.taken = true; node.size += o.size; }
      yield ['records', 1];
    } else if (op.op !== 'block') unknown(`${op.op} beside a boolean`);
    return node.size;
  };
  for (const node of nodes.values()) yield* settle(node);
}
// Steps 5 and 6 of a definition: the charges as they come, and into `out` each of its solids and,
// in `children`, the same of each shared child. A failed check ends them.
// With `placed`, a shared placement that reads the same as one before it is made but charges none of
// this, the mistake the shared cases must catch.
function* expand(d, values, out, placed) {
  const { ev } = evaluator(d, values);
  const read = function* (n) { yield* chargesOf(n, d, ev); return ev(n); };
  // A solid or its profile with its expressions evaluated.
  const evaluated = function* (o) {
    const got = {};
    for (const [k, v] of Object.entries(o)) got[k] = isAstNode(v) ? yield* read(v) : k === 'profile' ? yield* evaluated(v) : v;
    return got;
  };
  for (const id of Object.keys(d.checks ?? {}).sort()) if (!(yield* read(d.checks[id].expr))) yield ['check', 1];
  const consumed = consumedIds(d.representations);
  // The ops of one `of` scope. An op in a named group is held with it.
  const scope = function* (ops) {
    const nodes = new Map();
    for (const op of ops) yield* run(op, nodes, null);
    if ([...nodes.values()].some(({ op }) => op.of)) yield* assemble(nodes);
  };
  const run = function* (op, nodes, around) {
    if (op.when !== undefined && !(yield* read(op.when))) return;
    const node = { op, named: consumed.has(op.id), kids: [] };
    // Hidden where no `of` names it: neither drawn nor counted (limits.md, Counting records).
    if (op.emit === false && !node.named) unknown('a hidden op');
    node.held = node.named || !!around?.held;
    nodes.set(op.id, node);
    around?.kids.push(node);
    if (Object.hasOwn(SOLIDS, op.op)) {
      const solid = yield* evaluated(op);
      yield ['records', 1];
      if (!node.held) out.solids.push(solid);
    } else if (op.of) return;
    else if (op.op === 'group') for (const o of op.ops) yield* run(o, nodes, node);
    else if (node.held) unknown(`${op.op} in an operand`);
    else if (op.op === 'repeat') { const n = yield* read(op.count); for (let i = 0; i < n; i++) yield* scope([].concat(op.body)); }
    else if (op.op === 'use') {
      const { definition, values: set } = op.ref ?? values[op.slot];
      const bound = { ...set };
      for (const [k, n] of Object.entries(op.values ?? {})) bound[k] = yield* read(n);
      if (!op.shared) { yield* expand(docs[definition], bound, out, placed); return; }
      const child = { solids: [], children: [] };
      out.children.push(child);
      const inner = expand(docs[definition], bound, child, placed);
      const same = jcs([definition, bound]);
      if (placed?.has(same)) { for (const _ of inner); return; }
      placed?.add(same);
      yield ['instances', 1];
      yield* inner;
    } else unknown(op.op);
  };
  yield* scope(d.representations[0].ops);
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
// The charges of step 4 that can name a slot key, by limit.
const STEP4 = {
  depth: depthOfDefinition,
  uses: usesOfDefinition,
  slots: (d, values) => { const { own, placed } = slotBytesOf(d, values); return own + placed; },
  cost: costOfDefinition,
};
// The slot values an instance gives, those nested in them included.
const givenBy = (definition, values) => sum(taken(definition, values), ([, v]) => 1 + givenBy(v.definition, v.values));
// The one slot key such that the charge would pass with that slot unset, which counts its uses as at load
// (evaluation.md, Diagnostics); none past 64 slot values.
const keyOf = (limit, { definition, values = {} }) => {
  if (!STEP4[limit] || givenBy(definition, values) > 64) return undefined;
  const d = docs[definition];
  const passes = taken(definition, values).map(([k]) => k).filter((k) => {
    const { default: _, ...input } = d.inputs[k];
    const { [k]: __, ...rest } = values;
    return STEP4[limit]({ ...d, inputs: { ...d.inputs, [k]: input } }, rest) <= PER_INSTANCE[limit][1];
  });
  return passes.length === 1 ? passes[0] : undefined;
};
function* charges({ definition, values = {} }, placed) {
  const d = docs[definition];
  const out = { solids: [], children: [] };
  yield ['instances', 1];
  const { nodes, ops } = nodesOf(d, values);
  yield ['nodes', nodes];
  yield ['ops', ops];
  for (const [limit, count] of Object.entries(STEP4)) yield [limit, count(d, values)];
  yield* expand(d, values, out, placed);
  yield* bake(out);
}

function outcome({ limits, instances: list }, reuse) {
  const most = { ...PER_FILE, ...limits };
  const file = { instances: 0, vertices: 0, cost: 0, lookup: 0 };
  let stopped;
  const counts = {};
  const results = list.toSorted((a, b) => (a.path < b.path ? -1 : 1)).map((instance) => {
    const { path } = instance;
    if (stopped) return pending(path);
    const own = counts[path] = Object.fromEntries(Object.keys(PER_INSTANCE).map((k) => [k, 0]));
    try {
      for (const [limit, units] of charges(instance, reuse && new Set())) {
        if (limit === 'check') return failed(path);
        if (limit in file) {
          file[limit] += units;
          if (file[limit] > most[limit]) { stopped = stop(limit, path); return pending(path); }
        }
        if (!(limit in own)) continue;
        own[limit] += units;
        const [code, max] = PER_INSTANCE[limit];
        if (own[limit] > max) return failed(path, code, keyOf(limit, instance));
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
  // Reuse spares no vertices: step 7 counts each placement's mesh whatever step 6 reused.
  if (/^shared-(?!vertices).*-past-/.test(c.id)) check(!isDeepStrictEqual(outcome(c, true).got, c.expect), `case ${c.id} passes when a placement that reads the same charges nothing`);
}
console.log(`${cases.length} file limit cases, ${failures} failures`);
process.exit(failures ? 1 : 0);
