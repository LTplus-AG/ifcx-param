/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// Checks the wire schemas against the examples. Usage: node tools/check.mjs <examples dir>
// 1. The canonical definition schema is current with the source one.
// 2. Every document in <examples dir>/*.json validates.
// 3. Every source definition there, lowered by the example tool, validates as canonical.
// 4. The example tools' core schema and projection equal the published ones, every key and type,
//    and their unit table agrees with the schema's unit pattern and per-type unit lists.
// 5. In every <examples dir>/*.ifcx: each embedded document validates and is canonical, each
//    inline ifcxparam:: descriptor equals the core schema or the generated-schema projection.
// 6. Every derived record in those files validates against the record schema, and so does every
//    record set in ../vectors/records.json.
// 7. Mutation cases: each edits a valid document or record and must be rejected (or, where stated,
//    accepted).
// Exits 1 on any failure.
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { isDeepStrictEqual } from 'node:util';
import { load } from './schemas.mjs';

const EX = process.argv[2];
if (!EX) { console.error('usage: node tools/check.mjs <examples dir>'); process.exit(2); }
const { lower, definitionKey, parseInputKey, CORE_SCHEMAS, inputSchema, PARAM, UNITS, VALUE_TYPES, unitOf } = await import(pathToFileURL(resolve(EX, 'tools/lib.mjs')).href);
const { validate, validateDerived, validateRecordSet, canonicalCurrent, core, generated, common } = load();

let checks = 0; let failures = 0;
const ok = (cond, what) => { checks++; if (!cond) { failures++; console.log('FAIL ' + what); } };
const errors = (v = validate, n = 4) => (v.errors || []).slice(0, n).map((e) => `${e.instancePath || '/'} ${e.message}`).join('; ');
const valid = (doc, what) => { const v = validate(doc); ok(v, `${what}: ${errors()}`); return v; };
const read = (f) => JSON.parse(readFileSync(resolve(EX, f), 'utf8'));

ok(canonicalCurrent, 'definition-canonical-1.schema.json is stale: run node tools/schemas.mjs');

const files = readdirSync(EX).sort();
const docs = {};
for (const f of files.filter((f) => f.endsWith('.json'))) {
  docs[f] = read(f);
  if (!valid(docs[f], f) || docs[f].form !== 'source') continue;
  let lowered;
  try { lowered = lower(docs[f]).doc; } catch (e) { ok(false, `${f} lowers: ${e.message}`); continue; }
  valid(lowered, `${f} lowered`);
}

// The published projection of one input: its key family and descriptor.
const projection = (input) => (input.type?.slot !== undefined ? ['slot', generated.slot]
  : ['value', generated.value[input.type?.enum !== undefined ? 'enum' : input.type]]);

ok(isDeepStrictEqual(CORE_SCHEMAS, core), 'the example tools\' core schema equals core-1.ifcx');
for (const t of new Set([...Object.keys(generated.value), ...Object.keys(VALUE_TYPES), 'material'])) {
  const input = { type: t === 'enum' ? { enum: 'E' } : t };
  ok(isDeepStrictEqual(inputSchema(input), projection(input)), `the example tools' projection of ${t} equals generated-1.json`);
}
const slotInput = { type: { slot: { class: 'IfcBeam', requires: {} } } };
ok(isDeepStrictEqual(inputSchema(slotInput), projection(slotInput)), 'the example tools\' projection of a slot equals generated-1.json');

// The unit pattern is the compound-unit grammar over the example tools' named units, and agrees
// with their parser on sample strings; each declared type lists the units its literals take.
const name = `(?:${[...UNITS.keys()].filter((u) => u !== 'deg').join('|')})`;
const product = `${name}(?:\\.${name})*`;
ok(common.unit.pattern === `^(?:1|deg|${product}(?:/(?:${name}|\\(${product}\\)))?)$`, 'the unit pattern of common-1.schema.json is built from the named units');
const unitPattern = new RegExp(common.unit.pattern);
for (const u of [...UNITS.keys(), 'kg/m3', 'W/(m2.K)', 'm3/h', 'N.m', 'W/(K)', 'deg/s', 'm/s/s', 'W/m2.K', 'kg / m3', 'furlong', 'l/min', '1', '1/h', 'm/1', '1.m', '%']) {
  ok(unitPattern.test(u) === (unitOf(u) !== undefined), `the unit pattern and the example tools agree on ${u}`);
}
for (const [t, { dim, units }] of Object.entries(VALUE_TYPES).filter(([, v]) => v.dim)) {
  ok(isDeepStrictEqual(common[`quantity-${t}`].properties.u.enum, units) && units.length > 0 && units.every((u) => isDeepStrictEqual(unitOf(u)[2], dim)), `the ${t} units of common-1.schema.json are those of the example tools, each of its dimension`);
  const named = [...UNITS].filter(([, f]) => isDeepStrictEqual(f[2], dim)).map(([u]) => u);
  ok(named.length === 0 || isDeepStrictEqual(units, named), `the ${t} literals take every named unit of its dimension`);
}

