/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// Builds spec/vectors/file-limits.json and checks it (limits.md, File vectors).
//   node tools/file-limits.mjs           check (CI)
//   node tools/file-limits.mjs --write   regenerate

import { readFileSync, writeFileSync } from 'node:fs';
import { isDeepStrictEqual } from 'node:util';
import { load } from './schemas.mjs';
import { digestOf } from '../../docs/examples/tools/canon.mjs';
import { WEIGHTS, members as valuesOf, placed as entriesOf } from './weights.mjs';
import { bake as place, block as blockMesh, extrude, frame, mirrorPlane, revolve } from './geometry.mjs';
import * as trig from './trig.mjs';
import { placedIds, placements } from '../../docs/examples/tools/booleans.mjs';
import { comparedInputs, consumedIds, EvaluationError, evaluator, isAstNode, jcs, lower, matchingRows } from '../../docs/examples/tools/lib.mjs';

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
const [values] = column('| Per file | Values and use sites', 3);
const PER_FILE = { instances, vertices, cost: each, lookup: each, values };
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
  booleans: ['limitBooleanDepth', column('| Boolean nesting |', 4)[0]],
  lookup: ['limitLookup', column('| `lookup` units |', 4)[0]],
  listBytes: ['limitListBytes', column('| List bytes |', 4)[0]],
  records: ['limitRecords', column('| Emitted records |', 4)[0]],
  chain: ['limitFrames', column('| Frames |', 4)[0]],
  frames: ['limitFrames', column('| Frames |', 4)[1]],
  text: ['limitRecordText', column('| Text of records |', 4)[0]],
  values: ['limitValueBytes', column('| Values and use sites |', 4)[0]],
};
// The most that the slot values given times their ops may be for a charge to name a slot key.
const NAMED = ints(/times the ops that `limitNodeOps` counts, are more than ([\d,]+)/.exec(readFileSync(new URL('../evaluation.md', import.meta.url), 'utf8').replaceAll('\n', ' '))[1])[0];
const LIMIT_STRING = column('| String length |', 4)[0];

// ---- Definitions, each with the charges the cases below count on ----

const ZERO = 'sha256-' + '0'.repeat(64);
const pin = (name) => `example.org/file-limits/${name}@1.0.0`;
const definitions = {};
const docs = {};
const packages = {};
// Adds a definition and returns its canonical form. `entries` follow the one that holds `ops`.
// What each place and mirror draws, and the ops that only they name, which no walk counts where they are written.
const drawnBy = new Map(); const onlyPlaced = new Set();
const noting = (ops) => {
  for (const [op, draws] of placements(ops.map((op, i) => [op, `${i}`]))) drawnBy.set(op, draws.flatMap((named) => named.with.map(([o]) => o)));
  const ids = placedIds(ops);
  const mark = (o) => { if (ids.has(o.id)) onlyPlaced.add(o); [].concat(o.ops ?? [], o.body ?? []).forEach(mark); };
  ops.forEach(mark);
};
const define = (name, ops, { entries = [], ...members } = {}) => {
  const d = definitions[pin(name)] = {
    form: 'source', kind: 'definition', id: `example.org/file-limits/${name}`, version: '1.0.0',
    language: 'ifcx-param/1.0', class: 'IfcBuildingElementProxy', inputs: {}, ...members,
    representations: [{ identifier: 'Body', ops }, ...entries],
  };
  const { doc } = lower(d);
  doc.representations.forEach((r) => noting(r.ops));
  return docs[pin(name)] = doc;
};
const block = (id) => ({ op: 'block', id, x: '= [0 m, 1 m]', y: '= [0 m, 1 m]', z: '= [0 m, 1 m]' });
const ref = (name) => ({ definition: pin(name), digest: ZERO });
const shared = (id, name, rest = {}) => ({ op: 'use', id, ref: ref(name), shared: true, ...rest });
const count = { n: { type: 'integer', scope: 'instance', default: 1 } };
// 8 vertices, cost 49 + 9 = 58.
define('one', [block('a')]);
// 16 vertices in two meshes, cost 116.
define('two', [block('a'), block('b')]);
// Two placements of one child, which read the same: 3 instances, 16 vertices, cost
// 2 × (13 + 58) = 142.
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
// With `heavy` in its slot, cost 2 × (13 + 5,000,002) = 10,000,030, over limitCost.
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
// 128 × n lists that `flatten` gives, each of 126 elements from four lists: with the lists it reads,
// 8 × (126 + 4 + 126) = 2,048 bytes an iteration. And m of one element, as above.
define('flat-lists', [{ op: 'repeat', id: 'r', index: 'i', count: '= n', max: 64,
  body: { op: 'repeat', id: 's', index: 'j', count: 128, max: 128, body: { op: 'group', id: 'g', ops: [],
    when: `= len(flatten([${[32, 32, 32, 30].map((k) => `[${Array(k).fill(0)}]`).join(', ')}])) == 0` } } }, narrow],
{ inputs: counters('n', 'm'), tables: { narrow: LISTS.tables.narrow }, language: 'ifcx-param/1.1' });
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
// 6,250 × n hollow extrudes of 16 vertices and m more, at most 62,500 in all, whose static cost is
// just within limitCost; then, with `odd`, a triangle's extrude of 6
// vertices and its revolve of 11: 2 poles and 9 rings of the third point. The coordinates are short, so the bytes stay within
// their limit.
const triangle = (id) => ({ op: 'polygon', id, points: '= [[0 m, 0 m], [1 m, 0 m], [0 m, 1 m]]' });
const hollow = (id) => ({ op: 'extrude', id, depth: '= 1 m', profile: { op: 'rectangleHollow', id: `${id}p`, x: '= 4 m', y: '= 4 m', wall: '= 1 m' } });
define('hollows', [
  { op: 'repeat', id: 'r', index: 'i', count: '= n', max: 9, body: { op: 'repeat', id: 's', index: 'j', count: 6250, max: 6250, body: hollow('a') } },
  { op: 'repeat', id: 't', index: 'i', count: '= m', max: 6250, body: hollow('b') },
  { op: 'group', id: 'g', when: '= odd', ops: [
    { op: 'extrude', id: 'c', depth: '= 1 m', profile: triangle('cp') }, { op: 'revolve', id: 'd', angle: '= 45 deg', profile: triangle('dp') }] },
], { inputs: { ...counters('n', 'm'), odd: { type: 'boolean', scope: 'instance', default: false } } });
// Reads the string a slot value gives its input.
define('reads', [{ op: 'group', id: 'g', when: '= s == "x"', ops: [] }], { inputs: { s: { type: 'string', scope: 'instance', default: '' } } });
// A block that reads a material, and two uses of one whose default URI is at `limitString` and past it.
const clad = (name, uri) => define(name, [{ ...block('a'), material: '= m' }], { inputs: { m: { type: 'material', scope: 'instance', default: { uri } } } });
clad('clad', 'https://example.org/m');
for (const [side, n] of [['at', LIMIT_STRING], ['past', LIMIT_STRING + 1]]) {
  clad(`clad-${side}`, 'https://example.org/'.padEnd(n, 'm'));
  define(`cladding-${side}`, [{ ...shared('u', `clad-${side}`), shared: false }]);
}
define('holder', [{ op: 'use', id: 'a', slot: 's' }], { inputs: definitions[pin('host')].inputs });
// Candidates for the slot of `holder`, whose use of one adds 1 to its depth and its uses: a chain of
// n uses down to `one`; at most n uses of `one`, of which one is made; and a cost of n, which two
// nested repeats over an empty group and a derived value of k nodes make up, at any op weights.
const unshared = (id, name) => ({ op: 'use', id, ref: ref(name) });
for (let i = 1; i <= PER_INSTANCE.depth[1]; i++) define(`chain-${i}`, [unshared('a', i === 1 ? 'one' : `chain-${i - 1}`)]);
const many = (n) => define(`uses-${n}`, [{ op: 'repeat', id: 'r', index: 'i', count: 1, max: n, key: '= format(i, "0")', keyKind: 'ordinal', body: unshared('a', 'one') }]);
const costing = (n, name = `cost-${n}`, members = {}, ops = []) => {
  const filled = (b, k) => define(name, [...ops, { op: 'repeat', id: 'r', index: 'i', count: 1, max: 1000,
    body: { op: 'repeat', id: 's', index: 'j', count: 1, max: b, body: { op: 'group', id: 'g', ops: [] } } }],
  { ...members, derived: { a: { type: 'integer', expr: `= max(${Array(k - 1).fill(0).join(', ')})` } } });
  const cost = (b) => costOfDefinition(filled(b, 3), {}) - 3;
  const each = cost(2) - cost(1);
  const b = Math.floor((n - 3 - cost(1)) / each) + 1;
  filled(b, n - cost(b));
};
// A union of what its slot holds, in a group whose `when` is false: the nesting counts all the same, and no
// kernel is needed. The union and the use it names count 1 each. Its candidates chain n unions over a block.
define('joining', [{ op: 'group', id: 'g', when: '= false', ops: [{ op: 'union', id: 'u', of: ['a'] }, { op: 'use', id: 'a', slot: 's' }] }],
  { inputs: definitions[pin('host')].inputs });
