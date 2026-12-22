/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// The weight w(o) of each op and what a placed use pays for each entry it reads again, read from the
// tables of limits.md (Op weights).

import { readFileSync } from 'node:fs';

const section = readFileSync(new URL('../limits.md', import.meta.url), 'utf8').split('\n### Op weights\n')[1].split('\n#')[0];
export const WEIGHTS = new Map([...section.matchAll(/^\| `(\w+)` \| (\d[\d,]*) \|/gm)].map(([, op, w]) => [op, Number(w.replaceAll(',', ''))]));
if (WEIGHTS.size !== 15) throw new Error(`limits.md weighs ${WEIGHTS.size} ops, not 15`);

const units = (start) => {
  const row = section.split('\n').find((l) => l.startsWith(`| ${start} |`));
  if (!row) throw new Error(`limits.md prices no ${start}`);
  return Number(/\d+/.exec(row.split('|')[2])[0]);
};
const [INPUT, PACKAGE, CHECK, COMPARED, MEMBER] = ['an input', 'a table that names a `package`', 'an inline table that compares an input', 'an input that an inline table compares', 'a member of a slot value'].map(units);
// The inputs an inline table compares: those with an `input` column, but for materials and slots.
const compared = (d, t) => Object.entries(t.columns ?? {}).filter(([id, c]) => {
  const type = c?.role === 'input' ? d.inputs?.[id]?.type : undefined;
  return type !== undefined && type !== 'material' && type.slot === undefined;
}).length;
// E(d), d in canonical form, and M(o) for the `values` of its slot value.
export const placed = (d) => INPUT * Object.keys(d.inputs ?? {}).length
  + PACKAGE * Object.values(d.tables ?? {}).filter((t) => t.package).length
  + Object.values(d.tables ?? {}).map((t) => compared(d, t)).filter((n) => n > 0).reduce((s, n) => s + CHECK + COMPARED * n, 0);
export const members = (values) => MEMBER * Object.keys(values ?? {}).length;