const derivedRecords = [];
for (const f of files.filter((f) => f.endsWith('.ifcx'))) {
  const file = read(f);
  const byKey = {};
  for (const node of file.data) {
    const rec = node.attributes?.['ifcxparam::derived'];
    if (rec !== undefined) {
      derivedRecords.push(rec);
      ok(validateDerived(rec), `${f}: the derived record of ${node.path} validates: ${errors(validateDerived, 2)}`);
    }
    const text = node.attributes?.['ifcxparam::definition'];
    if (text === undefined) continue;
    const doc = JSON.parse(text);
    if (!valid(doc, `${f}: embedded ${doc.id}`)) continue;
    ok(doc.form === 'canonical', `${f}: embedded ${doc.id} is canonical`);
    if (doc.kind === 'definition') byKey[definitionKey(doc.id)] = doc;
  }
  for (const [key, descriptor] of Object.entries(file.schemas)) {
    if (!key.startsWith(PARAM)) continue;
    if (Object.hasOwn(core, key)) { ok(isDeepStrictEqual(descriptor, core[key]), `${f}: ${key} equals the core schema`); continue; }
    const m = parseInputKey(key);
    const input = m && byKey[m.key]?.inputs?.[m.id];
    const [family, expected] = input ? projection(input) : [];
    const fits = Boolean(m) && family === m.kind;
    ok(fits, `${f}: ${key} names an input of an embedded definition under its key family`);
    if (fits) ok(isDeepStrictEqual(descriptor, expected), `${f}: ${key} equals the generated-schema projection`);
  }
}

const recordSets = JSON.parse(readFileSync(new URL('../vectors/records.json', import.meta.url), 'utf8')).examples;
for (const e of recordSets) ok(validateRecordSet(e.records), `records.json "${e.name}" validates: ${errors(validateRecordSet, 2)}`);

