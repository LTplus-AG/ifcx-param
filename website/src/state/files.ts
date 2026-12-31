/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

/** The product on a bench as a file, written by the sealing engine from the values it has now. */

import { pageEngines } from '../engine/client.js';
import type { FileFormat, FileRequest, FileResult } from '../engine/types.js';
import { finishOf } from '../stage/finishes.js';
import { readDocument, setValues } from './document.js';
import { materialInputs, materialRef, type ProductState } from './product.js';

export const FORMATS: readonly { id: FileFormat; name: string; extension: 'ifcx' | 'ifc' }[] = [
  { id: 'IFCX', name: 'IFCX', extension: 'ifcx' },
  { id: 'IFC4X3', name: 'IFC4.3', extension: 'ifc' },
  { id: 'IFC4', name: 'IFC4', extension: 'ifc' },
];

export function fileRequest({ product, definition, values, finishes, refs }: ProductState, format: FileFormat, timestamp: string): FileRequest | undefined {
  if (!product) return undefined;
  const { title, materialUris } = readDocument(product.canonical);
  return {
    digest: product.digest, name: title, format, timestamp, values: setValues(values),
    materials: materialInputs(definition).map(({ id }) => {
      const uri = materialUris[id];
      const { name, color, opacity } = finishes[id] ?? finishOf(undefined);
      return { input: id, path: materialRef(refs, id), uri, code: uri?.split('/').at(-1) || name, color, opacity };
    }),
  };
}

export async function writeFile(state: ProductState, format: FileFormat): Promise<FileResult | undefined> {
  const request = fileRequest(state, format, new Date().toISOString().replace(/\.\d+Z$/, 'Z'));
  return request && state.product ? pageEngines().seal.call('file', request, state.product.canonical) : undefined;
}

export function fileName({ product }: ProductState, format: FileFormat): string {
  const slug = product ? readDocument(product.canonical).id.split('/').at(-1) : 'product';
  return `${slug}.${FORMATS.find(({ id }) => id === format)?.extension ?? 'json'}`;
}

export function download(text: string, name: string): void {
  const url = URL.createObjectURL(new Blob([text], { type: 'application/octet-stream' }));
  const link = Object.assign(document.createElement('a'), { href: url, download: name });
  link.click();
  setTimeout(() => URL.revokeObjectURL(url), 10_000);
}

/** The entity types of a STEP file, or the attributes of an IFCX file, by how often each is there. */
export function contents(text: string, format: FileFormat): [string, number][] {
  const counts = new Map<string, number>();
  const pattern = format === 'IFCX' ? /^\s*"((?:bsi|usd|ifcxparam|org)[^"]*::[^"]*)":/gm : /^#\d+\s*=\s*(IFC[A-Z0-9]+)/gm;
  for (const [, name] of text.matchAll(pattern)) counts.set(name, (counts.get(name) ?? 0) + 1);
  return [...counts].sort((a, b) => b[1] - a[1]);
}
