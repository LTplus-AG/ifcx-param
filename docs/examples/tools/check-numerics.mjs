/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// Checks lower.mjs and evaluate.mjs against the evaluation vectors of spec/types-numerics.md and
// spec/builtins.md (format in types-numerics.md, Vectors). The example tools do not typecheck and
// use JavaScript's Math for sin, cos and tan, so the cases in SKIP are not run here; each names
// why. Exits 1 on any failure. Usage: node check-numerics.mjs <vectors.json>...
import { readFileSync } from 'node:fs';
import { EvaluationError, evaluator, isPlainObject, jcs, lower } from './lib.mjs';

// Load errors that only typing finds; the example lowering has no type checker.
const TYPING = 'a typing rule; the example tools do not typecheck';
const SKIP = {
  'add-int-length': TYPING, 'add-length-angle': TYPING, 'mul-bool': TYPING, 'cmp-length-int': TYPING,
  'eq-string-int': TYPING, 'eq-enum-enum-other': TYPING, 'eq-list': TYPING, 'and-int': TYPING, 'not-int': TYPING,
  'neg-string': TYPING, 'if-int-length': TYPING, 'if-cond-int': TYPING, 'if-list-length': TYPING,
  'min-int-length': TYPING, 'floor-string': TYPING, 'div-decimal': TYPING, 'mod-length': TYPING,
  'sqrt-odd': TYPING, 'sin-int': TYPING, 'sin-length': TYPING, 'atan2-length-angle': TYPING,
  'roundto-length-int': TYPING, 'approx-mixed': TYPING, 'format-length': TYPING, 'format-string': TYPING,
  'concat-int': TYPING, 'lookup-key-type': TYPING, 'abs-bool': TYPING,
  'isset-table': 'the example lowering checks that isSet takes a name, not that it names an input',
};

const files = process.argv.slice(2);
if (!files.length) { console.error('usage: node check-numerics.mjs <vectors.json>...'); process.exit(2); }
const failures = [];
const fail = (what) => failures.push(what);
let run = 0; let skipped = 0;
const seen = new Set();

// The expected value as the example evaluator holds it: an integer or a quantity from its decimal
// string (read with round to nearest, ties to even), anything else as written; a list element by
// element, with its list of element types.
const expected = (v, type) => (Array.isArray(type) ? v.map((x, i) => expected(x, type[i]))
  : type === 'integer' || isPlainObject(type) && !Object.hasOwn(type, 'enum') ? Number(v) : v);
const show = (v) => { const t = JSON.stringify(v); return t.length > 80 ? `${t.slice(0, 77)}...` : t; };
const same = (a, b) => (Array.isArray(a) ? Array.isArray(b) && a.length === b.length && a.every((x, i) => same(x, b[i])) : Object.is(a, b));

for (const file of files) {
  const vectors = JSON.parse(readFileSync(file, 'utf8'));
  for (const c of vectors.cases) {
    const where = `${file}: ${c.id}`;
    if (seen.has(c.id)) fail(`${where}: duplicate id`);
    seen.add(c.id);
    if (Object.hasOwn(c, 'text') === Object.hasOwn(c, 'value') || Object.hasOwn(c, 'result') === Object.hasOwn(c, 'error')
      || (c.error && (!['load', 'evaluation'].includes(c.error) || typeof c.why !== 'string'))) { fail(`${where}: malformed case`); continue; }
    if (Object.hasOwn(SKIP, c.id)) { skipped++; continue; }
    run++;
    const scope = { ...vectors.scope, ...c.scope };
    const value = Object.hasOwn(c, 'text') ? c.text : c.value;
    const doc = {
      inputs: scope.inputs || {}, enums: scope.enums || {}, tables: scope.tables || {},
      checks: { vector: { severity: 'warning', expr: value } },
    };
    let ast;
    try { ast = lower(doc).doc.checks.vector.expr; } catch (e) {
      if (c.error !== 'load') fail(`${where}: load error ${e.message}`);
      continue;
    }
    if (c.error === 'load') { fail(`${where}: lowers to ${jcs(ast)}, expected a load error`); continue; }
    const given = scope.values || {};
    let got;
    try { got = evaluator({ ...doc, checks: {} }, given).ev(ast); } catch (e) {
      if (!(e instanceof EvaluationError)) fail(`${where}: tool error ${e.message}`);
      else if (c.error !== 'evaluation') fail(`${where}: evaluation error ${e.message}`);
      continue;
    }
    if (c.error) { fail(`${where}: gives ${show(got)}, expected an ${c.error} error`); continue; }
    if (!same(got, expected(c.result.value, c.result.type))) fail(`${where}: gives ${show(got)}, expected ${show(c.result.value)}`);
  }
}
for (const id of Object.keys(SKIP)) if (!seen.has(id)) fail(`SKIP names ${id}, which no vector file holds`);
for (const f of failures) console.log('FAIL ' + f);
console.log(`${run} cases run, ${skipped} skipped, ${failures.length} failures`);
process.exit(failures.length ? 1 : 0);