const chained = (n) => define(`unions-${n}`, [...Array.from({ length: n }, (_, i) => ({ op: 'union', id: `u${i}`, of: [`u${i + 1}`] })), block(`u${n}`)]);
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
define('keyed', [{ op: 'use', id: 'a', slot: 'c0' }], { inputs: { ...Object.fromEntries(Array.from({ length: 78 }, (_, i) => [`c${i}`, SLOT])), t: SLOT } });
// 2,048 placements of a shared child that takes one value, the last one `w` and the others `v`: 64 below each
// of 31 non-shared uses, and 64 here. A child for each type whose value can be long: a string, a
// material and a slot value.
const TEXTS = {
  string: { type: 'string', scope: 'instance', default: '' },
  material: { type: 'material', scope: 'instance', default: { uri: 'https://example.org/m' } },
  slot: SLOT,
};
const PLACES = 32 * 64;
for (const [type, input] of Object.entries(TEXTS)) {
  const taking = (k, from) => shared(`u${k}`, `takes-${type}`, { values: { v: `= ${from}` } });
  define(`takes-${type}`, [], { inputs: { v: input } });
  define(`passes-${type}`, Array.from({ length: 64 }, (_, k) => taking(k, 'v')), { inputs: { v: input } });
  define(`gives-${type}`, [
    ...Array.from({ length: 31 }, (_, k) => ({ ...unshared(`p${k}`, `passes-${type}`), values: { v: '= v' } })),
    ...Array.from({ length: 64 }, (_, k) => taking(k, k < 63 ? 'v' : 'w')),
  ], { inputs: { v: input, w: input } });
}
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
// Ops in k groups, each with an `at` of no effect: it counts as any other. The innermost group has none
// and adds no frame.
const HERE = { origin: '= [0 m, 0 m, 0 m]' };
const inFrames = (k, ops) => Array.from({ length: k }).reduce((held, _, i) => [{ op: 'group', id: `f${k - i}`, at: HERE, ops: held }], [{ op: 'group', id: 'f0', ops }]);
const CHAIN = PER_INSTANCE.chain[1];
const asked = { when: '= n > 1', at: HERE };
define('one-placed', [{ ...block('a'), at: HERE }]);
// The most frames a record can have, and with `n` a block, a shared use or an empty group with one more, or
// a use that is not shared, whose block has the one more.
define('deep-record', inFrames(CHAIN, [block('a'), { ...block('b'), ...asked }]), { inputs: count });
define('deep-child', inFrames(CHAIN, [shared('a', 'one-placed'), shared('b', 'one-placed', asked)]), { inputs: count });
define('deep-use', inFrames(CHAIN - 1, [unshared('a', 'one-placed'), { ...unshared('b', 'one-placed'), ...asked }]), { inputs: count });
define('deep-group', inFrames(CHAIN, [block('a'), { op: 'group', id: 'b', ops: [], ...asked }]), { inputs: count });
// A mirror with the most frames a record can have, its plane the innermost of them, and with `n` one with an `at` as well.
define('deep-mirror', inFrames(CHAIN - 1, [block('a'), ...[{}, asked].map((rest, i) => ({ op: 'mirror', id: `m${i}`, of: ['a'], plane: { x: '= 1 m' }, ...rest }))]), { inputs: count, language: 'ifcx-param/1.1' });
// A revolve whose angle reads the string `s` and whose `at` is one frame more than a record can have.
define('deep-turn', inFrames(CHAIN, [{ op: 'revolve', id: 'a', angle: '= lookup(turns, [s], "v", "exact")', at: HERE, profile: triangle('ap') }]), {
  inputs: { s: { type: 'string', scope: 'instance', default: 'k' } },
  tables: { turns: { keys: ['k'], columns: { k: { role: 'lookup', type: 'string' }, v: { role: 'lookup', type: 'angle' } }, rows: { r0: { k: 'k', v: { q: '90', u: 'deg' } } } } },
});
// 1,000 × n blocks in 50 frames, then m blocks in one.
const thousands = (max) => ({ op: 'repeat', id: 'r', index: 'i', count: '= n', max, body: { op: 'repeat', id: 's', index: 'j', count: 1000, max: 1000, body: block('a') } });
const placedMore = { ...more, body: { ...more.body, at: HERE } };
define('framed', [...inFrames(50, [thousands(5)]), placedMore], { inputs: counters('n', 'm') });
// Two placements in 50 frames of a child with 12,495 blocks in 10 frames: 2 × (50 + 124,950).
define('half-framed', inFrames(10, [{ op: 'repeat', id: 'r', index: 'i', count: 5, max: 5, body: { op: 'repeat', id: 's', index: 'j', count: 2499, max: 2499, body: block('a') } }]));
define('framed-twice', [...inFrames(50, ['a', 'b'].map((id) => shared(id, 'half-framed'))), placedMore], { inputs: counters('m') });
// n iterations in 49 frames, as in `held`, where the group and its block `a` each have an `at`. The blocks
// have 51, 50 and 50 frames, the union that stands for the group 50, the copy of these four 201, and the
// two unions 49 each: 500.
define('held-framed', [
  ...inFrames(49, [{ op: 'repeat', id: 'r', index: 'i', count: '= n', max: 500, body: [
    { op: 'difference', id: 'd', of: ['none', 'u', 'v'] }, { ...block('none'), when: '= false' },
    { op: 'union', id: 'u', of: ['g'] }, { op: 'union', id: 'v', of: ['g'] },
    { op: 'group', id: 'g', at: HERE, ops: [{ ...block('a'), at: HERE }, block('b'), block('c')] },
  ] }]),
  { ...placedMore, body: { ...block('e'), at: HERE } },
], { inputs: counters('n', 'm') });
// 50,000 blocks in 2 frames and as many in 3, then m in one: the last record passes both limits.
const half = (id, inner) => ({ op: 'repeat', id, index: 'i', count: 5, max: 5, body: { op: 'repeat', id: `${id}s`, index: 'j', count: 10_000, max: 10_000, body: inner } });
define('framed-blocks', [...inFrames(2, [half('r', block('a')), { op: 'group', id: 'g', at: HERE, ops: [half('u', block('b'))] }]), placedMore], { inputs: counters('m') });
// Two independent operands, each doubled at every level by two unions of the one before and a union of the
// two. `a` holds one block without frames, and its copies pass `limitRecords`; `b` one in 60 frames, whose
// copies pass `limitFrames`. The two empty differences, which draw nothing, name them in one order or the
// other. `skipped`, whose `when` is false, names `b` first.
const doubled = (id, first) => [first, ...Array.from({ length: 16 }, (_, i) => [
  ...['l', 'r'].map((side) => ({ op: 'union', id: `${id}${side}${i}`, of: [i ? `${id}${i}` : first.id] })),
  { op: 'union', id: `${id}${i + 1}`, of: [`${id}l${i}`, `${id}r${i}`] },
]).flat()];
const naming = (id) => ({ op: 'difference', id: `d${id}`, of: ['none', `${id}16`] });
const both = [{ ...block('none'), when: '= false' }, ...doubled('a', block('a')), ...doubled('b', inFrames(60, [block('b')])[0])];
define('records-first', [naming('a'), naming('b'), ...both]);
define('frames-first', [naming('b'), naming('a'), ...both]);
define('skipped-first', [{ ...naming('b'), id: 'skipped', when: '= false' }, naming('a'), naming('b'), ...both]);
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
add('cost-at-limit', { cost: 316 }, costs, [ok('a', 8), ok('b', 16), ok('c', 16)]);
add('cost-past-limit', { cost: 315 }, costs, [ok('a', 8), ok('b', 16), pending('c')], stop('cost', 'c'));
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
add('cost-instance-limit-alone', { cost: 10_000_088 }, costBoth, [failed('a', 'limitCost', 's'), ok('b', 8)]);
add('cost-both-limits', { cost: 10_000_029 }, costBoth, [pending('a'), pending('b')], stop('cost', 'a'));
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
metered('listBytes', 8, 'flatten-bytes', 'flat-lists', { n: 64 }, { n: 64, m: 1 });
metered('records', 1, 'records', 'blocks', { n: 10_000 }, { n: 10_000, m: 1 }, 800_000);
metered('records', 1, 'shared-records', 'blocks-twice', { n: 5000 }, { n: 5000, m: 1 }, 800_000);
metered('bytes', 1, 'bytes', 'brim', { width: 10, depth: 10 }, { width: 1, depth: 100 }, 640_846);
metered('vertices', 1, 'vertices', 'hollows', { n: 9, m: 6250 }, { n: 9, m: 6249, odd: true }, 1_000_000);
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
const NESTED = PER_INSTANCE.booleans[1] - 2;
for (const n of [NESTED, NESTED + 1]) chained(n);
metered('booleans', 1, 'slot-boolean-depth', 'joining', { s: ref(`unions-${NESTED}`) }, { s: ref(`unions-${NESTED + 1}`) }, 0, 's');
// The same as `slot-cost` with a candidate that has two inputs, which the slot value sets. The use pays for both and for
// both members. The one past the limit costs one unit more itself.
const TWO = { u: count.n, v: { type: 'string', scope: 'instance', default: '' } };
const sets = (name) => ({ s: { ...ref(name), values: { u: 1, v: 'x' } } });
const filling = (name, members, ops) => metered('cost', 1, `slot-cost-${name}`, 'holder', ...['at', 'past'].map((side, more) => {
  const id = `${name}-${side}`;
  costing(left, id, members(id), ops);
  costing(left + more - entriesOf(docs[pin(id)]) - valuesOf(sets(id).s.values), id, members(id), ops);
  return sets(id);
}), 0, 's');
filling('members', () => ({ inputs: TWO }));
// The same with a candidate that also has an inline table, a data package and a `cutOut`, whose ops are
// charged as any other. The use pays for the package and not for the inline table.
const rows = { columns: { k: { role: 'lookup', type: 'integer' }, v: { role: 'lookup', type: 'integer' } }, keys: ['k'], rows: { r: { k: 1, v: 1 } } };
const dataFor = (id) => packages[pin(`data-${id}`)] = {
  form: 'canonical', kind: 'package', id: `example.org/file-limits/data-${id}`, version: '1.0.0', language: 'ifcx-param/1.0',
  for: `example.org/file-limits/${id}`, licence: 'CC0-1.0', outputGrant: 'ifcx-param-output-1.0', ...rows,
};
filling('mixed', (id) => ({
  inputs: TWO,
  tables: { t: rows, p: { package: pin(`data-${id}`), digest: digestOf(dataFor(id)) } },
  interface: { envelopes: { hole: { kind: 'cutOut', op: 'extrude', depth: '= 1 m', profile: { op: 'circle', radius: '= 0.1 m' } } } },
}), ['t', 'p'].map((name) => ({ op: 'group', id: `g${name}`, when: `= lookup(${name}, [1], "v", "exact") == 1`, ops: [] })));
// The same with a candidate whose `union` names two operands, and with an iteration, an entry and a port
// that hold nothing to count, so each counts 1. The union needs no kernel, as in `joining`.
filling('operands', () => ({
  inputs: TWO,
  interface: { ports: { p: { frame: {}, domain: 'CABLE', flow: 'SINK' } } },
  entries: [{ identifier: 'Body', targetView: 'empty', ops: [] }],
}), [
  { op: 'group', id: 'gu', when: '= false', ops: [{ op: 'union', id: 'u', of: ['oa', 'ob'] }, block('oa'), block('ob')] },
  { op: 'repeat', id: 'x', index: 'k', count: 0, max: 3, body: [] },
]);
// The slot key a failed charge names. The instance gives 80 slot values: `c0`, which is too deep, 77 more
// that name 159 empty groups each, `t`, and one nested in it. The ops are 81 at the root, with its 79
// inputs and the value nested in `t`, 9 on the chain below `c0`, 77 × 159, and for `t` its groups, its input
// and the block of the nested candidate: 12,500 with 165 groups, so 1,000,000 with the slot values.
const keys = (k) => ({
  ...Object.fromEntries(Array.from({ length: 78 }, (_, i) => [`c${i}`, ref(i ? 'groups-159' : `chain-${DEPTH}`)])),
  t: setting(`groups-${k}`, ['p']),
});
define('groups-159', empty(159));
for (const k of [165, 166]) define(`groups-${k}`, empty(k), { inputs: { p: SLOT } });
add('slot-key-at-bound', null, [at('a', 'keyed', keys(165))], [failed('a', 'limitUseDepth', 'c0')]);
add('slot-key-past-bound', null, [at('a', 'keyed', keys(166))], [failed('a', 'limitUseDepth')]);
COUNTS['slot-key-at-bound'] = ['ops', 12_500];
COUNTS['slot-key-past-bound'] = ['ops', 12_501];
// limitString on a string an expression reads from a slot value, which starts with a character
// outside the BMP: the length is in code points.
const held = (n) => ({ s: { ...ref('reads'), values: { s: '\u{1f600}' + 'a'.repeat(n - 1) } } });
boundary('slot-string', 'holder', held(LIMIT_STRING), held(LIMIT_STRING + 1), 'limitString');
// limitString on the material a block reads: a node path given, one in a slot value and a default URI.
const path = (n) => ({ m: { ref: '\u{1f600}'.padEnd(n + 1, 'a') } });
boundary('material-path', 'clad', path(LIMIT_STRING), path(LIMIT_STRING + 1), 'limitString', 8);
const inSlot = (n) => ({ s: { ...ref('clad'), values: path(n) } });
boundary('slot-material', 'holder', inSlot(LIMIT_STRING), inSlot(LIMIT_STRING + 1), 'limitString', 8);
add('material-default-at-instance-limit', null, [at('a', 'cladding-at')], [ok('a', 8)]);
add('material-default-past-instance-limit', null, [at('a', 'cladding-past'), at('b', 'one')], [failed('a', 'limitString'), ok('b', 8)]);
// `n` bytes of text, nearly all in characters of four bytes, since a string that an expression reads and the
// path of a material have at most 4,096 characters.
const wideText = (n) => '\u{1f600}'.repeat(Math.floor(n / 4)) + 'x'.repeat(n % 4);
// The values of shared children, all of one length but the last, which takes what is left, and then is a
// byte longer. The keys of all uses count too.
const LONG = {
  string: (text) => text,
  material: (text) => ({ ref: text }),
  slot: (text) => ({ ...ref('reads'), values: { s: text } }),
};
const PLACED = Array.from({ length: 64 }, (_, k) => `u${k}`);
const GIVEN = [...PLACED, ...Array.from({ length: 31 }, (_, k) => `p${k}`).flatMap((p) => [p, ...PLACED.map((u) => `${p}/${u}`)])];
const FOR_VALUES = PER_INSTANCE.values[1] - sum(GIVEN, quoted);
// The bytes of text in each value but the last, and in the last.
const filled = (type) => {
  const each = Math.floor(FOR_VALUES / PLACES);
  const around = bytesOf(docs[pin(`takes-${type}`)], { v: LONG[type]('') });
  return [each - around, FOR_VALUES - each * (PLACES - 1) - around];
};
for (const [type, value] of Object.entries(LONG)) {
  const [v, w] = filled(type);
  const long = (more) => ({ v: value(wideText(v)), w: value(wideText(w + more)) });
  metered('values', 1, `values-${type}`, `gives-${type}`, long(0), long(1), 0);
}
// The per-file limit on those bytes. The children of `scans` have the values `{"n":2}`, and those of `pair` none:
// 14 and 4 bytes. Each of the four keys takes 3.
const valued = [at('a', 'scans', { n: 2 }), at('b', 'pair')];
add('values-at-limit', { values: 30 }, valued, [ok('a', 0), ok('b', 16)]);
add('values-past-limit', { values: 29 }, valued, [ok('a', 0), pending('b')], stop('values', 'b'));
// The last placement of `a` is 1,001 bytes past limitValueBytes, of which the file is charged one. `pair` adds
// 10. One byte less than `a` charges, and the per-file limit applies.
{
  const [v, w] = filled('slot');
  const value = (n) => LONG.slot('x'.repeat(n));
  const both = [at('a', 'gives-slot', { v: value(v), w: value(w + 1001) }), at('b', 'pair')];
  const charged = PER_INSTANCE.values[1] + 1;
  add('values-instance-limit-alone', { values: charged + 10 }, both, [failed('a', 'limitValueBytes'), ok('b', 16)]);
  add('values-both-limits', { values: charged - 1 }, both, [pending('a'), pending('b')], stop('values', 'a'));
}
// The final list crosses the limit before its only element can divide by zero.
define('list-order', [wide(128), {
  op: 'group', id: 'last', when: '= lookup(narrow, [floor(1 / m)], "v", "exact") == 1', ops: [],
}], LISTS);
add('list-before-element', null, [at('a', 'list-order', { n: 128, m: 0 })], [failed('a', 'limitListBytes')]);
// The same for records that only booleans hold.
metered('records', 1, 'held-records', 'held', { n: 10_000 }, { n: 10_000, m: 1 });
// The frames of one record or shared child, and those of an instance. The case that passes both limits on
// one record names that of the records.
metered('chain', 1, 'frames-record', 'deep-record', undefined, { n: 2 }, 8);
metered('chain', 1, 'frames-use', 'deep-use', undefined, { n: 2 }, 8);
metered('chain', 1, 'frames-child', 'deep-child', undefined, { n: 2 }, 8);
metered('chain', 1, 'frames-group', 'deep-group', undefined, { n: 2 }, 8);
metered('chain', 1, 'frames-mirror', 'deep-mirror', undefined, { n: 2 }, 8);
add('angle-before-frames', null, [at('a', 'deep-turn', { s: 'k'.repeat(LIMIT_STRING + 1) }), at('b', 'one')], [failed('a', 'limitString'), ok('b', 8)]);
metered('frames', 1, 'frames', 'framed', { n: 5 }, { n: 5, m: 1 }, 40_000);
metered('frames', 1, 'shared-frames', 'framed-twice', undefined, { m: 1 }, 199_920);
metered('frames', 1, 'held-frames', 'held-framed', { n: 500 }, { n: 500, m: 1 });
add('records-and-frames-past-instance-limit', null, [at('a', 'framed-blocks', { m: 1 }), at('b', 'one')], [failed('a', 'limitRecords'), ok('b', 8)]);
// The scope's booleans in document order, each after what it holds and names.
for (const [id, name, code] of [['records-before-frames', 'records-first', 'limitRecords'], ['frames-before-records', 'frames-first', 'limitFrames'], ['frames-first-when-false', 'skipped-first', 'limitFrames']]) {
  add(id, null, [at('a', name), at('b', 'one')], [failed('a', code), ok('b', 8)]);
}
// Use sites made long by nested repeats of one iteration, each with a key of up to 64 characters.
const label = { type: 'string', scope: 'instance', default: 'k'.repeat(64) };
const keyed = (k, body) => Array.from({ length: k }).reduce((held, _, i) => ({ op: 'repeat', id: `k${k - i}`, index: `i${k - i}`, count: 1, max: 1, key: '= label', body: held }), body);
const long = (id, k, key) => id + `:${key}`.repeat(k);
// The keys of `uses` and `packages`: n iterations of one use at a long site, whose definition has two uses and
// reads one data package twice, a shared child of the same definition, whose keys start at itself, and a use with
// the key `s`, whose definition reads a data package first in a check: its key is the last charge. A longer `s` makes
// the keys of that use and of its data package longer.
define('bare', []);
define('hub', [unshared('a', 'bare'), unshared('b', 'bare'),
  ...['g', 'h'].map((id) => ({ op: 'group', id, when: '= lookup(p, [1], "v", "exact") == 1', ops: [] }))], {
  tables: { p: { package: pin('data-hub'), digest: digestOf(dataFor('hub')) } } });