// Mutation cases. Each takes a deep copy of a valid document, edits it and states the expected outcome.
const basin = docs['wall-basin.json'];
const handle = docs['lever-handle.json'];
const pkg = docs['wall-basin-catalog.json'];
const door = docs['interior-door.json'];
const op0 = (d) => d.representations[0].ops[0];
const cases = [
  ['a form outside source and canonical', basin, (d) => { d.form = 'draft'; }],
  ['a kind outside definition and package', basin, (d) => { d.kind = 'product'; }],
  ['a missing language', basin, (d) => { delete d.language; }],
  ['a language after ifcx-param/1.3', basin, (d) => { d.language = 'ifcx-param/1.4'; }],
  ['an unknown document member', basin, (d) => { d.colour = 'white'; }],
  ['an id with an upper-case letter', basin, (d) => { d.id = 'Example.org/sanitary/wall-basin'; }],
  ['an id without a path', basin, (d) => { d.id = 'example.org'; }],
  ['a version that is not SemVer', basin, (d) => { d.version = '1.0'; }],
  ['a uri that is not https', basin, (d) => { d.uri = 'http://example.org/basin.json'; }],
  ['a uri with user information', basin, (d) => { d.uri = 'https://user@example.org/basin.json'; }],
  ['a null licence', basin, (d) => { d.licence = null; }],
  ['an input id outside the id grammar', basin, (d) => { d.inputs._width = d.inputs.width; }],
  ['an unknown input member', basin, (d) => { d.inputs.width.unit = 'mm'; }],
  ['an input without default that is not optional', basin, (d) => { delete d.inputs.width.default; }],
  ['an optional input without default', basin, (d) => { delete d.inputs.width.default; d.inputs.width.optional = true; }, true],
  ['a schedulable input without uri', basin, (d) => { delete d.inputs.width.uri; }],
  ['a step of zero', basin, (d) => { d.inputs.width.step = { q: '0', u: 'mm' }; }],
  ['a negative step', basin, (d) => { d.inputs.width.step = { q: '-10', u: 'mm' }; }],
  ['a range of three bounds', basin, (d) => { d.inputs.width.range.push({ q: '1000', u: 'mm' }); }],
  ['a length default in deg', basin, (d) => { d.inputs.width.default = { q: '600', u: 'deg' }; }],
  ['a quantity with an exponent', basin, (d) => { d.inputs.width.default = { q: '6e2', u: 'mm' }; }],
  ['a unit outside the unit table', basin, (d) => { d.inputs.width.default = { q: '600', u: 'furlong' }; }],
  ['a compound unit in an input default', basin, (d) => { d.inputs.width.default = { q: '600', u: 'mm.m/m' }; }],
  ['a dimensionless default in the unit 1', basin, (d) => { d.inputs.r = { type: 'dimensionless', default: { q: '0.35', u: '1' }, range: [{ q: '0', u: '1' }, { q: '1', u: '1' }], step: { q: '0.05', u: '1' }, displayUnit: '1' }; }, true],
  ['a bare fraction as a dimensionless default', basin, (d) => { d.inputs.r = { type: 'dimensionless', default: 0.35 }; }],
  ['a bare integer as a dimensionless default', basin, (d) => { d.inputs.r = { type: 'dimensionless', default: 1 }; }],
  ['a dimensionless default without a unit', basin, (d) => { d.inputs.r = { type: 'dimensionless', default: { q: '0.35' } }; }],
  ['a dimensionless default in percent', basin, (d) => { d.inputs.r = { type: 'dimensionless', default: { q: '35', u: '%' } }; }],
  ['a dimensionless default in a unit that cancels', basin, (d) => { d.inputs.r = { type: 'dimensionless', default: { q: '1', u: 'm/m' } }; }],
  ['an integer default in the unit 1', basin, (d) => { d.inputs.n = { type: 'integer', default: { q: '1', u: '1' } }; }],
  ['the unit 1 in a compound', basin, (d) => { d.inputs.width.displayUnit = '1/m'; }],
  ['a pressure default in bar', basin, (d) => { d.inputs.p = { type: 'pressure', default: { q: '1.5', u: 'bar' }, step: { q: '50', u: 'kPa' } }; }, true],
  ['a pressure default in a compound unit', basin, (d) => { d.inputs.p = { type: 'pressure', default: { q: '1', u: 'N/mm2' } }; }],
  ['a time default in minutes', basin, (d) => { d.inputs.t = { type: 'time', default: { q: '30', u: 'min' } }; }, true],
  ['a time default in Hz', basin, (d) => { d.inputs.t = { type: 'time', default: { q: '50', u: 'Hz' } }; }],
  ['a volumetric flow default in m3/h with a step in l/s', basin, (d) => { d.inputs.f = { type: 'volumetricFlow', default: { q: '36', u: 'm3/h' }, step: { q: '10', u: 'l/s' } }; }, true],
  ['a volumetric flow default in l/min', basin, (d) => { d.inputs.f = { type: 'volumetricFlow', default: { q: '6', u: 'l/min' } }; }],
  ['a volumetric flow default in a volume unit', basin, (d) => { d.inputs.f = { type: 'volumetricFlow', default: { q: '1', u: 'm3' } }; }],
  ['a voltage default in V', basin, (d) => { d.inputs.v = { type: 'voltage', default: { q: '230', u: 'V' } }; }, true],
  ['a bare voltage default', basin, (d) => { d.inputs.v = { type: 'voltage', default: 230 }; }],
  ['allowed on a pressure input', basin, (d) => { d.inputs.p = { type: 'pressure', default: { q: '1', u: 'bar' }, allowed: [{ q: '1', u: 'bar' }] }; }],
  ['a derived value of each M1b type', basin, (d) => { for (const t of ['dimensionless', 'pressure', 'time', 'volumetricFlow', 'voltage']) d.derived[t] = { type: t, expr: 1 }; }, true],
  ['a compound displayUnit', basin, (d) => { d.inputs.width.displayUnit = 'mm.m/m'; }, true],
  ['a displayUnit compound with deg', basin, (d) => { d.inputs.width.displayUnit = 'deg/s'; }],
  ['allowed together with range', basin, (d) => { d.inputs.width.allowed = [{ q: '600', u: 'mm' }]; }],
  ['allowed on a string input', basin, (d) => { d.inputs.code = { type: 'string', default: 'a', allowed: ['a'] }; }],
  ['range on a boolean input', basin, (d) => { d.inputs.flag = { type: 'boolean', default: true, range: [false, true] }; }],
  ['an integer step that is a quantity', basin, (d) => { d.inputs.n = { type: 'integer', default: 1, step: { q: '1', u: 'm' } }; }],
  ['an unknown input type', basin, (d) => { d.inputs.width.type = 'distance'; }],
  ['an AST node in a literal-only default', basin, (d) => { d.inputs.width.default = { op: 'lit', args: [0.6, { m: 1 }] }; }],
  ['expression text in a structural member', basin, (d) => { d.interface.ports.waste.domain = '= domain'; }],
  ['expression text in a literal-only member is a string', basin, (d) => { d.manufacturer = '= not an expression'; }, true],
  ['a derived value of type material', basin, (d) => { d.derived.wasteY.type = 'material'; }],
  ['a check without message', basin, (d) => { delete d.checks.wasteFits.message; }],
  ['a check severity outside error and warning', basin, (d) => { d.checks.wasteFits.severity = 'info'; }],
  ['an unknown op', basin, (d) => { op0(d).op = 'torus'; }],
  ['an unknown op member', basin, (d) => { op0(d).colour = 'white'; }],
  ['a block without z', basin, (d) => { delete op0(d).z; }],
  ['an op id outside the id grammar', basin, (d) => { op0(d).id = '_bowl'; }],
  ['an op id that is a literal', basin, (d) => { op0(d).id = 'true'; }],
  ['a ref segment that is a literal', basin, (d) => { d.derived.wasteY.expr = { op: 'ref', args: ['true'] }; }],
  ['a ref field that is a literal', basin, (d) => { d.derived.wasteY.expr = { op: 'ref', args: ['depth', 'false'] }; }],
  ['a get field that is a literal', basin, (d) => { d.derived.wasteY.expr = { op: 'get', args: [{ op: 'ref', args: ['depth'] }, 'true'] }; }],
  ['a lambda variable that is a literal', basin, (d) => { d.derived.wasteY.expr = { op: 'map', args: [{ op: 'list', args: [{ op: 'ref', args: ['depth'] }] }, { op: 'lambda', args: ['true', { op: 'ref', args: ['depth'] }] }] }; }],
  ['an enum member that is a literal', door, (d) => { d.enums.Swing = ['true', 'outward']; }],
  ['an extrude whose profile is a block', basin, (d) => { d.representations[0].ops[1].profile = { op: 'block', x: [0, 1], y: [0, 1], z: [0, 1] }; }],
  ['clips on a mesh op', basin, (d) => { d.representations[0].ops[1] = { id: 'm', op: 'mesh', digest: 'sha256-' + '0'.repeat(64), clips: '= x' }; }],
  ['a use with both ref and slot', basin, (d) => { d.representations[0].ops.push({ id: 'u', op: 'use', slot: 'handle', ref: { definition: 'example.org/a/b@1.0.0', digest: 'sha256-' + '0'.repeat(64) } }); }],
  ['a use ref with an extra member', basin, (d) => { d.representations[0].ops.push({ id: 'u', op: 'use', ref: { definition: 'example.org/a/b@1.0.0', digest: 'sha256-' + '0'.repeat(64), values: {} } }); }],
  ['a slot default with an extra member', basin, (d) => { d.inputs.h = { type: { slot: { class: 'IfcBeam', requires: {} } }, default: { definition: 'example.org/a/b@1.0.0', digest: 'sha256-' + '0'.repeat(64), extra: 1 } }; }],
  ['a use with neither ref nor slot', basin, (d) => { d.representations[0].ops.push({ id: 'u', op: 'use' }); }],
  ['a use without id', basin, (d) => { d.representations[0].ops.push({ op: 'use', slot: 'handle' }); }],
  ['a repeat whose max is an expression', basin, (d) => { d.representations[0].ops.push({ op: 'repeat', index: 'i', count: 2, max: '= 2', body: op0(d) }); }],
  ['a representation identifier in no release', basin, (d) => { d.representations[0].identifier = 'Box'; }],
  ['a port without size outside CABLE', basin, (d) => { delete d.interface.ports.waste.size; }],
  ['a CABLE port without size', basin, (d) => { const p = d.interface.ports.waste; p.domain = 'CABLE'; delete p.size; p.phases = 3; }, true],
  ['a rectangular port with a height', basin, (d) => { d.interface.ports.waste.height = '= 200 mm'; }, true],
  ['a port with a height and no size', basin, (d) => { const p = d.interface.ports.waste; p.height = p.size; delete p.size; }],
  ['a CABLE port with a height and no size', basin, (d) => { const p = d.interface.ports.waste; p.domain = 'CABLE'; p.height = p.size; delete p.size; }],
  ['a CABLE port with a height and a size', basin, (d) => { const p = d.interface.ports.waste; p.domain = 'CABLE'; p.height = p.size; }, true],
  ['a voltage on a PIPE port', basin, (d) => { d.interface.ports.waste.voltage = { q: '230', u: 'V' }; }],
  ['a port without frame', basin, (d) => { delete d.interface.ports.waste.frame; }],
  ['a frame with an unknown member', basin, (d) => { d.interface.ports.waste.frame.normal = [0, 0, 1]; }],
  ['a frame whose rotate is an object of axis and angle', basin, (d) => { d.interface.ports.waste.frame.rotate = { axis: '= [0, 0, 1]', angle: '= 10 deg' }; }, true],
  ['a frame whose rotate is an expression', basin, (d) => { d.interface.ports.waste.frame.rotate = '= r'; }, true],
  ['a frame whose rotate lacks its angle', basin, (d) => { d.interface.ports.waste.frame.rotate = { axis: '= [0, 0, 1]' }; }],
  ['a frame whose rotate has an unknown member', basin, (d) => { d.interface.ports.waste.frame.rotate = { axis: '= [0, 0, 1]', angle: '= 10 deg', spin: 1 }; }],
  ['an envelope of an unknown kind', basin, (d) => { d.interface.envelopes.functional.kind = 'access'; }],
  ['a cutOut envelope that is a block', basin, (d) => { d.interface.envelopes.functional.kind = 'cutOut'; }],
  ['an envelope with emit', basin, (d) => { d.interface.envelopes.functional.emit = false; }],
  ['a table with both catalog and rows', basin, (d) => { d.tables.sizes.rows = {}; d.tables.sizes.columns = { w: { role: 'article' } }; }],
  ['a lookup column without type', basin, (d) => { d.tables.inline = { columns: { k: { role: 'lookup' } }, rows: {} }; }],
  ['a flex case without expect', basin, (d) => { delete d.flex[0].expect; }],
  ['a flex check outcome outside pass and fail', basin, (d) => { d.flex[0].expect.checks.wasteFits = 'ok'; }],
  ['a source definition in canonical form keeps expression text', basin, (d) => { d.form = 'canonical'; }],
  ['expression text in a canonical expression position', handle, (d) => { op0(d).x = '= roseDiameter'; }],
  ['a typed literal in a canonical expression position', handle, (d) => { op0(d).z = [{ q: '0', u: 'm' }, { q: '10', u: 'mm' }]; }],
  ['a canonical lit holding {q, u}', handle, (d) => { op0(d).z.args[0] = { op: 'lit', args: [{ q: '0', u: 'm' }] }; }],
  ['a canonical lit of a fraction without dimension', handle, (d) => { op0(d).z.args[0] = { op: 'lit', args: [0.5] }; }],
  ['a canonical lit with a zero exponent', handle, (d) => { op0(d).z.args[0] = { op: 'lit', args: [0, { m: 1, s: 0 }] }; }],
  ['an AST node with an extra member', handle, (d) => { op0(d).z.extra = 1; }],
  ['a call to a name that is not a builtin', handle, (d) => { op0(d).z = { op: 'cbrt', args: [] }; }],
  ['a binary operator with one argument', handle, (d) => { op0(d).x.args[0] = { op: '/', args: [{ op: 'lit', args: [1] }] }; }],
  ['a ref argument that is not a name', handle, (d) => { op0(d).material = { op: 'ref', args: ['1abc'] }; }],
  ['a canonical enum member written as a string', handle, (d) => { d.enums = { Finish: ['matt'] }; }],
  ['a canonical enum member written as an object', handle, (d) => { d.enums = { Finish: [{ id: 'matt' }] }; }, true],
  ['a package in source form', pkg, (d) => { d.form = 'source'; }],
  ['a package without for', pkg, (d) => { delete d.for; }],
  ['a package without licence', pkg, (d) => { delete d.licence; }],
  ['a package with a null outputGrant', pkg, (d) => { d.outputGrant = null; }],
  ['a package with an unknown member', pkg, (d) => { d.inputs = {}; }],
  ['a package column with an unknown role', pkg, (d) => { d.columns.width.role = 'size'; }],
  ['a package cell with a unit outside the unit table', pkg, (d) => { d.rows.B600.width = { q: '600', u: 'furlong' }; }],
  ['a package cell enum literal with a bad member', pkg, (d) => { d.rows.B600.width = { enum: 'DN', member: 'Bad-1' }; }],
  ['a package key that is expression text', pkg, (d) => { d.keys = ['= x']; }],
  ['an enum input type that is expression text', basin, (d) => { d.inputs.e = { type: { enum: '= x' }, optional: true }; }],
  ['an AST node as a use op context', basin, (d) => { d.representations[0].ops.push({ id: 'u', op: 'use', slot: 'h', context: { op: 'lit', args: [1] } }); }],
  ['an AST node as a migration entry', basin, (d) => { d.migrations = [{ op: 'lit', args: [1] }]; }],
  ['a repeat max beyond 2^53 - 1', basin, (d) => { d.representations[0].ops.push({ op: 'repeat', index: 'i', count: 2, max: 2 ** 60, body: op0(d) }); }],
  ['a package cell that is an AST node', pkg, (d) => { d.rows.B600.width = { op: 'lit', args: [0.6, { m: 1 }] }; }],
];
// Record mutation cases: [what, base, edit, validator, accept].
const occurrence = derivedRecords.find((r) => r.ports !== undefined);
const plainHost = derivedRecords.find((r) => r.inputsHash === undefined);
const basinSet = recordSets.find((e) => e.name === 'basin B600 (catalog-products.ifcx)')?.records;
if (!basinSet) { console.log('FAIL records.json has no basin B600 example'); process.exit(1); }
const bowl = (s) => s.representations.Body[0];
const tail = (s) => s.representations.Body[1];
const recordCases = [
  ['a derived record with tolerance (Annex C item 20)', occurrence, (r) => { r.tolerance = 0.000001; }, validateDerived],
  ['an evaluator without @<semver> (Annex C item 21)', occurrence, (r) => { r.evaluator = 'ifcx-param-example-build/1'; }, validateDerived],
  ['a plain host evaluator with a version that is not semver', plainHost, (r) => { r.evaluator = 'ifcx-param@1.0'; }, validateDerived],
  ['an evaluator with a pre-release version', occurrence, (r) => { r.evaluator = 'ifcx-param@0.3.0-rc.1'; }, validateDerived, true],
  ['a scoped npm evaluator name', occurrence, (r) => { r.evaluator = '@ifcx/param@0.3.0'; }, validateDerived, true],
  ['an evaluator with no name', occurrence, (r) => { r.evaluator = '@0.3.0'; }, validateDerived],
  ['a derived record with an unknown member', occurrence, (r) => { r.colour = 'white'; }, validateDerived],
  ['a derived record with cuts but no baseKnown', occurrence, (r) => { r.cuts = []; }, validateDerived],
  ['a cut host record (1.1)', occurrence, (r) => { r.cuts = []; r.baseKnown = true; }, validateDerived, true],
  ['a plain host record with inputsHash', plainHost, (r) => { r.inputsHash = occurrence.inputsHash; }, validateDerived],
  ['a digest in upper case', occurrence, (r) => { r.sourceHash = r.sourceHash.toUpperCase().replace('SHA256', 'sha256'); }, validateDerived],
  ['dependencies without packages', occurrence, (r) => { delete r.dependencies.packages; }, validateDerived],
  ['an empty dependencies.meshes', occurrence, (r) => { r.dependencies.meshes = []; }, validateDerived],
  ['an empty context', occurrence, (r) => { r.context = {}; }, validateDerived],
  ['a handedness outside normal and mirrored', occurrence, (r) => { r.context = { handedness: 'left' }; }, validateDerived],
  ['a port record with a height', occurrence, (r) => { Object.values(r.ports)[0].height = 0.2; }, validateDerived, true],
  ['a port record with a height and no size', occurrence, (r) => { const p = Object.values(r.ports)[0]; p.height = 0.2; delete p.size; }, validateDerived],
  ['a port record whose height is a string', occurrence, (r) => { Object.values(r.ports)[0].height = '0.2'; }, validateDerived],
  ['a port without flow', occurrence, (r) => { delete Object.values(r.ports)[0].flow; }, validateDerived],
  ['an outputDigest child name with a slash', occurrence, (r) => { r.outputDigest['Body/x'] = r.sourceHash; }, validateDerived],
  ['an extrude record with block and profile', basinSet, (s) => { bowl(s).profile = tail(s).profile; bowl(s).depth = 1; }, validateRecordSet],
  ['an extrude record with block and a stray profile', basinSet, (s) => { bowl(s).profile = tail(s).profile; }, validateRecordSet],
  ['a record kind outside the four', basinSet, (s) => { bowl(s).record = 'block'; }, validateRecordSet],
  ['a frame with axis and no refDirection', basinSet, (s) => { delete tail(s).frames[0].refDirection; }, validateRecordSet],
  ['a profile record without its origin', basinSet, (s) => { delete tail(s).profile.origin; }, validateRecordSet],
  ['a profile record with its own frame', basinSet, (s) => { tail(s).profile.frame = { origin: [0.1, 0, 0] }; }, validateRecordSet, true],
  ['a profile frame without an origin', basinSet, (s) => { tail(s).profile.frame = { axis: [0, 0, 1], refDirection: [1, 0, 0] }; }, validateRecordSet],
  ['a profile with a list of frames', basinSet, (s) => { tail(s).profile.frames = [{ origin: [0, 0, 0] }]; }, validateRecordSet],
  ['a record without frames', basinSet, (s) => { delete bowl(s).frames; }, validateRecordSet],
  ['a record path that is not a field path', basinSet, (s) => { bowl(s).path = '/representations/0/ops/0'; }, validateRecordSet],
  ['a material that is a bare string', basinSet, (s) => { bowl(s).material = bowl(s).material.ref; }, validateRecordSet],
  ['a representation key with a part', basinSet, (s) => { s.representations['Body.material'] = s.representations.Body; }, validateRecordSet],
  ['an empty representation list', basinSet, (s) => { s.representations.Body = []; }, validateRecordSet],
  ['a revolve record with depth', basinSet, (s) => { Object.assign(tail(s), { record: 'revolve', angle: 1 }); }, validateRecordSet],
  ['a union record of two records', basinSet, (s) => { s.representations.Body = [{ record: 'boolean', path: '#/representations/0/ops/2', frames: [], operation: 'union', operands: [bowl(s), tail(s)] }]; }, validateRecordSet, true],
  ['a mesh record with a supplied mesh digest', basinSet, (s) => { s.representations.Body = [{ record: 'mesh', path: '#/representations/0/ops/0', frames: [], digest: 'sha256-' + '0'.repeat(64), part: 'material' }]; }, validateRecordSet, true],
];
for (const [what, base, edit, v, accept = false] of recordCases) {
  const d = structuredClone(base); edit(d);
  const got = v(d);
  ok(got === accept, `record case "${what}": expected ${accept ? 'accepted' : 'rejected'}, got ${got ? 'accepted' : 'rejected'}`);
}

for (const [what, base, edit, accept = false] of cases) {
  const d = structuredClone(base); edit(d);
  const v = validate(d);
  ok(v === accept, `case "${what}": expected ${accept ? 'accepted' : 'rejected'}, got ${v ? 'accepted' : 'rejected'}`);
}

console.log(`${checks} checks, ${failures} failures (${cases.length + recordCases.length} mutation cases)`);
process.exit(failures ? 1 : 0);
