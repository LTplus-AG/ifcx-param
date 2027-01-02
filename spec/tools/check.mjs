/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// Checks the wire schemas against the examples. Usage: node tools/check.mjs <examples dir> [<dir> ...]
// 1. The canonical definition schema is current with the source one.
// 2. Every document in <examples dir>/*.json validates, and so does every one in the other dirs. Every importer
//    profile in <dir>/profiles validates against the draft schema in its folder `schema`.
//    No file read from these directories holds a member name twice in one object.
// 3. Every source definition there, lowered by the example tool, validates as canonical.
// 4. The example tools' core schema and projection equal the newest published ones, every key and type,
//    their unit table agrees with the schema's unit pattern and per-type unit lists, and their closed
//    sets of ports and `keyKind` are the common schema's.
// 5. In every <examples dir>/*.ifcx and every <dir>/expected/*.ifcx: each embedded document validates and is canonical, each
//    inline ifcxparam:: descriptor equals a published version of the core schema or of the
//    generated-schema projection (wire-schemas.md, Schema versions); mutation cases of these.
// 6. Every derived record in those files validates against the record schema, and so does every
//    record set in ../vectors/records.json. The schema refuses the ports of a `portsDigest` case of
//    ../vectors/hashes.json exactly when the case expects `portShape`, but for a frame whose
//    directions fail `frameAxis`, which a schema cannot state; and the record of a `derivedRecord`
//    case exactly when the case expects `recordShape`.
// 7. Mutation cases: each edits a valid document or record and must be rejected (or, where stated,
//    accepted).
// 8. The two messages in <examples dir>/host-exchange validate against the draft host exchange
//    contract and keep the rules its schema cannot state (docs/host-exchange.md); mutation cases
//    of both.
// Exits 1 on any failure.
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { isDeepStrictEqual } from 'node:util';
import { compiler, load } from './schemas.mjs';
import { intakeError } from './supplied-meshes.mjs';
import { normalAxis, orthogonal } from './geometry.mjs';

const [EX, ...MORE] = process.argv.slice(2);
if (!EX) { console.error('usage: node tools/check.mjs <examples dir> [<dir> ...]'); process.exit(2); }
const { lower, definitionKey, parseInputKey, CORE_SCHEMAS, INPUT_KEY_PREFIXES, inputSchema, PARAM, UNITS, VALUE_TYPES, unitOf, digestOf, runFlex, PORT_SETS, KEY_KINDS, VOLTAGE_TYPES, INPUT_PARTS, PROPERTY_TARGET } = await import(pathToFileURL(resolve(EX, 'tools/lib.mjs')).href);
const { duplicateKey } = await import(pathToFileURL(resolve(EX, 'tools/verify.mjs')).href);
const { validate, validateDerived, validateRecordSet, validateHostExchange, canonicalCurrent, core, generated, common } = load();

let checks = 0; let failures = 0;
const ok = (cond, what) => { checks++; if (!cond) { failures++; console.log('FAIL ' + what); } };
const errors = (v = validate, n = 4) => (v.errors || []).slice(0, n).map((e) => `${e.instancePath || '/'} ${e.message}`).join('; ');
const valid = (doc, what) => { const v = validate(doc); ok(v, `${what}: ${errors()}`); return v; };
// JSON.parse keeps the last of two members of one name, so each file is searched for such a name first.
const read = (f) => {
  const text = readFileSync(resolve(EX, f), 'utf8'); const twice = duplicateKey(text);
  ok(twice === null, `${f} holds the member name ${twice} twice in one object`);
  return JSON.parse(text);
};

ok(canonicalCurrent, 'definition-canonical-1.schema.json is stale: run node tools/schemas.mjs');
ok(isDeepStrictEqual([common.portDomain, common.portFlow, common.portSystem, common.keyKind, common.portVoltageType, common.inputPart].map((d) => d.enum), [PORT_SETS.domain, PORT_SETS.flow, PORT_SETS.system, KEY_KINDS, VOLTAGE_TYPES, INPUT_PARTS]),
  'the example tools and the common schema list the same port sets, keyKind, voltageType and input parts');
ok(common.propertyTarget.pattern === PROPERTY_TARGET, 'the example tools and the common schema have the same pattern for the key of a `property` column');

const files = readdirSync(EX).sort();
const docs = {};
const jsonIn = (dir) => readdirSync(dir).sort().filter((f) => f.endsWith('.json'));
for (const f of [...jsonIn(EX), ...MORE.flatMap((dir) => jsonIn(dir).map((f) => resolve(dir, f)))]) {
  docs[f] = read(f);
  if (!valid(docs[f], f) || docs[f].form !== 'source') continue;
  let lowered;
  try { lowered = lower(docs[f]).doc; } catch (e) { ok(false, `${f} lowers: ${e.message}`); continue; }
  valid(lowered, `${f} lowered`);
}

for (const dir of MORE.map((d) => resolve(d, 'profiles')).filter((d) => existsSync(d))) {
  const v = compiler(true).compile(read(resolve(dir, 'schema/etim-profile-0.schema.json')));
  for (const f of jsonIn(dir)) ok(v(read(resolve(dir, f))), `profiles/${f}: ${errors(v)}`);
}

// The projection of one input in one published version: its key family and descriptor.
const projection = (input, version = generated.at(-1)) => (input.type?.slot !== undefined ? ['slot', version.slot]
  : ['value', version.value[input.type?.enum !== undefined ? 'enum' : input.type]]);

// Whether `descriptor` is `published`, which has no quantityKind, plus one: a string that is not empty
// and that `version` gives no type.
const addsKind = (descriptor, published, version) => typeof descriptor?.value?.quantityKind === 'string'
  && descriptor.value.quantityKind !== '' && !Object.values(version.value).some((d) => d.value.quantityKind === descriptor.value.quantityKind)
  && isDeepStrictEqual(descriptor, { value: { ...published.value, quantityKind: descriptor.value.quantityKind } });
// What is wrong with the ifcxparam:: descriptors of a file's `schemas`, given the definitions it embeds:
// the diagnostic of a descriptor that differs, or `{lint, attribute}`: 'addedKind', or 'noInput' for a key
// that names no input of its family in these definitions, or a bind key, which has no descriptor yet. A
// reader takes a file with either; the repository's own examples may have neither.
const schemaIssue = (attribute, issue) => (issue === 'differs' ? { kind: 'validation', code: 'schemaDiffers', attribute } : { lint: issue, attribute });
function schemaIssues(schemas, definitions, versions = { core, generated }) {
  const byKey = Map.groupBy(definitions, (d) => definitionKey(d.id));
  const issueOf = (key, descriptor) => {
    const fixed = versions.core.filter((v) => Object.hasOwn(v, key));
    if (fixed.length) return fixed.some((v) => isDeepStrictEqual(descriptor, v[key])) ? null : 'differs';
    if (!INPUT_KEY_PREFIXES.some((p) => key.startsWith(p))) return 'differs';
    const m = parseInputKey(key);
    const inputs = (byKey.get(m?.key) ?? []).filter((d) => Object.hasOwn(d.inputs ?? {}, m.id)).map((d) => d.inputs[m.id])
      .filter((input) => projection(input)[0] === m.kind);
    if (!inputs.length) return 'noInput';
    // One type, unless two versions of a definition wrongly disagree: the worse issue counts.
    const found = inputs.map((input) => {
      const published = versions.generated.map((v) => [v, projection(input, v)[1]]).filter(([, d]) => d !== undefined);
      if (published.some(([, d]) => isDeepStrictEqual(descriptor, d))) return null;
      return published.some(([v, d]) => v.mayGainQuantityKind?.includes(input.type) && addsKind(descriptor, d, v)) ? 'addedKind' : 'differs';
    });
    return found.find((i) => i === 'differs') ?? found.find((i) => i) ?? null;
  };
  return Object.entries(schemas).filter(([key]) => key.startsWith(PARAM)).map(([key, d]) => [key, issueOf(key, d)])
    .filter(([, i]) => i).map(([key, i]) => schemaIssue(key, i));
}

