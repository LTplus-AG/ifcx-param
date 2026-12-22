/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// Checks the load error vectors (spec/evaluation.md, Load vectors). The JavaScript tools have no
// full loader, so this checks the file's shape, not each case's outcome; the crate's conformance
// runner checks the outcomes.
// Usage: node tools/check-load.mjs vectors/load.json
// 1. Every case id is unique and every `section` names a heading of a spec file.
// 2. Every document passes the wire schemas as a canonical definition or data package, or fails
//    them only where a required member is missing or a row id is outside the id grammar, which the
//    case then expects as `load` at that member or row. Each document of a case's `bundle`, keyed by its `id@version`, passes: the definitions
//    its uses name and the lookup packages its tables pin, or for a package the `definition` it is
//    checked against.
// 3. Every `expect` is a non-empty list of {kind: "load", code, path}: a code of kind load in
//    error-codes.md, or a carrier check code of a slot value at a slot `default`, a root field path (`#` and a pointer) whose parent member is in the document,
//    sorted by the paths' UTF-16 code units with no path twice. A path past 4,096 characters is
//    cut: its first 4,096, or one fewer before an escape, then `…` and its length in parentheses. At most 1,000 are listed, with
//    `total`, the number in all, exactly when there are more.
// 4. `pins` is a list of mesh digests and `meshes` an object whose values pass the intake limits
//    (evaluation.md, Vectors). `notPinned` is expected exactly at each representation `mesh` op's
//    literal digest that is not in `pins`, wherever the op stands (spec-sketch.md, Supplied
//    meshes); an envelope takes no mesh. Every `ifc` error of
//    settable-attributes.md (decisions 2, 3 and 7) is expected, and `ifcBound` nowhere else:
//    `load` for an attribute that is not settable, a literal that is not a member of its
//    enumeration or a value not of its kind, `ifcBound` for a literal outside its IFC bound.
// 5. A `load` error at an `of` is expected exactly where the rules on a boolean's operands fail
//    (ops.md, Solids; spec-sketch.md, Union only), found by docs/examples/tools/booleans.mjs, and
//    `limitBooleanDepth` at `#` exactly where that tool counts booleans past the limit, those of a
//    `use` with `ref` included. `#` is the path of such a definition-wide limit only.
// 6. The errors of a data package, and those below `/tables` of a definition, are exactly the ones
//    docs/examples/tools/packages.mjs finds, with those of the packages its tables pin.
// Exits 1 on any failure.
import { readFileSync } from 'node:fs';
import { resolve, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';
import { isDeepStrictEqual } from 'node:util';
import { load } from './schemas.mjs';
import { supplied } from './supplied-meshes.mjs';
import { booleanDepth, ofErrors } from '../../docs/examples/tools/booleans.mjs';
import { ifcErrors } from '../../docs/examples/tools/types.mjs';
import { catalogErrors, inlineTableErrors, packageErrors, release } from '../../docs/examples/tools/packages.mjs';
import { digestOf } from '../../docs/examples/tools/canon.mjs';

const [VECTORS] = process.argv.slice(2);
if (!VECTORS) { console.error('usage: node tools/check-load.mjs <vectors file>'); process.exit(2); }
const SPEC = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const bundle = JSON.parse(readFileSync(VECTORS, 'utf8'));
const { validate, common } = load();

let checks = 0; let failures = 0;
const ok = (cond, what) => { checks++; if (!cond) { failures++; console.log('FAIL ' + what); } return cond; };

const slug = (h) => h.trim().toLowerCase().replace(/[^\p{L}\p{N} _-]/gu, '').replace(/ /g, '-');
const anchors = (file) => {
  let text = '';
  try { text = readFileSync(resolve(SPEC, file), 'utf8'); } catch (e) { if (e.code !== 'ENOENT') throw e; }
  return new Set(text.split('\n').filter((l) => /^#+ /.test(l)).map((l) => slug(l.replace(/^#+ /, ''))));
};
// Registry codes of kind load: a row `| `code` | load | ...` or `| load for a literal; ...`, and every row under Resolution but
// `meshUnresolved`, which step 6 finds and no loader raises.
const REGISTRY = readFileSync(resolve(SPEC, 'error-codes.md'), 'utf8');
const RESOLUTION = REGISTRY.split(/^### Resolution$/m)[1]?.split(/^#/m)[0] ?? '';
const LOAD_CODES = new Set([...REGISTRY.matchAll(/^\| `([a-z][A-Za-z0-9]*)` \| load(?: for a literal;[^|]*)? \|/gm), ...RESOLUTION.matchAll(/^\| `([a-z][A-Za-z0-9]*)` \|/gm)].map((m) => m[1]).filter((c) => c !== 'meshUnresolved'));
// Those of the static recurrence, reported at `#` (limits.md, Rules).
const WHOLE = new Set([...REGISTRY.matchAll(/^\| `([a-z][A-Za-z0-9]*)` \| load; evaluation, step 4, through a slot value \|/gm)].map((m) => m[1]));
const BOOLEANS = Number(/`limitBooleanDepth` \| [^|]* \| ([\d,]+) \|/.exec(readFileSync(resolve(SPEC, 'limits.md'), 'utf8'))[1].replaceAll(',', ''));
// The carrier check codes of a slot value, which are load errors at a slot `default`
// (value-resolution.md, Slots and nested values), and that of a member of its `values`.
const SLOT_CODES = ['slotClass', 'slotRequires']; const SLOT_VALUE_CODES = ['slotBound', 'undeclaredKey', 'valueType', 'enumMember'];
const slotDefault = (doc, { code, path }) => {
  const [, id, below] = /^#\/inputs\/([^/]+)\/default(\/values\/[^/]+)?$/.exec(path) ?? [];
  return id !== undefined && doc.inputs?.[id]?.type?.slot !== undefined && (below ? SLOT_VALUE_CODES : SLOT_CODES).includes(code);
};
const DIGEST = new RegExp(common.digest.pattern, 'u');
// The pointer of each `mesh` op's literal digest under `v`, at `at`, that is not in `pins`.
const unpinnedIn = (v, pins, at) => {
  if (v === null || typeof v !== 'object') return [];
  const here = v.op === 'mesh' && v.digest?.op === 'lit' && DIGEST.test(v.digest.args?.[0]) && !pins.has(v.digest.args[0]) ? [`${at}/digest`] : [];
  return [...here, ...Object.entries(v).flatMap(([k, x]) => unpinnedIn(x, pins, `${at}/${k.replace(/~/g, '~0').replace(/\//g, '~1')}`))];
};
// Those of a document's representation op trees, sorted by UTF-16 code units as `expect` is.
const unpinned = (doc, pins) => unpinnedIn(doc?.representations, pins, '/representations').sort();
// The member a JSON Pointer names, or undefined.
const member = (doc, pointer) => pointer.split('/').slice(1).map((t) => t.replace(/~1/g, '/').replace(/~0/g, '~'))
  .reduce((v, t) => (v !== null && typeof v === 'object' && Object.hasOwn(v, t) ? v[t] : undefined), doc);

const isPackage = (d) => d?.kind === 'package';
// The error of a table that pins a lookup package, at the table, or null.
const pinError = (doc, { package: pin, digest }, documents) => {
  const pkg = documents?.[pin];
  if (!isPackage(pkg)) return 'unresolved';
  if (digestOf(pkg) !== digest) return 'pinMismatch';
  const lookup = Object.values(pkg.columns).map((c) => c.role);
  return pkg.for === doc.id && release(pkg) <= release(doc) && pkg.keys && !pkg.accessories && lookup.includes('lookup') && !lookup.includes('input') && !packageErrors(pkg).length ? null : 'load';
};
// The errors of a case's document that the rules of tables and data packages give, as `code path`.
const tableErrors = ({ document: doc, definition, bundle: documents }) => {
  if (isPackage(doc)) {
    const own = packageErrors(doc);
    return own.length || definition === undefined ? own : catalogErrors(doc, documents[definition]);
  }
  const pinned = Object.entries(doc.tables ?? {}).filter(([, t]) => t.package !== undefined)
    .map(([name, t]) => ({ code: pinError(doc, t, documents), path: `#/tables/${name}` })).filter((e) => e.code);
  return [...inlineTableErrors(doc), ...pinned];
};

ok(bundle.format === 'ifcx-param-load-vectors/1', 'format is ifcx-param-load-vectors/1');
ok(['cases', 'description', 'format'].every((k) => Object.hasOwn(bundle, k)) && Object.keys(bundle).every((k) => ['cases', 'description', 'format', 'pins', 'meshes'].includes(k)), 'top-level members are format, description, cases and the optional pins and meshes');
const { pins } = supplied(bundle, ok, DIGEST);
ok(['notPinned', 'unresolved', 'pinMismatch', 'ifcBound'].every((c) => LOAD_CODES.has(c)), 'error-codes.md: the Resolution codes a loader raises and ifcBound are read as kind load');
// What a load report holds (evaluation.md, Load report).
const REPORTED = 1000;
const PATH = 4096;
const ids = new Set();
for (const c of bundle.cases) {
  const id = c.id;
  ok(typeof id === 'string' && !ids.has(id), `case ${id}: a unique string id`); ids.add(id);
  ok(Object.keys(c).every((k) => ['id', 'section', 'note', 'document', 'bundle', 'definition', 'expect', 'total'].includes(k)), `case ${id}: only id, section, note, document, bundle, definition, expect and total`);
  const [file, anchor] = String(c.section).split('#');
  ok(anchors(file).has(anchor), `case ${id}: section ${c.section} names a heading`);
  // An `if` error only repeats that the branch under it failed.
  ok(c.document?.form === 'canonical', `case ${id}: a canonical document`);
  const broken = validate(c.document) ? [] : validate.errors.filter((e) => e.keyword !== 'if');
  // The member a failure stands for: a missing one, or a row whose id breaks the pattern.
  const failed = (e) => e.params.missingProperty ?? (e.instancePath.endsWith('/rows') ? e.params.propertyName ?? e.propertyName : undefined);
  ok(broken.every((e) => failed(e) !== undefined && c.expect?.some((d) => d.code === 'load' && d.path === `#${e.instancePath}/${failed(e)}`)),
    `case ${id}: a document the schemas accept but for an expected missing member or row id: ${JSON.stringify(broken.slice(0, 2))}`);
  ok(c.definition === undefined || (isPackage(c.document) && c.bundle?.[c.definition]?.kind === 'definition'), `case ${id}: definition names one of the bundle, for a data package`);
  for (const [pin, d] of Object.entries(c.bundle ?? {})) {
    ok(d?.form === 'canonical' && validate(d) && pin === `${d.id}@${d.version}`, `case ${id} bundle ${pin}: a canonical document keyed by its id@version: ${JSON.stringify(validate.errors?.slice(0, 2))}`);
    // One that does not load is the use's error, at its `ref`.
    if (ifcErrors(d).length) ok(c.expect?.some((e) => e.code === 'load' && /\/ref$/.test(e.path)), `case ${id} bundle ${pin}: does not load, so the use that names it is expected`);
  }
  if (!ok(Array.isArray(c.expect) && c.expect.length > 0, `case ${id}: expect is a non-empty list`)) continue;
  ok(c.total === undefined ? c.expect.length <= REPORTED : c.expect.length === REPORTED && Number.isSafeInteger(c.total) && c.total > REPORTED,
    `case ${id}: at most ${REPORTED} expected, and a total exactly when there are more`);
  c.expect.forEach((d, i) => {
    ok(isDeepStrictEqual(Object.keys(d).sort(), ['code', 'kind', 'path']) && d.kind === 'load', `case ${id} expect[${i}]: {kind: "load", code, path}`);
    ok(LOAD_CODES.has(d.code) || WHOLE.has(d.code) || slotDefault(c.document, d), `case ${id} expect[${i}]: ${d.code} is a registry code of kind load, or a slot value's at a slot default`);
    const [, whole, length] = /^(.*)…\((\d+)\)$/su.exec(d.path) ?? [null, d.path];
    ok(length === undefined ? [...String(whole)].length <= PATH : [PATH - 1, PATH].includes([...whole].length) && !whole.endsWith('~') && Number(length) > PATH, `case ${id} expect[${i}]: a path is cut at ${PATH} characters`);
    const pointer = typeof whole === 'string' && whole.startsWith('#/') ? whole.slice(1) : null;
    ok(WHOLE.has(d.code) ? d.path === '#' : pointer !== null && member(c.document, pointer.slice(0, pointer.lastIndexOf('/'))) !== undefined,
      `case ${id} expect[${i}]: ${d.path} is a root field path whose parent is in the document, or # for a limit of the whole`);
    // JavaScript compares strings by UTF-16 code units.
    if (i > 0) ok(c.expect[i - 1].path < d.path, `case ${id} expect[${i}]: sorted by field path, no path twice`);
  });
  if (!broken.some((e) => Object.hasOwn(e.params, 'missingProperty'))) {
    const found = tableErrors(c).map((e) => `${e.code} ${e.path}`).sort();
    const listed = c.expect.filter((d) => isPackage(c.document) || d.path.startsWith('#/tables/')).map((d) => `${d.code} ${d.path}`).sort();
    ok(isDeepStrictEqual(listed, found), `case ${id}: the errors of tables and packages are ${JSON.stringify(found)}`);
  }
  const unpinnedAt = unpinned(c.document, pins).map((p) => `#${p}`);
  ok(isDeepStrictEqual(c.expect.filter((d) => d.code === 'notPinned').map((d) => d.path), unpinnedAt), `case ${id}: notPinned exactly at ${JSON.stringify(unpinnedAt)}`);
  const ofAt = ofErrors(c.document, (pin) => c.bundle?.[pin]).map(({ path }) => `#${path}`);
  ok(isDeepStrictEqual(c.expect.filter((d) => d.code === 'load' && d.path.endsWith('/of')).map((d) => d.path), ofAt), `case ${id}: load at an of exactly at ${JSON.stringify(ofAt)}`);
  const deep = !ofAt.length && booleanDepth(c.document, (pin) => c.bundle?.[pin]) > BOOLEANS;
  ok(c.expect.some((d) => d.code === 'limitBooleanDepth') === deep, `case ${id}: limitBooleanDepth ${deep ? 'expected' : 'not expected'}`);
  // The schemas already reject these attributes, so their expressions are not typed.
  const malformed = (path) => broken.some((e) => `${e.instancePath}/`.startsWith(`${path}/`));
  const ifc = ifcErrors(c.document, malformed).map(({ code, path }) => `${code} #${path}`);
  const expected = c.expect.map((d) => `${d.code} ${d.path}`);
  ok(ifc.every((e) => expected.includes(e)), `case ${id}: expects ${JSON.stringify(ifc)}`);
  ok(expected.every((e) => !e.startsWith('ifcBound ') || ifc.includes(e)), `case ${id}: ifcBound only at a literal outside its bound`);
}
console.log(`${checks} checks, ${failures} failures, ${bundle.cases.length} cases`);
process.exit(failures ? 1 : 0);