// A row for the 1 of its input.
define('tabled', [], { inputs: count, tables: { t: { columns: { n: { role: 'input' } }, rows: { r1: { n: 1 } } } } });
define('checking', [], {
  tables: { p: { package: pin('data-checking'), digest: digestOf(dataFor('checking')) } },
  checks: { a: { expr: '= lookup(p, [1], "v", "exact") == 1', severity: 'error', message: { en: 'found' } } } });
{
  // 3 uses for each iteration and 4 more are at most those of limitUseCount.
  const most = (USES - 4) / 3;
  const inside = (site) => ['a', 'b', 'p'].map((name) => (site ? `${site}/${name}` : name));
  const around = sum(['w', ...inside('')], quoted) + bytesOf(docs[pin('bare')], {}) + quoted('v:') + quoted('v:/p');
  let found;
  for (let k = 50; !found; k++) {
    for (let length = 1; length <= 256 && !found; length++) {
      const id = 'u'.repeat(length);
      const site = long(`${id}:0000`, k, label.default);
      const each = sum([site, ...inside(site)], quoted);
      const n = Math.floor((PER_INSTANCE.values[1] - around) / each);
      const rest = PER_INSTANCE.values[1] - around - n * each;
      // The key `s` stands in two of the keys counted.
      if (n <= most && rest >= 2 && rest < 128 && rest % 2 === 0) found = { k, id, n, rest: rest / 2 };
    }
  }
  const { k, id, n, rest } = found;
  const filler = [
    { op: 'repeat', id: 'r', index: 'i', count: '= n', max: most, key: '= format(i, "0000")', keyKind: 'ordinal', body: keyed(k, unshared(id, 'hub')) },
    shared('w', 'hub'),
  ];
  define('sites', [
    ...filler,
    { op: 'repeat', id: 't', index: 'i', count: 1, max: 1, key: '= s', body: unshared('v', 'checking') },
  ], { inputs: { n: count.n, s: label, label } });
  metered('values', 1, 'values-keys', 'sites', { n, s: 's'.repeat(rest) }, { n, s: 's'.repeat(rest + 1) }, 0);
  // The same up to the last use, whose key alone passes the limit by one byte. Its values are a row, or none.
  define('tabled-sites', [
    ...filler,
    { op: 'repeat', id: 't', index: 'i', count: 1, max: 1, key: '= s', body: { ...unshared('v', 'tabled'), values: { n: '= m' } } },
  ], { inputs: { n: count.n, m: count.n, s: label, label } });
  const s = 's'.repeat(quoted('v:/p') + 2 * rest + 1);
  add('values-after-table', null, [at('a', 'tabled-sites', { n, s }), at('b', 'one')], [failed('a', 'limitValueBytes'), ok('b', 8)]);
  add('table-before-values', null, [at('a', 'tabled-sites', { n, m: 2, s }), at('b', 'one')], [failed('a', 'rowNoMatch'), ok('b', 8)]);
  COUNTS['values-after-table'] = ['values', PER_INSTANCE.values[1] + 1];
}
// The text of records at long sites: n iterations of `held`, then k blocks with the material `c`, once and in
// two shared children, whose paths start at themselves. The last record is a block whose material `m` takes
// what is left, and one byte more.
const { material } = TEXTS;
define('lines', [{ op: 'repeat', id: 'r', index: 'i', count: '= n', max: 10_000, body: { ...block('a'), material: '= c' } }], { inputs: { ...counters('n'), c: material } });
const KEYS = 52;
const LINES = { ...counters('n', 'k'), c: material, label };
define('texts', [keyed(KEYS, [{ ...unshared('u', 'held'), values: { n: '= n' } }, { ...unshared('v', 'lines'), values: { n: '= k', c: '= c' } }])], { inputs: LINES });
const texts = (id) => ({ ...unshared(id, 'texts'), values: Object.fromEntries(Object.keys(LINES).map((name) => [name, `= ${name}`])) });
const lastText = { ...block('z'), material: '= m' };
const TEXT = { inputs: { ...LINES, m: material } };
define('text-once', [texts('a'), lastText], TEXT);
define('text-twice', [...['a', 'b'].map((id) => ({ ...texts(id), shared: true })), lastText], TEXT);
define('text-framed', [...inFrames(25, [texts('a'), texts('b')]), { ...lastText, at: HERE }], TEXT);
{
  const max = PER_INSTANCE.text[1];
  const bytes = (v) => Buffer.byteLength(jcs(v));
  const c = { ref: '\u{1f600}"' };
  const op = '#/representations/0/ops/0/body';
  // A block of `lines`, and an iteration of `held`: the blocks, the union that stands for their group, the copy
  // of these four, and the two unions.
  const line = (above, key = label.default, own = c) => quoted(long(`${above}v`, KEYS, key) + op) + bytes(own) + quoted('c');
  const held = (above) => {
    const of = (list) => sum(list, (path) => quoted(`${long(`${above}u`, KEYS, label.default)}${op}/${path}`));
    return 2 * of(['4/ops/0', '4/ops/1', '4/ops/2', '4']) + of(['2', '3']);
  };
  const least = quoted('#/representations/0/ops/1') + bytes({ ref: '' }) + quoted('m');
  const m = (left, more = 0) => ({ ref: wideText(left - least + more) });
  const boundary = (id, name, given, left, drawn) =>
    metered('text', 1, id, name, { ...given, m: m(left) }, { ...given, m: m(left, 1) }, 8 * drawn);
  {
    const k = Math.floor((max - least) / line('a/'));
    boundary('record-text', 'text-once', { k, c }, max - k * line('a/'), k + 1);
  }
  {
    const n = Math.floor((max - least) / held('a/'));
    const k = Math.floor((max - n * held('a/') - least) / line('a/'));
    boundary('held-record-text', 'text-once', { n, k, c }, max - n * held('a/') - k * line('a/'), k + 1);
  }
  {
    const k = Math.floor((max - least) / (2 * line('')));
    boundary('shared-record-text', 'text-twice', { k, c }, max - 2 * k * line(''), 2 * k + 1);
  }
  // Two times 5,000 blocks in 25 frames each, which reach limitFrames. Their text leaves less than the last
  // record takes.
  {
    const k = PER_INSTANCE.frames[1] / 25 / 2;
    const each = Math.floor((max - least) / (2 * k));
    const key = 'k'.repeat(Math.floor((each - line('a/', '')) / KEYS));
    const c = { ref: wideText(each - line('a/', key, { ref: '' })) };
    const given = { k, c, label: key, m: m(max - 2 * k * each, 1) };
    add('frames-and-record-text-past-instance-limit', null, [at('a', 'text-framed', given), at('b', 'one')], [failed('a', 'limitFrames'), ok('b', 8)]);
    // What is counted before the last record, which adds enough to pass the limit.
    COUNTS['frames-and-record-text-past-instance-limit'] = ['text', 2 * k * each];
  }
}

