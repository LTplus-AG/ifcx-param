/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// Builds spec/vectors/limits.json from the limit table below and checks it (spec/limits.md, Vectors).
//   node tools/limits.mjs           check (CI)
//   node tools/limits.mjs --write   regenerate
// The check also compares the table with the one in spec/limits.md, recounts every case with the
// counting rules, validates every document against the wire schemas, and runs every case through
// the example tools: a case of a limit they enforce must give its outcome, and a case of a limit
// they do not enforce must load and evaluate, which shows it breaks no other rule.

import { readFileSync, writeFileSync } from 'node:fs';
import { pathToFileURL } from 'node:url';
import { load } from './schemas.mjs';

// ---- The table: every row of spec/limits.md, as its Code, Checked and Number cells read ----

const TABLE = [
  ['limitFileBytes', 'intake', '536,870,912 bytes (512 MiB)'],
  ['limitEmbedded', 'intake', '4,194,304 bytes (4 MiB) each; 67,108,864 (64 MiB) per file'],
  ['limitMesh', 'intake', '1,000,000 per node; 50,000,000 per file'],
  ['limitStructure', 'intake', '1,000,000 entries; 10,000,000 attributes; depth 64'],
  ['limitJsonDepth', 'load', '600'],
  ['limitAstDepth', 'load', '256'],
  ['limitAstNodes', 'load', '100,000'],
  ['limitPow', 'load', '16'],
  ['limitDigits', 'load', '400'],
  ['limitUnitNames', 'load', '64'],
  ['limitExponent', 'load', '2,147,483,647'],
  ['limitPoints', 'load', '10,000'],
  ['limitRepeat', 'load', '10,000'],
  ['limitTable', 'load', '10,000 rows; 1,000,000 cells'],
  ['limitUseDepth', 'load; evaluation, step 4', '8'],
  ['limitUseCount', 'load; evaluation, step 4', '4,096'],
  ['limitCost', 'load; evaluation, step 4', '10,000,000 units'],
  ['limitString', 'evaluation', '4,096 code points'],
  ['limitLookup', 'evaluation', '10,000,000 units per instance'],
  ['limitListBytes', 'evaluation', '16,777,216 bytes (16 MiB) per instance'],
  ['limitListLength', 'evaluation', '10,000'],
  ['limitRecords', 'evaluation', '100,000 per instance'],
  ['limitOutput', 'evaluation', '1,000,000 vertices; 67,108,864 bytes (64 MiB) per instance'],
];
// The limits the vectors test, with the number each case counts against.
const LIMIT = {
  limitJsonDepth: 600, limitAstDepth: 256, limitAstNodes: 100000, limitPow: 16, limitDigits: 400,
  limitUnitNames: 64, limitExponent: 2147483647, limitPoints: 10000, limitRepeat: 10000,
  limitTable: 10000, limitUseDepth: 8, limitUseCount: 4096, limitString: 4096, limitLookup: 10000000,
};

// ---- Building blocks ----

const ZERO = 'sha256-' + '0'.repeat(64);
const doc = (name, members) => ({
  form: 'source', kind: 'definition', id: `example.org/limits/${name}`, version: '1.0.0',
  language: 'ifcx-param/1.0', class: 'IfcBuildingElementProxy', ...members,
});
const key = (d) => `${d.id}@${d.version}`;
const block = { op: 'block', id: 'box', x: '= [0 m, 1 m]', y: '= [0 m, 1 m]', z: '= [0 m, 1 m]' };
const body = (...ops) => ({ representations: [{ identifier: 'Body', ops }] });
const useOf = (d) => ({ op: 'use', id: 'u', ref: { definition: key(d), digest: ZERO } });
const list = (n, f) => Array.from({ length: n }, (_, i) => f(i));
const nest = (n, inner, wrap) => { let v = inner; for (let i = 0; i < n; i++) v = wrap(v); return v; };
const ok = 'ok';
const err = (kind, code) => ({ kind, code });

