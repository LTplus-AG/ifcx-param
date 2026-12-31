/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

/**
 * Runs the engine off the page's thread, so that a slider never waits for a boolean. The page starts one worker for
 * what a drag shows and one that seals and writes files. The first starts helpers of its own for the booleans.
 */

import { initWasmWithRetry } from '@ifc-lite/wasm-lifecycle';
import * as kernel from '@ifc-lite/wasm/ifcx-param';
import kernelUrl from '@ifc-lite/wasm/ifcx-param_bg.wasm?url';
import * as evaluator from 'ifcx-param';
import evaluatorUrl from 'ifcx-param/wasm?url';
import { createEngineClient } from './client.js';
import { ProductEngine } from './core.js';
import { createHelperPool } from './helpers.js';
import type { EngineReady, EngineRequest, EngineResponse } from './protocol.js';
import { constructionSteps } from './steps.js';
import type { EngineCalls } from './types.js';

const started = performance.now();
const helperCount = self.name === 'live' ? Math.min(3, Math.max(0, Math.floor((navigator.hardwareConcurrency || 4) / 2) - 1)) : 0;

const pool = createHelperPool({
  count: helperCount,
  local: (job) => engine.bakeShapes(job),
  spawn: () => createEngineClient(new Worker(new URL('./engine.worker.ts', import.meta.url), { type: 'module', name: 'helper' })),
});
const engine = new ProductEngine(evaluator, kernel, pool.run);
const ready = Promise.all([
  initWasmWithRetry(() => evaluator.init(evaluatorUrl), { label: 'ifcx-param evaluator' }),
  initWasmWithRetry(() => kernel.default({ module_or_path: kernelUrl }), { label: 'ifcx-param kernel' }),
]);

const calls: EngineCalls = {
  open: async (text) => engine.open(text),
  flex: (digest, values) => engine.flex(digest, values),
  seal: async (digest, canonical, values) => engine.seal(digest, canonical, values),
  steps: (_digest, canonical, values) => constructionSteps(engine, canonical, values),
  shapes: async (job) => engine.bakeShapes(job),
  // The writers read IFC schemas, so they load with the first file.
  file: async (request, canonical) => (await import('./file.js')).productFile(engine, request, canonical),
};

/** The buffers of a reply, to hand over instead of copying. */
function buffersOf(value: unknown, found = new Set<ArrayBuffer>()): Set<ArrayBuffer> {
  if (ArrayBuffer.isView(value)) {
    if (value.buffer instanceof ArrayBuffer) found.add(value.buffer);
  } else if (Array.isArray(value)) {
    for (const entry of value) if (typeof entry === 'object') buffersOf(entry, found);
  } else if (typeof value === 'object' && value !== null) {
    for (const member of ['parts', 'tool', 'positions', 'normals', 'indices'] as const) {
      if (member in value) buffersOf((value as Record<string, unknown>)[member], found);
    }
  }
  return found;
}

function post(message: EngineResponse | EngineReady, transfer: Transferable[] = []): void {
  self.postMessage(message, { transfer });
}

self.onmessage = async ({ data: { id, call, args } }: MessageEvent<EngineRequest>) => {
  try {
    await ready;
    const answer = calls[call] as (...given: unknown[]) => Promise<unknown>;
    const value = await answer(...args);
    post({ id, value }, [...buffersOf(value)]);
  } catch (error) {
    post({ id, error: error instanceof Error ? error.message : String(error) });
  }
};

ready.then(
  () => post({ ready: true, milliseconds: performance.now() - started, evaluator: `ifcx-param@${evaluator.version()}` }),
  (error: unknown) => post({ ready: false, error: error instanceof Error ? error.message : String(error) }),
);
