/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// Checks the load error vectors (spec/evaluation.md, Load vectors). The JavaScript tools have no
// full loader, so this checks the file's shape, not each case's outcome; the crate's conformance
// runner checks the outcomes.
// Usage: node tools/check-load.mjs vectors/load.json
// 1. Every case id is unique and every `section` names a heading of a spec file.
// 2. Every document passes the wire schemas as a canonical definition or data package, or fails
//    them only where a required member is missing, a row id is outside the id grammar, an accessory has an unknown member, a member is
//    outside its closed set or a `property` column names a key no column writes, which the case then expects as `load` at that member or row, or at a value a flex case expects or gives, which it
//    expects as `load` where `flexFault` says and nowhere else at one. Each document of a
//    case's `bundle`, keyed by its `id@version`, passes: the definitions its uses name and the
//    lookup packages its tables pin, or for a package the `definition` it is checked against.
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
// 7. Op ids are unique in a definition (ops.md, Common members): of the ops that share one, all but
//    one are expected as `load` at their `id`. A bundle definition that repeats one does not load, so
//    the `ref` that names it is expected.
// 8. The errors docs/examples/tools/ports.mjs finds are expected, `portSize` nowhere else, and `load`
//    at a stated port `domain`, `flow` or `system` or a `keyKind` nowhere else.
// 9. `load` at a stated `material` is expected exactly where it is not a bare reference to a material
//    input (Annex C item 147), and at every `emit` of a profile, which the schemas refuse too (item 148), or that
//    hides a shared `use` (item 126).
//    `load` at the `at` of an op or the `frame` of a port is expected exactly where it is an expression
//    before 1.2 (item 149), and at the `plane` of a `mirror` where it is one in any release.
// 10. `load` at the binding of a nested enum input is expected exactly where the binding has no enum as
//    its type or, through `ref`, one with a member that the nested enum lacks (item 150). `slotClass`
//    and `slotRequires` are expected exactly at each slot `default` whose candidate in `bundle` does not
//    fit the slot.
// 11. `load` at a `targetView` is expected exactly where docs/examples/tools/lower.mjs finds a baked child
//    name with a `/` or that another entry could give too (item 151).
// 12. `load` at an `ifcProperty` or a member of it is expected exactly where
//    docs/examples/tools/ifc-property.mjs finds one (item 177), and at the `displayUnit` of an input or a property
//    exactly where display-unit.mjs there does (item 198); check 6 covers the columns.
// 13. The errors docs/examples/tools/datums.mjs finds are expected, and at a datum or a member of one that names a datum,
//    `load` nowhere else but at a datum that closes a cycle.
// Exits 1 on any failure.
import { readFileSync } from 'node:fs';
import { resolve, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';
import { isDeepStrictEqual } from 'node:util';
import { load } from './schemas.mjs';
import { supplied } from './supplied-meshes.mjs';
import { datumErrors } from '../../docs/examples/tools/datums.mjs';
import { booleanDepth, hiddenSharedUses, ofErrors, voidErrors } from '../../docs/examples/tools/booleans.mjs';
import { ifcErrors, typeOf } from '../../docs/examples/tools/types.mjs';
import { catalogErrors, inlineTableErrors, nfcErrors, packageErrors, release } from '../../docs/examples/tools/packages.mjs';
import { portErrors } from '../../docs/examples/tools/ports.mjs';
import { ifcPropertyErrors } from '../../docs/examples/tools/ifc-property.mjs';
import { displayUnitErrors } from '../../docs/examples/tools/display-unit.mjs';
import { digestOf } from '../../docs/examples/tools/canon.mjs';
import { childNameErrors, nameReads, propExpr } from '../../docs/examples/tools/lower.mjs';
import { enumBindingError, slotCandidateError } from '../../docs/examples/tools/evaluate.mjs';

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
// Registry codes of kind load: a row `| `code` | load | ...` `| load for a literal; ...` or `| load in a document; ...`, and every row under Resolution but
// `meshUnresolved`, which step 6 finds and no loader raises.
const REGISTRY = readFileSync(resolve(SPEC, 'error-codes.md'), 'utf8');
const RESOLUTION = REGISTRY.split(/^### Resolution$/m)[1]?.split(/^#/m)[0] ?? '';
const LOAD_CODES = new Set([...REGISTRY.matchAll(/^\| `([a-z][A-Za-z0-9]*)` \| load(?: (?:for a literal|in a document);[^|]*)? \|/gm), ...RESOLUTION.matchAll(/^\| `([a-z][A-Za-z0-9]*)` \|/gm)].map((m) => m[1]).filter((c) => c !== 'meshUnresolved'));
// Of the limits of the static recurrence, which a loader reports at `#` (limits.md, Rules), the one
// counted again below. A case that expects another fails until this tool counts that one too.
const WHOLE = 'limitBooleanDepth';
const BOOLEANS = Number(/`limitBooleanDepth` \| [^|]* \| ([\d,]+) \|/.exec(readFileSync(resolve(SPEC, 'limits.md'), 'utf8'))[1].replaceAll(',', ''));
// The carrier check codes of a slot value, which are load errors at a slot `default`
// (value-resolution.md, Slots and nested values), and that of a member of its `values`.
const SLOT_CODES = ['slotClass', 'slotRequires']; const SLOT_VALUE_CODES = ['slotBound', 'undeclaredKey', 'valueType', 'enumMember'];
const slotDefault = (doc, { code, path }) => {
  const [, id, below] = /^#\/inputs\/([^/]+)\/default(\/values\/[^/]+)?$/.exec(path) ?? [];
  return id !== undefined && doc.inputs?.[id]?.type?.slot !== undefined && (below ? SLOT_VALUE_CODES : SLOT_CODES).includes(code);
};
// The pointer of a value a flex case expects of a derived value or property, and of one it gives an input.
const EXPECTED = /^\/flex\/\d+\/(?:expect\/(?:derived|properties)|values)\/[^/]+/;
const pattern = ({ pattern: p }) => { const re = new RegExp(p, 'u'); return (v) => typeof v === 'string' && re.test(v); };
// The literals that are objects, by the members of each: those a value may be, and those only an input's may.
const SCALARS = [{ q: pattern(common.decimal), u: pattern(common.unit) }, { enum: (v) => typeof v === 'string', member: pattern(common.id) }];
const LITERALS = [...SCALARS, { uri: pattern(common.httpsUri) }, { definition: pattern(common.pin), digest: pattern(common.digest), values: () => true }];
const OPTIONAL = new Set(['values']);
// Where such a value `v` at `at`, which the schemas refuse, is reported (evaluation.md, Load vectors): at the
// one member at fault of the literal whose members it has, and at itself when it has those of none or of
// several. Undefined for two members at fault.
const flexFault = (v, at) => {
  if (v === null || typeof v !== 'object' || Array.isArray(v)) return at;
  const kinds = (/^\/flex\/\d+\/values/.test(at) ? LITERALS : SCALARS).filter((kind) => Object.keys(kind).some((k) => Object.hasOwn(v, k)));
  if (kinds.length !== 1) return at;
  const missing = Object.keys(kinds[0]).filter((k) => !OPTIONAL.has(k) && !Object.hasOwn(v, k));
  const wrong = [...missing, ...Object.keys(v).filter((k) => !Object.hasOwn(kinds[0], k) || !kinds[0][k](v[k]))];
  return wrong.length === 1 ? `${at}/${wrong[0].replace(/~/g, '~0').replace(/\//g, '~1')}` : undefined;
};
// The members with a closed set (spec-sketch.md, Ports). A `use` may bind an input named `keyKind`.
const CLOSED = /^\/inputs\/[^/]+\/part$|^\/interface\/ports\/[^/]+\/(?:domain|flow|system|voltageType)$|^\/representations\/.*(?<!\/values)\/keyKind$/;
// The cable fields of a port, which only a CABLE port has, and the type of each (spec-sketch.md, Ports).
const CABLE = { voltage: { kg: 1, m: 2, s: -3, A: -1 }, voltageType: 'string', phases: 'integer', crossSection: { m: 2 } };
const CABLE_FIELD = new RegExp(`^/interface/ports/[^/]+/(?:${Object.keys(CABLE).join('|')})$`);
// Whether the example typer refuses `node` as a value of `type`. It says nothing about a name of a type it does not know.
const mistyped = (node, type, doc) => {
  try { const t = typeOf(node, doc); return t !== null && !isDeepStrictEqual(t, type); } catch { return true; }
};
// The cable fields of ports of another domain, and those of a CABLE port whose expression has another type.
const cableErrors = (doc) => Object.entries(doc?.interface?.ports ?? {}).flatMap(([id, p]) => Object.keys(CABLE)
  .filter((k) => Object.hasOwn(p, k) && (p.domain !== 'CABLE' || (propExpr(p[k]) !== undefined && mistyped(propExpr(p[k]), CABLE[k], doc))))
  .map((k) => ({ code: 'load', path: `/interface/ports/${id.replace(/~/g, '~0').replace(/\//g, '~1')}/${k}` })));
// The key a `property` column writes, which, as those of `properties`, the schemas hold to `propertyTarget`.
const TARGET = /^(?:\/tables\/[^/]+)?\/columns\/[^/]+\/property$/;
// The `size` of a port, whose one `load` where it stands is that of a required one with a `when`.
const SIZE = /^\/interface\/ports\/[^/]+\/size$/;
// An `ifcProperty`, or a member of it. `load` at one is expected exactly where ifc-property.mjs finds it.
const IFC_PROPERTY = /^\/(?:inputs|properties)\/[^/]+\/ifcProperty(?:\/[^/]+)?$/;
const DISPLAY_UNIT = /^\/(?:inputs|properties)\/[^/]+\/displayUnit$/;
const token = (k) => k.replace(/~/g, '~0').replace(/\//g, '~1');
// Every op at or under `v`, profiles too, as [op, pointer].
const opsIn = (v, at) => {
  if (Array.isArray(v)) return v.flatMap((o, i) => opsIn(o, `${at}/${i}`));
  if (typeof v?.op !== 'string') return [];
  const inner = v.op === 'element' ? (v.representations ?? []).flatMap((r, i) => opsIn(r.ops, `${at}/representations/${i}/ops`)) : [];
  const cases = v.op === 'switch' ? Object.entries(v.cases ?? {}) : [];
  return [[v, at], ...['ops', 'body', 'profile'].flatMap((k) => opsIn(v[k], `${at}/${k}`)), ...inner, ...cases.flatMap(([k, x]) => opsIn(x, `${at}/cases/${token(k)}`))];
};
// Those of a definition's voids, and of its representations, envelopes and voids.
const voidOps = (doc) => Object.entries(doc?.interface?.voids ?? {}).flatMap(([id, v]) => opsIn(v, `/interface/voids/${token(id)}`));
const opsOf = (doc) => [...(doc?.representations ?? []).flatMap((r, i) => opsIn(r.ops, `/representations/${i}/ops`)),
  ...Object.entries(doc?.interface?.envelopes ?? {}).flatMap(([id, e]) => opsIn(e, `/interface/envelopes/${token(id)}`)), ...voidOps(doc)];
// The members of ops that v1.0 has and refuses in this form, by the last token of their pointer.
const isMaterial = (doc, { op, args }) => op === 'ref' && args.length === 1 && doc.inputs?.[args[0]]?.type === 'material';
const early = (doc, frame) => frame?.op !== undefined && ['ifcx-param/1.0', 'ifcx-param/1.1'].includes(doc.language);
const REFUSED = {
  targetView: (doc) => childNameErrors(doc ?? {}),
  material: (doc) => [...opsOf(doc).filter(([op]) => op.material !== undefined && !isMaterial(doc, op.material)), ...voidOps(doc).filter(([op]) => op.material !== undefined && isMaterial(doc, op.material))].map(([, at]) => `${at}/material`),
  emit: (doc, nested) => [...opsOf(doc).filter(([op, at]) => op.emit !== undefined && at.endsWith('/profile')).map(([, at]) => `${at}/emit`),
    ...hiddenSharedUses(doc, nested)],
  at: (doc) => opsOf(doc).filter(([op]) => early(doc, op.at)).map(([, at]) => `${at}/at`),
  plane: (doc) => opsOf(doc).filter(([op]) => op.op === 'mirror' && op.plane?.op !== undefined).map(([, at]) => `${at}/plane`),
  frame: (doc) => Object.entries(doc?.interface?.ports ?? {}).filter(([, p]) => early(doc, p.frame)).map(([id]) => `/interface/ports/${token(id)}/frame`),
};
// The bindings of nested enum inputs, as [pointer, whether it is a load error]: with `ref` to a
// definition of `documents` both rules hold, with `slot` the type alone, since the candidate is known later.
const enumBindings = (doc, documents) => opsOf(doc).filter(([op]) => op.op === 'use').flatMap(([op, at]) => Object.entries(op.values ?? {}).flatMap(([id, node]) => {
  const nested = op.ref ? documents?.[op.ref.definition] : undefined;
  const type = op.ref ? nested?.inputs?.[id]?.type : doc.inputs?.[op.slot]?.type?.slot?.requires?.inputs?.[id];
  if (type?.enum === undefined) return [];
  const error = enumBindingError(doc, node, nested ?? {}, type.enum);
  return [[`${at}/values/${token(id)}`, error === 'type' || (nested !== undefined && error === 'member')]];
}));
// The slot defaults of `doc` whose candidate in `documents` does not fit, as `code path`.
const unfit = (doc, documents) => Object.entries(doc?.inputs ?? {}).flatMap(([id, { type, default: value }]) => {
  const candidate = type?.slot && documents?.[value?.definition];
  const code = candidate && slotCandidateError(doc, id, candidate);
  return code ? [`${code} #/inputs/${token(id)}/default`] : [];
});
const DIGEST = new RegExp(common.digest.pattern, 'u');
// The pointer of each `mesh` op's literal digest under `v`, at `at`, that is not in `pins`.
const unpinnedIn = (v, pins, at) => {
  if (v === null || typeof v !== 'object') return [];
  const here = v.op === 'mesh' && v.digest?.op === 'lit' && DIGEST.test(v.digest.args?.[0]) && !pins.has(v.digest.args[0]) ? [`${at}/digest`] : [];
  return [...here, ...Object.entries(v).flatMap(([k, x]) => unpinnedIn(x, pins, `${at}/${k.replace(/~/g, '~0').replace(/\//g, '~1')}`))];
};
// Those of a document's representation op trees, sorted by UTF-16 code units as `expect` is.
const unpinned = (doc, pins) => unpinnedIn(doc?.representations, pins, '/representations').sort();
// The pointer of the `id` of every op under `v`, at `at`, by id: solids, profiles, structure ops and
// envelopes alike. An expression has an `op` and no `id`.
const opIds = (v, at, out = new Map()) => {
  if (v === null || typeof v !== 'object') return out;
  if (typeof v.op === 'string' && typeof v.id === 'string') out.set(v.id, [...(out.get(v.id) ?? []), `${at}/id`]);
  for (const [k, x] of Object.entries(v)) opIds(x, `${at}/${k.replace(/~/g, '~0').replace(/\//g, '~1')}`, out);
  return out;
};
// The pointers of each op id a definition repeats, a list for each id.
const repeated = (doc) => [...opIds({ representations: doc?.representations, interface: { envelopes: doc?.interface?.envelopes, voids: doc?.interface?.voids } }, '').values()].filter((at) => at.length > 1);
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
  return pkg.for === doc.id && release(pkg) <= release(doc) && pkg.keys && !pkg.accessories && lookup.includes('lookup') && !lookup.includes('input') && !packageErrors(pkg).length ? null : nfcErrors(pkg).size ? 'notNfc' : 'load';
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
ok(['notPinned', 'unresolved', 'pinMismatch', 'ifcBound', 'portSize'].every((c) => LOAD_CODES.has(c)), 'error-codes.md: the Resolution codes a loader raises, ifcBound and portSize are read as kind load');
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
  // Nor does one that says a property object, which has no `op`, is no bare expression either.
  const bare = (e) => /^\/properties\/[^/]+$/.test(e.instancePath) && (e.keyword === 'anyOf'
    || ['op', 'args'].includes(e.params.missingProperty) || ['expr', 'displayUnit', 'ifcProperty', 'when'].includes(e.params.additionalProperty)) && !Object.hasOwn(member(c.document, e.instancePath) ?? {}, 'op');
  const broken = validate(c.document) ? [] : validate.errors.filter((e) => e.keyword !== 'if' && !bare(e));
  const loadAt = (path) => c.expect?.some((d) => d.code === 'load' && d.path === `#${path}`);
  // Text that is not in NFC has its own code in place of `load`.
  const refusedAt = (path) => loadAt(path) || c.expect?.some((d) => d.code === 'notNfc' && d.path === `#${path}`);
  // The member a failure stands for: a missing one, a row, an input or a property whose name breaks the pattern, or below, in
  // `at`, the value itself when it is outside its closed set.
  const unknown = (e) => (/^\/accessories\/[^/]+$/.test(e.instancePath) ? e.params.additionalProperty : undefined);
  const failed = (e) => e.params.missingProperty ?? unknown(e) ?? (IFC_PROPERTY.test(e.instancePath) ? e.params.additionalProperty : undefined) ?? (/\/(?:rows|inputs|properties)$/.test(e.instancePath) ? e.params.propertyName ?? e.propertyName : undefined);
  const others = broken.filter((e) => !EXPECTED.test(e.instancePath));
  const at = (e) => ((e.keyword === 'enum' && CLOSED.test(e.instancePath)) || (e.keyword === 'false schema' && e.instancePath.endsWith('/profile/emit')) || (e.keyword === 'not' && SIZE.test(e.instancePath)) || (['minProperties', 'maxProperties', 'additionalProperties'].includes(e.keyword) && e.instancePath.endsWith('/plane')) || (e.keyword === 'pattern' && TARGET.test(e.instancePath)) || (['type', 'pattern'].includes(e.keyword) && IFC_PROPERTY.test(e.instancePath)) ? e.instancePath : failed(e) !== undefined && `${e.instancePath}/${token(failed(e))}`);
  // The schemas refuse the cable fields of a port as a whole, here at the port.
  const cable = cableErrors(c.document).map(({ path }) => path);
  const cableAt = (e) => (e.keyword === 'not' ? cable.filter((p) => p.slice(0, p.lastIndexOf('/')) === e.instancePath) : []);
  ok(others.every((e) => (cableAt(e).length ? cableAt(e).every(loadAt) : at(e) && refusedAt(at(e)))),
    `case ${id}: a document the schemas accept but for an expected missing member, row id, property key, accessory member, closed set, cable field, required size, mirror plane, profile emit, ifcProperty or flex literal: ${JSON.stringify(others.slice(0, 2))}`);
  const refused = new Set(broken.flatMap((e) => EXPECTED.exec(e.instancePath)?.[0] ?? []));
  const faults = [...refused].map((at) => flexFault(member(c.document, at), at) ?? `${at}: no path is fixed for this value`).sort();
  const literals = (c.expect ?? []).filter((d) => d.code === 'load').map((d) => String(d.path).slice(1)).filter((p) => EXPECTED.test(p)).sort();
  ok(isDeepStrictEqual(literals, faults), `case ${id}: load at a flex case's values exactly at ${JSON.stringify(faults)}`);
  ok(c.definition === undefined || (isPackage(c.document) && c.bundle?.[c.definition]?.kind === 'definition'), `case ${id}: definition names one of the bundle, for a data package`);
  for (const [pin, d] of Object.entries(c.bundle ?? {})) {
    ok(d?.form === 'canonical' && validate(d) && pin === `${d.id}@${d.version}`, `case ${id} bundle ${pin}: a canonical document keyed by its id@version: ${JSON.stringify(validate.errors?.slice(0, 2))}`);
    // One that does not load is the use's error, at its `ref`.
    if (ifcErrors(d).length || repeated(d).length) ok(c.expect?.some((e) => e.code === 'load' && /\/ref$/.test(e.path)), `case ${id} bundle ${pin}: does not load, so the use that names it is expected`);
  }
  if (!ok(Array.isArray(c.expect) && c.expect.length > 0, `case ${id}: expect is a non-empty list`)) continue;
  ok(c.total === undefined ? c.expect.length <= REPORTED : c.expect.length === REPORTED && Number.isSafeInteger(c.total) && c.total > REPORTED,
    `case ${id}: at most ${REPORTED} expected, and a total exactly when there are more`);
  c.expect.forEach((d, i) => {
    ok(isDeepStrictEqual(Object.keys(d).sort(), ['code', 'kind', 'path']) && d.kind === 'load', `case ${id} expect[${i}]: {kind: "load", code, path}`);
    ok(LOAD_CODES.has(d.code) || d.code === WHOLE || slotDefault(c.document, d), `case ${id} expect[${i}]: ${d.code} is a registry code of kind load that this tool checks, or a slot value's at a slot default`);
    const [, whole, length] = /^(.*)…\((\d+)\)$/su.exec(d.path) ?? [null, d.path];
    ok(length === undefined ? [...String(whole)].length <= PATH : [PATH - 1, PATH].includes([...whole].length) && !whole.endsWith('~') && Number(length) > PATH, `case ${id} expect[${i}]: a path is cut at ${PATH} characters`);
    const pointer = typeof whole === 'string' && whole.startsWith('#/') ? whole.slice(1) : null;
    ok(d.code === WHOLE ? d.path === '#' : pointer !== null && member(c.document, pointer.slice(0, pointer.lastIndexOf('/'))) !== undefined,
      `case ${id} expect[${i}]: ${d.path} is a root field path whose parent is in the document, or # for ${WHOLE}`);
    // JavaScript compares strings by UTF-16 code units.
    if (i > 0) ok(c.expect[i - 1].path < d.path, `case ${id} expect[${i}]: sorted by field path, no path twice`);
  });
  if (!others.some((e) => Object.hasOwn(e.params, 'missingProperty'))) {
    // One mistake is one error, at the deeper path.
    const deeper = others.filter((e) => unknown(e) !== undefined).map((e) => `#${e.instancePath}/${token(unknown(e))}`);
    const found = [...tableErrors(c).filter(({ path }) => !deeper.some((d) => d.startsWith(`${path}/`))).map((e) => `${e.code} ${e.path}`), ...deeper.map((path) => `load ${path}`)].sort();
    const listed = c.expect.filter((d) => isPackage(c.document) || d.path.startsWith('#/tables/')).map((d) => `${d.code} ${d.path}`).sort();
    ok(isDeepStrictEqual(listed, found), `case ${id}: the errors of tables and packages are ${JSON.stringify(found)}`);
  }
  const unpinnedAt = unpinned(c.document, pins).map((p) => `#${p}`);
  ok(isDeepStrictEqual(c.expect.filter((d) => d.code === 'notPinned').map((d) => d.path), unpinnedAt), `case ${id}: notPinned exactly at ${JSON.stringify(unpinnedAt)}`);
  // A definition that does not load says nothing about the boolean that would read it.
  const loads = (d) => d !== undefined && ifcErrors(d).length === 0 && repeated(d).length === 0;
  const nested = (pin) => (loads(c.bundle?.[pin]) ? c.bundle[pin] : undefined);
  // Before 1.1 the release check refuses the member as a whole.
  const datums = c.document.language === 'ifcx-param/1.0' ? [] : datumErrors(c.document).map(({ path }) => `#${path}`);
  ok(datums.every((p) => c.expect.some((d) => d.code === 'load' && d.path === p)), `case ${id}: expects load at ${JSON.stringify(datums)}`);
  const reads = nameReads(c.document);
  const cyclic = (n, seen = new Set()) => reads[n].some(function visit(m) { return m === n || (!seen.has(m) && seen.add(m) && (reads[m] ?? []).some(visit)); });
  const declared = (n) => Object.hasOwn(c.document.inputs ?? {}, n);
  ok(c.expect.every((d) => !/^#\/datums\/[^/]+(\/(?!at$|by$|frame$|in$).*)?$/.test(d.path) || datums.includes(d.path) || cyclic(d.path.split('/')[2]) || declared(d.path.split('/')[2])), `case ${id}: load at a datum only where one is wrong`);
  const ofs = ofErrors(c.document, nested);
  const ofAt = ofs.map(({ path }) => `#${path}`);
  ok(isDeepStrictEqual(c.expect.filter((d) => d.code === 'load' && d.path.endsWith('/of')).map((d) => d.path), ofAt), `case ${id}: load at an of exactly at ${JSON.stringify(ofAt)}`);
  // Before 1.1 the release check refuses the voids as a whole, too.
  const voids = c.document.language === 'ifcx-param/1.0' ? [] : voidErrors(c.document).map(({ path }) => `#${path}`);
  ok(isDeepStrictEqual(c.expect.filter((d) => d.code === 'load' && /^#\/interface\/voids\/.*\/(?:material|part|op)$/.test(d.path)).map((d) => d.path), voids), `case ${id}: load at a member no op of a void has, exactly at ${JSON.stringify(voids)}`);
  const beside = c.document.language !== 'ifcx-param/1.0' && Object.keys(c.document.interface?.voids ?? {}).length
    ? Object.entries(c.document.interface.envelopes ?? {}).filter(([, e]) => e.kind === 'cutOut').map(([id]) => `#/interface/envelopes/${token(id)}/kind`).sort() : [];
  ok(isDeepStrictEqual(c.expect.filter((d) => /^#\/interface\/envelopes\/[^/]+\/kind$/.test(d.path)).map((d) => d.path), beside), `case ${id}: load at the kind of a cutOut beside voids, exactly at ${JSON.stringify(beside)}`);
  for (const at of repeated(c.document)) {
    const found = c.expect.filter((d) => d.code === 'load' && at.includes(d.path.slice(1)));
    ok(found.length === at.length - 1, `case ${id}: one op id at ${at.join(', ')}, so all but one of them are expected`);
  }
  // A cycle of ops has no depth; any other error in an `of` leaves one, over the ops it does name.
  const deep = !ofs.some(({ cycle }) => cycle) && booleanDepth(c.document, (pin) => c.bundle?.[pin]) > BOOLEANS;
  ok(c.expect.some((d) => d.code === WHOLE) === deep, `case ${id}: ${WHOLE} ${deep ? 'expected' : 'not expected'}`);
  // The schemas already reject these attributes, so their expressions are not typed.
  const malformed = (path) => broken.some((e) => `${e.instancePath}/`.startsWith(`${path}/`));
  const ifc = ifcErrors(c.document, malformed).map(({ code, path }) => `${code} #${path}`);
  const expected = c.expect.map((d) => `${d.code} ${d.path}`);
  ok(ifc.every((e) => expected.includes(e)), `case ${id}: expects ${JSON.stringify(ifc)}`);
  ok(expected.every((e) => !e.startsWith('ifcBound ') || ifc.includes(e)), `case ${id}: ifcBound only at a literal outside its bound`);
  const ports = [...new Set([...portErrors(c.document), ...cableErrors(c.document)].map(({ code, path }) => `${code} #${path}`))].sort();
  const listed = c.expect.filter((d) => d.code === 'portSize' || (d.code === 'load' && [CLOSED, CABLE_FIELD, SIZE].some((r) => r.test(d.path.slice(1))) && member(c.document, d.path.slice(1)) !== undefined)).map((d) => `${d.code} ${d.path}`).sort();
  ok(isDeepStrictEqual(listed, ports), `case ${id}: the errors of closed sets, cable fields and port sizes are ${JSON.stringify(ports)}`);
  const standard = ifcPropertyErrors(c.document).map(({ path }) => `#${path}`).sort();
  ok(isDeepStrictEqual(c.expect.filter((d) => d.code === 'load' && IFC_PROPERTY.test(d.path.slice(1))).map((d) => d.path), standard), `case ${id}: load at an ifcProperty exactly at ${JSON.stringify(standard)}`);
  const shown = displayUnitErrors(c.document).map(({ path }) => `#${path}`).sort();
  ok(isDeepStrictEqual(c.expect.filter((d) => d.code === 'load' && DISPLAY_UNIT.test(d.path.slice(1))).map((d) => d.path), shown), `case ${id}: load at a displayUnit exactly at ${JSON.stringify(shown)}`);
  if (!isPackage(c.document)) {
    const texts = [...nfcErrors(c.document).values()].map(({ path }) => path).sort();
    ok(isDeepStrictEqual(c.expect.filter((d) => d.code === 'notNfc' && !d.path.startsWith('#/tables/')).map((d) => d.path), texts.filter((p) => !p.startsWith('#/tables/'))), `case ${id}: notNfc exactly at ${JSON.stringify(texts)}`);
    for (const [at, wrong] of enumBindings(c.document, c.bundle)) ok(loadAt(at) === wrong, `case ${id}: load ${wrong ? '' : 'not '}expected at the enum binding ${at}`);
    const slots = unfit(c.document, c.bundle).sort();
    ok(isDeepStrictEqual(expected.filter((e) => SLOT_CODES.includes(e.split(' ')[0])), slots), `case ${id}: the slot defaults whose candidate does not fit are ${JSON.stringify(slots)}`);
  }
  for (const [name, find] of Object.entries(REFUSED)) {
    const found = find(c.document, nested).map((p) => `#${p}`).sort();
    // An input can have such a name, as a map key, and a datum has an `at` and a `frame` of its own.
    const loads = c.expect.filter((d) => d.code === 'load' && d.path.endsWith(`/${name}`) && !/\/values\/[^/]*$|^#\/(?:inputs|datums)\//.test(d.path) && member(c.document, d.path.slice(1)) !== undefined);
    ok(isDeepStrictEqual(loads.map((d) => d.path), found), `case ${id}: load at a ${name} exactly at ${JSON.stringify(found)}`);
  }
}
console.log(`${checks} checks, ${failures} failures, ${bundle.cases.length} cases`);
process.exit(failures ? 1 : 0);