// ---- Cases: one at the limit and one past it per row with vectors ----

const cases = [];
// An expression case: a text or JSON value evaluated as in numerics.json.
const expr = (id, code, count, input, outcome, extra = {}) => cases.push({ id, code, count, ...input, ...extra, outcome });
// A document case: a definition, with the definitions its uses name.
const document = (id, code, count, definition, outcome, bundle) =>
  cases.push({ id, code, count, document: definition, ...(bundle ? { bundle } : {}), outcome });
// The pair for one limit: at the limit (n = limit) and past it (n = limit + 1).
const pair = (code, make) => [LIMIT[code], LIMIT[code] + 1].forEach((n, i) => make(n, i === 0));

// JSON nesting: arrays nested in a derived value at depth 3 of the document. The document at the
// limit still breaks the AST depth limit, the next rule; past it, nesting is found first.
pair('limitJsonDepth', (n, at) => document(`json-depth-${n}`, 'limitJsonDepth', n,
  doc(`json-depth-${n}`, { derived: { v: { type: 'integer', expr: nest(n - 3, 0, (v) => [v]) } } }),
  at ? err('load', 'limitAstDepth') : err('load', 'limitJsonDepth')));
// AST depth: n − 1 nested abs around a literal, as text and as AST nodes.
pair('limitAstDepth', (n, at) => {
  const outcome = at ? ok : err('load', 'limitAstDepth');
  expr(`ast-depth-text-${n}`, 'limitAstDepth', n, { text: `= ${'abs('.repeat(n - 1)}1${')'.repeat(n - 1)}` }, outcome);
  expr(`ast-depth-ast-${n}`, 'limitAstDepth', n, { value: nest(n - 1, { op: 'lit', args: [1] }, (a) => ({ op: 'abs', args: [a] })) }, outcome);
});
// AST nodes: one max call over n − 2 zeros, plus a derived literal.
pair('limitAstNodes', (n, at) => document(`ast-nodes-${n}`, 'limitAstNodes', n,
  doc(`ast-nodes-${n}`, { derived: {
    a: { type: 'integer', expr: `= max(${list(n - 2, () => '0').join(',')})` },
    b: { type: 'integer', expr: '= 0' },
  } }), at ? ok : err('load', 'limitAstNodes')));
pair('limitPow', (n, at) => expr(`pow-${n}`, 'limitPow', n, { text: `= pow(2, ${n})` }, at ? ok : err('load', 'limitPow')));
// Digits: 1 and then n − 1 fraction zeros, as a numeral and as a q.
pair('limitDigits', (n, at) => {
  const outcome = at ? ok : err('load', 'limitDigits');
  const digits = `1.${'0'.repeat(n - 1)}`;
  expr(`digits-numeral-${n}`, 'limitDigits', n, { text: `= ${digits}` }, outcome);
  expr(`digits-q-${n}`, 'limitDigits', n, { value: { q: digits, u: 'm' } }, outcome);
});
pair('limitUnitNames', (n, at) => expr(`unit-names-${n}`, 'limitUnitNames', n,
  { value: { q: '1', u: list(n, () => 'm').join('.') } }, at ? ok : err('load', 'limitUnitNames')));
// Exponents: a literal's dimension, and a typing result of nested pow (16^7 within, 16^8 past).
pair('limitExponent', (n, at) => expr(`exponent-literal-${n}`, 'limitExponent', n,
  { value: { op: 'lit', args: [1, { m: n }] } }, at ? ok : err('load', 'limitExponent')));
[7, 8].forEach((k) => expr(`exponent-pow-${16 ** k}`, 'limitExponent', 16 ** k,
  { text: `= ${'pow('.repeat(k)}1 m${', 16)'.repeat(k)}` }, k === 7 ? ok : err('load', 'limitExponent'),
  k === 8 ? { typing: true } : {}));