const FIELDS = {
  format: 'ifcx-param-file-limit-vectors/1',
  description: 'Per-file limit vectors for spec/limits.md, generated by spec/tools/file-limits.mjs; the File vectors section of limits.md defines this format.',
  limits: PER_FILE,
};
// One definition or case per line, so a diff names those it changes.
const lines = (open, items, close) => `${open}\n${items.map((i) => `    ${i}`).join(',\n')}\n  ${close}`;
const text = `{\n${Object.entries(FIELDS).map(([k, v]) => `  ${JSON.stringify(k)}: ${JSON.stringify(v)},\n`).join('')}`
  + `  "definitions": ${lines('{', Object.entries(definitions).map(([k, d]) => `${JSON.stringify(k)}: ${JSON.stringify(d)}`), '}')},\n`
  + `  "packages": ${lines('{', Object.entries(packages).map(([k, d]) => `${JSON.stringify(k)}: ${JSON.stringify(d)}`), '}')},\n`
  + `  "cases": ${lines('[', cases.map((c) => JSON.stringify(c)), ']')}\n}\n`;
const FILE = new URL('../vectors/file-limits.json', import.meta.url);

if (process.argv.includes('--write')) { writeFileSync(FILE, text); console.log(`wrote ${cases.length} cases`); process.exit(0); }

