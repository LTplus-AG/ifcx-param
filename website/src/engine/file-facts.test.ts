/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

import { createHash } from 'node:crypto';
import { beforeAll, describe, expect, it } from 'vitest';
import type { ProductEngine } from './core.js';
import { productFile } from './file.js';
import { fileFacts } from './file-facts.js';
import { openText, publicText, testEngine, testGallery } from './test-engine.js';
import type { FileFormat, Values } from './types.js';

let engine: ProductEngine;
const gallery = testGallery();

beforeAll(() => {
  engine = testEngine();
});

const modelBySlug = (slug: string) => {
  const found = gallery.models.find((model) => model.slug === slug);
  if (!found) throw new Error(`Missing gallery model: ${slug}`);
  return found;
};

const exportModel = (slug: string, format: FileFormat, values: Values = {}) => {
  const model = modelBySlug(slug);
  const opened = openText(engine, publicText(`gallery/${model.source}`));
  return productFile(engine, {
    digest: opened.digest,
    format,
    values,
    name: model.title,
    timestamp: '2026-12-31T00:00:00Z',
    materials: model.materials.map(({ input, ref, color, opacity }) => ({
      input, path: ref, code: input, uri: `https://example.org/${input}`, color, opacity,
    })),
  }, opened.canonical);
};