// Points: a polygon on the parabola y = x², counter-clockwise.
pair('limitPoints', (n, at) => document(`points-${n}`, 'limitPoints', n,
  doc(`points-${n}`, body({ op: 'extrude', id: 'e', depth: '= 1 m',
    profile: { op: 'polygon', id: 'p', points: `= [${list(n, (i) => `[${i} m,${i * i} m]`).join(',')}]` } })),
  at ? ok : err('load', 'limitPoints')));
pair('limitRepeat', (n, at) => document(`repeat-${n}`, 'limitRepeat', n,
  doc(`repeat-${n}`, body({ op: 'repeat', id: 'r', index: 'i', count: 1, max: n, body: block })),
  at ? ok : err('load', 'limitRepeat')));
pair('limitTable', (n, at) => document(`table-rows-${n}`, 'limitTable', n,
  doc(`table-rows-${n}`, { tables: { t: {
    keys: ['k'], columns: { k: { role: 'lookup', type: 'integer' } },
    rows: Object.fromEntries(list(n, (i) => [`r${i}`, { k: i }])),
  } } }), at ? ok : err('load', 'limitTable')));
// use depth: a chain of n uses, each definition using the next; the last holds a block.
pair('limitUseDepth', (n, at) => {
  const chain = [doc(`use-depth-${n}-${n}`, body(block))];
  for (let i = n - 1; i >= 0; i--) chain.unshift(doc(`use-depth-${n}-${i}`, body(useOf(chain[0]))));
  const [root, ...rest] = chain;
  document(`use-depth-${n}`, 'limitUseDepth', n, root, at ? ok : err('load', 'limitUseDepth'),
    Object.fromEntries(rest.map((d) => [key(d), d])));
});
// use occurrences: one use in a repeat whose max is n.
pair('limitUseCount', (n, at) => {
  const leaf = doc(`use-count-leaf-${n}`, body(block));
  document(`use-count-${n}`, 'limitUseCount', n, doc(`use-count-${n}`, body({
    op: 'repeat', id: 'r', index: 'i', count: 1, max: n, key: '= format(i, "0")', keyKind: 'ordinal', body: useOf(leaf),
  })), at ? ok : err('load', 'limitUseCount'), { [key(leaf)]: leaf });
});
// String length: concat of two halves, and a format pattern of n zeros.
pair('limitString', (n, at) => {
  const outcome = at ? ok : err('evaluation', 'limitString');
  const h = Math.floor(n / 2);
  expr(`string-concat-${n}`, 'limitString', n, { text: `= concat("${'a'.repeat(h)}", "${'a'.repeat(n - h)}")` }, outcome);
  expr(`string-format-${n}`, 'limitString', n, { text: `= format(1, "${'0'.repeat(n)}")` }, outcome);
});
// lookup units: four exact lookups of a 2,499 code point key in a 1,000-row table charge
// 4 × (1,000 × 1 + 1,000 × 2,499) = 10,000,000; one more on a 1-row integer table adds 1.
{
  const probe = 'k'.repeat(2499);
  const scope = { tables: {
    t: { keys: ['k'], columns: { k: { role: 'lookup', type: 'string' }, v: { role: 'lookup', type: 'integer' } },
      rows: Object.fromEntries(list(1000, (i) => [`r${i}`, { k: i === 999 ? probe : `k${i}`, v: 1 }])) },
    u: { keys: ['k'], columns: { k: { role: 'lookup', type: 'integer' }, v: { role: 'lookup', type: 'integer' } },
      rows: { r0: { k: 0, v: 1 } } },
  } };
  const four = list(4, () => `lookup(t, ["${probe}"], "v", "exact")`).join(' + ');
  expr('lookup-10000000', 'limitLookup', 10000000, { scope, text: `= ${four}` }, ok);
  expr('lookup-10000001', 'limitLookup', 10000001, { scope, text: `= ${four} + lookup(u, [0], "v", "exact")` },
    err('evaluation', 'limitLookup'));
}