ok(isDeepStrictEqual(CORE_SCHEMAS, core.at(-1)), 'the example tools\' core schema equals the newest published one');
for (const t of new Set([...Object.keys(generated.at(-1).value), ...Object.keys(VALUE_TYPES), 'material'])) {
  const input = { type: t === 'enum' ? { enum: 'E' } : t };
  ok(isDeepStrictEqual(inputSchema(input), projection(input)), `the example tools' projection of ${t} equals the newest published one`);
}
const slotInput = { type: { slot: { class: 'IfcBeam', requires: {} } } };
ok(isDeepStrictEqual(inputSchema(slotInput), projection(slotInput)), 'the example tools\' projection of a slot equals the newest published one');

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
const baked = MORE.map((d) => resolve(d, 'expected')).filter((d) => existsSync(d))
  .flatMap((d) => readdirSync(d).sort().filter((f) => f.endsWith('.ifcx')).map((f) => resolve(d, f)));
for (const f of [...files.filter((f) => f.endsWith('.ifcx')), ...baked]) {
  const file = read(f);
  const definitions = [];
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
    if (doc.kind === 'definition') definitions.push(doc);
  }
  // Stricter than a reader: a lint fails too (schemaIssues).
  const issues = new Map(schemaIssues(file.schemas, definitions).map((i) => [i.attribute, i]));
  for (const key of Object.keys(file.schemas).filter((k) => k.startsWith(PARAM))) {
    ok(!issues.has(key), `${f}: the descriptor of ${key} equals a published version: ${JSON.stringify(issues.get(key))}`);
  }
}

for (const c of JSON.parse(readFileSync(new URL('../vectors/records.json', import.meta.url), 'utf8')).curves) {
  if (c.records) ok(validateRecordSet(c.records), `curve records ${c.id}: ${errors(validateRecordSet, 2)}`);
}
const recordSets = JSON.parse(readFileSync(new URL('../vectors/records.json', import.meta.url), 'utf8')).examples;
for (const e of recordSets) {
  const sets = (x) => [x.records, ...Object.values(x.elements ?? {}).flatMap(sets)];
  for (const s of sets(e)) ok(validateRecordSet(s), `records.json "${e.name}" validates: ${errors(validateRecordSet, 2)}`);
}

