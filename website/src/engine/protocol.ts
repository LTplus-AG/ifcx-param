/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

import type { EngineCall } from './types.js';

export interface EngineRequest { id: number; call: EngineCall; args: unknown[] }
export type EngineResponse = { id: number; value: unknown } | { id: number; error: string };
export type EngineReady = { ready: true; milliseconds: number; evaluator: string } | { ready: false; error: string };
