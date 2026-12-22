/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// Checks the export acceptance: check-ifc.mjs finds nothing in the exports of the examples and of every case that
// exports without an error, finds each fault of broken-exports.mjs, and finds it when any one parameter of the
// expected files is changed; and the published IDS is the one make-ids.mjs writes. Exits 1 on any failure.
// Usage: node check-acceptance.mjs <examples dir> [--write | --for-ids <dir>]
// --write writes the IDS in place of comparing it. --for-ids also writes files for check-ids.py: `good/<case>/` with an
// IDS and its exports, and `broken/<IDS name>/` with those that must fail.
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { broken, FAULTS } from './broken-exports.mjs';
import { checkIfc } from './check-ifc.mjs';
import { applyCase, CASES } from './export-cases.mjs';
import { exportFacts } from './export-facts.mjs';
import { exportIfc, SCHEMAS } from './export-ifc.mjs';
import { makeIds } from './make-ids.mjs';

const [EX, option, dir] = process.argv.slice(2);
if (!EX || (option !== undefined && option !== '--write' && !(option === '--for-ids' && dir))) { console.error('usage: node check-acceptance.mjs <examples dir> [--write | --for-ids <dir>]'); process.exit(2); }
let checks = 0; const failures = [];
const check = (what, ok) => { checks++; if (!ok) failures.push(what); };
const read = (name) => JSON.parse(readFileSync(`${EX}/${name}.ifcx`, 'utf8'));
const save = (path, text) => { if (option !== '--for-ids') return; const file = `${dir}/${path}`; mkdirSync(file.slice(0, file.lastIndexOf('/')), { recursive: true }); writeFileSync(file, text); };
const slug = (name) => name.replace(/[^A-Za-z0-9]+/g, '-');
const original = read('catalog-products');

const ids = `${EX}/expected/catalog-products.ids`; const text = makeIds(original);
if (option === '--write') writeFileSync(ids, text);
check(`the IDS is not ${ids}`, readFileSync(ids, 'utf8') === text);

// Exports without a fault. `STATES` are cases with an export error that the facts work out.
const STATES = ['profile changed after baking', 'records without the digest of a bake profile', 'bake profile without a list of representations', 'two edges that supply a pin', 'type with a pin from two base nodes', 'value of the type on an occurrence', 'occurrence with another pin than its type', 'occurrences that cannot be trusted', 'ports whose record has no digest', 'baked mesh with an index outside its points'];
const NOTED = [...STATES, ...CASES.map((c) => c.name).filter((name) => /later release|slash/.test(name))];
const files = [['catalog-products', original], ['casement-in-wall', read('casement-in-wall')], ...CASES.map((c) => [c.name, applyCase(original, c)])];
for (const [name, file] of files) {
  for (const schema of Object.keys(SCHEMAS)) {
    const result = exportIfc(structuredClone(file), schema); if (result.errors.length && !STATES.includes(name)) continue;
    const notes = []; const problems = checkIfc(file, schema, result.text, { notes });
    check(`${schema}, ${name}: ${notes.length} notes`, NOTED.includes(name) === Boolean(notes.length));
    check(`${schema}, ${name}: ${problems.length} problems, first: ${problems[0]}`, !problems.length);
    check(`${schema}, ${name}: problems with any geometry`, !checkIfc(file, schema, result.text, { anyGeometry: true }).length);
    save(`good/${slug(name)}/rules.ids`, makeIds(file)); save(`good/${slug(name)}/${schema}.ifc`, result.text);
  }
}

// The faults.
for (const fault of FAULTS) {
  const file = fault.of ? applyCase(original, CASES.find((c) => c.name === fault.of)) : original;
  for (const schema of Object.keys(SCHEMAS)) {
    const bad = broken(exportIfc(structuredClone(file), schema).text, fault);
    check(`${schema}: not found: ${fault.name}`, checkIfc(file, schema, bad).length > 0);
    if (fault.ids) { save(`broken/${slug(fault.name)}-${schema}.ifc`, bad); save('broken/rules.ids', text); }
  }
}

