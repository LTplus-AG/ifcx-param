/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

/** The page's side of the engine: calls that answer with a promise, and a flex that keeps up with a slider. */

import { createWorkerRpc, type RpcReply, type RpcWorker } from '@ifc-lite/wasm-lifecycle';
import type { EngineReady, EngineRequest, EngineResponse } from './protocol.js';
import { supervise } from './supervise.js';
import type { EngineCall, EngineCalls, EngineReply } from './types.js';

export interface EngineInfo { milliseconds: number; evaluator: string }

export interface EngineClient {
  readonly ready: Promise<EngineInfo>;
  call<K extends EngineCall>(name: K, ...args: Parameters<EngineCalls[K]>): Promise<EngineReply<K>>;
  dispose(): void;
}

function decode(data: unknown): RpcReply<number> | undefined {
  if (typeof data !== 'object' || data === null || !('id' in data)) return undefined;
  const reply = data as EngineResponse;
  return 'error' in reply ? { id: reply.id, error: new Error(reply.error) } : { id: reply.id, value: reply.value };
}

export function createEngineClient(worker: RpcWorker): EngineClient {
  const rpc = createWorkerRpc({ worker, label: 'Evaluation engine', decode });
  const ready = rpc.start<EngineInfo>({
    // The worker starts by itself; this only waits for it.
    post: () => undefined,
    accept: (data) => {
      if (typeof data !== 'object' || data === null || !('ready' in data)) return undefined;
      const answer = data as EngineReady;
      return answer.ready ? { ready: { milliseconds: answer.milliseconds, evaluator: answer.evaluator } } : { error: new Error(answer.error) };
    },
    timeoutMs: 60_000,
  });
  return {
    ready,
    call: async <K extends EngineCall>(call: K, ...args: Parameters<EngineCalls[K]>) => {
      await ready;
      return rpc.request<EngineReply<K>>((id): EngineRequest => ({ id, call, args }));
    },
    dispose: () => rpc.dispose(),
  };
}

const spawn = (name: string) => createEngineClient(new Worker(new URL('./engine.worker.ts', import.meta.url), { type: 'module', name }));
/** A definition typed into the playground can ask for more than a browser has, so no worker is waited for without end. */
const start = (name: string, timeoutMs: number) => supervise(() => spawn(name), { timeoutMs });
let engines: { live: EngineClient; seal: EngineClient } | undefined;

/** The page's two engines: one answers a drag, and the other seals and writes files without holding it up. */
export function pageEngines(): { live: EngineClient; seal: EngineClient } {
  engines ??= { live: start('live', 20_000), seal: start('seal', 60_000) };
  return engines;
}

let build: EngineClient | undefined;
/** A third engine, started when the construction section comes near, so that its many steps hold nobody up. */
export function buildEngine(): EngineClient {
  build ??= start('build', 60_000);
  return build;
}

/**
 * Runs the newest job only: while one is under way, a later one replaces whatever waits. A replaced job resolves with
 * undefined, so a caller can tell that something newer is on its way.
 */
export function latestOnly<Input, Output>(run: (input: Input) => Promise<Output>): (input: Input) => Promise<Output | undefined> {
  let busy = false;
  let waiting: { input: Input; settle: (result: Promise<Output> | undefined) => void } | undefined;
  const start = async (input: Input): Promise<Output> => {
    busy = true;
    try {
      return await run(input);
    } finally {
      busy = false;
      const next = waiting;
      waiting = undefined;
      if (next) next.settle(start(next.input));
    }
  };
  return (input) => {
    if (!busy) return start(input);
    waiting?.settle(undefined);
    return new Promise<Output | undefined>((resolve) => { waiting = { input, settle: resolve }; });
  };
}
