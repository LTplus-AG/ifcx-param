/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// Checks lower.mjs against the lowering vectors of spec/grammar-and-lowering.md, then round-trips
// every vector's AST and every expression in the examples: each AST is printed as text and parsed
// back to the same AST.
// The printer is a test aid; the grammar does not fix one text form. Exits 1 on any failure.
// Usage: node check-lowering.mjs <vectors.json> <examples dir>
import { readFileSync, readdirSync } from 'node:fs';
import { PRIO, UNITS, WALKED, isAstNode, isExpressionText, isPlainObject, jcs, lower, parseExpression } from './lib.mjs';

const [vectorsPath, EX = '.'] = process.argv.slice(2);
const failures = [];
const fail = (what) => failures.push(what);

// Vectors. A case lowers one expression value in a source definition whose declarations are the
// file's scope, with the case's scope members replacing the file's. The value sits in a check, or
// in the named host ops of the file at the string "$value".
const vectors = JSON.parse(readFileSync(vectorsPath, 'utf8'));
const names = (list, decl) => Object.fromEntries((list || []).map((n) => [n, decl(n)]));
// The host with the value placed, and the path of the value within it.
function place(x, value, path = []) {
  if (x === '$value') return [value, path];
  if (!x || typeof x !== 'object') return [x, null];
  let at = null;
  const out = Array.isArray(x) ? [] : {};
  for (const [k, v] of Object.entries(x)) { const [w, p] = place(v, value, [...path, k]); out[k] = w; at ??= p; }
  return [out, at];
}
function vectorDoc(c, scope) {
  const value = Object.hasOwn(c, 'text') ? c.text : Object.hasOwn(c, 'valueJson') ? JSON.parse(c.valueJson) : c.value;
  const doc = {
    inputs: Object.fromEntries(Object.entries(scope.inputs || {}).map(([n, type]) => [n, { type, optional: true }])),
    derived: names(scope.derived, () => ({ type: 'integer', expr: 1 })),
    tables: names(scope.tables, () => ({})),
    datums: names(scope.datums, () => ({ plane: 'x', at: '= 0 m' })),
    context: names(scope.contexts, () => ({ from: 'parent' })),
    enums: scope.enums || {},
  };
  if (!c.host) return [{ ...doc, checks: { vector: { severity: 'warning', expr: value } } }, (d) => d.checks.vector.expr];
  // A host that does not exist or holds no "$value" is a mistake in the file, not a lowering error.
  if (!Object.hasOwn(vectors.hosts || {}, c.host)) throw new Error(`vector ${c.id}: no host ${c.host}`);
  const [ops, path] = place(vectors.hosts[c.host], value);
  if (!path) throw new Error(`vector ${c.id}: host ${c.host} holds no "$value"`);
  return [{ ...doc, representations: [{ identifier: 'Body', ops }] }, (d) => path.reduce((x, k) => x[k], d.representations[0].ops)];
}
const ids = new Set();
// Each vector's AST with its enums, round-tripped below with the examples.
const vectorAsts = [];
for (const c of vectors.cases) {
  if (ids.has(c.id)) fail(`vector ${c.id}: duplicate id`);
  ids.add(c.id);
  let got; let error;
  let doc; let read;
  try { [doc, read] = vectorDoc(c, { ...vectors.scope, ...c.scope }); } catch (e) { fail(e.message); continue; }
  try { got = read(lower(doc, { checkFields: false }).doc); } catch (e) { error = e.message; }
  if (c.error) { if (!error) fail(`vector ${c.id}: lowers to ${jcs(got)}, expected a ${c.error} error`); }
  else if (error) fail(`vector ${c.id}: ${error}`);
  else if (jcs(got) !== jcs(c.ast)) fail(`vector ${c.id}: lowers to ${jcs(got)}, expected ${jcs(c.ast)}`);
  else vectorAsts.push([c.id, got, doc.enums]);
}

