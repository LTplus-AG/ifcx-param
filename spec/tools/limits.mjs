/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// Builds spec/vectors/limits.json from the table in spec/limits.md and checks it (limits.md, Vectors).
//   node tools/limits.mjs           check (CI)
//   node tools/limits.mjs --write   regenerate

import { readFileSync, writeFileSync } from 'node:fs';
import { load } from './schemas.mjs';
import { WEIGHTS, placed as entriesOf } from './weights.mjs';
import { isAstNode, lower, evaluator, typeOf } from '../../docs/examples/tools/lib.mjs';
import { drawnCount, placedIds, placements } from '../../docs/examples/tools/booleans.mjs';

// ---- The table of limits.md: code to its Checked cell and the numbers of its Number cell ----

const TABLE = new Map();
for (const line of readFileSync(new URL('../limits.md', import.meta.url), 'utf8').split('\n')) {
  const cells = line.split('|').slice(1, -1).map((c) => c.trim());
  const code = /^`(limit[A-Za-z]+)`$/.exec(cells[1] ?? '')?.[1];
  if (!code || cells.length !== 5) continue;
  if (TABLE.has(code)) throw new Error(`limits.md: ${code} twice`);
  const numbers = [...cells[3].matchAll(/\d[\d,]*/g)].map((m) => Number(m[0].replaceAll(',', '')));
  TABLE.set(code, { checked: cells[2], numbers });
}
// The error kind of each Checked cell, as the registry's Kind column writes it.
const KIND = { intake: 'validation of the file', 'validation of a node': 'validation', load: 'load', 'load; intake, on an embedded supplied mesh': 'load; validation of the file, on an embedded supplied mesh', evaluation: 'evaluation', 'load; evaluation': 'load for `flatten`; evaluation', 'load; evaluation, step 4': 'load; evaluation, step 4, through a slot value', 'evaluation, step 4': 'evaluation, step 4' };

// ---- Building blocks ----

const ZERO = 'sha256-' + '0'.repeat(64);
const doc = (name, members) => ({
  form: 'source', kind: 'definition', id: `example.org/limits/${name}`, version: '1.0.0',
  language: 'ifcx-param/1.0', class: 'IfcBuildingElementProxy', ...members,
});
// A data package, of one lookup column and no rows unless `members` says otherwise.
const pkg = (name, members) => ({
  form: 'canonical', kind: 'package', id: `example.org/limits/${name}`, version: '1.0.0', language: 'ifcx-param/1.0',
  for: 'example.org/limits/product', licence: 'CC0-1.0', outputGrant: 'ifcx-param-output-1.0',
  keys: ['k'], columns: { k: { role: 'lookup', type: 'integer' } }, rows: {}, ...members,
});
const key = (d) => `${d.id}@${d.version}`;
const V11 = { language: 'ifcx-param/1.1' };
// A host that gives an integer.
const HOST = { host: { from: 'parent', provides: { rating: { type: 'integer' } } } };
const block = { op: 'block', id: 'box', x: '= [0 m, 1 m]', y: '= [0 m, 1 m]', z: '= [0 m, 1 m]' };
const body = (...ops) => ({ representations: [{ identifier: 'Body', ops }] });
const useOf = (d) => ({ op: 'use', id: 'u', ref: { definition: key(d), digest: ZERO } });
const list = (n, f) => Array.from({ length: n }, (_, i) => f(i));
const nest = (n, inner, wrap) => { let v = inner; for (let i = 0; i < n; i++) v = wrap(v); return v; };
// `part` names a second number of a limit, which `PARTS` places in its Number cell.
const PARTS = { limitTable: { cells: 1 } };
const limitOf = (code, part) => TABLE.get(code).numbers[part ? PARTS[code][part] : 0];
// The kind a case's outcome carries: the first word of the registry kind of its Checked cell.
const err = (code) => ({ kind: KIND[TABLE.get(code).checked].split(' ')[0].replace(';', ''), code });

// ---- Cases ----

// A case holds `text` or `value` (an expression, as numerics.json evaluates one) or `document`, a
// definition or a data package (with `bundle`, the definitions its uses name), the count it reaches, and its outcome.
const cases = [];
const add = (code, id, count, fields, outcome) => cases.push({ id, code, count, ...fields, outcome });
// For each limit: `make(n)` gives each case's id prefix and fields, at the limit (outcome `atLimit`)
// and one past it (the limit's own error).
const pair = (code, make, atLimit = 'ok', part = undefined) => [limitOf(code, part), limitOf(code, part) + 1].forEach((n, i) => {
  for (const [id, fields] of make(n)) add(code, `${id}-${n}`, n, fields, i === 0 ? atLimit : err(code));
});

// JSON nesting: arrays nested in a derived value at depth 3 of the document. No member takes free
// JSON that deep, so at the limit the arrays break other load rules: a load error with any code
// but its own.
pair('limitJsonDepth', (n) => [['json-depth', { document: doc(`json-depth-${n}`, { derived: { v: { type: 'integer', expr: nest(n - 3, 0, (v) => [v]) } } }) }]],
  { kind: 'load' });