describe('fileFacts', () => {
  it('computes exact SHA-256, schema, entity count, property sets, ETIM/ETIM MC classifications and ports from real STEP exports', async () => {
    const vesselIfc43 = await exportModel('expansion-vessel', 'IFC4X3');
    const facts = await fileFacts(vesselIfc43.text, 'IFC4X3');

    const expectedSha = createHash('sha256').update(vesselIfc43.text, 'utf8').digest('hex');
    expect(facts.sha256).toBe(expectedSha);
    expect(facts.bytes).toBe(Buffer.byteLength(vesselIfc43.text, 'utf8'));
    expect(facts.schema).toBe('IFC4X3_ADD2');
    expect(facts.entities).toBe(vesselIfc43.text.match(/^#\d+=/gm)?.length);
    expect(vesselIfc43.facts).toEqual(facts);
    expect(facts.sweptSolids + facts.triangulatedFaceSets).toBeGreaterThan(0);
    expect(facts.propertySets).toContain('IfcxParam_Values');
    expect(facts.propertySets).toContain('Pset_TankTypeCommon');
    expect(facts.classifications).toEqual(expect.arrayContaining([
      expect.objectContaining({ system: 'ETIM', code: 'EC010958', uri: 'https://identifier.buildingsmart.org/uri/etim/etim/10.0/class/EC010958' }),
      expect.objectContaining({ system: 'ETIM MC', code: 'MC000037', uri: 'https://identifier.buildingsmart.org/uri/etim/etim-mc/2025/class/MC000037' }),
    ]));
    expect(facts.ports).toEqual(expect.arrayContaining([
      expect.objectContaining({ name: 'system', domain: 'PIPE', flow: 'SOURCEANDSINK', system: 'HEATING' }),
    ]));

    // IFC4 schema header is read from the file itself, distinct from IFC4X3.
    const vesselIfc4 = await exportModel('expansion-vessel', 'IFC4');
    const facts4 = await fileFacts(vesselIfc4.text, 'IFC4');
    expect(facts4.schema).toBe('IFC4');
    expect(facts4.sha256).not.toBe(facts.sha256);
  });

  it('distinguishes pure swept-solid STEP exports from boolean triangulated-mesh STEP exports', async () => {
    // Facade bay with `seat: false` has no boolean cuts, so every solid exports as a sweep.
    const facadeSwept = await exportModel('facade-bay', 'IFC4X3', { seat: false });
    const sweptFacts = await fileFacts(facadeSwept.text, 'IFC4X3');
    expect(sweptFacts.sweptSolids).toBeGreaterThan(0);
    expect(sweptFacts.triangulatedFaceSets).toBe(0);

    // Washbasin station contains boolean cuts, so its body exports as triangulated face sets.
    const basin = await exportModel('washbasin-station', 'IFC4X3');
    const basinFacts = await fileFacts(basin.text, 'IFC4X3');
    expect(basinFacts.triangulatedFaceSets).toBeGreaterThan(0);
    expect(basinFacts.classifications).toEqual(expect.arrayContaining([
      expect.objectContaining({ system: 'ETIM', code: 'EC011550' }),
    ]));
    expect(basinFacts.ports).toEqual(expect.arrayContaining([
      expect.objectContaining({ name: 'waste', domain: 'PIPE', flow: 'SOURCE', system: 'WASTEWATER' }),
    ]));
  });

  it('extracts IFCX facts directly from exported JSON text including ports and classifications', async () => {
    const vesselIfcx = await exportModel('expansion-vessel', 'IFCX');
    const facts = await fileFacts(vesselIfcx.text, 'IFCX');

    const expectedSha = createHash('sha256').update(vesselIfcx.text, 'utf8').digest('hex');
    expect(facts.sha256).toBe(expectedSha);
    expect(facts.schema).toBe('ifcx_alpha');
    expect(facts.entities).toBe((JSON.parse(vesselIfcx.text) as { data: unknown[] }).data.length);
    expect(facts.sweptSolids).toBe(0);
    expect(facts.triangulatedFaceSets).toBeGreaterThan(0);
    expect(facts.propertySets).toContain('IfcxParam_Values');
    expect(facts.classifications).toEqual(expect.arrayContaining([
      expect.objectContaining({ system: 'ETIM', code: 'EC010958' }),
      expect.objectContaining({ system: 'ETIM MC', code: 'MC000037' }),
    ]));
    expect(facts.ports).toEqual(expect.arrayContaining([
      expect.objectContaining({ name: 'system', domain: 'PIPE', flow: 'SOURCEANDSINK', system: 'HEATING' }),
    ]));
  });

  it('counts swept solids (extrude + revolve) and ports from a minimal parametric definition', async () => {
    const sweptDef = JSON.stringify({
      form: 'source',
      kind: 'definition',
      language: 'ifcx-param/1.0',
      id: 'example.org/hvac/swept-cylinder',
      version: '1.0.0',
      class: 'IfcTank',
      label: { en: 'Swept cylinder' },
      manufacturer: 'Example',
      uri: 'https://example.org/swept-cylinder',
      licence: 'CC0-1.0',
      outputGrant: 'ifcx-param-output-1.0',
      inputs: {
        radius: { type: 'length', default: { q: '120', u: 'mm' } },
        height: { type: 'length', default: { q: '400', u: 'mm' } },
        steel: { type: 'material', default: { uri: 'https://identifier.buildingsmart.org/uri/fish/midas-materials/26/class/STEEL' } },
      },
      representations: [{
        identifier: 'Body',
        ops: [
          {
            id: 'base',
            op: 'extrude',
            material: '= steel',
            depth: '= height',
            profile: { op: 'circle', radius: '= radius' },
          },
          {
            id: 'cap',
            op: 'revolve',
            material: '= steel',
            at: { origin: ['= 0 mm', '= 0 mm', '= height'], axis: [0, -1, 0], refDirection: [1, 0, 0] },
            angle: '= 360 deg',
            profile: {
              op: 'polygon',
              points: [['= 0 mm', '= 0 mm'], ['= radius', '= 0 mm'], ['= radius * 0.6', '= 40 mm'], ['= 0 mm', '= 40 mm']],
            },
          },
        ],
      }],
      interface: {
        ports: {
          inlet: {
            code: '1',
            domain: 'PIPE',
            flow: 'SINK',
            system: 'HEATING',
            nominalSize: 'DN25',
            size: '= 25 mm',
            frame: { origin: ['= 0 mm', '= 0 mm', '= 0 mm'], axis: [0, 0, -1], refDirection: [1, 0, 0] },
          },
        },
      },
    });

    const opened = openText(engine, sweptDef);
    const req = {
      digest: opened.digest,
      values: {},
      name: 'Swept cylinder',
      timestamp: '2026-12-31T00:00:00Z',
      materials: [{ input: 'steel', path: 'material-steel', code: 'STEEL', uri: 'https://example.org/steel', color: [0.5, 0.5, 0.5] as const, opacity: 1 }],
    };

    const ifc4 = await productFile(engine, { ...req, format: 'IFC4' }, opened.canonical);
    const facts4 = await fileFacts(ifc4.text, 'IFC4');
    expect(facts4.schema).toBe('IFC4');
    expect(facts4.sweptSolids).toBe(2);
    expect(facts4.triangulatedFaceSets).toBe(0);
    expect(facts4.ports.length).toBe(ifc4.text.match(/=IFCDISTRIBUTIONPORT\(/g)?.length ?? 0);
    expect(facts4.ports.length).toBeGreaterThanOrEqual(1);
    expect(facts4.ports.every((port) => port.name === 'inlet' && port.domain === 'PIPE' && port.flow === 'SINK' && port.system === 'HEATING')).toBe(true);

    const ifc43 = await productFile(engine, { ...req, format: 'IFC4X3' }, opened.canonical);
    const facts43 = await fileFacts(ifc43.text, 'IFC4X3');
    expect(facts43.schema).toBe('IFC4X3_ADD2');
    expect(facts43.sweptSolids).toBe(2);
    expect(facts43.triangulatedFaceSets).toBe(0);
    expect(facts43.ports.length).toBe(ifc43.text.match(/=IFCDISTRIBUTIONPORT\(/g)?.length ?? 0);
    expect(facts43.ports.every((port) => port.name === 'inlet' && port.domain === 'PIPE' && port.flow === 'SINK' && port.system === 'HEATING')).toBe(true);
  });
});
