/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// The thread that holds the evaluator and runs the tools (evaluator.js). It says once that it is
// ready, then gives one answer to each request.
import { parentPort, workerData } from 'node:worker_threads';

import * as evaluator from '../index.js';
import { createTools } from '../tools/index.js';

const { wasm, bundle, casesMs } = workerData;
const skipped = [];
evaluator.initSync(wasm);
const tools = new Map(createTools(evaluator, { bundle, casesMs, skipped: (file) => skipped.push(file) }).map((t) => [t.name, t]));

/** The result of a request as JSON text, or what was thrown. */
function answer({ name, request }) {
  try {
    return { result: JSON.stringify(tools.get(name).call(JSON.parse(request).params.arguments)) };
  } catch (e) {
    return { error: String(e?.stack ?? e) };
  }
}

parentPort.on('message', (request) => parentPort.postMessage({ ...answer(request), skipped }));
parentPort.postMessage('ready');
