/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

import type { StudioLight } from './studio.js';

let shared: Promise<StudioLight> | undefined;

/** The studio light, computed once for all viewports, off the page's thread. */
export function sharedLight(): Promise<StudioLight> {
  shared ??= new Promise((resolve, reject) => {
    const worker = new Worker(new URL('./studio.worker.ts', import.meta.url), { type: 'module' });
    worker.onmessage = ({ data }: MessageEvent<StudioLight>) => { worker.terminate(); resolve(data); };
    worker.onerror = (event) => { worker.terminate(); reject(new Error(event.message || 'The studio light did not load')); };
  });
  return shared;
}