// ---- The count: each instance's charges in the canonical order, over the ops used above ----

const { validate } = load();
let failures = 0;
const check = (cond, what) => { if (!cond) { failures++; console.log('FAIL ' + what); } };
for (const [key, d] of Object.entries({ ...definitions, ...packages })) {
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
// The ops below one that a walk counts: those it holds and those it draws.
function isStanding(o) { return !onlyPlaced.has(o); }
function below(op) { return [...[].concat(op.ops ?? [], op.body ?? []).filter(isStanding), ...(drawnBy.get(op) ?? [])]; }
// Cost(o) and Cost(d) of the static recurrence; `slots` maps a slot input to its candidate, and a
// slot without one counts as at load. An iteration, an entry and a port count at least 1.
function costOf(op, slots) {
  const { ops, body, profile, key, of, ...own } = op;
  const [leaf, swept] = [() => 0, () => costOf(profile, slots)];
  const inner = { block: leaf, polygon: leaf, circle: leaf, rectangleHollow: leaf, difference: () => of.length, union: () => of.length, extrude: swept, revolve: swept,
    mirror: () => of.length + below(op).reduce((s, o) => s + costOf(o, slots), 0),
    group: () => below(op).reduce((s, o) => s + costOf(o, slots), 0), repeat: () => op.max * Math.max(1, nodes(key ?? null) + [].concat(body).reduce((s, o) => s + costOf(o, slots), 0)),
    use: () => { const d = reached(op, slots); return d ? entriesOf(d) + valuesOf(slots[op.slot]?.values) + costOfDefinition(d, {}) : 0; } }[op.op] ?? unknown(op.op);
  return WEIGHTS.get(op.op) + nodes(own) + inner();
}
function costOfDefinition({ representations, interface: { envelopes = {}, ports = {}, ...face } = {}, ...rest }, slots) {
  const sum = (list, cost) => Object.values(list).reduce((s, x) => s + cost(x), 0); const each = (o) => costOf(o, slots);
  return nodes(rest) + nodes(face) + sum(ports, (p) => Math.max(1, nodes(p))) + sum(envelopes, each)
    + sum(representations, ({ ops, ...entry }) => Math.max(1, nodes(entry) + sum(ops.filter(isStanding), each)));
}
// The definition a use reaches, if any.
function reached(op, slots) { return docs[op.ref?.definition ?? slots[op.slot]?.definition]; }
// Uses(d) and Depth(d) over the same ops.
const usesOf = (op, slots) => {
  if (op.op === 'use') { const d = reached(op, slots); return d ? 1 + usesOfDefinition(d, {}) : 0; }
  return (op.max ?? 1) * below(op).reduce((s, o) => s + usesOf(o, slots), 0);
};
const usesOfDefinition = (d, slots) => d.representations[0].ops.filter(isStanding).reduce((s, o) => s + usesOf(o, slots), 0);
const depthOf = (op, slots) => {
  if (op.op === 'use') { const d = reached(op, slots); return d ? 1 + depthOfDefinition(d, {}) : 0; }
  return Math.max(0, ...[...(op.ops ?? []), ...[].concat(op.body ?? [])].map((o) => depthOf(o, slots)));
};
const depthOfDefinition = (d, slots) => Math.max(0, ...d.representations[0].ops.map((o) => depthOf(o, slots)));
// Booleans(d) over the same ops. Two booleans may name one op, so each op is counted once.
const booleansOfDefinition = (d, slots) => {
  const { ops } = d.representations[0];
  const byId = new Map(opsOf(ops).map((o) => [o.id, o]));
  const known = new Map();
  const most = (list, f) => list.reduce((m, o) => Math.max(m, f(o)), 0);
  const count = (o) => {
    if (o.op === 'mirror') return most(o.of.map((id) => byId.get(id)), booleans);
    if (o.of) return 1 + most(o.of.map((id) => byId.get(id)), (x) => booleans(x) + (['group', 'switch', 'repeat', 'mirror', 'use'].includes(x.op) ? 1 : 0));
    if (o.op === 'use') { const inner = reached(o, slots); return inner ? booleansOfDefinition(inner, {}) : 0; }
    return most([].concat(o.ops ?? [], o.body ?? []), booleans);
  };
  const booleans = (o) => { if (!known.has(o)) known.set(o, count(o)); return known.get(o); };
  return most(ops, booleans);
};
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
// What `limitNodeOps` counts of a definition whatever its slot values (limits.md, Nodes in step 4): its
// ops, a profile being part of its solid, each with its cases, its operands, what it draws and the `values` a `use`
// sets, and its inputs, each with what a slot requires.
const sizeOf = (d) => sum([...opsOf(d.representations.flatMap((r) => r.ops)), ...Object.values(d.interface?.envelopes ?? {})], (o) => 1 + size(o.cases) + size(drawnBy.get(o) ?? o.of) + size(o.values))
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

// The value of input `id` of d in its `sourceHash` form, `values` those set on it.
function sourceValue(d, id, values) {
  const { type, default: preset = null } = d.inputs[id];
  const v = values[id] ?? preset;
  if (v === null || ['integer', 'boolean', 'string'].includes(type)) return v;
  if (type === 'material') return v.ref ?? v.uri;
  if (!type.slot) unknown(`a value of type ${JSON.stringify(type)} in a shared child`);
  const inner = docs[v.definition];
  return {
    definition: inner.id,
    values: Object.fromEntries(Object.keys(v.values ?? {}).map((k) => [k, sourceValue(inner, k, v.values)])),
  };
}
// What `limitValueBytes` counts for a shared child of d.
function bytesOf(d, values) {
  return Buffer.byteLength(jcs(Object.fromEntries(Object.keys(d.inputs ?? {}).map((id) => [id, sourceValue(d, id, values)]))), 'utf8');
}
function sum(list, f) { return list.reduce((n, v) => n + f(v), 0); }
// The RFC 8785 bytes of a string.
function quoted(s) { return Buffer.byteLength(jcs(s), 'utf8'); }
// A path or a use site in a definition placed at `site`, none for the root and a shared child.
const rooted = (site, path) => (!site ? path : path.startsWith('#') ? site + path : `${site}/${path}`);
// The tables of d by name, a pinned one as its data package.
const tablesOf = (d) => Object.fromEntries(Object.entries(d.tables ?? {}).map(([name, t]) => [name, t.package ? packages[t.package] : t]));

// The charges of evaluating an expression: 8 bytes for each element of a list, and of what `flatten` gives, and the units of each
// lookup, R × (K + L), then the key of a data package that `reads` does not hold yet, for d placed at `site`.
function* chargesOf(n, d, ev, reads, site) {
  if (!isAstNode(n) || n.op === 'lit') return;
  if (['if', '&&', '||', 'switch'].includes(n.op)) unknown('a charge a branch may skip');
  if (n.op === 'list') yield ['listBytes', 8 * n.args.length];
  if (n.op === 'lookup') {
    const [table, keys] = n.args;
    yield* chargesOf(keys, d, ev, reads, site);
    const name = isAstNode(table) ? table.args[0] : table;
    const t = tablesOf(d)[name];
    const length = ev(keys).reduce((s, k) => s + (typeof k === 'string' ? [...k].length : 0), 0);
    yield ['lookup', Object.keys(t.rows).length * (t.keys.length + length)];
    if (d.tables[name].package && !reads.has(name)) { reads.add(name); yield ['values', quoted(rooted(site, name))]; }
    return;
  }
  for (const a of n.args) yield* chargesOf(a, d, ev, reads, site);
  if (n.op === 'flatten') yield ['listBytes', 8 * ev(n).length];
}

// The mesh of each solid op, from its evaluated members.
const SOLIDS = { block: blockMesh, extrude, revolve };
// The records the booleans of one `of` scope add once its ops have evaluated (limits.md, Counting
// records), in the order of `ops`, the scope's, each op after those it holds and then those its `of` names.
// `nodes` holds {op, named, kids, own} by id for each op of the scope whose `when` holds,
// `own` the text of its own record; `size` is the records an op gives in all, those it holds included,
// `listed` the frames on them, `text` their text, and `taken` whether a boolean has it.
function* assemble(nodes, ops) {
  const settle = function* (node) {
    if (node.size !== undefined) return node.size;
    const { op, named, kids, frames, own } = node;
    const one = function* () { yield ['records', 1]; yield ['frames', frames.length]; yield ['text', own]; };
    node.size = 1;
    node.listed = frames.length;
    node.text = own;
    if (op.op === 'group') {
      let [records, size, listed, text] = [0, 0, 0, 0];
      for (const kid of kids) if (!kid.named) { const n = yield* settle(kid); size += n; listed += n && kid.listed; text += n && kid.text; records += n ? (kid.op.op === 'group' ? kid.records : 1) : 0; }
      node.records = records;
      if (named && records > 1) { yield* one(); size += 1; listed += frames.length; text += own; }
      Object.assign(node, { size, listed, text });
    } else if (op.of) {
      const operands = [];
      for (const id of op.of) operands.push(nodes.has(id) && (yield* settle(nodes.get(id))) ? nodes.get(id) : null);
      const full = operands.filter(Boolean);
      if (!full.length || (op.op === 'difference' && !operands[0])) { node.size = 0; return 0; }
      if (!named) unknown('a drawn boolean, whose points its kernel decides');
      for (const o of full) { if (o.taken) { yield ['records', o.size]; yield ['frames', o.listed]; yield ['text', o.text]; } o.taken = true; node.size += o.size; node.listed += o.listed; node.text += o.text; }
      yield* one();
    } else if (op.op !== 'block') unknown(`${op.op} beside a boolean`);
    return node.size;
  };
  const all = new Map();
  const note = (op) => { all.set(op.id, op); if (op.op === 'group') op.ops.forEach(note); };
  ops.forEach(note);
  const seen = new Set();
  const visit = function* (id) {
    if (seen.has(id)) return;
    seen.add(id);
    const op = all.get(id);
    for (const o of op.op === 'group' ? op.ops : []) yield* visit(o.id);
    for (const o of op.of ?? []) yield* visit(o);
    if (nodes.has(id)) yield* settle(nodes.get(id));
  };
  for (const id of all.keys()) yield* visit(id);
}
// Steps 5 and 6 of a definition: the charges as they come, and into `out` each of its solids and,
// in `children`, the same of each shared child. A failed check ends them.
// With `placed`, a shared placement that reads the same as one before it is made but charges none of
// this, the mistake the shared cases must catch. `enclosing` holds the frames around d, innermost first, and
// `site` is the use site it is placed at, below the root or the innermost shared child.
function* expand(d, values, out, placed, enclosing = [], site = '') {
  const { ev: evOutside, evWith } = evaluator(d, values, tablesOf(d));
  // The index of each keyed repeat around an op, which only its key reads, and the keys.
  const indices = {}, keys = [];
  const ev = (n) => (Object.keys(indices).length ? evWith(indices, n) : evOutside(n));
  // The bytes of the path of the record of the op at a path here.
  const lengths = new Map();
  const lengthOf = (path) => {
    if (!lengths.has(path)) lengths.set(path, quoted(rooted(site, path)));
    return lengths.get(path);
  };
  const reads = new Set();
  const read = function* (n) { yield* chargesOf(n, d, ev, reads, site); return ev(n); };
  // A solid or its profile with its expressions evaluated.
  const evaluated = function* (o) {
    const got = {};
    for (const [k, v] of Object.entries(o)) got[k] = isAstNode(v) ? yield* read(v) : k === 'profile' ? yield* evaluated(v) : v;
    return got;
  };
  // The frames of an op: its own `at`, if any, then those around it.
  const within = function* (op, around) {
    if (!op.at) return around;
    const own = {};
    for (const m of ['axis', 'origin', 'refDirection']) if (op.at[m]) own[m] = yield* read(op.at[m]);
    yield ['chain', around.length + 1];
    return [frame(own), ...around];
  };
  for (const id of Object.keys(d.checks ?? {}).sort()) if (!(yield* read(d.checks[id].expr))) yield ['check', 1];
  const consumed = consumedIds(d.representations);
  // The ops at `path`, one or a list, each with its own path.
  const placedAt = (ops, path) => (Array.isArray(ops) ? ops.map((op, i) => [op, `${path}/${i}`]) : [[ops, path]]);
  // The ops of one `of` scope. An op in a named group is held with it.
  const scope = function* (ops, frames, path) {
    const nodes = new Map();
    for (const [op, own] of placedAt(ops, path)) yield* run(op, nodes, null, frames, own);
    if ([...nodes.values()].some(({ op }) => op.of)) yield* assemble(nodes, [].concat(ops));
  };
  const paths = new Map();
  const note = (ops, path) => { for (const [o, own] of placedAt(ops, path)) { paths.set(o, own); if (o.ops) note(o.ops, `${own}/ops`); } };
  note(d.representations[0].ops, '#/representations/0/ops');
  const run = function* (op, nodes, around, outer, path, drawn = false) {
    if (!drawn && !isStanding(op)) return;
    if (op.when !== undefined && !(yield* read(op.when))) return;
    // Members evaluate in name order, and `angle` is the one that comes before `at`.
    const { angle, ...others } = op;
    const first = angle === undefined ? {} : { angle: yield* read(angle) };
    const frames = yield* within(op, outer);
    const node = { op, named: consumed.has(op.id), kids: [], frames, own: lengthOf(path) };
    // Hidden where no `of` names it: neither drawn nor counted (limits.md, Counting records).
    if (op.emit === false && !node.named) unknown('a hidden op');
    node.held = node.named || !!around?.held;
    nodes.set(op.id, node);
    around?.kids.push(node);
    if (Object.hasOwn(SOLIDS, op.op)) {
      const { material, ...members } = others;
      if (material) {
        // Its name comes first among the members of a block.
        if (op.op !== 'block') unknown(`a material on ${op.op}`);
        const [part] = material.args;
        const form = values[part] ?? d.inputs[part].default;
        if ([...(form.ref ?? form.uri)].length > LIMIT_STRING) throw new EvaluationError('material over the cap', 'limitString');
        node.own += Buffer.byteLength(jcs(form), 'utf8') + quoted(part);
      }
      const solid = { ...first, ...(yield* evaluated(members)) };
      yield ['records', 1];
      yield ['frames', frames.length];
      yield ['text', node.own];
      if (!node.held) out.solids.push({ ...solid, frames });
    } else if (op.op === 'mirror') {
      if (node.held) unknown('a mirror in an operand');
      const [axis, at] = Object.entries(op.plane)[0];
      const c = yield* read(at);
      yield ['chain', frames.length + 1];
      for (const o of drawnBy.get(op)) { if (o.op !== 'block') unknown(`${o.op} in a mirror`); yield* run(o, new Map(), null, [mirrorPlane(axis, c), ...frames], paths.get(o), true); }
    } else if (op.of) { if (op.material) unknown('a material on a boolean'); }
    else if (op.op === 'group') for (const [o, own] of placedAt(op.ops, `${path}/ops`)) yield* run(o, nodes, node, frames, own);
    else if (node.held) unknown(`${op.op} in an operand`);
    else if (op.op === 'repeat') {
      const n = yield* read(op.count);
      for (let i = 0; i < n; i++) {
        if (op.key) { indices[op.index] = i; keys.push(yield* read(op.key)); }
        yield* scope(op.body, frames, `${path}/body`);
        if (op.key) { keys.pop(); delete indices[op.index]; }
      }
    }
    else if (op.op === 'use') {
      const { definition, values: set } = op.ref ?? values[op.slot];
      const bound = { ...set };
      for (const [k, n] of Object.entries(op.values ?? {})) {
        const input = n.op === 'ref' && d.inputs?.[n.args[0]];
        // A material or a slot value passes on as it is, with the default that stands for it.
        bound[k] = input && (input.type === 'material' || input.type.slot) ? values[n.args[0]] ?? input.default : yield* read(n);
      }
      // Its tables check the values before anything is counted.
      const inner = docs[definition];
      for (const t of Object.values(tablesOf(inner))) {
        if (t.rows && comparedInputs(inner, t).length && !matchingRows(inner, t, bound).length) throw new EvaluationError('no row holds the values', 'rowNoMatch');
      }
      const own = rooted(site, [op.id, ...keys].join(':'));
      yield ['values', quoted(own)];
      if (!op.shared) { yield* expand(docs[definition], bound, out, placed, frames, own); return; }
      const child = { solids: [], children: [] };
      out.children.push(child);
      const steps = expand(inner, bound, child, placed);
      const same = jcs([definition, bound]);
      if (placed?.has(same)) { for (const _ of steps); return; }
      placed?.add(same);
      yield ['values', bytesOf(docs[definition], bound)];
      yield ['frames', frames.length];
      yield ['instances', 1];
      yield* steps;
    } else unknown(op.op);
  };
  yield* scope(d.representations[0].ops, enclosing, '#/representations/0/ops');
}
// Step 7: the parent's meshes, then each shared child's, as if all had one material: one baked node, whose
// stored mesh grows by each mesh in turn. Only the instances of `texts` have two, far below limitOutput.
function* bake(out) {
  let before = 0;
  for (const solid of out.solids) {
    const mesh = place(SOLIDS[solid.op](solid, trig), solid.frames);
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
  booleans: booleansOfDefinition,
};
// The slot values an instance gives, those nested in them included.
const givenBy = (definition, values) => sum(taken(definition, values), ([, v]) => 1 + givenBy(v.definition, v.values));
// The one slot key such that the charge would pass with that slot unset, which counts its uses as at load
// (evaluation.md, Diagnostics); none where the slot values given times the ops pass the bound.
const keyOf = (limit, { definition, values = {} }) => {
  const d = docs[definition];
  if (!STEP4[limit] || givenBy(definition, values) * nodesOf(d, values).ops > NAMED) return undefined;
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
  const file = { instances: 0, vertices: 0, cost: 0, lookup: 0, values: 0 };
  let stopped;
  const counts = {};
  const results = list.toSorted((a, b) => (a.path < b.path ? -1 : 1)).map((instance) => {
    const { path } = instance;
    if (stopped) return pending(path);
    const own = counts[path] = Object.fromEntries(Object.keys(PER_INSTANCE).map((k) => [k, 0]));
    try {
      for (const [limit, counted] of charges(instance, reuse && new Set())) {
        if (limit === 'check') return failed(path);
        // Values past the instance limit are counted up to the byte that passes it.
        const units = limit === 'values' ? Math.min(counted, PER_INSTANCE.values[1] - own.values + 1) : counted;
        if (limit in file) {
          file[limit] += units;
          if (file[limit] > most[limit]) { stopped = stop(limit, path); return pending(path); }
        }
        if (!(limit in own)) continue;
        // Each record or shared child counts its own frames.
        own[limit] = limit === 'chain' ? Math.max(own[limit], units) : own[limit] + units;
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
