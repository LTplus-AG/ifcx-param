/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// Checks lower.mjs against the lowering vectors of spec/grammar-and-lowering.md, then round-trips
// every expression in the examples: each AST is printed as text and parsed back to the same AST.
// The printer is a test aid; the grammar does not fix one text form. Exits 1 on any failure.
// Usage: node check-lowering.mjs <vectors.json> <examples dir>
import { readFileSync, readdirSync } from 'node:fs';
import { jcs, lower, parseExpression, isPlainObject } from './lib.mjs';

const [vectorsPath, EX = '.'] = process.argv.slice(2);
const failures = [];
const fail = (what) => failures.push(what);

// Vectors. A case lowers one expression value in a source definition whose declarations are the
// file's scope, with the case's scope members replacing the file's.
const vectors = JSON.parse(readFileSync(vectorsPath, 'utf8'));
const ids = new Set();
for (const c of vectors.cases) {
  if (ids.has(c.id)) fail(`vector ${c.id}: duplicate id`);
  ids.add(c.id);
  const scope = { ...vectors.scope, ...c.scope };
  const doc = {
    inputs: Object.fromEntries((scope.inputs || []).map((n) => [n, { type: 'length', optional: true }])),
    ...(scope.contexts?.length && { context: Object.fromEntries(scope.contexts.map((n) => [n, { from: 'parent' }])) }),
    enums: scope.enums || {},
    checks: { vector: { severity: 'warning', expr: Object.hasOwn(c, 'text') ? c.text : c.value } },
  };
  let got; let error;
  try { got = lower(doc).doc.checks.vector.expr; } catch (e) { error = e.message; }
  if (c.error) { if (!error) fail(`vector ${c.id}: lowers to ${jcs(got)}, expected a ${c.error} error`); }
  else if (error) fail(`vector ${c.id}: ${error}`);
  else if (jcs(got) !== jcs(c.ast)) fail(`vector ${c.id}: lowers to ${jcs(got)}, expected ${jcs(c.ast)}`);
}

// Printer. Each node prints with the precedence of its text form; an operand of lower precedence
// is parenthesised (the right operand of a left-associative operator at equal precedence too).
const BINARY = { '||': 2, '&&': 3, '==': 4, '!=': 4, '<': 5, '>': 5, '<=': 5, '>=': 5, '+': 6, '-': 6, '*': 7, '/': 7 };
// A dimension with a unit of factor 1, so the shortest decimal of the double lowers back to it.
const UNIT_OF = { '{"m":1}': 'm', '{"m":2}': 'm2', '{"m":3}': 'm3', '{"rad":1}': 'rad', '{"kg":1}': 'kg', '{"s":1}': 's',
  '{"K":1}': 'K', '{"kg":1,"m":-1,"s":-2}': 'Pa', '{"kg":1,"m":2,"s":-3}': 'W', '{"A":-1,"kg":1,"m":2,"s":-3}': 'V' };
// The shortest round-trip decimal of a double, without an exponent.
function decimal(v) {
  const [mant, exp = '0'] = String(Math.abs(v)).split('e');
  const [ip, fp = ''] = mant.split('.');
  const e = Number(exp); const digits = ip + fp; const point = ip.length + e;
  const body = point <= 0 ? '0.' + '0'.repeat(-point) + digits
    : point >= digits.length ? digits + '0'.repeat(point - digits.length) : digits.slice(0, point) + '.' + digits.slice(point);
  return (v < 0 ? '-' : '') + body.replace(/^0+(?=\d)/, '');
}
const isNumberLit = (n) => n.op === 'lit' && typeof n.args[0] === 'number';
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
    const unit = UNIT_OF[jcs(dim)];
    if (!unit) throw new Error(`no text form for a literal of dimension ${jcs(dim)}`);
    return [`${d} ${unit}`, 9];
  }
  if (n.op === 'ref') return [n.args.join('.'), 9];
  if (n.op === 'list') return [`[${n.args.map((a) => print(a)[0]).join(', ')}]`, 9];
  // A minus before a numeral would fold into it (rule 4), so neg of a number literal keeps parentheses.
  if (n.op === 'neg') return [isNumberLit(n.args[0]) ? `-(${print(n.args[0])[0]})` : `-${wrap(n.args[0], 8)}`, 8];
  if (n.op === '!') return [`!${wrap(n.args[0], 8)}`, 8];
  if (n.op === 'lambda') return [`${n.args[0]} => ${print(n.args[1])[0]}`, 1];
  if (n.op === 'get') {
    // A field after a name or a literal would extend a field path or a numeral, so those keep parentheses.
    const [v, f] = n.args; const t = print(v)[0];
    return [`${['ref', 'lit'].includes(v.op) && !(v.op === 'lit' && typeof v.args[0] === 'string') ? `(${t})` : t}.${f}`, 9];
  }
  if (Object.hasOwn(BINARY, n.op)) {
    const p = BINARY[n.op];
    return [`${wrap(n.args[0], p)} ${n.op} ${wrap(n.args[1], p + 1)}`, p];
  }
  return [`${n.op}(${n.args.map((a) => print(a)[0]).join(', ')})`, 9];
}

// Round trip. Every top-level AST of a lowered document, and every expression text of a source one.
const isAst = (x) => isPlainObject(x) && Object.keys(x).sort().join() === 'args,op';
const asts = (x, out = []) => {
  if (isAst(x)) out.push(x);
  else if (x && typeof x === 'object') Object.values(x).forEach((v) => asts(v, out));
  return out;
};
const texts = (x, out = []) => {
  if (typeof x === 'string' && x.startsWith('=')) out.push(x);
  else if (x && typeof x === 'object') Object.values(x).forEach((v) => texts(v, out));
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
  // A canonical document holds no expression text; its strings beginning with `=` are op names.
  for (const t of doc.form === 'canonical' ? [] : texts(doc)) {
    let ast;
    try { ast = parseExpression(t, enums); } catch (e) { fail(`${name}: ${t}: ${e.message}`); continue; }
    roundTrip(`${name}: ${t}`, ast, enums);
  }
  // Expression positions only: literal-only members (rows, flex, defaults) hold no AST.
  for (const k of ['inputs', 'derived', 'checks', 'datums', 'representations', 'interface', 'properties', 'ifc']) {
    for (const ast of asts(lowered[k])) roundTrip(`${name}: ${k}`, ast, enums);
  }
}

for (const f of failures) console.log('FAIL ' + f);
console.log(`${vectors.cases.length} vectors, ${documents.length} documents, ${roundTrips} round trips, ${failures.length} failures`);
process.exitCode = failures.length ? 1 : 0;