// JSON nesting of the canonical form: a block whose x is a list holding 254 nested abs around a
// quantity, which canonical form nests BASE deep with the document around it; each group adds 2
// and a repeat 1. The source nests under 100.
const ABS = 254, SHELL = 10, BASE = SHELL + 2 * ABS;
const canonicalDepth = (name, groups, repeats) => {
  let op = { ...block, x: `= [${'abs('.repeat(ABS)}0 m${')'.repeat(ABS)}, 1 m]` };
  for (let i = 0; i < repeats; i++) op = { op: 'repeat', id: `r${i}`, index: `i${i}`, count: 1, max: 1, body: op };
  for (let i = 0; i < groups; i++) op = { op: 'group', id: `g${i}`, ops: [op] };
  return { document: doc(name, body(op)), canonical: true };
};
pair('limitJsonDepth', (n) => [['json-depth-canonical', canonicalDepth(`json-depth-canonical-${n}`, (n - BASE) >> 1, (n - BASE) & 1)]]);
add('limitJsonDepth', 'json-depth-canonical-42-groups', BASE + 2 * 42, canonicalDepth('json-depth-canonical-42-groups', 42, 0), err('limitJsonDepth'));
// JSON nesting of a data package, in a migration, which the schema leaves open.
pair('limitJsonDepth', (n) => [['package-depth', { document: pkg(`package-depth-${n}`, { migrations: nest(n - 1, 0, (v) => [v]) }) }]]);
// Names: characters are code points, so a name holding one outside the BMP is a UTF-16 code unit
// longer than its count. An input id, a document id, an op id, a property key, a row id and a part;
// then an unknown member, which breaks another rule at the limit and only its own past it.
{
  const long = (n) => 'n'.repeat(n);
  const wide = (n) => '\u{1f600}' + long(n - 1);
  const named = (what, n, members) => [`name-${what}`, { document: doc(`name-${what}-${n}`, members) }];
  pair('limitName', (n) => [
    named('input', n, { inputs: { [long(n)]: { type: 'integer', default: 1 } } }),
    ['name-document', { document: doc('d'.repeat(n - 'example.org/limits/'.length), {}) }],
    named('datum', n, { ...V11, datums: { [long(n)]: { plane: 'x', at: '= 0 m' } } }),
    named('context', n, { ...V11, context: { [long(n)]: { kind: 'viewCut' } } }),
    named('context-field', n, { ...V11, context: { host: { from: 'parent', provides: { [long(n)]: { type: 'length' } } } } }),
    named('output', n, { ...V11, interface: { outputs: { [long(n)]: { type: 'integer', expr: '= 1' } } } }),
    named('op', n, body({ ...block, id: long(n) })),
    named('property', n, { properties: { [wide(n)]: '= 1' } }),
    named('row', n, { tables: { t: { keys: ['k'], columns: { k: { role: 'lookup', type: 'integer' } }, rows: { [long(n)]: { k: 1 } } } } }),
    named('element-view', n, { ...V11, ...body({ op: 'element', id: 'e', class: 'IfcMember', representations: [{ identifier: 'Body', targetView: long(n), ops: [] }] }) }),
    named('part', n, { inputs: { mat: { type: 'material', default: { uri: 'https://example.org/steel' } } }, ...body({ ...block, material: '= mat', part: wide(n) }) }),
  ]);
  pair('limitName', (n) => [
    ['package-name-id', { document: pkg('p'.repeat(n - 'example.org/limits/'.length), {}) }],
    ['package-name-row', { document: pkg(`package-name-row-${n}`, { rows: { [long(n)]: { k: 1 } } }) }],
  ]);
  pair('limitName', (n) => [named('unknown', n, { [wide(n)]: 1 })], { kind: 'load' });
}
// AST depth: n − 1 nested abs around a literal, as text and as AST nodes.
pair('limitAstDepth', (n) => [
  ['ast-depth-text', { text: `= ${'abs('.repeat(n - 1)}1${')'.repeat(n - 1)}` }],
  ['ast-depth-ast', { value: nest(n - 1, { op: 'lit', args: [1] }, (a) => ({ op: 'abs', args: [a] })) }],
]);
// AST nodes: one max call over n − 2 zeros, plus a derived literal.
pair('limitAstNodes', (n) => [['ast-nodes', { document: doc(`ast-nodes-${n}`, { derived: {
  a: { type: 'integer', expr: `= max(${list(n - 2, () => '0').join(',')})` }, b: { type: 'integer', expr: '= 0' },
} }) }],
// The same with the `at` of a datum for the derived literal.
['ast-nodes-datum', { document: doc(`ast-nodes-datum-${n}`, { ...V11, derived: { a: { type: 'integer', expr: `= max(${list(n - 2, () => '0').join(',')})` } },
  datums: { left: { plane: 'x', at: '= 0 m' } } }) }],
// And with the expression of an output.
['ast-nodes-output', { document: doc(`ast-nodes-output-${n}`, { ...V11, derived: { a: { type: 'integer', expr: `= max(${list(n - 2, () => '0').join(',')})` } },
  interface: { outputs: { o: { type: 'integer', expr: '= 0' } } } }) }]]);
