/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

/**
 * The colours of the chosen finishes on a written IFC file. The definition names materials, and what they look like is
 * a choice of this page, so the page adds it: one surface style on each solid or mesh of a material.
 */

import type { Vec3 } from './types.js';

const ASPECT = /^#\d+=IFCSHAPEASPECT\(\(([^)]*)\),'([^']*)'/gm;
const REPRESENTATION = /^#(\d+)=IFCSHAPEREPRESENTATION\(#\d+,'Body','([^']*)',\(([^)]*)\)\);/gm;
const END = '\nENDSEC;\nEND-ISO-10303-21;';
const references = (list: string) => list.match(/#\d+/g) ?? [];

const real = (value: number) => {
  const text = String(Number(Math.min(1, Math.max(0, value)).toFixed(4)));
  return text.includes('.') ? text : `${text}.`;
};

export interface Appearance { color: Vec3; opacity: number }

/** @param looks The appearance of each material input, in sRGB. A shape aspect of the file has the name of its input. */
export function withColours(step: string, looks: Readonly<Record<string, Appearance>>): string {
  const end = step.lastIndexOf(END);
  if (end < 0) return step;
  const items = new Map<string, string[]>();
  for (const [, id, kind, list] of step.matchAll(REPRESENTATION)) if (kind !== 'MappedRepresentation') items.set(`#${id}`, references(list));
  const shown = new Map<string, string[]>();
  for (const [, representations, input] of step.matchAll(ASPECT)) {
    shown.set(input, [...shown.get(input) ?? [], ...references(representations).flatMap((id) => items.get(id) ?? [])]);
  }
  // A product of one material is written without aspects.
  const [only, ...others] = Object.keys(looks);
  if (!shown.size && only !== undefined && !others.length) shown.set(only, [...items.values()].flat());

  let last = 0;
  for (const [, id] of step.matchAll(/^#(\d+)=/gm)) last = Math.max(last, Number(id));
  const lines: string[] = [];
  const add = (entity: string) => { lines.push(`#${++last}=${entity};`); return `#${last}`; };
  for (const [input, solids] of shown) {
    const look = looks[input];
    if (!look || !solids.length) continue;
    const rgb = add(`IFCCOLOURRGB($,${look.color.map(real).join(',')})`);
    const shading = add(`IFCSURFACESTYLESHADING(${rgb},${real(1 - look.opacity)})`);
    const style = add(`IFCSURFACESTYLE($,.BOTH.,(${shading}))`);
    for (const solid of new Set(solids)) add(`IFCSTYLEDITEM(${solid},(${style}),$)`);
  }
  return lines.length ? `${step.slice(0, end)}\n${lines.join('\n')}${step.slice(end)}` : step;
}