// The export of the example, checked against the example with one state in which it must not be exported so.
const PARAM = 'ifcxparam::'; const elbow = (file) => file.data.find((n) => n.inherits?.pipeFittingType);
for (const [name, change] of [
  ['stale', (o) => { o.attributes[`${PARAM}stale`] = { status: 'stale', reason: 'stale' }; }], ['with no record', (o) => { delete o.attributes[`${PARAM}derived`]; }],
  ['whose values are others', (o) => { o.attributes[`${PARAM}derived`].inputsHash = `sha256-${'0'.repeat(64)}`; }], ['whose mesh fails its digest', (o) => { o.attributes[`${PARAM}derived`].outputDigest.Body = `sha256-${'0'.repeat(64)}`; }],
  ['whose record is of a later release', (o) => { o.attributes[`${PARAM}derived`].language = 'ifcx-param/2.0'; }],
  ['whose ports fail their digest', (o) => { o.attributes[`${PARAM}derived`].portsDigest = `sha256-${'0'.repeat(64)}`; }]]) {
  const file = structuredClone(original); change(elbow(file));
  for (const schema of Object.keys(SCHEMAS)) {
    check(`${schema}: not found: an elbow ${name}`, checkIfc(file, schema, exportIfc(structuredClone(original), schema).text).length > 0);
    check(`${schema}: problems without the elbow ${name}`, !checkIfc(file, schema, exportIfc(structuredClone(file), schema).text).length);
  }
}
// The value that says of which type an occurrence is, where all types have one manufacturer: another value of the elbow's
// type. With no value of its own the IDS cannot require the type, and make-ids.mjs names the occurrence.
{
  const file = structuredClone(original); const types = file.data.filter((n) => n.attributes?.[`${PARAM}catalog`] && n.attributes[`${PARAM}ref`]); const type = types.find((t) => t.path === elbow(file).inherits.pipeFittingType);
  for (const t of types) t.attributes[`${PARAM}catalog`].manufacturer = 'One maker'; delete type.attributes[`${PARAM}ifc`];
  const specification = (ids) => ids.split('</specification>').find((s) => s.includes('IFC4: occurrence Elbow_1,')); const ofCatalog = (s) => s.split('\n').filter((l) => /IfcxParam_Catalog|Pset_Manufacturer|IfcxParam_Values/.test(l));
  const notes = []; const some = ofCatalog(specification(makeIds(file, notes)));
  check(`the type of the elbow is told by ${some}`, some.length && !some.some((l) => l.includes('One maker')) && !notes.length);
}
{
  const file = structuredClone(original); const twin = structuredClone(file.data.find((n) => n.path === elbow(file).inherits.pipeFittingType)); twin.path = '0f0f0f0f-0000-5000-8000-000000000021'; file.data.push(twin);
  const notes = []; makeIds(file, notes); check(`a type like that of the elbow: ${notes}`, notes.length === 2 && notes.every((n) => /occurrence Elbow_1, .* and not of .*, /.test(n)));
}

// What another exporter may add: a name of the context, a direction of north, and the latitude and longitude of a site.
for (const schema of Object.keys(SCHEMAS)) {
  const more = exportIfc(structuredClone(original), schema).text.replace("CONTEXT($,'Model',3,0.00001,#2,$)", "CONTEXT('3D','Model',3,0.00001,#2,#999999)").replace(/(=IFCSITE\(.*\.ELEMENT\.),\$,\$/, '$1,(47,22,30),(8,32,0)').replace('\nENDSEC;\nEND-', '\n#999999=IFCDIRECTION((0.,1.));\nENDSEC;\nEND-');
  const notes = []; check(`${schema}: attributes that no row names are problems`, more.includes("'3D'") && more.includes('(8,32,0)') && !checkIfc(original, schema, more, { notes }).length && notes.length === 4);
}

// Each parameter of the expected files changed once, and each instance once with another entity.
const parameters = (s) => { // splits at the commas outside brackets and strings
  const out = ['']; let depth = 0; let quoted = false;
  for (const c of s) { if (c === "'") quoted = !quoted; if (!quoted) { if (c === '(') depth++; if (c === ')') depth--; if (c === ',' && !depth) { out.push(''); continue; } } out[out.length - 1] += c; }
  return out;
};
const other = (p) => {
  if (p === '$') return "'x'"; if (p === '*' || p[0] === '#') return '$';
  if (p[0] === "'") return /^'[0-3][\w$]{21}'$/.test(p) ? `${p.slice(0, -2)}${p.at(-2) === '0' ? '1' : '0'}'` : `${p.slice(0, -1)}~'`;
  if (p[0] === '.') return { '.T.': '.F.', '.F.': '.T.' }[p] ?? '.OTHER.';
  if (p[0] === '(') { const [first, ...rest] = parameters(p.slice(1, -1)); return `(${rest.length ? rest : other(first)})`; }
  return /^IFC/.test(p) ? p.replace(/^\w+/, 'IFCOTHER') : /^-?\d+$/.test(p) ? `${Number(p) + 1}` : '7.77';
};
for (const schema of Object.keys(SCHEMAS)) {
  const lines = readFileSync(`${EX}/expected/catalog-products.${schema}.ifc`, 'utf8').split('\n'); const expected = exportFacts(original, schema);
  lines.forEach((line, i) => {
    const m = /^(#\d+=)(\w+)\((.*)\);$/.exec(line); if (!m) return; const [, id, type, all] = m; const list = parameters(all);
    for (const changed of [`${id}${type}X(${all});`, ...list.map((p, k) => `${id}${type}(${list.with(k, other(p)).join(',')});`)]) {
      const notes = []; check(`${schema}: not found: ${changed.slice(0, 160)}`, checkIfc(original, schema, lines.with(i, changed).join('\n'), { expected, notes }).length + notes.length > 0);
    }
  });
}
console.log(`${checks} checks, ${failures.length} failures`);
for (const f of failures) console.log(`FAIL ${f}`);
process.exitCode = failures.length ? 1 : 0;