const VECTORS = {
  format: 'ifcx-param-limit-vectors/1',
  description: 'Boundary vectors for spec/limits.md, generated by spec/tools/limits.mjs; the Vectors section of limits.md defines this format.',
  limits: LIMIT,
  cases,
};

// One case per line, so a diff names the cases it changes.
const text = '{\n' + Object.entries(VECTORS).map(([k, v]) => k === 'cases'
  ? `  "cases": [\n${v.map((c) => '    ' + JSON.stringify(c)).join(',\n')}\n  ]`
  : `  ${JSON.stringify(k)}: ${JSON.stringify(v)}`).join(',\n') + '\n}\n';
const FILE = new URL('../vectors/limits.json', import.meta.url);

if (process.argv.includes('--write')) { writeFileSync(FILE, text); console.log(`wrote ${cases.length} cases`); process.exit(0); }

let failures = 0;
const check = (cond, what) => { if (!cond) { failures++; console.log('FAIL ' + what); } };

check(readFileSync(FILE, 'utf8') === text, 'spec/vectors/limits.json is not what tools/limits.mjs gives; run it with --write');

// The table in limits.md: one row per code, with the Code, Checked and Number cells above.
const md = readFileSync(new URL('../limits.md', import.meta.url), 'utf8');
const rows = new Map();
for (const line of md.split('\n')) {
  const cells = line.split('|').slice(1, -1).map((c) => c.trim());
  const code = /^`(limit[A-Za-z]+)`$/.exec(cells[1] ?? '')?.[1];
  if (code && cells.length === 5) { check(!rows.has(code), `limits.md: ${code} twice`); rows.set(code, cells); }
}
check(rows.size === TABLE.length, `limits.md has ${rows.size} limit rows, the tool ${TABLE.length}`);
for (const [code, checked, number] of TABLE) {
  const cells = rows.get(code);
  check(cells && cells[2] === checked && cells[3] === number, `limits.md: ${code} reads ${cells ? `${cells[2]} | ${cells[3]}` : 'nothing'}, the tool ${checked} | ${number}`);
}
for (const code of Object.keys(LIMIT)) check(TABLE.some(([c]) => c === code), `${code} has vectors but no row`);

// The registry lists every code of the table.
const registry = readFileSync(new URL('../error-codes.md', import.meta.url), 'utf8');
for (const [code] of TABLE) check(registry.includes(`| \`${code}\` |`), `error-codes.md has no row for ${code}`);

// Recount each case by its counting rule (spec/limits.md, The table).
const jsonDepth = (v) => (v === null || typeof v !== 'object' ? 0
  : 1 + Math.max(0, ...Object.values(v).map(jsonDepth)));