pair('limitPow', (n) => [['pow', { text: `= pow(2, ${n})` }]]);
// Digits: 1 and then n − 1 fraction zeros, as a numeral and as a q.
pair('limitDigits', (n) => [
  ['digits-numeral', { text: `= 1.${'0'.repeat(n - 1)}` }],
  ['digits-q', { value: { q: `1.${'0'.repeat(n - 1)}`, u: 'm' } }],
]);
// Unit names: m joined by `.`, after a numeral in text and as a u.
pair('limitUnitNames', (n) => {
  const u = list(n, () => 'm').join('.');
  return [['unit-names-text', { text: `= 1 ${u}` }], ['unit-names', { value: { q: '1', u } }]];
});
pair('limitExponent', (n) => [['exponent-literal', { value: { op: 'lit', args: [1, { m: n }] } }]]);
// Typing results: pow nested seven deep with exponent 16, closed by 7 or 8, gives 7 × 16^7 within
// the limit and 8 × 16^7 = 2^31, the limit plus one.
for (const last of [7, 8]) {
  add('limitExponent', `exponent-pow-${last * 16 ** 7}`, last * 16 ** 7,
    { text: `= ${'pow('.repeat(8)}1 m${', 16)'.repeat(7)}, ${last})`, ...(last === 8 ? { typing: true } : {}) },
    last === 7 ? 'ok' : err('limitExponent'));
}
// Elements the flatten calls of one expression give: one call over two lists, and a call in a call,
// whose 3,000 elements count twice.
for (const n of [limitOf('limitListLength'), limitOf('limitListLength') + 1]) {
  const zeros = (k) => `[${list(k, () => '0').join(',')}]`;
  const past = n > limitOf('limitListLength');
  for (const [id, text] of [['flatten', `= len(flatten([${zeros(5000)}, ${zeros(n - 5000)}]))`],
    ['flatten-nested', `= len(flatten([flatten([${zeros(3000)}]), ${zeros(n - 6000)}]))`]]) {
    add('limitListLength', `${id}-${n}`, n, { text, ...(past ? { typing: true } : {}) }, past ? err('limitListLength') : 'ok');
  }
  // In an expression that reads a field of a context, in a branch that is not taken where the context is unbound, and in one that reads a datum.
  for (const [id, members, type, text] of [
    ['context', { context: HOST }, 'integer', `= if(isBound(host), len(flatten([${zeros(5000)}, [host.rating, ${zeros(n - 5001).slice(1)}])), 0)`],
    ['datum', { datums: { left: { plane: 'x', at: '= 1 m' } } }, 'length', `= left * len(flatten([${zeros(5000)}, ${zeros(n - 5000)}]))`]]) {
    add('limitListLength', `flatten-${id}-${n}`, n, { document: doc(`flatten-${id}-${n}`, { ...V11, ...members, derived: { a: { type, expr: text } } }), ...(past ? { typing: true } : {}) }, past ? err('limitListLength') : 'ok');
  }
}
// Points: a comb, counter-clockwise: along y = 0, then back along a top edge zigzagging between 1 and 2.
pair('limitPoints', (n) => {
  const pts = [[0, 0], [n - 3, 0], ...list(n - 2, (i) => [n - 3 - i, 1 + ((n - 3 - i) % 2)])];
  return [['points', { document: doc(`points-${n}`, body({ op: 'extrude', id: 'e', depth: '= 1 m',
    profile: { op: 'polygon', id: 'p', points: `= [${pts.map(([x, y]) => `[${x} m,${y} m]`).join(',')}]` } })) }]];
});
const symbol = (ops) => ({ ...V11, representations: [{ identifier: 'FootPrint', targetView: 'PLAN_VIEW', ops }] });
const drawn = { class: 'cut', style: 'edge' };
pair('limitPoints', (n) => [['polyline', { document: doc(`polyline-${n}`, symbol([
  { op: 'polyline', id: 'path', ...drawn, points: '= [' + list(n, (i) => '[' + i + ' m,0 m]').join(',') + ']' },
])) }]]);
const drawing = (ops) => ({ inputs: {}, ...symbol(ops) });
// A full turn gives 33 samples for one two-element list. An n-point polyline
// evaluates a list of n two-element lists. The closing copy costs no list bytes.
const turns = (count) => ({ op: 'repeat', index: 'i', count, max: count, body: {
  op: 'arc', ...drawn, center: '= [0 m,0 m]', radius: '= 1 m', start: '= 0 deg', end: '= 360 deg',
} });
const runs = (count, length, closed = false) => ({ op: 'repeat', index: 'i', count, max: count, body: {
  op: 'polyline', ...drawn, closed, points: '= [' + list(length, (i) => '[' + i + ' m,0 m]').join(',') + ']',
} });
// 10,000 × 33 + 6,700 × 100 = 1,000,000 points. Both cases spend 16,240,000 list bytes.
pair('limitOutput', (n) => [['curve-points', { document: doc('curve-points-' + n, drawing([
  turns(10000), runs(6699, 100), runs(1, 100, n > 1000000),
])) }]]);
// 9,306 × 33 + 6,872 × 100 + 56 × 101 + 47 = 1,000,001 points. The last XY list
// takes the byte count to 8 × (2 × 9,306 + 3 × 692,847), before that run can be kept.
add('limitListBytes', 'curve-list-before-output', 16777224, {
  document: doc('curve-list-before-output', drawing([turns(9306), runs(6872, 100), runs(56, 100, true), runs(1, 47)])),
}, err('limitListBytes'));
// Two repeats under 53 groups each. The path is 350 ASCII characters, so a 50-character
// style, class cut and three pairs of quotes cost 409 bytes. Six of ten styles add one byte.
// 8192 × (6 × 410 + 4 × 409) = 32 MiB. Lengthen one style in the last iteration for +1.
pair('limitRecordText', (n) => [['curve-text', { document: doc('curve-text-' + n, drawing(
  [8191, 1].map((count) => nest(53, {
    op: 'repeat', index: 'i', count, max: count, body: list(10, (i) => ({
      op: 'line', class: 'cut', from: '= [0 m,0 m]', to: '= [1 m,0 m]',
      style: 's'.repeat(i < 6 || (i === 6 && count === 1 && n > 33554432) ? 51 : 50),
    })),
  }, (op) => ({ op: 'group', ops: [op] }))),
)) }]]);
// The flatten bound applies while typing, before the polyline sees a list.
pair('limitListLength', (n) => [['curve-flatten', { document: doc('curve-flatten-' + n, drawing([
  { op: 'polyline', ...drawn, points: '= flatten([[' + list(n, (i) => '[' + i + ' m,0 m]').join(',') + ']])' },
])) }]]);
pair('limitRepeat', (n) => [['repeat', { document: doc(`repeat-${n}`, body({ op: 'repeat', id: 'r', index: 'i', count: 1, max: n, body: block })) }]]);
// Weighted cost: two nested repeats over an empty group, work no record meters, and a derived value
// of k nodes that makes up the rest. Then one case per weight of limits.md (Op weights): the op
// next to those repeats, so that a weight one too low or too high moves the outcome.
{
  const w = (...ops) => ops.reduce((s, o) => s + WEIGHTS.get(o), 0);
  // The document that costs n in all, `cost` of it in the ops given.
  const costing = (name, n, ops, cost, members = {}) => {
    const a = 1000;
    const outer = w('repeat') + 1; // its weight and its count
    const b = Math.floor((n - cost - 2 * outer - 2) / (a * w('group'))) - Math.ceil(outer / w('group'));
    const k = n - cost - outer - a * (outer + b * w('group'));
    const inner = { op: 'repeat', id: 's', index: 'j', count: 1, max: b, body: { op: 'group', id: 'g', ops: [] } };
    return doc(name.toLowerCase(), {
      ...members,
      derived: { a: { type: 'integer', expr: `= max(${list(k - 1, () => '0').join(', ')})` } },
      ...body(...ops, { op: 'repeat', id: 'r', index: 'i', count: 1, max: a, body: inner }),
    });
  };
  const LENGTH = '= 1 m';
  // Each profile and its nodes. A polygon's are its list, three points and their coordinates.
  const PROFILES = {
    rectangle: [{ x: LENGTH, y: LENGTH }, 2],
    rectangleHollow: [{ x: LENGTH, y: LENGTH, wall: '= 0.1 m' }, 3],
    circle: [{ radius: LENGTH }, 1],
    circleHollow: [{ radius: LENGTH, wall: '= 0.1 m' }, 2],
    polygon: [{ points: '= [[0 m, 0 m], [1 m, 0 m], [0 m, 1 m]]' }, 10],
  };
  const solid = (op, profile) => {
    const [members, nodes] = PROFILES[profile];
    const own = op === 'extrude' ? { depth: LENGTH } : { angle: '= 90 deg' };
    return [{ op, id: 'x', ...own, profile: { op: profile, ...members } }, w(op, profile) + 1 + nodes];
  };
  const leaf = doc('cost-empty', body());
  const count = { type: 'integer', default: 0 };
  const KEYED = { key: '= format(i, "0")', keyKind: 'ordinal' };
  const both = { side: { type: { enum: 'Side' }, default: { enum: 'Side', member: 'left' } } };
  // Each placement of it reads the two inputs again, and pays nothing for the use that no iteration reaches.
  const placed = doc('cost-placed', { inputs: { a: count, b: count }, ...body({ ...KEYED, op: 'repeat', id: 'r', index: 'i', count: 0, max: 0, body: useOf(leaf) }) });
  // An inline table that compares the two inputs, one that compares one, and one that only looks up.
  const row = (...ids) => ({ columns: Object.fromEntries(ids.map((id) => [id, { role: 'input' }])), rows: { r: Object.fromEntries(ids.map((id) => [id, 0])) } });
  const checked = doc('cost-checked', { inputs: { a: count, b: count, m: { type: 'material', default: { uri: 'https://example.org/steel' } } },
    tables: { both: row('a', 'b'), one: row('a'), read: { keys: ['k'], columns: { k: { role: 'lookup', type: 'integer' } }, rows: { r: { k: 0 } } } }, ...body({ op: 'group', id: 'g', ops: [] }) });
  const checking = ['checked', { ...useOf(checked), id: 'x' }, w('use') + 3 + (1 + 2) + (1 + 1) + w('group')];
  const placing = (shared) => [`placed${shared ? '-shared' : ''}`, { ...useOf(placed), id: 'x', ...(shared && { shared }) }, w('use') + 2 + w('repeat') + 1];
  const one = [
    ['switch', { op: 'switch', id: 'x', on: '= side', cases: { left: [], right: [] } }, w('switch') + 1, { enums: { Side: ['left', 'right'] }, inputs: both }],
    ['use', { ...useOf(leaf), id: 'x' }, w('use') + 1],
    placing(false), placing(true), checking,
    // Its three members are lists of two numbers.
    ['block', { ...block, id: 'x' }, w('block') + 9],
    // A digest chosen by value is resolved in step 6, so the case loads without the mesh.
    ['mesh', { op: 'mesh', id: 'x', digest: `= if(true, "${ZERO}", "${ZERO}")` }, w('mesh') + 1 + 1 + 2 * 2],
    ...Object.keys(PROFILES).map((p) => [`extrude-${p}`, ...solid('extrude', p)]),
    ['revolve-rectangle', ...solid('revolve', 'rectangle')],
    // A `when` of 12 nodes, and the 5 elements that its `flatten` gives.
    ['flatten', { ...block, id: 'x', when: '= len(flatten([[1, 2, 3], [4, 5]])) == 5' }, w('block') + 9 + 12 + 5, { language: 'ifcx-param/1.1' }],
    // The same with a field of a context for one of the elements: a name is one node.
    ['flatten-context', { ...block, id: 'x', when: '= len(flatten([[1, host.rating, 3], [4, 5]])) == 5' }, w('block') + 9 + 12 + 5, { ...V11, context: HOST }],
    // The same in the key of a repeat of 3, whose every iteration counts both.
    ['flatten-key', { op: 'repeat', id: 'x', index: 'k', count: 0, max: 3, key: '= format(k + len(flatten([[1], [2, 3]])), "0")', body: [] }, w('repeat') + 1 + 3 * (12 + 3), { language: 'ifcx-param/1.1' }],
    // Three blocks beside a boolean of them, which counts its own weight and one for each name, and not its operands again.
    ...['union', 'difference'].map((op) => [op, { op: 'group', id: 'x', ops: [{ op, id: 'y', of: ['p', 'q', 't'] }, ...['p', 'q', 't'].map((id) => ({ ...block, id }))] },
      w('group', op) + 3 + 3 * (w('block') + 9)]),
    // A block that two places draw and that counts nothing where it is written.
    ['place', { op: 'group', id: 'x', ops: [{ op: 'place', id: 'y', of: ['p'] }, { op: 'place', id: 'z', of: ['p'] }, { ...block, id: 'p' }] },
      w('group') + 2 * (w('place', 'block') + 1 + 9), V11],
    // A union that one draws with its block, which counts where it is written too, as a boolean names it.
    ['mirror', { op: 'group', id: 'x', ops: [{ op: 'mirror', id: 'y', of: ['u'], plane: { x: '= 1 m' } }, { op: 'union', id: 'u', of: ['p'] }, { ...block, id: 'p' }] },
      w('group', 'mirror', 'union', 'block', 'block') + 1 + 1 + 1 + 2 * 9, V11],
    // Its entries, one of them empty, and what its properties, its attributes and the `when` of an entry hold.
    ['element', { op: 'element', id: 'x', class: 'IfcMember', properties: { p: '= 1 m', q: { expr: '= 1 m', when: '= true' } }, ifc: { Tag: '= "t"' },
      representations: [{ identifier: 'Body', when: '= 1 == 1', ops: [{ ...block, id: 'p' }] }, { identifier: 'Body', ops: [] }] }, w('element', 'block') + 2 + 1 + 2 + 1 + 3 + 9, V11],
    // What holds no op and no expression counts 1: each iteration, the port, and the entry added below.
    ['repeat-empty', { op: 'repeat', id: 'x', index: 'k', count: 0, max: 3, body: [] }, w('repeat') + 1 + 3],
    // The expression of an output counts its nodes.
    ['output', { op: 'group', id: 'x', ops: [] }, w('group') + 3, { ...V11, interface: { outputs: { o: { type: 'integer', expr: '= 1 + 1' } } } }],
    // The ops of a void count as those of an entry, and a void without one counts 1.
    ['void', { op: 'group', id: 'x', ops: [] }, w('group', 'block') + 9 + 1, { ...V11, interface: { voids: { a: { ...block, id: 'p' }, b: [] } } }],
    ['port', { op: 'group', id: 'x', ops: [] }, w('group') + 1, { interface: { ports: { p: { frame: {}, domain: 'CABLE', flow: 'SINK' } } } }],
  ];
  // The document past the limit names one more operand than the one at it, and nothing else differs.
  const named = (n) => {
    const of = ['p', 'q', 't'].slice(0, n === limitOf('limitCost') ? 2 : 3);
    return costing('cost-of', n, [{ op: 'union', id: 'y', of }, ...['p', 'q', 't'].map((id) => ({ ...block, id }))], w('union') + of.length + 3 * (w('block') + 9));
  };
  const entry = (n) => { const d = costing(`cost-entry-${n}`, n, [], 1); return { ...d, representations: [...d.representations, { identifier: 'Body', targetView: 'empty', ops: [] }] }; };
  pair('limitCost', (n) => [
    ['cost', { document: costing(`cost-${n}`, n, [], 0) }],
    ['cost-of', { document: named(n) }],
    ['cost-entry', { document: entry(n) }],
    ...[
      ['line', { from: '= [0 m, 0 m]', to: '= [1 m, 0 m]' }, 6],
      ['arc', { center: '= [0 m, 0 m]', radius: LENGTH, start: '= 0 deg', end: '= 90 deg' }, 6],
      ['polyline', { points: '= [[0 m,0 m],[1 m,0 m]]' }, 7],
    ].map(([op, args, nodes]) => {
      const d = costing('cost-' + op + '-' + n, n, [{ op, id: 'x', ...drawn, ...args }], w(op) + nodes);
      return ['cost-' + op, { document: { ...d, ...symbol(d.representations[0].ops) } }];
    }),
    ...one.map(([name, op, cost, members]) => [`cost-${name}`, { document: costing(`cost-${name}-${n}`, n, [op], cost, members),
      ...(op.op === 'use' && { bundle: { [key(leaf)]: leaf, ...(name === 'checked' ? { [key(checked)]: checked } : name !== 'use' && { [key(placed)]: placed }) } }) }]),
  ]);
}
// Nested booleans: a chain of n unions over a block; n / 2 unions, each of a group that holds the
// next and counts one more for the union it stands for, with one union around them when n is odd;
// and a union of a use, which counts one, of a definition with n - 2.
const union = (id, of) => ({ op: 'union', id, of: [of] });
const unions = (n) => [...list(n, (i) => union(`u${i}`, i + 1 < n ? `u${i + 1}` : 'box')), block];
// Each root visits itself, the common union, 30 unions and 30 groups,
// plus seven children. The boolean names count 1 + 30 + 30*30. Moving
// one group out of reach costs one visit, replaced by an eighth child.
function drawnEntry(identifier, count, mode = '') {
  const prefix = identifier.toLowerCase();
  const elsewhere = mode === 'elsewhere';
  const empty = () => ({ op: 'group', ops: [] });
  const groups = list(30, (i) => ({ ...empty(), id: `${prefix}g${i}` }));
  groups[0].ops = list(elsewhere ? 8 : 7, empty);
  const sides = list(30, (i) => ({ op: 'union', id: `${prefix}s${i}`, of: groups.map((o) => o.id) }));
  if (elsewhere) {
    const inner = groups.pop();
    groups.push({ op: 'group', ops: [inner] });
  }
  const middle = { op: 'union', id: `${prefix}m`, of: sides.map((o) => o.id) };
  const roots = list(Math.floor(count / 1000), (i) => union(`${prefix}u${i}`, middle.id));
  if (count % 1000) roots.push({ ...empty(), id: `${prefix}extra` });
  const place = { op: 'place', of: roots.map((o) => o.id) };
  const ops = [...groups, ...sides, middle, ...roots];
  // Reusing a root in a second placement adds nothing.
  if (mode === 'zero') ops.push({ op: 'repeat', index: 'i', count: 0, max: 0, body: place });
  else if (elsewhere) ops.push(place);
  else ops.push(place, { op: 'mirror', of: [roots[0].id], plane: { x: '= 0 m' } });
  return { identifier, ops };
}
const drawnDoc = (id, ...representations) => ({ document: doc(id, { ...V11, representations }) });
pair('limitDrawn', (n) => [
  ['drawn', drawnDoc(`drawn-${n}`, drawnEntry('Body', n))],
  // The Body and the void each have about half.
  ['drawn-void', { document: doc(`drawn-void-${n}`, { ...V11, representations: [drawnEntry('Body', 500000)], interface: { voids: { hole: drawnEntry('Void', n - 500000).ops } } }) }],
]);
// At the limit, the walk finishes and only the placement's sibling check
// fails. Visiting the outside operand would instead exceed the limit.
const outside = (n) => [drawnEntry('Body', n - 1000), drawnEntry('Clearance', 1000, 'elsewhere')];
const atDrawn = limitOf('limitDrawn');
add('limitDrawn', 'drawn-elsewhere-at', atDrawn, drawnDoc('drawn-elsewhere-at', ...outside(atDrawn)), { kind: 'load' });
for (const mode of ['zero', 'elsewhere', 'entries']) {
  const n = limitOf('limitDrawn') + 1;
  // In the last walk the name of an operand outside the list still
  // counts. The limit stops that walk before its sibling check.
  let entries;
  if (mode === 'elsewhere') entries = outside(n);
  else if (mode === 'entries') entries = [drawnEntry('Body', 500000), drawnEntry('Clearance', n - 500000)];
  else entries = [drawnEntry('Body', n, mode)];
  add('limitDrawn', `drawn-${mode}`, n, drawnDoc(`drawn-${mode}`, ...entries), err('limitDrawn'));
}
pair('limitBooleanDepth', (n) => {
  let ops = [block];
  for (let i = n >> 1; i > 0; i--) ops = [union(`u${i}`, `g${i}`), { op: 'group', id: `g${i}`, ops }];
  if (n & 1) ops.unshift(union('u0', 'u1'));
  const leaf = doc(`boolean-depth-leaf-${n}`, body(...unions(n - 2)));
  return [
    ['boolean-depth', { document: doc(`boolean-depth-${n}`, body(...unions(n))) }],
    ['boolean-depth-groups', { document: doc(`boolean-depth-groups-${n}`, body(...ops)) }],
    // A mirror as an operand counts one, and what it draws.
    ['boolean-depth-mirror', { document: doc(`boolean-depth-mirror-${n}`, { ...V11, ...body(union('top', 'm'), { op: 'mirror', id: 'm', of: ['u0'], plane: { x: '= 1 m' } }, ...unions(n - 2)) }) }],
    ['boolean-depth-use', { document: doc(`boolean-depth-use-${n}`, body(union('top', 'u'), useOf(leaf))), bundle: { [key(leaf)]: leaf } }],
  ];
});
pair('limitTable', (n) => {
  const rows = Object.fromEntries(list(n, (i) => [`r${i}`, { k: i }]));
  return [
    ['table-rows', { document: doc(`table-rows-${n}`, { tables: { t: { keys: ['k'], columns: { k: { role: 'lookup', type: 'integer' } }, rows } } }) }],
    ['package-rows', { document: pkg(`package-rows-${n}`, { rows }) }],
  ];
});
// Table cells: a row may leave cells out, and rows times columns counts them all the same, so empty
// rows keep the file small. 1,000,001 is 9,901 × 101, both within the rows.
pair('limitTable', (n) => {
  const columns = n % 100 === 0 ? 100 : 101;
  const table = {
    keys: ['c0'], columns: Object.fromEntries(list(columns, (i) => [`c${i}`, { role: 'lookup', type: 'integer' }])),
    rows: Object.fromEntries(list(n / columns, (i) => [`r${i}`, {}])),
  };
  return [
    ['table-cells', { part: 'cells', document: doc(`table-cells-${n}`, { tables: { t: table } }) }],
    ['package-cells', { part: 'cells', document: pkg(`package-cells-${n}`, table) }],
  ];
}, 'ok', 'cells');
// use depth: a chain of n uses, each definition using the next; the last holds a block.
pair('limitUseDepth', (n) => {
  const chain = [doc(`use-depth-${n}-${n}`, body(block))];
  for (let i = n - 1; i >= 0; i--) chain.unshift(doc(`use-depth-${n}-${i}`, body(useOf(chain[0]))));
  const [root, ...rest] = chain;
  // n elements, each in the one before; and n - 3 of them around a use of a definition with two and a block.
  const nested = (n, inner, id) => list(n, (i) => `${id}${i}`).reduce((ops, e) => [{ op: 'element', id: e, class: 'IfcMember', representations: [{ identifier: 'Body', ops }] }], inner);
  const inner = doc(`use-depth-element-leaf-${n}`, { ...V11, ...body(...nested(2, [block], 'f')) });
  return [['use-depth', { document: root, bundle: Object.fromEntries(rest.map((d) => [key(d), d])) }],
    ['use-depth-element', { document: doc(`use-depth-element-${n}`, { ...V11, ...body(...nested(n, [block], 'e')) }) }],
    ['use-depth-element-use', { document: doc(`use-depth-element-use-${n}`, { ...V11, ...body(...nested(n - 3, [useOf(inner)], 'e')) }), bundle: { [key(inner)]: inner } }]];
});
// use occurrences: one use in a repeat whose max is n, and the same repeat drawn by a place alone.
pair('limitUseCount', (n) => {
  const leaf = doc(`use-count-leaf-${n}`, body(block));
  const member = (id, ...ops) => ({ op: 'element', id, class: 'IfcMember', representations: [{ identifier: 'Body', ops }] });
  const framed = doc(`use-count-framed-${n}`, { ...V11, ...body(member('m', block)) });
  const repeat = { op: 'repeat', id: 'r', index: 'i', count: 1, max: n, key: '= format(i, "0")', keyKind: 'ordinal', body: useOf(leaf) };
  return [
    ['use-count', { document: doc(`use-count-${n}`, body(repeat)), bundle: { [key(leaf)]: leaf } }],
    // Each iteration reaches a use and the element in its definition; past the limit one element more stands beside.
    ['use-count-element', { document: doc(`use-count-element-${n}`, { ...V11, ...body({ ...repeat, max: Math.floor(n / 2), body: useOf(framed) }, ...list(n % 2, () => member('e'))) }), bundle: { [key(framed)]: framed } }],
    ['use-count-place', { document: doc(`use-count-place-${n}`, { ...V11, ...body(repeat, { op: 'place', id: 'p', of: ['r'] }) }), bundle: { [key(leaf)]: leaf } }],
  ];
});
// Slots by path, all unset: 64 uses of a definition with 64 uses of one whose slots take EACH bytes at
// each path, and slots in the root for the rest. The root's uses sit in a repeat whose max is 0.
{
  const slot = { type: { slot: { class: 'IfcBuildingElementProxy', requires: {} } }, optional: true };
  const MEMBER = 77, USES = 64;
  // Ids of slots whose paths, `before` bytes and the id, take `bytes` bytes in all.
  const fill = (bytes, before) => {
    const n = Math.ceil(bytes / (MEMBER + before + 240));
    const each = Math.floor(bytes / n);
    return list(n, (i) => `s${i}_`.padEnd(each - MEMBER - before + (i < bytes - n * each ? 1 : 0), 'x'));
  };
  const reading = (ids) => ({ inputs: Object.fromEntries(ids.map((id) => [id, slot])) });
  const slots = (ids) => ids.map((id, i) => ({ op: 'use', id: `v${i}`, slot: id }));
  const two = (i) => String(i).padStart(2, '0');
  const uses = (d, n = USES) => list(n, (i) => ({ ...useOf(d), id: `u${two(i)}` }));
  const none = (ops) => ({ op: 'repeat', id: 'r', index: 'i', count: 0, max: 0, key: '= format(i, "0")', keyKind: 'ordinal', body: ops });
  // Op ids are unique in a definition, so those of a second entry start with `c`.
  const apart = (o) => ({ ...o, id: `c${o.id.slice(o.op === 'use' && o.ref ? 1 : 0)}`, ...(o.ops && { ops: o.ops.map(apart) }), ...(o.body && { body: o.body.map(apart) }) });
  const entries = (identifiers, ops) => ({ representations: identifiers.map((identifier, i) => ({ identifier, ops: i ? ops(identifier).map(apart) : ops(identifier) })) });
  const bundle = (...docs) => Object.fromEntries(docs.map((d) => [key(d), d]));
  const most = limitOf('limitSlotBytes');
  const EACH = most / USES ** 2 - 1;
  // The two definitions below the root, `n` uses in the first.
  const below = (name, n, identifiers = ['Body']) => {
    const ids = fill(EACH, 'u00/u00/'.length);
    const leaf = doc(`${name}-leaf`, { ...reading(ids), ...entries(identifiers, () => slots(ids)) });
    return [doc(`${name}-mid`, entries(identifiers, () => [{ op: 'group', id: 'g', when: '= false', ops: uses(leaf, n) }])), leaf];
  };
  const rest = (n) => fill(n - USES ** 2 * EACH, 0);
  pair('limitSlotBytes', (n) => {
    const name = `slot-bytes-${n}`;
    const [mid, leaf] = below(name, USES);
    return [['slot-bytes', { document: doc(name, { ...reading(rest(n)), ...body(none([...uses(mid), ...slots(rest(n))])) }), bundle: bundle(leaf, mid) }]];
  });
  // Two shared children with half the paths each, which their own body keys hold.
  pair('limitSlotBytes', (n) => {
    const name = `slot-bytes-shared-${n}`;
    const [mid, leaf] = below(name, USES / 2);
    const half = doc(`${name}-half`, body(none(uses(mid))));
    const shared = uses(half, 2).map((u) => ({ ...u, shared: true }));
    return [['slot-bytes-shared', { document: doc(name, { ...reading(rest(n)), ...body(...shared, ...slots(rest(n))) }), bundle: bundle(leaf, mid, half) }]];
  });
  // As many bytes for each of two identifiers: the greater counts, not their sum.
  pair('limitSlotBytes', (n) => {
    const name = `slot-bytes-identifiers-${n}`;
    const both = ['Body', 'Clearance'];
    const [mid, leaf] = below(name, USES, both);
    const ops = (identifier) => [none([...uses(mid), ...slots(rest(identifier === 'Body' ? most : n))])];
    return [['slot-bytes-identifiers', { document: doc(name, { ...reading([...new Set([...rest(most), ...rest(n)])]), ...entries(both, ops) }), bundle: bundle(leaf, mid) }]];
  });
}
// String length: concat of two halves, and a format pattern of n zeros.
pair('limitString', (n) => [
  ['string-concat', { text: `= concat("${'a'.repeat(n >> 1)}", "${'a'.repeat(n - (n >> 1))}")` }],
  ['string-format', { text: `= format(1, "${'0'.repeat(n)}")` }],
]);
// A string an expression reads: an input's value, its default, and the cell a lookup returns. Each
// starts with a character outside the BMP, as the names above.
pair('limitString', (n) => {
  const long = '\u{1f600}' + 'a'.repeat(n - 1);
  const s = { type: 'string', default: '' };
  const column = (type) => ({ role: 'lookup', type });
  return [
    ['string-input', { scope: { inputs: { s }, values: { s: long } }, text: '= s' }],
    ['string-default', { scope: { inputs: { s: { ...s, default: long } } }, text: '= s' }],
    ['string-lookup', { scope: { tables: { t: { keys: ['k'], columns: { k: column('integer'), v: column('string') }, rows: { r0: { k: 0, v: long } } } } },
      text: '= lookup(t, [0], "v", "exact")' }],
  ];
});
// lookup units: one exact lookup in a 1,000-row table with a key of N / 1,000 − 1 code points
// charges 1,000 × (1 + N / 1,000 − 1) = N; one more on a 1-row integer table adds 1.
{
  const N = limitOf('limitLookup');
  const probe = 'k'.repeat(N / 1000 - 1);
  const scope = { tables: {
    t: { keys: ['k'], columns: { k: { role: 'lookup', type: 'string' }, v: { role: 'lookup', type: 'integer' } },
      rows: Object.fromEntries(list(1000, (i) => [`r${i}`, { k: i === 999 ? probe : `k${i}`, v: 1 }])) },
    u: { keys: ['k'], columns: { k: { role: 'lookup', type: 'integer' }, v: { role: 'lookup', type: 'integer' } },
      rows: { r0: { k: 0, v: 1 } } },
  } };
  pair('limitLookup', (n) => [['lookup', { scope, text: `= lookup(t, ["${probe}"], "v", "exact")${n > N ? ' + lookup(u, [0], "v", "exact")' : ''}` }]]);
}

