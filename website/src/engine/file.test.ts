/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

import { beforeAll, describe, expect, it } from 'vitest';
import type { ProductEngine } from './core.js';
import { productFile } from './file.js';
import { withColours } from './ifc-colours.js';
import { materialsIn, openText, publicText, testEngine, testGallery } from './test-engine.js';
import type { FileFormat, Opened, Values } from './types.js';
import { readDocument } from '../state/document.js';

let engine: ProductEngine;
let basin: Opened;
const source = publicText('gallery/washbasin-station.source.json');
beforeAll(() => {
  engine = testEngine();
  basin = openText(engine, source);
});

const write = (format: FileFormat, values: Values = {}, unclassed?: string) => productFile(engine, {
  digest: basin.digest, format, values, name: 'Washbasin station', timestamp: '2026-12-31T00:00:00Z',
  materials: materialsIn(basin.canonical).map((input) => ({
    input, path: `material-${input}`, code: input, uri: input === unclassed ? undefined : `https://example.org/${input}`, color: [0.5, 0.25, 1] as const, opacity: input === 'water' ? 0.4 : 1,
  })),
}, basin.canonical);

const materialsOf = (model: ReturnType<typeof testGallery>['models'][number]) => model.materials.map(({ input, ref, color, opacity }) => ({
  input, path: ref, code: input, uri: `https://example.org/${input}`, color, opacity,
}));

const rooted = (step: string) => [...step.matchAll(/^#\d+=(IFC\w+)\('([0-9A-Za-z_$]{22})'/gm)].map(([, type, id]) => `${type} ${id}`).sort();

describe('a file of the product', () => {
  it('is the same bytes for the same request', async () => {
    expect((await write('IFC4X3')).text).toBe((await write('IFC4X3')).text);
    expect((await write('IFCX')).text).toBe((await write('IFCX')).text);
  });

  it('describes the same occurrence and type after a change', async () => {
    const lasting = (step: string) => rooted(step).filter((entity) => /^IFC(PROJECT|SITE|BUILDING|SANITARYTERMINAL|SANITARYTERMINALTYPE|BUILDINGSTOREY) /.test(entity));
    const [before, after] = [await write('IFC4X3', { width: 0.9 }), await write('IFC4X3', { width: 1.2 })];
    expect(after.text).not.toBe(before.text);
    expect(lasting(before.text).some((entity) => entity.startsWith('IFCSANITARYTERMINAL '))).toBe(true);
    expect(lasting(after.text)).toEqual(lasting(before.text));
    expect(new Set(rooted(before.text)).size).toBe(rooted(before.text).length);
  });

  it.each(['IFC4', 'IFC4X3'] as const)('has geometry and one style for each material in %s', async (format) => {
    const { text } = await write(format);
    expect(text).toMatch(/^#\d+=IFC(TRIANGULATEDFACESET|EXTRUDEDAREASOLID|REVOLVEDAREASOLID)\(/m);
    const styles = text.match(/=IFCSURFACESTYLE\(/g)?.length;
    expect(styles).toBe(text.match(/=IFCSHAPEASPECT\(/g)?.length);
    expect(text).toContain('IFCCOLOURRGB($,0.5,0.25,1.)');
    const ids = [...text.matchAll(/^#(\d+)=/gm)].map(([, id]) => id);
    expect(new Set(ids).size).toBe(ids.length);
  });

  it.each(['IFC4X3', 'IFCX'] as const)('names a material without a class and refers to nothing for it in %s', async (format) => {
    const { text } = await write(format, {}, 'ceramic');
    expect(text).toContain(format === 'IFCX' ? '"code": "ceramic"' : "IFCMATERIAL('ceramic'");
    expect(text).not.toMatch(/IFCLIBRARYREFERENCE\(''|"uri": ""/);
    if (format === 'IFC4X3') expect(text).not.toMatch(/IFCLIBRARYREFERENCE\([^)]*'ceramic'/);
  });

  it('gives the IFCX file its definition, values and meshes, and no colour that would void their digests', async () => {
    const { text } = await write('IFCX', { width: 1.2 });
    const paths = (JSON.parse(text) as { data: { path: string }[] }).data.map(({ path }) => path);
    expect(paths.length).toBeGreaterThan(8);
    expect(text).toContain('usd::usdgeom::mesh');
    expect(text).not.toContain('presentation::');
  });
});

it('leaves a file alone that has nothing to colour', () => {
  const step = 'DATA;\n#1=IFCPROJECT($);\nENDSEC;\nEND-ISO-10303-21;';
  expect(withColours(step, { ceramic: { color: [1, 1, 1], opacity: 1 } })).toBe(step);
});

it.each(testGallery().models.map((model) => ({ slug: model.slug, model })))('writes the $slug of the gallery as a file', async ({ model }) => {
  const { digest, canonical } = openText(engine, publicText(`gallery/${model.source}`));
  const { text } = await productFile(engine, {
    digest, format: 'IFC4X3', values: {}, name: model.title, timestamp: '2026-12-31T00:00:00Z',
    materials: materialsOf(model),
  }, canonical);
  expect(text, model.slug).toMatch(new RegExp(`=${model.occurrence!.class.toUpperCase()}\\(`));
  expect(text, model.slug).toMatch(/=IFC(TRIANGULATEDFACESET|EXTRUDEDAREASOLID)\(/);
});

it.each(['IFC4', 'IFC4X3'] as const)('writes what the page shows of the vessel into %s: its property set, its classes and its port', async (format) => {
  const model = testGallery().models.find(({ slug }) => slug === 'expansion-vessel')!;
  const { digest, canonical } = openText(engine, publicText(`gallery/${model.source}`));
  const { properties, classification } = readDocument(canonical);
  const mapped = Object.values(properties).flatMap(({ ifc }) => ifc ?? []);
  expect(mapped).toEqual(['Pset_TankTypeCommon.TankNominalCapacity']);
  const { text, issues } = await productFile(engine, { digest, format, values: {}, name: model.title, timestamp: '2026-12-31T00:00:00Z', materials: materialsOf(model) }, canonical);
  // The property came with IFC4.3, so the IFC4 file cannot have it, and the page has to say so.
  expect(text.includes("'TankNominalCapacity'")).toBe(format === 'IFC4X3');
  expect(issues.some(({ message }) => message.includes('IFC4 has no such property'))).toBe(format === 'IFC4');
  expect(classification.map(({ code }) => code)).toEqual(['EC010958', 'MC000037']);
  for (const { code } of classification) expect(text).toContain(`'${code}'`);
  expect(text).toMatch(/=IFCDISTRIBUTIONPORT\(/);
});