// Mutation cases. Each takes a deep copy of a valid document, edits it and states the expected outcome.
const basin = docs['wall-basin.json'];
const handle = docs['lever-handle.json'];
const pkg = docs['wall-basin-catalog.json'];
const door = docs['interior-door.json'];
const op0 = (d) => d.representations[0].ops[0];
const cutOut = () => ({ kind: 'cutOut', op: 'extrude', profile: { op: 'circle', radius: '= 34 mm' }, depth: '= 100 mm' });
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
  ...['min', 'max', 'x', 'y', 'z'].map((part) => [`an input that is the ${part} of its uri`, basin, (d) => { d.inputs.width.part = part; }, true]),
  ...['MIN', 'w', '', null, ['x'], { op: 'lit', args: ['x'] }].map((part) => [`the part ${JSON.stringify(part)} of an input`, basin, (d) => { d.inputs.width.part = part; }]),
  ...[['an input', (d) => d.inputs.width], ['a property', (d) => (d.properties['bsi::ifc::prop::Width'] = { expr: '= width' })]].flatMap(([what, of]) => [
    [`${what} that is a standard IFC property`, basin, (d) => { of(d).ifcProperty = { set: 'Pset_A', name: 'X' }; }, true],
    ...[{ set: 'Qto_A', name: 'X' }, { set: 'Pset_', name: 'X' }, { set: 'pset_A', name: 'X' }, { set: 'Pset_A', name: '' }, { set: 'Pset_A', name: '= x' }, { set: 'Pset_A' }, { name: 'X' }, { set: 'Pset_A', name: 'X', type: 'x' }, 'Pset_A', null, { op: 'lit', args: ['x'] }]
      .map((v) => [`the ifcProperty ${JSON.stringify(v)} of ${what}`, basin, (d) => { of(d).ifcProperty = v; }])]),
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
  ['a current default in A', basin, (d) => { d.inputs.i = { type: 'current', default: { q: '32', u: 'A' }, range: [{ q: '6', u: 'A' }, { q: '32', u: 'A' }], step: { q: '0.5', u: 'A' } }; }, true],
  ['a current default in mA', basin, (d) => { d.inputs.i = { type: 'current', default: { q: '30', u: 'mA' } }; }],
  ['a current default in V', basin, (d) => { d.inputs.i = { type: 'current', default: { q: '230', u: 'V' } }; }],
  ['a bare voltage default', basin, (d) => { d.inputs.v = { type: 'voltage', default: 230 }; }],
  ['allowed on a pressure input', basin, (d) => { d.inputs.p = { type: 'pressure', default: { q: '1', u: 'bar' }, allowed: [{ q: '1', u: 'bar' }] }; }],
  ['a derived value of each M1b type', basin, (d) => { for (const t of ['dimensionless', 'pressure', 'time', 'volumetricFlow', 'voltage']) d.derived[t] = { type: t, expr: 1 }; }, true],
  ['a derived current', basin, (d) => { d.derived.amps = { type: 'current', expr: 1 }; }, true],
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
  ['a voltageType on a PIPE port', basin, (d) => { d.interface.ports.waste.voltageType = 'AC'; }],
  ['a voltageType expression on a CABLE port', basin, (d) => { const p = d.interface.ports.waste; p.domain = 'CABLE'; p.voltageType = '= if(true, "AC", "DC")'; }, true],
  ['a phases with a when on a CABLE port', basin, (d) => { const p = d.interface.ports.waste; p.domain = 'CABLE'; p.phases = { expr: '= 3', when: '= true' }; }, true],
  ['a phases object without when', basin, (d) => { const p = d.interface.ports.waste; p.domain = 'CABLE'; p.phases = { expr: '= 3' }; }],
  ['a phases object with a displayUnit', basin, (d) => { const p = d.interface.ports.waste; p.domain = 'CABLE'; p.phases = { expr: '= 3', when: '= true', displayUnit: '1' }; }],
  ['a size with a when on a CABLE port', basin, (d) => { const p = d.interface.ports.waste; p.domain = 'CABLE'; p.size = { expr: p.size, when: '= true' }; }, true],
  ['a size with a when on a CABLE port with a height', basin, (d) => { const p = d.interface.ports.waste; p.domain = 'CABLE'; p.height = p.size; p.size = { expr: p.size, when: '= true' }; }],
  ['a size with a when on a PIPE port', basin, (d) => { const p = d.interface.ports.waste; p.size = { expr: p.size, when: '= true' }; }],
  ['a frame with a when', basin, (d) => { const p = d.interface.ports.waste; p.frame = { expr: p.frame, when: '= true' }; }],
  ...['ifcxparam::row', 'usd::xformop', 'bsi::ifc::class', 'bsi::ifc::prop::TypeName', '= a'].map((key) => [
    `a definition whose properties hold ${key}`, basin, (d) => { d.properties[key] = '= width'; },
  ]),
  ...['org.example::prop::Weight', 'bsi::ifc::prop::TypeNames'].map((key) => [
    `a definition whose properties hold ${key}`, basin, (d) => { d.properties[key] = '= width'; }, true,
  ]),
  ['a property with a when', basin, (d) => { d.properties['bsi::ifc::prop::Width'] = { expr: '= width', when: '= true' }; }, true],
  ['a voltage on a PIPE port', basin, (d) => { d.interface.ports.waste.voltage = { q: '230', u: 'V' }; }],
  ...[['domain', 'WIRELESS'], ['domain', 'USERDEFINED'], ['domain', 'pipe'], ['flow', 'NOTDEFINED'], ['system', 'USERDEFINED'], ['system', 'NOTDEFINED'], ['system', '']]
    .map(([k, v]) => [`a port ${k} of ${JSON.stringify(v)}`, basin, (d) => { d.interface.ports.waste[k] = v; }]),
  ...[['domain', 'CABLECARRIER'], ['flow', 'SOURCEANDSINK'], ['system', 'RETURN_CIRCUIT']]
    .map(([k, v]) => [`a port ${k} of ${v}`, basin, (d) => { d.interface.ports.waste[k] = v; }, true]),
  ['a keyKind other than ordinal', basin, (d) => { d.representations[0].ops.push({ op: 'repeat', index: 'i', count: 2, max: 2, keyKind: 'index', body: op0(d) }); }],
  ['a keyKind of ordinal', basin, (d) => { d.representations[0].ops.push({ op: 'repeat', index: 'i', count: 2, max: 2, keyKind: 'ordinal', body: op0(d) }); }, true],
  ...[['', { x: '= 1 m' }, true], [' of two axes', { x: '= 1 m', y: '= 1 m' }], [' of none', {}], [' written as an expression', '= 1 m']]
    .map(([what, plane, valid]) => [`a mirror with a plane${what}`, basin, (d) => { d.representations[0].ops.push({ op: 'mirror', of: ['a'], plane }); }, valid]),
  ['a mirror without a plane', basin, (d) => { d.representations[0].ops.push({ op: 'mirror', of: ['a'] }); }],
  ['a place', basin, (d) => { d.representations[0].ops.push({ op: 'place', of: ['a'] }); }, true],
  ['a place without an of', basin, (d) => { d.representations[0].ops.push({ op: 'place' }); }],
  ['a port without frame', basin, (d) => { delete d.interface.ports.waste.frame; }],
  ['a frame with an unknown member', basin, (d) => { d.interface.ports.waste.frame.normal = [0, 0, 1]; }],
  ['a frame whose rotate is an object of axis and angle', basin, (d) => { d.interface.ports.waste.frame.rotate = { axis: '= [0, 0, 1]', angle: '= 10 deg' }; }, true],
  ['a frame whose rotate is an expression', basin, (d) => { d.interface.ports.waste.frame.rotate = '= r'; }, true],
  ['a frame whose rotate lacks its angle', basin, (d) => { d.interface.ports.waste.frame.rotate = { axis: '= [0, 0, 1]' }; }],
  ['a frame whose rotate has an unknown member', basin, (d) => { d.interface.ports.waste.frame.rotate = { axis: '= [0, 0, 1]', angle: '= 10 deg', spin: 1 }; }],
  ['an envelope of an unknown kind', basin, (d) => { d.interface.envelopes.functional.kind = 'access'; }],
  ['a cutOut envelope that is a block', basin, (d) => { d.interface.envelopes.functional.kind = 'cutOut'; }],
  ['a cutOut envelope', basin, (d) => { d.interface.envelopes.hole = cutOut(); }, true],
  ['a cutOut envelope of a rectangle', basin, (d) => { d.interface.envelopes.hole = { ...cutOut(), profile: { op: 'rectangle', x: '= 1 m', y: '= 1 m' } }; }],
  ['a cutOut envelope with clips', basin, (d) => { d.interface.envelopes.hole = { ...cutOut(), clips: [] }; }],
  ['an extrude envelope of another kind', basin, (d) => { d.interface.envelopes.hole = { ...cutOut(), kind: 'installation' }; }],
  ['a cutOut envelope whose profile has an emit', basin, (d) => { d.interface.envelopes.hole = cutOut(); d.interface.envelopes.hole.profile.emit = true; }],
  ['an envelope with emit', basin, (d) => { d.interface.envelopes.functional.emit = false; }],
  ['a table with both catalog and rows', basin, (d) => { d.tables.sizes.rows = {}; d.tables.sizes.columns = { w: { role: 'article' } }; }],
  ['a lookup column without type', basin, (d) => { d.tables.inline = { columns: { k: { role: 'lookup' } }, rows: {} }; }],
  ['a flex case without expect', basin, (d) => { delete d.flex[0].expect; }],
  ...['derived', 'properties'].flatMap((m) => [
    [`a quantity, an integer, a text, a boolean and an enum member as expected ${m}`, basin, (d) => { d.flex[0].expect[m] = { a: { q: '0.35', u: '1' }, b: 1, c: '= text', d: false, e: { enum: 'E', member: 'm' } }; }, true],
    [`a bare fraction as expected ${m}`, basin, (d) => { d.flex[0].expect[m] = { a: 0.35 }; }],
    [`an AST node as expected ${m}`, basin, (d) => { d.flex[0].expect[m] = { a: { op: 'lit', args: [0.35, {}] } }; }],
  ]),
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
  ...['ifcxparam::row', 'ifcxparam::value::org.example::width', 'usd::xformop', 'bsi::ifc::class', 'bsi::ifc::material', 'bsi::ifc::presentation::opacity', 'bsi::ifc::prop::', 'bsi::ifc::prop::TypeName'].map((key) => [
    `a property column that writes ${key}`, pkg, (d) => { d.columns.weight = { role: 'property', type: 'mass', property: key, uri: 'https://example.org/weight' }; },
  ]),
  ['a property column of a table that writes ifcxparam::catalog', basin, (d) => { d.tables.inline = { columns: { a: { role: 'property', type: 'string', property: 'ifcxparam::catalog', uri: 'https://example.org/a' } }, rows: {} }; }],
  ...['org.example::prop::Weight', 'bsi::ifc::prop::TypeNames', 'ifcxparams::a'].map((key) => [
    `a property column that writes ${key}`, pkg, (d) => { d.columns.weight = { role: 'property', type: 'mass', property: key, uri: 'https://example.org/weight' }; }, true,
  ]),
  ['a package column with an unknown role', pkg, (d) => { d.columns.width.role = 'size'; }],
  ['a package cell with a unit outside the unit table', pkg, (d) => { d.rows.B600.width = { q: '600', u: 'furlong' }; }],
  ['a package cell enum literal with a bad member', pkg, (d) => { d.rows.B600.width = { enum: 'DN', member: 'Bad-1' }; }],
  ['a package cell that is a slot value', pkg, (d) => { d.rows.B600.width = { definition: 'example.org/a/b@1.0.0', digest: 'sha256-' + '0'.repeat(64) }; }, true],
  ['a package cell slot value with a nested slot value', pkg, (d) => { const pin = { definition: 'example.org/a/b@1.0.0', digest: 'sha256-' + '0'.repeat(64) }; d.rows.B600.width = { ...pin, values: { s: pin } }; }],
  ['an inline table cell slot value with a nested slot value', basin, (d) => { const pin = { definition: 'example.org/a/b@1.0.0', digest: 'sha256-' + '0'.repeat(64) }; d.tables.inline = { columns: { a: { role: 'input' } }, rows: { r: { a: { ...pin, values: { s: pin } } } } }; }],
  ['a package cell slot value with an extra member', pkg, (d) => { d.rows.B600.width = { definition: 'example.org/a/b@1.0.0', digest: 'sha256-' + '0'.repeat(64), extra: 1 }; }],
  ['a package row id with a hyphen', pkg, (d) => { d.rows['B-600'] = d.rows.B600; }],
  ['an inline table row id with a leading digit', basin, (d) => { d.tables.inline = { columns: { a: { role: 'article' } }, rows: { 600: { a: 'B-600' } } }; }],
  ['a package with an accessory and its columns', pkg, (d) => { d.accessories = { lamp: { input: 'lit', label: { en: 'Lamp' } } }; for (const role of ['article', 'gtin', 'text']) d.columns[role + 'Lamp'] = { role, accessory: 'lamp' }; }, true],
  ['an accessory without input', pkg, (d) => { d.accessories = { lamp: { label: { en: 'Lamp' } } }; }],
  ['an accessory with its own article number', pkg, (d) => { d.accessories = { lamp: { input: 'lit', article: 'L-1' } }; }],
  ['an accessory whose id is no id', pkg, (d) => { d.accessories = { 'lamp-1': { input: 'lit' } }; }],
  ['a status column of an accessory', pkg, (d) => { d.columns.lampState = { role: 'status', accessory: 'lamp' }; }],
  ['a lookup column of an accessory', pkg, (d) => { d.columns.lampSize = { role: 'lookup', type: 'length', accessory: 'lamp' }; }],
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
// The record schema refuses a port vector exactly when its fault is one of shape, not of the digest alone.
for (const { name, record, expect } of JSON.parse(readFileSync(new URL('../vectors/hashes.json', import.meta.url), 'utf8')).derivedRecord) {
  if (['portShape', 'portDigest'].includes(expect?.code)) continue;
  // A record of a release the schema does not know: the vector accepts it, and the schema cannot.
  if (!expect && record.language !== undefined && !common.language.enum.includes(record.language)) continue;
  // No schema states the order of `cuts` (cuts.md, The stamp): it accepts a list that is at fault for that alone.
  const unordered = expect?.pointer === '/cuts' && Array.isArray(record.cuts) && record.cuts.some((c, i, all) => i > 0 && !(all[i - 1].child < c.child || (all[i - 1].child === c.child && all[i - 1].void < c.void)));
  ok(validateDerived(record) === (!expect || !!unordered), `hashes.json derivedRecord "${name}": the record schema and the vector agree on the shape: ${errors(validateDerived, 2)}`);
}
for (const { name, record: { ports, portsDigest }, expect } of JSON.parse(readFileSync(new URL('../vectors/hashes.json', import.meta.url), 'utf8')).portsDigest) {
  if (ports === undefined || portsDigest === undefined) continue;
  const triples = Object.values(ports).map((p) => p?.frame).filter((f) => ['axis', 'refDirection'].every((k) => Array.isArray(f?.[k]) && f[k].length === 3 && f[k].every(Number.isFinite)));
  const directed = triples.every((f) => normalAxis(f.axis) && normalAxis(f.refDirection) && orthogonal(f.axis, f.refDirection));
  ok(validateDerived({ ...occurrence, ports, portsDigest }) === (expect?.code !== 'portShape' || !directed), `hashes.json portsDigest "${name}": the record schema and the vector agree on the shape`);
}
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
  ['a derived record with cuts but no baseKnown', occurrence, (r) => { r.language = 'ifcx-param/1.1'; r.cuts = []; }, validateDerived],
  ['a cut host record (1.1)', occurrence, (r) => { r.language = 'ifcx-param/1.1'; r.cuts = []; r.baseKnown = true; }, validateDerived, true],
  ['a cut host record of a v1.0 definition', occurrence, (r) => { r.cuts = []; r.baseKnown = true; }, validateDerived],
  ['a record with outputs (1.1)', occurrence, (r) => { r.language = 'ifcx-param/1.1'; r.outputs = {}; }, validateDerived, true],
  ['outputs in the record of a v1.0 definition', occurrence, (r) => { r.outputs = {}; }, validateDerived],
  ['a plain host record with inputsHash', plainHost, (r) => { r.inputsHash = occurrence.inputsHash; }, validateDerived],
  ['a digest in upper case', occurrence, (r) => { r.sourceHash = r.sourceHash.toUpperCase().replace('SHA256', 'sha256'); }, validateDerived],
  ['dependencies without packages', occurrence, (r) => { delete r.dependencies.packages; }, validateDerived],
  ['an empty dependencies.meshes', occurrence, (r) => { r.dependencies.meshes = []; }, validateDerived],
  ['an empty context', occurrence, (r) => { r.context = {}; }, validateDerived],
  ['a handedness outside normal and mirrored', occurrence, (r) => { r.context = { handedness: 'left' }; }, validateDerived],
  ['a port record with a height', occurrence, (r) => { Object.values(r.ports)[0].height = 0.2; }, validateDerived, true],
  ['a port record with a height and no size', occurrence, (r) => { const p = Object.values(r.ports)[0]; p.height = 0.2; delete p.size; }, validateDerived],
  ['a port record whose height is a string', occurrence, (r) => { Object.values(r.ports)[0].height = '0.2'; }, validateDerived],
  ...[['size', 0], ['size', -0.032], ['height', 0], ['domain', 'WIRELESS'], ['flow', 'NOTDEFINED'], ['system', '']]
    .map(([k, v]) => [`a port record whose ${k} is ${JSON.stringify(v)}`, occurrence, (r) => { Object.values(r.ports)[0][k] = v; }, validateDerived]),
  ...[['AC', true], ['DC', true], ['ACDC', true], ['AC/DC'], ['ac'], [''], [null]]
    .map(([v, valid]) => [`a port record whose voltageType is ${JSON.stringify(v)}`, occurrence, (r) => { const p = Object.values(r.ports)[0]; p.domain = 'CABLE'; p.voltageType = v; }, validateDerived, valid]),
  ['a port record with an IFC4.3 system', occurrence, (r) => { Object.values(r.ports)[0].system = 'MONITORINGSYSTEM'; }, validateDerived, true],
  ['a record with ports and no portsDigest', occurrence, (r) => { delete r.portsDigest; }, validateDerived],
  ['a record with a portsDigest and no ports', occurrence, (r) => { delete r.ports; }, validateDerived],
  ['a record with neither ports nor portsDigest', occurrence, (r) => { delete r.ports; delete r.portsDigest; }, validateDerived, true],
  ['a record without a bakeProfileDigest', occurrence, (r) => { delete r.bakeProfileDigest; }, validateDerived],
  ['a plain host record with a bakeProfileDigest', plainHost, (r) => { r.bakeProfileDigest = r.sourceHash; }, validateDerived],
  ['a port record of a PIPE without a size', occurrence, (r) => { delete Object.values(r.ports)[0].size; }, validateDerived],
  ['a port record of a CABLE without a size', occurrence, (r) => { const p = Object.values(r.ports)[0]; p.domain = 'CABLE'; delete p.size; }, validateDerived, true],
  ...[['voltage', 230], ['voltageType', 'AC'], ['phases', 1], ['crossSection', 0.000016]].flatMap(([k, v]) => [['PIPE'], ['CABLE', true]]
    .map(([domain, valid]) => [`a port record with a ${k} on a ${domain} port`, occurrence, (r) => { const p = Object.values(r.ports)[0]; p.domain = domain; p[k] = v; }, validateDerived, valid])),
  ...[0, 4, 1.5].map((n) => [`a port record with ${n} phases`, occurrence, (r) => { const p = Object.values(r.ports)[0]; p.domain = 'CABLE'; p.phases = n; }, validateDerived]),
  ['a port without flow', occurrence, (r) => { delete Object.values(r.ports)[0].flow; }, validateDerived],
  ['an outputDigest child name with a slash', occurrence, (r) => { r.outputDigest['Body/x'] = r.sourceHash; }, validateDerived],
  ['an extrude record with block and profile', basinSet, (s) => { bowl(s).profile = tail(s).profile; bowl(s).depth = 1; }, validateRecordSet],
  ['an extrude record with block and a stray profile', basinSet, (s) => { bowl(s).profile = tail(s).profile; }, validateRecordSet],
  ['a record kind outside the four', basinSet, (s) => { bowl(s).record = 'block'; }, validateRecordSet],
  ['a frame with axis and no refDirection', basinSet, (s) => { delete tail(s).frames[0].refDirection; }, validateRecordSet],
  ...[['', { mirror: { x: 1 } }, true], [' of two axes', { mirror: { x: 1, y: 1 } }], [' of none', { mirror: {} }], [' with an origin', { mirror: { x: 1 }, origin: [0, 0, 0] }]]
    .map(([what, plane, valid]) => [`a mirror plane${what} among the frames`, basinSet, (s) => { tail(s).frames.push(plane); }, validateRecordSet, valid]),
  ['a mirror plane as the frame of a profile', basinSet, (s) => { tail(s).profile.frame = { mirror: { x: 1 } }; }, validateRecordSet],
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