// These cases use literal lists and full turns only. Recount both budgets in evaluation
// order, including when regenerating. The general example evaluator does not meter list bytes.
function curveUsage(c) {
  const d = lower(c.document).doc;
  const { ev } = evaluator(d, {});
  let bytes = 0; let points = 0; let first;
  for (const { count, body } of d.representations[0].ops) {
    const arc = body.op === 'arc';
    const xy = ev(arc ? body.center : body.points);
    if (arc && ev(body.end) - ev(body.start) !== 2 * Math.PI) throw new Error('expected a full turn');
    const charge = 8 * (xy.length + (arc ? 0 : xy.reduce((n, point) => n + point.length, 0)));
    const samples = arc ? 33 : xy.length + Number(body.closed);
    const repetitions = ev(count);
    for (let i = 0; i < repetitions; i++) {
      bytes += charge;
      if (bytes > limitOf('limitListBytes')) first ??= 'limitListBytes';
      points += samples;
      if (points > limitOf('limitOutput')) first ??= 'limitOutput';
    }
  }
  if (c.code === 'limitListBytes' && points !== limitOf('limitOutput') + 1) throw new Error(c.id + ': expected competing point limit');
  if (first !== c.outcome.code) throw new Error(c.id + ': first limit is ' + (first ?? 'none'));
  return { limitListBytes: bytes, limitOutput: points };
}

