/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// Checks lower.mjs and evaluate.mjs against the evaluation vectors of spec/types-numerics.md and
// spec/builtins.md (format in types-numerics.md, Vectors), and the types of types.mjs against each
// result's type. Lowering does not typecheck, so a case marked `typing` must lower and then fail
// typing; it is not run. Exits 1 on any failure.
// Usage: node check-numerics.mjs <vectors.json>...
import { readFileSync } from 'node:fs';
import { EvaluationError, IllTyped, evaluator, isPlainObject, jcs, lower, typeOf } from './lib.mjs';


const files = process.argv.slice(2);
if (!files.length) { console.error('usage: node check-numerics.mjs <vectors.json>...'); process.exit(2); }
const failures = [];
const fail = (what) => failures.push(what);
let run = 0; let typingOnly = 0;
const seen = new Set();

// A result value in the syntax its type requires: safe integer digits, or a JSON number that reads
// (round to nearest) as a finite double other than -0; a boolean; a string or member id; a list of
// the list type's length. Anything else, an unknown type tag included, is a malformed case.
const INTEGER = /^-?(0|[1-9][0-9]*)$/;
const NUMBER = /^-?(0|[1-9][0-9]*)(\.[0-9]+)?([eE][-+]?[0-9]+)?$/;
// A dimension: base units mapped to non-zero integer exponents ({} is dimensionless).
const BASE = new Set(['m', 'kg', 's', 'A', 'K', 'mol', 'cd', 'rad']);
const isQuantity = (type) => isPlainObject(type) && !Object.hasOwn(type, 'enum')
  && Object.entries(type).every(([k, e]) => BASE.has(k) && Number.isInteger(e) && e !== 0);
const numeric = (v, re, ok) => { if (typeof v !== 'string' || !re.test(v)) return false; const x = Number(v); return ok(x) && !Object.is(x, -0); };
const wellFormed = (v, type) => {
  if (Array.isArray(type)) return Array.isArray(v) && v.length === type.length && v.every((x, i) => wellFormed(x, type[i]));
  if (type === 'integer') return numeric(v, INTEGER, Number.isSafeInteger);
  if (isQuantity(type)) return numeric(v, NUMBER, Number.isFinite);
  if (type === 'boolean') return typeof v === 'boolean';
  return (type === 'string' || typeof type?.enum === 'string') && typeof v === 'string';
};
// The expected value as the example evaluator holds it: an integer or a quantity from its decimal
// string (read with round to nearest, ties to even), anything else as written; a list element by
// element, with its list of element types.
const expected = (v, type) => (Array.isArray(type) ? v.map((x, i) => expected(x, type[i]))
  : type === 'integer' || isQuantity(type) ? Number(v) : v);
// The cases marked `typing`, pinned, so a flag added or removed must change this list too.
const TYPING = new Set([
  'add-int-length', 'add-length-angle', 'mul-bool', 'cmp-length-int', 'eq-string-int',
  'eq-enum-enum-other', 'eq-list', 'and-int', 'not-int', 'neg-string', 'if-int-length',
  'if-cond-int', 'if-list-length', 'min-int-length', 'div-decimal', 'mod-length', 'sqrt-odd',
  'floor-string', 'sin-int', 'sin-length', 'atan2-length-angle', 'abs-bool', 'roundto-length-int',
  'approx-mixed', 'isset-table', 'lookup-key-type', 'concat-int', 'format-length', 'format-string',
  'switch-key-type', 'switch-key-dimension', 'switch-key-twice', 'switch-key-twice-real',
  'switch-key-twice-unit', 'switch-values-type', 'switch-untaken-type', 'switch-on-list',
  'len-string', 'at-real-index', 'at-mixed', 'at-empty', 'at-string', 'sum-empty', 'sum-mixed',
  'sum-strings', 'sum-number', 'sum-lists', 'flatten-mixed', 'flatten-mixed-long', 'flatten-flat', 'flatten-empty-sum'
]);
const show = (v) => { const t = JSON.stringify(v); return t.length > 80 ? `${t.slice(0, 77)}...` : t; };
const same = (a, b) => (Array.isArray(a) ? Array.isArray(b) && a.length === b.length && a.every((x, i) => same(x, b[i])) : Object.is(a, b));

for (const file of files) {
  const vectors = JSON.parse(readFileSync(file, 'utf8'));
  for (const c of vectors.cases) {
    const where = `${file}: ${c.id}`;
    if (seen.has(c.id)) fail(`${where}: duplicate id`);
    seen.add(c.id);
    const typing = c.typing === true;
    if (typing !== TYPING.has(c.id)) fail(`${where}: the typing flag disagrees with TYPING`);
    if (Object.hasOwn(c, 'text') === Object.hasOwn(c, 'value') || Object.hasOwn(c, 'result') === Object.hasOwn(c, 'error')
      || (c.error && (!['load', 'evaluation'].includes(c.error) || typeof c.why !== 'string')) || (typing && c.error !== 'load')
      || (c.result && !wellFormed(c.result.value, c.result.type))) { fail(`${where}: malformed case`); continue; }
    const scope = { ...vectors.scope, ...c.scope };
    const value = Object.hasOwn(c, 'text') ? c.text : c.value;
    const doc = {
      inputs: scope.inputs || {}, enums: scope.enums || {}, tables: scope.tables || {},
      checks: { vector: { severity: 'warning', expr: value } },
    };
    if (typing) typingOnly++; else run++;
    let lowered;
    try { lowered = lower(doc).doc; } catch (e) {
      // A typing case is one only a type checker rejects, so the example lowering must accept it.
      if (typing) fail(`${where}: marked typing, but lowering rejects it: ${e.message}`);
      else if (c.error !== 'load') fail(`${where}: load error ${e.message}`);
      continue;
    }
    const ast = lowered.checks.vector.expr;
    let type; let illTyped;
    try { type = typeOf(ast, lowered); } catch (e) {
      if (!(e instanceof IllTyped)) { fail(`${where}: tool error ${e.message}`); continue; }
      illTyped = e.message;
    }
    if (typing) { if (!illTyped) fail(`${where}: marked typing, but is typed ${jcs(type)}`); continue; }
    if (c.error === 'load') { fail(`${where}: lowers to ${jcs(ast)}, expected a load error`); continue; }
    if (illTyped) fail(`${where}: ${illTyped}`);
    else if (c.result && jcs(type) !== jcs(c.result.type)) fail(`${where}: is typed ${jcs(type)}, expected ${jcs(c.result.type)}`);
    let got;
    // The evaluator reads the lowered document, as a conforming one does.
    try { got = evaluator({ ...lowered, checks: {} }, scope.values || {}).ev(ast); } catch (e) {
      if (!(e instanceof EvaluationError)) fail(`${where}: tool error ${e.message}`);
      else if (c.error !== 'evaluation') fail(`${where}: evaluation error ${e.message}`);
      continue;
    }
    if (c.error) { fail(`${where}: gives ${show(got)}, expected an ${c.error} error`); continue; }
    if (!same(got, expected(c.result.value, c.result.type))) fail(`${where}: gives ${show(got)}, expected ${show(c.result.value)}`);
  }
}
for (const f of failures) console.log('FAIL ' + f);
console.log(`${run} cases run, ${typingOnly} typing cases rejected by typing, ${failures.length} failures`);
process.exit(failures.length ? 1 : 0);