// The draft host exchange contract. `exchangeProblem` gives why a message's text is refused, or null:
// size, nesting and duplicate names before any recursive step, then the limits of each part, then the
// schema, then the rules under "What the schema does not check" in docs/host-exchange.md. The checks
// that page leaves to the receiver, such as values against their inputs, are not made here.
const MESSAGE_BYTES = 67108864; const MESSAGE_DEPTH = 602;
const { meshes: { maxProperties: MAX_MESHES }, fromHost: { properties: { losses: { maxItems: MAX_LOSSES } } },
  loss: { properties: { message: { maxLength: MAX_LOSS_MESSAGE } } } } = validateHostExchange.schema.$defs;
const pointed = (msg, path) => path.slice(2).split('/').map((s) => s.replaceAll('~1', '/').replaceAll('~0', '~'))
  .reduce((v, k) => (v !== null && typeof v === 'object' && Object.hasOwn(v, k) ? v[k] : undefined), msg);
// The maps whose keys are the author's names, with how many levels of them: the object that holds the
// names is no pin, and a name is not read as a member, whatever it is. `rows` has row and column ids.
const KEYED = { __proto__: null, rows: 2, ...Object.fromEntries(['accessories', 'anchors', 'cases', 'checks', 'columns', 'context', 'datums', 'derived', 'documents',
  'enums', 'envelopes', 'inputs', 'outputs', 'ports', 'properties', 'provides', 'tables', 'types', 'values', 'voids'].map((k) => [k, 1])) };