const LIMITS = {};
for (const { code, part } of cases) LIMITS[part ? `${code}.${part}` : code] = limitOf(code, part);
const FIELDS = {
  format: 'ifcx-param-limit-vectors/1',
  description: 'Boundary vectors for spec/limits.md, generated by spec/tools/limits.mjs. See Vectors in limits.md. The curve point cases recount both list bytes and points. The example evaluator alone does not meter list bytes.',
  limits: LIMITS,
};
// One case per line, so a diff names the cases it changes.
const text = `{\n${Object.entries(FIELDS).map(([k, v]) => `  ${JSON.stringify(k)}: ${JSON.stringify(v)},\n`).join('')}`
  + `  "cases": [\n${cases.map((c) => '    ' + JSON.stringify(c)).join(',\n')}\n  ]\n}\n`;
const FILE = new URL('../vectors/limits.json', import.meta.url);

const curveCounts = new Map();
for (const c of cases) {
  if (c.code !== 'limitOutput' && c.code !== 'limitListBytes') continue;
  const usage = curveUsage(c);
  if (usage[c.code] !== c.count) throw new Error(c.id + ': wrong curve count');
  curveCounts.set(c, usage[c.code]);
}
if (process.argv.includes('--write')) { writeFileSync(FILE, text); console.log(`wrote ${cases.length} cases`); process.exit(0); }