// Printer. Each node prints with the precedence of its text form; an operand of lower precedence
// is parenthesised (the right operand of a left-associative operator at equal precedence too).
// The parser's precedence table; `=>` prints as a lambda, not a binary operator.
const BINARY = Object.fromEntries(Object.entries(PRIO).filter(([o]) => o !== '=>'));
// Each dimension's unit of factor 1, so the shortest decimal of the double lowers back to it.
const UNIT_OF = Object.fromEntries([...UNITS].filter(([, [n, d]]) => n === 1n && d === 1n).map(([u, [, , dim]]) => [jcs(dim), u]));
// limitUnitNames (spec/limits.md).
const MAX_UNIT_NAMES = 64;
// A unit of factor 1 for a dimension, as the crate's printer writes it: the named unit, or a
// compound of base unit names (m3 and m2 for powers of m), positive exponents before the `/` and
// negative ones after it, with m on both sides when no exponent is positive.
function unitText(dim) {
  if (UNIT_OF[jcs(dim)]) return UNIT_OF[jcs(dim)];
  const bases = Object.keys(dim).sort();
  const count = bases.reduce((k, b) => k + (b === 'm' ? Math.ceil(Math.abs(dim[b]) / 3) : Math.abs(dim[b])), 0)
    + (bases.some((b) => dim[b] > 0) ? 0 : 2);
  if (count > MAX_UNIT_NAMES) throw new Error(`no text form for a literal of dimension ${jcs(dim)}: more than ${MAX_UNIT_NAMES} unit names`);
  const above = []; const below = [];
  for (const b of bases) {
    for (let left = Math.abs(dim[b]); left > 0;) {
      const [name, n] = b !== 'm' ? [b, 1] : left >= 3 ? ['m3', 3] : left === 2 ? ['m2', 2] : ['m', 1];
      (dim[b] > 0 ? above : below).push(name); left -= n;
    }
  }
  if (!above.length) { above.push('m'); below.push('m'); }
  const den = below.length > 1 ? `/(${below.join('.')})` : below.length ? `/${below[0]}` : '';
  return above.join('.') + den;
}
// The shortest round-trip decimal of a double, without an exponent.
function decimal(v) {
  const [mant, exp = '0'] = String(Math.abs(v)).split('e');
  const [ip, fp = ''] = mant.split('.');
  const e = Number(exp); const digits = ip + fp; const point = ip.length + e;
  const body = point <= 0 ? '0.' + '0'.repeat(-point) + digits
    : point >= digits.length ? digits + '0'.repeat(point - digits.length) : digits.slice(0, point) + '.' + digits.slice(point);
  return (v < 0 ? '-' : '') + body.replace(/^0+(?=\d)/, '');
}
function print(n) {
  const wrap = (x, min) => { const [t, p] = print(x); return p < min ? `(${t})` : t; };
  if (n.op === 'lit') {
    const [v, dim] = n.args;
    if (n.args.length === 1) {
      if (isPlainObject(v)) return [`${v.enum}.${v.member}`, 9];
      return [typeof v === 'string' ? JSON.stringify(v) : String(v), 9];
    }
    const d = decimal(v);
    if (jcs(dim) === '{}') return [d.includes('.') ? d : d + '.0', 9];
    return [`${d} ${unitText(dim)}`, 9];
  }
  if (n.op === 'ref') return [n.args.join('.'), 9];
  if (n.op === 'list') return [`[${n.args.map((a) => print(a)[0]).join(', ')}]`, 9];
  // A minus before a numeral would fold into it (rule 4), so neg of a number literal keeps parentheses.
  if (n.op === 'neg') return [n.args[0].op === 'lit' && typeof n.args[0].args[0] === 'number' ? `-(${print(n.args[0])[0]})` : `-${wrap(n.args[0], 8)}`, 8];
  if (n.op === '!') return [`!${wrap(n.args[0], 8)}`, 8];
  if (n.op === 'lambda') return [`${n.args[0]} => ${print(n.args[1])[0]}`, 1];
  if (n.op === 'get') {
    // A field after a name or a literal would extend a field path or a numeral, so those keep parentheses.
    const [v, f] = n.args;
    const [t, p] = print(v);
    const bare = p === 9 && v.op !== 'ref' && !(v.op === 'lit' && typeof v.args[0] !== 'string');
    return [`${bare ? t : `(${t})`}.${f}`, 9];
  }
  if (Object.hasOwn(BINARY, n.op)) {
    const p = BINARY[n.op];
    return [`${wrap(n.args[0], p)} ${n.op} ${wrap(n.args[1], p + 1)}`, p];
  }
  return [`${n.op}(${n.args.map((a) => print(a)[0]).join(', ')})`, 9];
}

// Round trip. Every top-level AST of a lowered document, and every expression text of a source one.
// The outermost values at any depth of x that pass the test.
const collect = (x, test, out = []) => {
  if (test(x)) out.push(x);
  else if (x && typeof x === 'object') Object.values(x).forEach((v) => collect(v, test, out));
  return out;
};
let roundTrips = 0;
function roundTrip(name, ast, enums) {
  roundTrips++;
  let text;
  try {
    text = '= ' + print(ast)[0];
    const back = parseExpression(text, enums);
    if (jcs(back) !== jcs(ast)) fail(`${name}: ${jcs(ast)} prints as ${text}, which parses to ${jcs(back)}`);
  } catch (e) { fail(`${name}: ${text ?? jcs(ast)}: ${e.message}`); }
}
for (const [id, ast, enums] of vectorAsts) roundTrip(`vector ${id}`, ast, enums);
const documents = [];
for (const f of readdirSync(EX).filter((x) => x.endsWith('.json')).sort()) documents.push([f, JSON.parse(readFileSync(`${EX}/${f}`, 'utf8'))]);
for (const f of readdirSync(EX).filter((x) => x.endsWith('.ifcx')).sort()) {
  for (const n of JSON.parse(readFileSync(`${EX}/${f}`, 'utf8')).data) {
    const bytes = n.attributes?.['ifcxparam::definition'];
    if (typeof bytes === 'string') documents.push([`${f} ${n.path}`, JSON.parse(bytes)]);
  }
}
for (const [name, doc] of documents) {
  let lowered;
  try { lowered = lower(doc).doc; } catch (e) { fail(`${name}: ${e.message}`); continue; }
  const enums = lowered.enums || {};
  // Expression text sits only in members that hold expressions: an input's `ui.enabled` and
  // `ui.visible`, and the other walked members. Elsewhere a string beginning with `=` is a string,
  // and in a canonical document such strings are op names.
  const holders = [...WALKED.filter((k) => k !== 'inputs').map((k) => doc[k]),
    ...Object.values(doc.inputs || {}).flatMap((i) => [i?.ui?.enabled, i?.ui?.visible])];
  for (const t of doc.form === 'canonical' ? [] : collect(holders, isExpressionText)) {
    let ast;
    try { ast = parseExpression(t, enums); } catch (e) { fail(`${name}: ${t}: ${e.message}`); continue; }
    roundTrip(`${name}: ${t}`, ast, enums);
  }
  // Expression positions only: literal-only members (rows, flex, defaults) hold no AST.
  for (const k of WALKED) {
    for (const ast of collect(lowered[k], isAstNode)) roundTrip(`${name}: ${k}`, ast, enums);
  }
}

for (const f of failures) console.log('FAIL ' + f);
console.log(`${vectors.cases.length} vectors, ${documents.length} documents, ${roundTrips} round trips, ${failures.length} failures`);
process.exitCode = failures.length ? 1 : 0;
