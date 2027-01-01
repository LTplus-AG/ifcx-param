/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// Checks the expected files of the reference definitions. For each importer profile: the ETIM xChange file is the one
// make-xchange.mjs writes; the baked IFCX file, which ifc-lite's `param import-etim` and `param batch` made from it,
// verifies, was evaluated by the version that EVALUATOR names, embeds the definition as it is and every row of the catalogue as far as the class states it, and has a
// type and an occurrence for each row; its IFC4 and IFC4X3_ADD2 exports are those of export-ifc.mjs, without an
// error, and check-ifc.mjs finds nothing in them; and its IDS is the one make-ids.mjs writes.
// Exits 1 on any failure. Usage: node check-products.mjs <reference dir> [--write]
// --write writes the files that this repository makes, all but the baked ones, in place of comparing them.
import { readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { isDeepStrictEqual } from 'node:util';
import { checkIfc } from './check-ifc.mjs';
import { exportIfc, SCHEMAS } from './export-ifc.mjs';
import { jcs, lower } from './lib.mjs';
import { makeIds } from './make-ids.mjs';
import { xchangeOf } from './make-xchange.mjs';
import { verify } from './verify.mjs';

const [dir, option] = process.argv.slice(2);
if (!dir || (option !== undefined && option !== '--write')) { console.error('usage: node check-products.mjs <reference dir> [--write]'); process.exit(2); }
let checks = 0; const failures = [];
const check = (what, ok) => { checks++; if (!ok) failures.push(what); };
const json = (path) => JSON.parse(readFileSync(`${dir}/${path}.json`, 'utf8'));
const PARAM = 'ifcxparam::';
// The version that reference/README.md names. A new bake changes both.
const EVALUATOR = 'ifcx-param@0.6.0';
// A standard property that the definition names for one schema and the other lacks: its value stays in
// IfcxParam_Values, and the export reports it (reference/README.md, Expansion vessel).
const LACKS = { 'expansion-vessel': /not written: the target schema lacks it$/ };

for (const name of readdirSync(`${dir}/profiles`).filter((f) => f.endsWith('.json')).map((f) => f.slice(0, -'.json'.length)).sort()) {
  const expected = (file, text) => {
    const path = `${dir}/expected/${name}.${file}`;
    if (option === '--write') writeFileSync(path, text);
    check(`${path} is not what the tools write`, readFileSync(path, 'utf8') === text);
  };
  expected('xchange.json', xchangeOf(dir, name).catalogue);

  const baked = JSON.parse(readFileSync(`${dir}/expected/${name}.ifcx`, 'utf8'));
  const { fails, lines } = verify(structuredClone(baked));
  check(`${name}: ${fails} failures of verify.mjs, first: ${lines.find((l) => /FAIL/.test(l))}`, fails === 0);

  const stamps = new Set(baked.data.flatMap((n) => n.attributes?.[`${PARAM}derived`]?.evaluator ?? []));
  check(`${name}: evaluated by ${[...stamps].join(', ')}, not by ${EVALUATOR}`, isDeepStrictEqual([...stamps], [EVALUATOR]));

  const documents = baked.data.flatMap((n) => n.attributes?.[`${PARAM}definition`] ?? []);
  check(`${name}: the embedded definition is not that of this folder`, documents.includes(jcs(lower(json(name)).doc)));
  const pack = documents.map((text) => JSON.parse(text)).find((d) => d.kind === 'package');
  const catalogue = json(`${name}-catalog`); const { notInClass } = json(`profiles/${name}`);
  check(`${name}: the embedded package is another`, ['id', 'version', 'for', 'licence', 'outputGrant'].every((m) => pack?.[m] === catalogue[m]));
  check(`${name}: the rows are others`, isDeepStrictEqual(Object.keys(pack?.rows ?? {}).sort(), Object.keys(catalogue.rows).sort()));
  for (const [id, row] of Object.entries(catalogue.rows)) for (const [column, cell] of Object.entries(row)) {
    const got = pack?.rows[id]?.[column];
    // xChange names a language with its country; an input without a feature of the class stays empty.
    const want = column === 'name' ? Object.fromEntries(Object.entries(cell).map(([l, text]) => [{ en: 'en-GB', de: 'de-DE' }[l], text]))
      : Object.hasOwn(notInClass?.inputs ?? {}, column) ? null : cell;
    check(`${name}, row ${id}: ${column} is ${JSON.stringify(got)}, not ${JSON.stringify(want)}`, isDeepStrictEqual(got, want));
  }
  const types = baked.data.filter((n) => n.attributes?.[`${PARAM}row`] !== undefined);
  const articles = types.map((n) => n.attributes[`${PARAM}catalog`]?.articleNumber).sort();
  check(`${name}: not one type for each row`, isDeepStrictEqual(articles, Object.values(catalogue.rows).map((r) => r.articleNumber).sort()));
  for (const { path } of types) check(`${name}: not one occurrence with geometry of ${path}`, baked.data.filter((n) => Object.values(n.inherits ?? {}).includes(path) && n.children?.Body).length === 1);

  for (const schema of Object.keys(SCHEMAS)) {
    const { text, errors, losses } = exportIfc(structuredClone(baked), schema);
    expected(`${schema}.ifc`, text);
    check(`${name}, ${schema}: ${errors.length} errors, first: ${errors[0]?.message}`, !errors.length);
    const lost = losses.filter(({ message }) => !LACKS[name]?.test(message));
    check(`${name}, ${schema}: lost ${lost[0]?.message}`, !lost.length);
    const notes = []; const problems = checkIfc(baked, schema, text, { notes });
    check(`${name}, ${schema}: ${problems.length} problems, first: ${problems[0]}`, !problems.length);
    check(`${name}, ${schema}: ${notes.length} notes, first: ${notes[0]}`, !notes.length);
  }
  const notes = []; expected('ids', makeIds(baked, notes));
  check(`${name}: the IDS cannot require the type of ${notes[0]}`, !notes.length);
}
console.log(`${checks} checks, ${failures.length} failures`);
for (const f of failures) console.log(`FAIL ${f}`);
process.exitCode = failures.length ? 1 : 0;