let failures = 0;
const check = (cond, what) => { if (!cond) { failures++; console.log('FAIL ' + what); } };
let current = null;
try { current = readFileSync(FILE, 'utf8'); } catch (e) { if (e.code !== 'ENOENT') throw e; }
check(current === text, 'spec/vectors/limits.json is not what tools/limits.mjs gives; run it with --write');

// Every code of the table has a registry row whose Kind matches its Checked cell.
const registry = readFileSync(new URL('../error-codes.md', import.meta.url), 'utf8');
for (const [code, { checked }] of TABLE) check(registry.includes(`| \`${code}\` | ${KIND[checked]} |`), `error-codes.md has no row for ${code} of kind ${KIND[checked]}`);

// Recounts by the counting rules, independent of how a case was built (so they do not reuse the
// example lowering's own depth walk); every code with vectors has one.
const maxOf = (xs, f) => xs.reduce((m, x) => Math.max(m, f(x)), 0);
const jsonDepth = (v) => (v === null || typeof v !== 'object' ? 0 : 1 + maxOf(Object.values(v), jsonDepth));
const nodes = (n) => (n.op === 'lit' ? [] : n.args.filter((a) => a !== null && typeof a === 'object'));
const astDepth = (n) => 1 + maxOf(nodes(n), astDepth);
const quoted = (t) => [...t.matchAll(/"([^"]*)"/g)].map((m) => m[1]);
const recount = {
  // A canonical case by its shape: SHELL levels around the block's x list, 2 per abs, 2 per
  // group, 1 per repeat (canonicalDepth above), counted without the lowering it checks.
  limitJsonDepth: (c) => {
    if (!c.canonical) return jsonDepth(c.document);
    let d = SHELL, op = c.document.representations[0].ops[0];
    for (;;) {
      if (op.op === 'group') { d += 2; op = op.ops[0]; } else if (op.op === 'repeat') { d += 1; op = op.body; } else break;
    }
    return d + 2 * (op.x.split('abs(').length - 1);
  },
  // The longest member name or id string.
  limitName: (c) => maxOf([c.document], function longest(v) {
    if (v === null || typeof v !== 'object') return 0;
    const ids = Array.isArray(v) ? [] : [...Object.keys(v), ...['id', 'part', 'targetView'].map((k) => v[k]).filter((x) => typeof x === 'string')];
    return Math.max(maxOf(ids, (x) => [...x].length), maxOf(Object.values(v), longest));
  }),
  limitAstDepth: (c) => (c.value ? astDepth(c.value) : c.text.split('abs(').length),
  limitPow: (c) => Number(/pow\(2, (\d+)\)$/.exec(c.text)[1]),
  limitExponent: (c) => (c.value ? c.value.args[1].m : 16 ** (c.text.split('pow(').length - 2) * Number(/, (\d+)\)$/.exec(c.text)[1])),
  limitRecordText: (c) => c.document.representations[0].ops.reduce((total, root, index) => {
    let op = root; let path = '#/representations/0/ops/' + index;
    while (op.op === 'group') { path += '/ops/0'; op = op.ops[0]; }
    return total + op.count * op.body.reduce((sum, line, i) => sum + [path + '/body/' + i, line.style, line.class]
      .reduce((bytes, v) => bytes + Buffer.byteLength(JSON.stringify(v)), 0), 0);
  }, 0),
  limitOutput: (c) => curveCounts.get(c),
  limitListBytes: (c) => curveCounts.get(c),
  limitRepeat: (c) => c.document.representations[0].ops[0].max,
  // Every op's weight and the nodes of its lowered expressions, a repeat's body `max` times. It
  // holds for these shapes: a key only where `max` is 0 or the body is empty, one case or none that costs. A use adds what
  // it places: the inputs and the cost of its definition. A name in an `of` counts 1, and so do an
  // iteration, an entry and a port that hold nothing to count, and each element a `flatten` gives. A place
  // and a mirror count what they draw, and an op that only they name counts there alone.
  limitCost: function cost(c) {
    const { doc: d } = lower(c.document);
    const placed = (d) => entriesOf(lower(d).doc) + cost({ ...c, document: d });
    const [only, draws] = [placedIds(d.representations), placements(d.representations.flatMap((r, i) => r.ops.map((op, j) => [op, `/representations/${i}/ops/${j}`])))];
    const costed = (x) => {
      if (x === null || typeof x !== 'object') return 0;
      if (Array.isArray(x)) return x.filter((o) => !(o?.op && only.has(o.id))).reduce((s, o) => s + costed(o), 0);
      if (x.op === 'flatten') return 1 + x.args[0].args.reduce((s, l) => s + l.args.length, 0) + costed(x.args);
      if (isAstNode(x)) return x.op === 'lit' ? 1 + (typeof x.args[0] === 'string' ? Math.floor([...x.args[0]].length / 64) : 0) : 1 + costed(x.args);
      // The entries of an element count 1 each.
      if (x.op === 'element') return WEIGHTS.get('element') + x.representations.length + costed(x.properties) + costed(x.ifc) + costed(x.representations);
      const { body: inner, key, ...own } = x;
      return (x.op === 'use' ? placed(c.bundle[x.ref.definition]) : 0) + (WEIGHTS.get(x.op) ?? 0) + (x.of?.length ?? 0) + Object.values(own).reduce((s, v) => s + costed(v), 0)
        + (draws.get(x) ?? []).flatMap((named) => named.with).reduce((s, [o]) => s + costed(o), 0) + (inner ? x.max * Math.max(1, costed(key) + costed(inner)) : 0);
    };
    const each = (list) => Object.values(list ?? {}).reduce((s, x) => s + Math.max(1, costed(x)), 0);
    return costed(d.derived) + each(d.representations) + each(d.interface?.ports) + each(d.interface?.voids) + costed(d.interface?.outputs);
  },
  limitDrawn: (c) => drawnCount(c.document),
  // Booleans(d) by recursion over the ops these cases use, whose ids are unique in their document.
  limitBooleanDepth: (c) => {
    const depth = (d) => {
      const { ops } = d.representations[0];
      const byId = new Map(); const add = (o) => { byId.set(o.id, o); (o.ops ?? []).forEach(add); };
      ops.forEach(add);
      const known = new Map();
      const of = (o) => {
        if (!known.has(o)) {
          known.set(o, o.op === 'union' ? 1 + maxOf(o.of, (id) => of(byId.get(id)) + (['union', 'block'].includes(byId.get(id).op) ? 0 : 1))
            : o.op === 'mirror' ? maxOf(o.of, (id) => of(byId.get(id)))
            : o.op === 'use' ? depth(c.bundle[o.ref.definition]) : maxOf(o.ops ?? [], of));
        }
        return known.get(o);
      };
      return maxOf(ops, of);
    };
    return depth(c.document);
  },
  limitTable: (c) => { const { rows, columns } = c.document.tables?.t ?? c.document; return Object.keys(rows).length * (c.part === 'cells' ? Object.keys(columns).length : 1); },
  // Uses: max × Uses of the body, and 1 for a use and an element and for what it reaches or holds.
  limitUseCount: (c) => {
    const uses = (o) => (o.op === 'repeat' ? o.max * uses(o.body) : o.op === 'use' ? 1 + all(c.bundle[o.ref.definition]) : o.op === 'element' ? 1 + all(o) : 0);
    const all = (d) => d.representations.flatMap((r) => r.ops).reduce((s, o) => s + uses(o), 0);
    return all(c.document);
  },
  // Every slot path written out, for each identifier, and those of the shared children: a path's
  // bytes, and `"":"",` around it and a digest of 71.
  limitSlotBytes: (c) => {
    const count = (d) => {
      const paths = {}; let shared = 0;
      const follow = (d, identifier, prefix) => {
        const each = (o) => {
          if (o.slot) (paths[identifier] ??= new Set()).add(prefix + o.slot);
          else if (o.shared) shared += count(c.bundle[o.ref.definition]);
          else if (o.op === 'use') follow(c.bundle[o.ref.definition], identifier, `${prefix}${o.id}/`);
          else [].concat(o.ops ?? [], o.body ?? []).forEach(each);
        };
        for (const r of d.representations) if (r.identifier === identifier) r.ops.forEach(each);
      };
      for (const { identifier } of d.representations) follow(d, identifier, '');
      return maxOf(Object.values(paths), (p) => [...p].reduce((n, path) => n + Buffer.byteLength(path) + 6 + 71, 0)) + shared;
    };
    return count(c.document);
  },
  // The max call, its arguments, and the derived literal or the datum's, read from the text so the recount does
  // not depend on the lowering it checks; it holds for this one shape.
  limitAstNodes: (c) => 2 + c.document.derived.a.expr.split(',').length,
  // Each element is a 0; those of the inner call, if there is one, count twice.
  limitListLength: (c) => {
    if (c.id.startsWith('curve-flatten-')) return c.document.representations[0].ops[0].points.match(/\[[^[\]]*\]/g).length;
    if (c.document) return [...c.document.derived.a.expr.matchAll(/\[([^[\]]+)\]/g)].reduce((s, [, l]) => s + l.split(',').length, 0);
    return c.text.match(/0/g).length + (/flatten\(\[flatten\(\[\[([^\]]*)/.exec(c.text)?.[1].split(',').length ?? 0);
  },
  limitDigits: (c) => (c.text ?? c.value.q).replace(/[^0-9]/g, '').length,
  limitUnitNames: (c) => (c.value?.u ?? /\S+$/.exec(c.text)[0]).split(/[./()]/).filter(Boolean).length,
  limitPoints: (c) => ((c.document.representations[0].ops[0].profile ?? c.document.representations[0].ops[0]).points.match(/\[[^[\]]*\]/g) || []).length,
  limitUseDepth: (c) => {
    let d = 0; let [op] = c.document.representations[0].ops;
    for (; ['use', 'element'].includes(op.op); d++) [op] = (op.op === 'use' ? c.bundle[op.ref.definition] : op).representations[0].ops;
    return d;
  },
  // The one string the expression reads from its scope, or the literals it holds.
  limitString: (c) => [...(c.scope?.values?.s ?? c.scope?.inputs?.s.default ?? c.scope?.tables.t.rows.r0.v ?? quoted(c.text).join(''))].length,
  // R × (K + L) per lookup.
  limitLookup: (c) => [...c.text.matchAll(/lookup\((\w), \[([^\]]*)\]/g)].reduce((s, [, t, k]) =>
    s + Object.keys(c.scope.tables[t].rows).length * (c.scope.tables[t].keys.length + quoted(k).reduce((l, q) => l + [...q].length, 0)), 0),
};
// The codes the example tools enforce, and how their errors read.
const byCode = Object.fromEntries(['limitDrawn', 'limitJsonDepth', 'limitAstDepth', 'limitString', 'limitDigits', 'limitName', 'limitTable', 'limitUnitNames', 'limitExponent', 'limitListLength', 'limitRepeat']
  .map((code) => [code, (e) => e.code === code]));
const ENFORCED = { ...byCode, limitPow: (e) => /pow takes an integer literal exponent/.test(e.message) };
const { validate } = load();
const ids = new Set();
for (const c of cases) {
  const where = `case ${c.id}`;
  check(!ids.has(c.id), `${where}: duplicate id`); ids.add(c.id);
  const limit = limitOf(c.code, c.part);
  // Within the limit a case passes or breaks another rule; past it, it breaks this one.
  check(c.count <= limit ? c.outcome === 'ok' || c.outcome.code !== c.code : c.outcome.code === c.code, `${where}: outcome does not follow the count`);
  const docs = c.document ? [c.document, ...Object.values(c.bundle || {})] : [];
  // The wire schemas state no limit, and refuse any unknown member.
  const refused = c.id.startsWith('name-unknown-');
  for (const d of docs) check(validate(d) !== refused, `${where}: ${d.id} against the wire schema: ${JSON.stringify(validate.errors?.[0])}`);
  // The example tools: lowering, then for an expression case, evaluation.
  let got = null;
  try {
    if (c.document) {
      for (const d of docs) {
        const { doc: l } = lower(d);
        if (c.typing) for (const v of Object.values(l.derived ?? {})) typeOf(v.expr, l);
      }
    }
    else {
      const l = lower({ inputs: c.scope?.inputs || {}, tables: c.scope?.tables || {}, checks: { vector: { severity: 'warning', expr: c.text ?? c.value } } }).doc;
      typeOf(l.checks.vector.expr, l);
      evaluator({ ...l, checks: {} }, c.scope?.values || {}).ev(l.checks.vector.expr);
    }
  } catch (e) { got = e; }
  const n = recount[c.code]?.(c);
  check(n === c.count, `${where}: recounts to ${n}`);
  check(c.outcome === 'ok' || c.outcome.kind === err(c.outcome.code ?? c.code).kind, `${where}: outcome kind is not its code's`);
  // A kind-only outcome expects any error except the case's own.
  const other = ENFORCED[c.code] ? (e) => !ENFORCED[c.code](e) : () => true;
  const expected = c.id === 'polyline-10001' ? (e) => e.code === 'limitPoints' : c.outcome === 'ok' ? null : c.outcome.code ? ENFORCED[c.outcome.code] : other;
  if (expected) check(got && expected(got), `${where}: the example tools give ${got ? got.message.slice(0, 80) : 'no error'}`);
  else check(!got, `${where}: the example tools reject it: ${got?.message.slice(0, 120)}`);
}
console.log(`${cases.length} limit cases, ${TABLE.size} table rows, ${failures} failures`);
process.exit(failures ? 1 : 0);