const isPin = (x, keyed) => keyed === 0 && typeof x.digest === 'string' && (x.definition ?? x.package) !== undefined;
const below = (x, keyed) => Object.entries(x).map(([k, v]) => [k, v, keyed > 0 ? keyed - 1 : Array.isArray(x) ? 0 : KEYED[k] ?? 0]);
const pinsIn = (x, keyed = 0) => (x === null || typeof x !== 'object' ? []
  : [...(isPin(x, keyed) ? [[x.definition === undefined ? 'package' : 'definition', x.definition ?? x.package, x.digest]] : []), ...below(x, keyed).flatMap(([, v, n]) => pinsIn(v, n))]);
// Every string value with the form of a mesh digest, except the digest of a pin: a literal in a `mesh`
// op's expression, or an input default, table cell or value that chooses the mesh.
const meshNames = (x, keyed = 0) => (typeof x === 'string' ? (new RegExp(common.digest.pattern).test(x) ? [x] : [])
  : x === null || typeof x !== 'object' ? []
    : below(x, keyed).filter(([k]) => k !== 'digest' || !isPin(x, keyed)).flatMap(([, v, n]) => meshNames(v, n)));
function exchangeProblem(text) {
  const intake = intakeError(text, MESSAGE_BYTES, MESSAGE_DEPTH);
  if (intake) return intake === 'limitJsonDepth' ? 'depth' : 'size';
  let msg;
  try { if (duplicateKey(text) !== null) return 'duplicate'; msg = JSON.parse(text); } catch { return 'json'; }
  // The parts are counted before the schema runs, since Ajv collects every error of a large part. The
  // message can have any shape here.
  const members = (x) => (x !== null && typeof x === 'object' ? Object.values(x) : []);
  const held = members(msg?.meshes); const lost = members(msg?.losses);
  if (held.length > MAX_MESHES || lost.length > MAX_LOSSES) return 'size';
  if (lost.some((l) => typeof l?.message === 'string' && [...l.message].length > MAX_LOSS_MESSAGE)) return 'size';
  for (const x of [msg?.definition, msg?.package, ...members(msg?.documents), ...held]) {
    const e = x === undefined ? null : intakeError(JSON.stringify(x));
    if (e) return e === 'limitJsonDepth' ? 'depth' : 'size';
  }
  if (!validateHostExchange(msg)) return 'schema';
  const keyed = (map) => Object.entries(map).every(([d, v]) => digestOf(v) === d);
  const { meshes = {}, losses, ...rest } = msg;
  // A source definition is lowered first, since formula text can hold a digest.
  if (msg.package !== undefined) try { rest.definition = lower(msg.definition).doc; } catch { return 'load'; }
  if (!keyed(meshes)) return 'digest';
  if (Object.values(meshes).some((m) => m.faceVertexIndices.length % 3 || m.faceVertexIndices.some((i) => i >= m.points.length))) return 'mesh';
  if (!meshNames(rest).every((d) => Object.hasOwn(meshes, d))) return 'noMesh';
  if (msg.package === undefined) {
    if (!keyed(msg.documents)) return 'digest';
    const pinned = ([kind, pin, d]) => Object.hasOwn(msg.documents, d) && msg.documents[d].kind === kind && pin === `${msg.documents[d].id}@${msg.documents[d].version}`;
    const pins = pinsIn(msg);
    if (!pins.every(pinned)) return 'pin';
    const wanted = new Set(pins.map(([, , d]) => d));
    if (!Object.entries(msg.documents).every(([d, x]) => wanted.has(d) || x.for === msg.definition.id)) return 'extra';
    const tables = [msg.definition, ...Object.values(msg.documents)].flatMap((x) => Object.values(x.tables ?? {}).map((t) => [x.id, t]));
    if (!tables.every(([id, t]) => t.package === undefined || msg.documents[t.digest].for === id)) return 'for';
    return Object.keys(msg.values).every((id) => Object.hasOwn(msg.definition.inputs ?? {}, id)) ? null : 'input';
  }
  if (pinsIn(rest).length) return 'pin';
  if (msg.package.for !== msg.definition.id) return 'for';
  if (!isDeepStrictEqual(Object.keys(msg.types).sort(), Object.keys(msg.package.rows).sort())) return 'row';
  return losses.every((l) => l.path === undefined || pointed(msg, l.path) !== undefined) ? null : 'path';
}
const [fromHost, toHost] = ['from-host.json', 'to-host.json'].map((f) => read(`host-exchange/${f}`));
for (const [f, msg, definition, packages] of [
  ['from-host.json', fromHost, () => lower(fromHost.definition).doc, {}],
  ['to-host.json', toHost, () => toHost.definition,
    Object.fromEntries(Object.entries(toHost.definition.tables ?? {}).filter(([, t]) => t.package).map(([id, t]) => [id, toHost.documents[t.digest]]))],
]) {
  const why = exchangeProblem(readFileSync(resolve(EX, 'host-exchange', f), 'utf8'));
  ok(why === null, `host-exchange/${f}: ${why}: ${errors(validateHostExchange)}`);
  try {
    const flex = runFlex(definition(), packages);
    ok(flex.length > 0 && flex.every((r) => !r.problems.length), `host-exchange/${f}: flex cases: ${flex.flatMap((r) => r.problems).join('; ')}`);
  } catch (e) { ok(false, `host-exchange/${f} lowers and evaluates: ${e.message}`); }
}
const mesh0 = (m) => Object.values(m.meshes)[0];
const NO_DIGEST = 'sha256-' + '0'.repeat(64);
// Puts an edited mesh back under its own digest, so that only the edit is wrong.
const remesh = (edit) => (m) => {
  const [[old, mesh]] = Object.entries(m.meshes); edit(mesh);
  const now = digestOf(mesh); delete m.meshes[old]; m.meshes[now] = mesh;
  for (const [row, d] of Object.entries(m.types)) if (d === old) m.types[row] = now;
};
const knob = (m) => m.definition.representations[0].ops.find((o) => o.op === 'mesh');
const meshOp = (digest) => (m) => { m.definition.representations = [{ identifier: 'Body', ops: [{ id: 'part', op: 'mesh', digest }] }]; };
const slot = (extra) => ({ definition: 'example.org/a/b@1.0.0', digest: NO_DIGEST, ...extra });
// Adds an edited copy of the lookup package under its own digest.
const addDocument = (edit) => (m) => { const d = structuredClone(Object.values(m.documents)[0]); edit(d); m.documents[digestOf(d)] = d; };
// Edits the pinned lookup package and pins it again.
const editPackage = (edit) => (m) => { const d = Object.values(m.documents)[0]; edit(d); m.documents = { [digestOf(d)]: d }; m.definition.tables.sizes.digest = digestOf(d); };
// [what, base, edit, the problem expected or null].
const exchangeCases = [
  ...['format', 'definition', 'package', 'meshes', 'types', 'losses'].map((k) => [`a message from the host without ${k}`, fromHost, (m) => { delete m[k]; }, 'schema']),
  ...['format', 'definition', 'documents', 'values'].map((k) => [`a message to the host without ${k}`, toHost, (m) => { delete m[k]; }, 'schema']),
  ...[fromHost, toHost].flatMap((base) => ['ifcx-param-host-exchange/1', 'ifcx-param-host-exchange', 0]
    .map((v) => [`the format ${JSON.stringify(v)} in ${base === fromHost ? 'a message from' : 'a message to'} the host`, base, (m) => { m.format = v; }, 'schema'])),
  ['a message from the host with an unknown member', fromHost, (m) => { m.host = 'x'; }, 'schema'],
  ['a message with the members of both', fromHost, (m) => { m.documents = {}; m.values = {}; }, 'schema'],
  ['a canonical definition from the host', fromHost, (m) => { m.definition = lower(m.definition).doc; }, 'schema'],
  ['a source definition to the host', toHost, (m) => { m.definition = structuredClone(fromHost.definition); }, 'schema'],
  ['a definition from the host that breaks the definition schema', fromHost, (m) => { m.definition.inputs.width.unit = 'mm'; }, 'schema'],
  ['a package from the host that breaks the package schema', fromHost, (m) => { m.package.columns.width.role = 'size'; }, 'schema'],
  ['expression text in a definition to the host', toHost, (m) => { m.definition.derived.side.expr = '= depth'; }, 'schema'],
  ['a source document among the documents', toHost, (m) => { m.documents[NO_DIGEST] = structuredClone(fromHost.definition); }, 'schema'],
  ['no meshes', fromHost, (m) => { m.meshes = {}; }, 'schema'],
  ['a mesh key that is not a digest', fromHost, (m) => { m.meshes.box = mesh0(m); }, 'schema'],
  ['a mesh with normals', fromHost, (m) => { mesh0(m).normals = []; }, 'schema'],
  ['a point of two numbers', fromHost, (m) => { mesh0(m).points[0].pop(); }, 'schema'],
  ['a negative index', fromHost, (m) => { mesh0(m).faceVertexIndices[0] = -1; }, 'schema'],
  ['a type that names no digest', fromHost, (m) => { m.types.P300 = 'box'; }, 'schema'],
  ['no losses found', fromHost, (m) => { m.losses = []; }, null],
  ['a loss without a message', fromHost, (m) => { delete m.losses[0].message; }, 'schema'],
  ['a loss with an unknown subject', fromHost, (m) => { m.losses[0].subject = 'other'; }, 'schema'],
  ['a loss path that is not a pointer', fromHost, (m) => { m.losses[0].path = 'inputs.width'; }, 'schema'],
  ['a quantity value with a unit', toHost, (m) => { m.values.depth = { q: '90', u: 'mm' }; }, 'schema'],
  ['a null value', toHost, (m) => { m.values.depth = null; }, 'schema'],
  ['a material value as a node path', toHost, (m) => { m.values.material = { ref: 'a' }; }, 'schema'],
  ['a slot value with a unit inside', toHost, (m) => { m.values.size = slot({ values: { w: { q: '1', u: 'm' } } }); }, 'schema'],
  ['a slot value that holds a material and a nested slot value', toHost, (m) => { m.values.size = slot({ values: { m: { uri: 'https://example.org/m' }, s: slot({ values: { w: 0.1 } }) } }); }, 'pin'],
  ['a nested slot value with a unit inside', toHost, (m) => { m.values.size = slot({ values: { s: slot({ values: { w: { q: '1', u: 'm' } } }) } }); }, 'schema'],
  ['10,001 losses', fromHost, (m) => { m.losses = Array(10001).fill(m.losses[0]); }, 'size'],
  ['a loss message of 4,097 characters', fromHost, (m) => { m.losses[0].message = 'x'.repeat(4097); }, 'size'],
  ['a loss message that is a digest', fromHost, (m) => { m.losses[0].message = NO_DIGEST; }, null],
  ['10,001 meshes', fromHost, (m) => { const mesh = mesh0(m); for (let i = 0; i <= 10000; i++) m.meshes[`sha256-${String(i).padStart(64, '0')}`] = mesh; }, 'size'],
  ['a mesh over the embedded limit', fromHost, remesh((mesh) => { mesh.points = Array(600000).fill([0, 0, 0]); }), 'size'],
  ['a mesh over the embedded limit that also breaks the schema', fromHost, (m) => { mesh0(m).points = 'x'.repeat(4194304); }, 'size'],
  ['a message whose meshes, losses and definition are not objects', fromHost, (m) => { m.meshes = 1; m.losses = [null]; m.definition = null; }, 'schema'],
  ['a name tagged und', fromHost, (m) => { m.definition.inputs.width.label = { und: 'Width' }; }, null],
  ['a slot value with an extra member', toHost, (m) => { m.values.size = slot({ extra: 1 }); }, 'schema'],
  ['a package for another definition', fromHost, (m) => { m.package.for = 'example.org/air/other'; }, 'for'],
  ['a mesh under another digest', fromHost, (m) => { m.meshes[NO_DIGEST] = mesh0(m); }, 'digest'],
  ['an index past the last point', fromHost, remesh((mesh) => { mesh.faceVertexIndices[0] = 8; }), 'mesh'],
  ['an index count that is not a multiple of 3', fromHost, remesh((mesh) => { mesh.faceVertexIndices.pop(); }), 'mesh'],
  ['a type that names no row', fromHost, (m) => { m.types.P500 = m.types.P400; }, 'row'],
  ['a row without a type', fromHost, (m) => { delete m.types.P400; }, 'row'],
  ['a type whose mesh is not in the message', fromHost, (m) => { m.types.P300 = NO_DIGEST; }, 'noMesh'],
  ['two types with one mesh', fromHost, (m) => { m.types.P300 = m.types.P400; }, null],
  ['a loss path that leads nowhere', fromHost, (m) => { m.losses[0].path = '#/definition/inputs/length'; }, 'path'],
  ['a mesh to the host under another digest', toHost, (m) => { m.meshes[NO_DIGEST] = mesh0(m); }, 'digest'],
  ['a mesh to the host with an index past the last point', toHost, (m) => { const mesh = mesh0(m); mesh.faceVertexIndices[0] = 8; m.meshes = { [digestOf(mesh)]: mesh }; }, 'mesh'],
  ['an empty meshes to the host', toHost, (m) => { m.meshes = {}; }, 'schema'],
  ['a mesh op whose mesh is not in the message', toHost, (m) => { delete m.meshes; }, 'noMesh'],
  ['no mesh op and no meshes', toHost, (m) => { delete m.meshes; m.definition.representations[0].ops = m.definition.representations[0].ops.filter((o) => o !== knob(m)); }, null],
  ['a mesh op from the host whose mesh is not in the message', fromHost, meshOp(NO_DIGEST), 'noMesh'],
  ['a mesh named in formula text that is not in the message', fromHost, meshOp(`= "${NO_DIGEST}"`), 'noMesh'],
  ['a mesh named in a branch of formula text that is not in the message', fromHost, meshOp(`= if(insulated, "${NO_DIGEST}", "${Object.keys(fromHost.meshes)[0]}")`), 'noMesh'],
  ['a mesh named in formula text', fromHost, meshOp(`= "${Object.keys(fromHost.meshes)[0]}"`), null],
  ['formula text that does not load', fromHost, (m) => { m.definition.derived.depth.expr = '= width +'; }, 'load'],
  ['a pinned table from the host', fromHost, (m) => { m.definition.tables.flows = { package: 'example.org/air/flows@1.0.0', digest: NO_DIGEST }; delete m.definition.derived.neckLabel; delete m.definition.interface.ports.inlet.nominalSize; }, 'pin'],
  ['a pinned definition from the host', fromHost, (m) => { m.definition.representations = [{ identifier: 'Body', ops: [{ id: 'u', op: 'use', ref: { definition: 'example.org/a/b@1.0.0', digest: NO_DIGEST } }] }]; }, 'pin'],
  ['a mesh chosen by an input default that is not in the message', toHost, (m) => { m.definition.inputs.shape = { type: 'string', default: NO_DIGEST }; }, 'noMesh'],
  ['a mesh chosen by a value that is not in the message', toHost, (m) => { m.definition.inputs.shape = { type: 'string', default: '' }; m.values.shape = NO_DIGEST; }, 'noMesh'],
  ['a mesh chosen by a package cell that is not in the message', toHost, (m) => { const d = Object.values(m.documents)[0]; d.rows.S2.shape = NO_DIGEST; m.documents = { [digestOf(d)]: d }; m.definition.tables.sizes.digest = digestOf(d); }, 'noMesh'],
  ['a row whose cells named package and digest repeat the pin of a document, so the digest names a mesh', toHost, (m) => { const [[digest, p]] = Object.entries(m.documents); addDocument((d) => { d.id = 'example.org/electrical/floor-box-range'; for (const r of Object.values(d.rows)) Object.assign(r, { package: `${p.id}@${p.version}`, digest }); })(m); }, 'noMesh'],
  ['a row with cells named definition and digest that are no pin', toHost, editPackage((d) => { for (const r of Object.values(d.rows)) Object.assign(r, { definition: 'a', digest: 'b' }); }), null],
  ['values of inputs named package and digest that are no pin', toHost, (m) => { for (const k of ['package', 'digest']) { m.definition.inputs[k] = { type: 'string', default: '' }; m.values[k] = 'a'; } }, null],
  ...['rows', 'values', 'inputs', 'constructor'].map((k) => [`a table named ${k}, which holds a pin`, toHost, (m) => { m.definition.tables = { [k]: m.definition.tables.sizes }; }, null]),
  ...['rows', 'values', 'constructor'].map((k) => [`an input named ${k}, whose default pins a missing document`, toHost, (m) => { m.definition.inputs[k] = { type: { slot: { class: 'IfcDoor', requires: {} } }, default: slot({}) }; }, 'pin']),
  ['a use whose ref pins a package', toHost, (m) => { const { package: definition, digest } = m.definition.tables.sizes; m.definition.representations[0].ops.push({ id: 'u', op: 'use', ref: { definition, digest } }); }, 'pin'],
  ['a document under another digest', toHost, (m) => { m.documents[NO_DIGEST] = Object.values(m.documents)[0]; }, 'digest'],
  ['a catalog package for the definition', toHost, addDocument((d) => { d.id = 'example.org/electrical/floor-box-range'; }), null],
  ['a document that nothing calls for', toHost, addDocument((d) => { d.for = 'example.org/electrical/other'; }), 'extra'],
  ['a pinned package for another definition', toHost, (m) => { const d = Object.values(m.documents)[0]; d.for = 'example.org/electrical/other'; m.documents = { [digestOf(d)]: d }; m.definition.tables.sizes.digest = digestOf(d); }, 'for'],
  ['a pinned package that is not in the message', toHost, (m) => { m.documents = {}; }, 'pin'],
  ['a pin whose version is not the document\'s', toHost, (m) => { m.definition.tables.sizes.package = 'example.org/electrical/floor-box-sizes@1.0.1'; }, 'pin'],
  ['a slot value whose document is not in the message', toHost, (m) => { m.values.size = slot({ values: { w: 0.1 } }); }, 'pin'],
  ['a value for no input', toHost, (m) => { m.values.width = 0.1; }, 'input'],
  ['no values, so every default', toHost, (m) => { m.values = {}; }, null],
];
// Cases no edited object can give: [what, base, edit of its text, the problem expected]. The edit
// replaces the first match, and must find one.
const swap = (from, to) => (text) => { if (!text.includes(from)) throw new Error(`no ${from}`); return text.replace(from, () => to); };
const side = JSON.stringify(toHost.definition.derived.side.expr);
const nested = (n) => '{"op":"neg","args":['.repeat(n) + side + ']}'.repeat(n);
const textCases = [
  ['an expression nested 3,000 deep', toHost, swap(side, nested(3000)), 'depth'],
  ['an expression nested 100 deep', toHost, swap(side, nested(100)), null],
  ['nesting without an end', toHost, () => '['.repeat(1e6), 'depth'],
  ['a message over 64 MiB', toHost, (t) => t + ' '.repeat(MESSAGE_BYTES), 'size'],
  ['a duplicate member in values', toHost, swap('"lid":true,', '"lid":true,"lid":false,'), 'duplicate'],
  ['a duplicate row in types', fromHost, swap('"types":{', `"types":{"P300":"${NO_DIGEST}",`), 'duplicate'],
  ['text that is not JSON', toHost, (t) => t.slice(1), 'json'],
  ['a value too large for a double', toHost, swap('"depth":0.09', '"depth":1e999'), 'schema'],
];
for (const [what, base, edit, want] of [...exchangeCases.map(([what, base, edit, want]) => [what, base, (t) => { const m = JSON.parse(t); edit(m); return JSON.stringify(m); }, want]), ...textCases]) {
  const got = exchangeProblem(edit(JSON.stringify(base)));
  ok(got === want, `exchange case "${what}": expected ${want ?? 'accepted'}, got ${got ?? 'accepted'}`);
}

