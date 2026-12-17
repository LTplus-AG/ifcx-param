/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// Checks the load error vectors (spec/evaluation.md, Load vectors). The JavaScript tools have no
// full loader, so this checks the file's shape, not each case's outcome; the crate's conformance
// runner checks the outcomes.
// Usage: node tools/check-load.mjs vectors/load.json
// 1. Every case id is unique and every `section` names a heading of a spec file.
// 2. Every document passes the wire schemas as a canonical definition, and so does each
//    definition of a case's `bundle`, keyed by its `id@version`: the definitions its uses name.
// 3. Every `expect` is a non-empty list of {kind: "load", code, path}: a code of kind load in
//    error-codes.md, a root field path (`#` and a pointer) whose parent member is in the document,
//    sorted by the paths' UTF-16 code units with no path twice.
// Exits 1 on any failure.
import { readFileSync } from 'node:fs';
import { resolve, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';
import { isDeepStrictEqual } from 'node:util';
import { load } from './schemas.mjs';

const [VECTORS] = process.argv.slice(2);
if (!VECTORS) { console.error('usage: node tools/check-load.mjs <vectors file>'); process.exit(2); }
const SPEC = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const bundle = JSON.parse(readFileSync(VECTORS, 'utf8'));
const { validate } = load();

let checks = 0; let failures = 0;
const ok = (cond, what) => { checks++; if (!cond) { failures++; console.log('FAIL ' + what); } return cond; };

const slug = (h) => h.trim().toLowerCase().replace(/[^\p{L}\p{N} _-]/gu, '').replace(/ /g, '-');
const anchors = (file) => {
  let text = '';
  try { text = readFileSync(resolve(SPEC, file), 'utf8'); } catch (e) { if (e.code !== 'ENOENT') throw e; }
  return new Set(text.split('\n').filter((l) => /^#+ /.test(l)).map((l) => slug(l.replace(/^#+ /, ''))));
};
// Registry codes of kind load: a row `| `code` | load | ...`.
const LOAD_CODES = new Set([...readFileSync(resolve(SPEC, 'error-codes.md'), 'utf8')
  .matchAll(/^\| `([a-z][A-Za-z0-9]*)` \| load \|/gm)].map((m) => m[1]));
// The member a JSON Pointer names, or undefined.
const member = (doc, pointer) => pointer.split('/').slice(1).map((t) => t.replace(/~1/g, '/').replace(/~0/g, '~'))
  .reduce((v, t) => (v !== null && typeof v === 'object' && Object.hasOwn(v, t) ? v[t] : undefined), doc);

ok(bundle.format === 'ifcx-param-load-vectors/1', 'format is ifcx-param-load-vectors/1');
ok(isDeepStrictEqual(Object.keys(bundle).sort(), ['cases', 'description', 'format']), 'top-level members are format, description and cases');
const ids = new Set();
for (const c of bundle.cases) {
  const id = c.id;
  ok(typeof id === 'string' && !ids.has(id), `case ${id}: a unique string id`); ids.add(id);
  ok(Object.keys(c).every((k) => ['id', 'section', 'note', 'document', 'bundle', 'expect'].includes(k)), `case ${id}: only id, section, note, document, bundle and expect`);
  const [file, anchor] = String(c.section).split('#');
  ok(anchors(file).has(anchor), `case ${id}: section ${c.section} names a heading`);
  ok(c.document?.form === 'canonical' && validate(c.document), `case ${id}: a canonical document the schemas accept: ${JSON.stringify(validate.errors?.slice(0, 2))}`);
  for (const [pin, d] of Object.entries(c.bundle ?? {})) {
    ok(d?.form === 'canonical' && validate(d) && pin === `${d.id}@${d.version}`, `case ${id} bundle ${pin}: a canonical definition keyed by its id@version: ${JSON.stringify(validate.errors?.slice(0, 2))}`);
  }
  if (!ok(Array.isArray(c.expect) && c.expect.length > 0, `case ${id}: expect is a non-empty list`)) continue;
  c.expect.forEach((d, i) => {
    ok(isDeepStrictEqual(Object.keys(d).sort(), ['code', 'kind', 'path']) && d.kind === 'load', `case ${id} expect[${i}]: {kind: "load", code, path}`);
    ok(LOAD_CODES.has(d.code), `case ${id} expect[${i}]: ${d.code} is a registry code of kind load`);
    const pointer = typeof d.path === 'string' && d.path.startsWith('#/') ? d.path.slice(1) : null;
    ok(pointer !== null && member(c.document, pointer.slice(0, pointer.lastIndexOf('/'))) !== undefined,
      `case ${id} expect[${i}]: ${d.path} is a root field path whose parent is in the document`);
    // JavaScript compares strings by UTF-16 code units.
    if (i > 0) ok(c.expect[i - 1].path < d.path, `case ${id} expect[${i}]: sorted by field path, no path twice`);
  });
}
console.log(`${checks} checks, ${failures} failures, ${bundle.cases.length} cases`);
process.exit(failures ? 1 : 0);
