/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

import react from '@vitejs/plugin-react';
import { defineConfig } from 'vitest/config';

export default defineConfig({
  plugins: [react()],
  server: { port: 5190 },
  preview: { port: 5191 },
  build: { target: 'esnext', chunkSizeWarningLimit: 1500 },
  optimizeDeps: { exclude: ['@ifc-lite/wasm', 'ifcx-param'] },
  worker: { format: 'es' },
  test: {
    // The tests evaluate whole products with the real kernel, which takes seconds on a busy machine.
    testTimeout: 30_000,
    reporters: [
      'default',
      ...(process.env.GITHUB_ACTIONS === 'true' ? ['github-actions'] : []),
    ],
  },
});