// Schema version cases: the core schema and the descriptor of one input of every type, `edit`ed, and
// the issue expected on each key; `v2` adds an invented version 2 to the published ones.
const kinds = { id: 'example.org/test/kinds', inputs: Object.fromEntries([...Object.keys(generated[0].value), 'slot'].map((t) => [t, { type: { enum: { enum: 'E' }, slot: slotInput.type }[t] ?? t }])) };
const inputKey = (t, family = 'value') => `${PARAM}${family}::${definitionKey(kinds.id)}::${t}`;
const allSchemas = { ...core[0], ...Object.fromEntries(Object.entries(kinds.inputs).map(([t, input]) => { const [family, d] = projection(input, generated[0]); return [inputKey(t, family), d]; })) };
const VOLT = 'Electric voltage';
const v2 = { core: [...core, structuredClone(core[0])], generated: [...generated, structuredClone(generated[0])] };
v2.core[1][PARAM + 'derived'].value.objectRestrictions.values.extra = { dataType: 'String', optional: true };
v2.generated[1].value.voltage.value.quantityKind = VOLT;
delete v2.generated[1].mayGainQuantityKind;
// Sets the quantityKind of an input's descriptor.
const kindOf = (t, quantityKind, family) => (s) => { s[inputKey(t, family)].value.quantityKind = quantityKind; };
const issue = (t, i, family) => [schemaIssue(inputKey(t, family), i)];
const other = (type) => ({ id: kinds.id, inputs: { voltage: { type } } });
// [what, edit, the issues expected, versions, definitions].
const schemaCases = [
  ['every descriptor of version 1', () => {}, []],
  ...generated[0].mayGainQuantityKind.map((t) => [`a quantity kind added to ${t}`, kindOf(t, VOLT), issue(t, 'addedKind')]),
  ...Object.keys(kinds.inputs).filter((t) => !generated[0].mayGainQuantityKind.includes(t) && t !== 'slot')
    .map((t) => [`another quantity kind on ${t}`, kindOf(t, VOLT), issue(t, 'differs')]),
  ['a quantity kind on a slot', kindOf('slot', VOLT, 'slot'), issue('slot', 'differs', 'slot')],
  ['a missing quantity kind on length', (s) => { delete s[inputKey('length')].value.quantityKind; }, issue('length', 'differs')],
  ...['Length', 'Power', ''].map((k) => [`the quantity kind ${JSON.stringify(k)} on voltage`, kindOf('voltage', k), issue('voltage', 'differs')]),
  ['a quantity kind on voltage that no version knows', kindOf('voltage', 'A new kind'), issue('voltage', 'addedKind')],
  ['a null quantity kind on voltage', kindOf('voltage', null), issue('voltage', 'differs')],
  ['a quantity kind on voltage that is an object', kindOf('voltage', {}), issue('voltage', 'differs')],
  ['a quantity kind and another member added to voltage', (s) => { kindOf('voltage', VOLT)(s); s[inputKey('voltage')].value.optional = true; }, issue('voltage', 'differs')],
  ['a quantity kind added beside the value of voltage', (s) => { s[inputKey('voltage')].quantityKind = VOLT; }, issue('voltage', 'differs')],
  ['a quantity kind on voltage with another data type', (s) => { s[inputKey('voltage')].value = { dataType: 'Integer', quantityKind: VOLT }; }, issue('voltage', 'differs')],
  ['a null descriptor', (s) => { s[inputKey('voltage')] = null; }, issue('voltage', 'differs')],
  ['a member added to the derived record\'s descriptor', (s) => { s[PARAM + 'derived'] = v2.core[1][PARAM + 'derived']; }, [schemaIssue(PARAM + 'derived', 'differs')]],
  ['a quantity kind added to a core descriptor', (s) => { s[PARAM + 'row'].value.quantityKind = VOLT; }, [{ kind: 'validation', code: 'schemaDiffers', attribute: 'ifcxparam::row' }]],
  ['a member order of its own', (s) => { s[inputKey('length')].value = { quantityKind: 'Length', dataType: 'Real' }; }, []],
  ['a key that names no input', (s) => { s[inputKey('none')] = s[inputKey('length')]; }, issue('none', 'noInput')],
  ['a slot key for an input that is no slot', (s) => { s[inputKey('length', 'slot')] = s[inputKey('length')]; }, issue('length', 'noInput', 'slot')],
  ['a bind key', (s) => { s[inputKey('voltage', 'bind')] = s[inputKey('voltage')]; }, issue('voltage', 'noInput', 'bind')],
  ['a fixed key that no version has', (s) => { s[PARAM + 'new'] = s[PARAM + 'row']; }, [schemaIssue(PARAM + 'new', 'differs')]],
  ['a fixed key that no version has, with an input\'s path', (s) => { s[inputKey('voltage', 'new')] = s[inputKey('voltage')]; }, issue('voltage', 'differs', 'new')],
  ['version 1, read with version 2 known', () => {}, [], v2],
  ['version 2 of two keys and version 1 of the others', (s) => { kindOf('voltage', VOLT)(s); s[PARAM + 'derived'] = v2.core[1][PARAM + 'derived']; }, [], v2],
  ['a kind of neither version', kindOf('voltage', 'Volt'), issue('voltage', 'addedKind'), v2],
  ['an added kind, two versions of the definition', kindOf('voltage', VOLT), issue('voltage', 'addedKind'), undefined, [kinds, other('voltage')]],
  ['an added kind, two versions of the definition with two types', kindOf('voltage', VOLT), issue('voltage', 'differs'), undefined, [kinds, other('dimensionless')]],
];
for (const [what, edit, want, versions, definitions = [kinds]] of schemaCases) {
  const schemas = structuredClone(allSchemas); edit(schemas);
  const got = schemaIssues(schemas, definitions, versions);
  ok(isDeepStrictEqual(got, want), `schema case "${what}": expected ${JSON.stringify(want)}, got ${JSON.stringify(got)}`);
}

console.log(`${checks} checks, ${failures} failures (${cases.length + recordCases.length + exchangeCases.length + textCases.length + schemaCases.length} mutation cases)`);
process.exit(failures ? 1 : 0);
