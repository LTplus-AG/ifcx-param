/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

/**
 * The product as a file: the definition, its values and its baked meshes in one IFCX file, and the same product as
 * IFC4 or IFC4.3 with its profiles and sweeps kept where the schema has them. These are the writers of the packages.
 */

import { exportParametricIfcx } from '@ifc-lite/create';
import { applyParamDraftOps, ifcxParamEvaluator, IFCX_VERSION, stringifyIfcx, type IfcxFile, type IfcxNode } from '@ifc-lite/ifcx';
import { uuidV5 } from '@ifc-lite/encoding';
import { createLocalParamHost } from '@ifc-lite/param-runtime/local';
import type { ProductEngine } from './core.js';
import { fileFacts } from './file-facts.js';
import { withColours } from './ifc-colours.js';
import type { FileRequest, FileResult } from './types.js';

const CLASS_URI = 'https://identifier.buildingsmart.org/uri/buildingsmart/ifc/4.3/class/';
const ifcClass = (code: string) => ({ 'bsi::ifc::class': { code, uri: CLASS_URI + code } });
const STOREY = 'storey';
/** The namespace of the ids below. */
const PRODUCTS = '6e0c6f0e-5d0b-4b57-9a55-0f1f7a3f3c1d';
/** Each file describes the same occurrence of a definition with other values, so its path, and with it its GlobalId, stays. */
const pathOf = (definition: string, role: 'occurrence' | 'type') => uuidV5(PRODUCTS, `${definition}#${role}`);

/** A project with one storey and the materials, for the product to stand in. */
function project({ name, materials, timestamp }: FileRequest): IfcxFile {
  const data: IfcxNode[] = [
    { path: 'project', attributes: { ...ifcClass('IfcProject'), 'ifcxparam::bakeProfile': { representations: ['Body', 'Clearance'] } }, children: { Site: 'site' } },
    { path: 'site', attributes: ifcClass('IfcSite'), children: { Building: 'building' } },
    { path: 'building', attributes: ifcClass('IfcBuilding'), children: { Level: STOREY } },
    { path: STOREY, attributes: ifcClass('IfcBuildingStorey') },
    // No colour here: a baked shape would inherit it, and its digest does not cover what it inherits.
    ...materials.map(({ path, code, uri }): IfcxNode => ({ path, attributes: { 'bsi::ifc::material': { code, ...(uri ? { uri } : {}) } } })),
  ];
  return {
    header: { id: `ifclite-${name.toLowerCase().replace(/[^a-z0-9]+/g, '-')}`, ifcxVersion: IFCX_VERSION, dataVersion: '1.0.0', author: 'IFClite', timestamp },
    imports: [], schemas: {}, data,
  };
}

function merged(base: IfcxFile, layer: readonly IfcxNode[], schemas: IfcxFile['schemas']): IfcxFile {
  const nodes = new Map(base.data.map((node) => [node.path, node]));
  for (const node of layer) {
    const known = nodes.get(node.path);
    nodes.set(node.path, known ? {
      ...known, ...node,
      ...(known.attributes || node.attributes ? { attributes: { ...known.attributes, ...node.attributes } } : {}),
      ...(known.children || node.children ? { children: { ...known.children, ...node.children } } : {}),
    } : node);
  }
  return { ...base, schemas: { ...base.schemas, ...schemas }, data: [...nodes.values()] };
}

/** The writer gives a new type a random path. It is a UUID, so nothing else in the file has the same text. */
function withStableType(file: IfcxFile, random: string | undefined, path: string): IfcxFile {
  return random === undefined ? file : JSON.parse(JSON.stringify(file).replaceAll(random, path)) as IfcxFile;
}

export async function productFile(engine: ProductEngine, request: FileRequest, canonical: string): Promise<FileResult> {
  const started = performance.now();
  const base = project(request);
  const host = createLocalParamHost(engine.kernel, engine.evaluator);
  try {
    const definition = JSON.parse(canonical) as { id: string };
    const placed = await applyParamDraftOps({ stack: [base] }, [{
      op: 'place', path: pathOf(definition.id, 'occurrence'), storey: STOREY, definition, position: [0, 0, 0], name: request.name,
      inputs: { ...request.values, ...Object.fromEntries(request.materials.map(({ input, path }) => [input, { ref: path }])) },
    }], host);
    const file = withStableType(merged(base, placed.layer, placed.schemas), placed.applied[0]?.type, pathOf(definition.id, 'type'));
    if (request.format === 'IFCX') {
      const text = stringifyIfcx(file, true);
      const milliseconds = performance.now() - started;
      return { text, facts: await fileFacts(text, 'IFCX'), issues: [], milliseconds };
    }
    const exported = await exportParametricIfcx([file], {
      schema: request.format, evaluator: ifcxParamEvaluator({ load: engine.evaluator.load }),
    });
    const text = withColours(exported.content, Object.fromEntries(request.materials.map(({ input, color, opacity }) => [input, { color, opacity }])));
    const milliseconds = performance.now() - started;
    return { text, facts: await fileFacts(text, request.format), issues: exported.issues.map(({ message }) => ({ message })), milliseconds };
  } finally {
    host.dispose();
  }
}
