/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// Checks export-ifc.mjs: the expected files of catalog-products.ifcx byte for byte, that a second export is the
// same, that only the header holds the time stamp, that the order in which a node names its children changes nothing, and what an export of each case of export-cases.mjs reports.
// Exits 1 on any failure. Usage: node check-export.mjs <examples dir> [--write]
// --write writes the expected files in place of comparing them.
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { applyCase, CASES, messages } from './export-cases.mjs';
import { exportIfc, SCHEMAS } from './export-ifc.mjs';

const [EX, option] = process.argv.slice(2);
if (!EX || (option !== undefined && option !== '--write')) { console.error('usage: node check-export.mjs <examples dir> [--write]'); process.exit(2); }
let checks = 0; const failures = [];
const check = (what, ok) => { checks++; if (!ok) failures.push(what); };
const original = JSON.parse(readFileSync(`${EX}/catalog-products.ifcx`, 'utf8'));
// The reports that no message matches, and the messages that no report matches.
const differences = (reports, expected) => [
  ...reports.filter(({ message }) => !expected.some((e) => message.includes(e))).map(({ message }) => `unexpected: ${message}`),
  ...expected.filter((e) => !reports.some(({ message }) => message.includes(e))).map((e) => `missing: ${e}`)];

for (const schema of Object.keys(SCHEMAS)) {
  const expected = `${EX}/expected/catalog-products.${schema}.ifc`;
  const { text, errors, losses } = exportIfc(structuredClone(original), schema);
  if (option === '--write') { mkdirSync(`${EX}/expected`, { recursive: true }); writeFileSync(expected, text); }
  check(`${schema}: the export is not ${expected}`, readFileSync(expected, 'utf8') === text);
  check(`${schema}: the example has errors or losses`, !errors.length && !losses.length);
  check(`${schema}: two exports differ`, exportIfc(structuredClone(original), schema).text === text);
  const [later, now] = ['2030-01-01T00:00:00Z', original.header.timestamp].map((timeStamp) => exportIfc(structuredClone(original), schema, { timeStamp }).text.split('\n'));
  const changed = later.flatMap((line, i) => (line === now[i] ? [] : [line]));
  check(`${schema}: another time stamp changes more than FILE_NAME`, later.length === now.length && changed.length === 1 && changed[0].startsWith('FILE_NAME('));
  check(`${schema}: the file is not ASCII`, /^[\n\x20-\x7e]*$/.test(text));
  for (const c of CASES) {
    const file = applyCase(original, c); const turned = structuredClone(file); const result = exportIfc(file, schema);
    for (const n of turned.data) if (n.children) n.children = Object.fromEntries(Object.entries(n.children).reverse());
    check(`${schema}, ${c.name}: the export depends on the order of the children`, exportIfc(turned, schema).text === result.text);
    for (const kind of ['errors', 'losses']) for (const d of differences(result[kind], messages(c[kind], schema))) check(`${schema}, ${c.name}, ${kind}: ${d}`, false);
    for (const has of messages(c.has, schema)) check(`${schema}, ${c.name}: the export has no ${has}`, has instanceof RegExp ? has.test(result.text) : result.text.includes(has));
    for (const no of messages(c.without, schema)) check(`${schema}, ${c.name}: the export has ${no}`, !result.text.includes(no));
    const instances = new Set(result.text.match(/^#\d+(?==)/gm)); const [gone] = (result.text.match(/#\d+/g) ?? []).filter((ref) => !instances.has(ref));
    check(`${schema}, ${c.name}: ${gone} is not in the export`, gone === undefined);
    check(`${schema}, ${c.name}: the export is ${c.same ? 'not ' : ''}that of the example`, (result.text === text) === Boolean(c.same));
  }
}
console.log(`${checks} checks, ${failures.length} failures`);
for (const f of failures) console.log(`FAIL ${f}`);
process.exitCode = failures.length ? 1 : 0;
