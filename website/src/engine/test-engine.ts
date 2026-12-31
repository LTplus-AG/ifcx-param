/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

/** The engine on the WebAssembly modules the page ships, loaded from the packages: no stand-in for either. */

import { readFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import * as evaluator from 'ifcx-param';
import * as kernel from '@ifc-lite/wasm/ifcx-param';
import { record } from '../definition/definition.js';
import type { Gallery, GalleryModel } from '../state/gallery.js';
import type { EngineClient } from './client.js';
import { ProductEngine } from './core.js';
import { productFile } from './file.js';
import { constructionSteps } from './steps.js';
import type { EngineCalls, Opened, Values } from './types.js';

const require = createRequire(import.meta.url);

export function testEngine(): ProductEngine {
  evaluator.initSync(readFileSync(require.resolve('ifcx-param/wasm')));
  kernel.initSync({ module: readFileSync(require.resolve('@ifc-lite/wasm/ifcx-param_bg.wasm')) });
  return new ProductEngine(evaluator, kernel);
}

/** The engine behind the interface of its worker. */
export function testClient(engine: ProductEngine): EngineClient {
  const calls: EngineCalls = {
    open: async (text) => engine.open(text),
    flex: (digest, values) => engine.flex(digest, values),
    seal: async (digest, canonical, values) => engine.seal(digest, canonical, values),
    steps: (_digest, canonical, values) => constructionSteps(engine, canonical, values),
    shapes: async (job) => engine.bakeShapes(job),
    file: (request, canonical) => productFile(engine, request, canonical),
  };
  return {
    ready: Promise.resolve({ milliseconds: 0, evaluator: 'test' }),
    call: (name, ...args) => (calls[name] as (...given: unknown[]) => Promise<never>)(...args),
    dispose: () => undefined,
  };
}

export function publicText(name: string): string {
  return readFileSync(new URL(`../../public/${name}`, import.meta.url), 'utf8');
}

export const testGallery = (): Gallery => JSON.parse(publicText('gallery/gallery.json')) as Gallery;

export function openText(engine: ProductEngine, text: string): Opened {
  const opened = engine.open(text);
  if (!opened.ok) throw new Error(opened.check.messages[0]?.message ?? 'The definition does not load');
  return opened.product;
}

/** The values of a gallery model with the materials that its bake refers to. */
export const bakedValues = (model: GalleryModel, values: Values = {}): Values =>
  ({ ...values, ...Object.fromEntries(model.materials.map(({ input, ref }) => [input, { ref }])) });

export function materialsIn(canonical: string): string[] {
  const inputs = record(record(JSON.parse(canonical))?.inputs) ?? {};
  return Object.keys(inputs).filter((input) => record(inputs[input])?.type === 'material');
}