const astNodes = (n) => (n.op === 'lit' ? 1 : 1 + n.args.filter((a) => typeof a === 'object').reduce((s, a) => s + astNodes(a), 0));
const astDepth = (n) => (n.op === 'lit' ? 1 : 1 + Math.max(0, ...n.args.filter((a) => typeof a === 'object').map(astDepth)));
const EX = new URL('../../docs/examples/', import.meta.url);
const lib = await import(new URL('tools/lib.mjs', EX).href);
const { lower, evaluator, EvaluationError } = lib;
const wrap = (c) => ({ inputs: {}, tables: c.scope?.tables || {}, checks: { vector: { severity: 'warning', expr: c.text ?? c.value } } });
const useDepth = (c) => { let d = 0; let cur = c.document; while (cur.representations[0].ops[0].op === 'use') { d++; cur = c.bundle[cur.representations[0].ops[0].ref.definition]; } return d; };
const recount = {
  limitJsonDepth: (c) => jsonDepth(c.document),
  limitAstDepth: (c) => (c.text ? c.text.split('abs(').length : astDepth(c.value)),
  limitAstNodes: (c) => Object.values(lower(c.document).doc.derived).reduce((s, d) => s + astNodes(d.expr), 0),
  limitPow: (c) => Number(/pow\(2, (\d+)\)/.exec(c.text)[1]),
  limitDigits: (c) => (c.text ?? c.value.q).replace(/[^0-9]/g, '').length,
  limitUnitNames: (c) => c.value.u.split(/[./()]/).filter(Boolean).length,
  limitExponent: (c) => (c.value ? c.value.args[1].m : 16 ** (c.text.split('pow(').length - 1)),
  limitPoints: (c) => c.document.representations[0].ops[0].profile.points.split('],[').length,
  limitRepeat: (c) => c.document.representations[0].ops[0].max,
  limitTable: (c) => Object.keys(c.document.tables.t.rows).length,
  limitUseDepth: useDepth,
  limitUseCount: (c) => c.document.representations[0].ops[0].max,
  limitString: (c) => (/format/.test(c.text) ? /"(0+)"/.exec(c.text)[1].length : [...c.text.matchAll(/"(a*)"/g)].reduce((s, m) => s + m[1].length, 0)),
  // R × K + R × L per lookup (spec/limits.md, lookup units).
  limitLookup: (c) => [...c.text.matchAll(/lookup\((\w), \[([^\]]*)\]/g)].reduce((s, [, t, k]) => {
    const tab = c.scope.tables[t]; const R = Object.keys(tab.rows).length;
    return s + R + (k.startsWith('"') ? R * (k.length - 2) : 0);
  }, 0),
};
const ENFORCED = { // the codes the example tools enforce, and how their errors read
  limitJsonDepth: /document nesting deeper than 600/, limitAstDepth: /deeper than 256 nodes/,
  limitPow: /pow takes an integer literal exponent from 0 to 16/, limitString: /string over its cap/,
};
const { validate } = load();
const ids = new Set();
for (const c of cases) {
  const where = `case ${c.id}`;
  check(!ids.has(c.id), `${where}: duplicate id`); ids.add(c.id);
  check(c.count === LIMIT[c.code] || c.count === LIMIT[c.code] + 1 || c.code === 'limitExponent', `${where}: count is neither the limit nor one past it`);
  // Within the limit the case loads and evaluates, or breaks another rule; past it, it breaks this one.
  check(c.count <= LIMIT[c.code] ? c.outcome === ok || c.outcome.code !== c.code : c.outcome.code === c.code, `${where}: outcome does not follow the count`);
  try { check(recount[c.code](c) === c.count, `${where}: recounts to ${recount[c.code](c)}`); } catch (e) { check(false, `${where}: recount failed: ${e.message}`); }
  for (const d of c.document ? [c.document, ...Object.values(c.bundle || {})] : []) {
    if (c.code === 'limitJsonDepth') continue; // nested past the AST depth limit, which no schema states
    check(validate(d), `${where}: ${d.id} fails the wire schema: ${JSON.stringify(validate.errors?.[0])}`);
  }
  // The example tools: lowering, then for an expression case, evaluation.
  const expect = c.outcome === ok ? null : c.outcome.code;
  const enforced = expect && ENFORCED[expect];
  let got = null;
  try {
    if (c.document) [c.document, ...Object.values(c.bundle || {})].forEach((d) => lower(d));
    else {
      const lowered = lower(wrap(c)).doc;
      evaluator({ ...lowered, checks: {} }, {}).ev(lowered.checks.vector.expr);
    }
  } catch (e) { got = e; }
  if (enforced) check(got && enforced.test(got.message), `${where}: the example tools give ${got ? got.message.slice(0, 80) : 'no error'}`);
  else check(!got, `${where}: the example tools reject it: ${got?.message.slice(0, 120)}${got instanceof EvaluationError ? ' (evaluation)' : ''}`);
}
console.log(`${cases.length} limit cases, ${TABLE.length} table rows, ${failures} failures`);
process.exit(failures ? 1 : 0);
