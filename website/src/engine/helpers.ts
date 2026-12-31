/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

/**
 * Pool of nested helper workers for shape baking, with automatic fallback to local execution.
 * When `Worker` is unavailable inside a worker, or a helper fails to start or dies mid-job,
 * its jobs run in the calling worker instead of failing the evaluation.
 */

import type { EngineClient } from './client.js';
import type { ShapeRunner } from './core.js';
import type { BakedShape, ShapeJob } from './types.js';

export interface HelperPoolOptions {
  /** Maximum number of helper workers to spawn (0 always runs locally). */
  count: number;
  /** Evaluates one shape job locally in the calling worker. */
  local: (job: ShapeJob) => BakedShape[];
  /** Creates a single helper worker client. */
  spawn: () => EngineClient;
  /** Capability check for nested workers; defaults to `typeof Worker === 'function'`. */
  available?: () => boolean;
}

export interface HelperPool {
  /** `ShapeRunner` suitable for `new ProductEngine(evaluator, kernel, pool.run)`. */
  readonly run: ShapeRunner;
  /** Number of currently active helper workers. */
  readonly size: number;
  /** Terminates all helper workers and prevents future spawns. */
  dispose(): void;
}

interface HelperSlot {
  readonly client: EngineClient;
  started: boolean;
  dead: boolean;
}

function disposeQuietly(client: EngineClient): void {
  try {
    client.dispose();
  } catch (error) {
    // swallow-ok: cleaning up a failed helper must not interrupt local fallback
    void error;
  }
}

/**
 * Runs shape jobs across up to `count` nested helper workers plus the calling worker itself.
 * The last lane stays local, matching `engine.worker.ts`, and any helper spawn/start/runtime
 * failure transparently falls back to `local(job)`.
 */
export function createHelperPool(options: HelperPoolOptions): HelperPool {
  const maxHelpers = Math.max(0, Math.floor(options.count));
  const { local, spawn } = options;
  const available = options.available ?? (() => typeof Worker === 'function');

  const slots: HelperSlot[] = [];
  let disposed = false;
  let spawningDisabled = false;

  const evict = (slot: HelperSlot): void => {
    if (slot.dead) return;
    slot.dead = true;
    const index = slots.indexOf(slot);
    if (index >= 0) slots.splice(index, 1);
    disposeQuietly(slot.client);
  };

  const trySpawn = (): HelperSlot | undefined => {
    if (disposed || spawningDisabled || maxHelpers === 0) return undefined;
    try {
      if (!available()) {
        spawningDisabled = true;
        return undefined;
      }
      const client = spawn();
      const slot: HelperSlot = { client, started: false, dead: false };
      client.ready.then(
        () => {
          if (!slot.dead) slot.started = true;
        },
        () => {
          // If a helper cannot even start (e.g. broken URL or blocked nested worker), stop trying to spawn more.
          spawningDisabled = true;
          evict(slot);
        },
      );
      slots.push(slot);
      return slot;
    } catch (error) {
      // swallow-ok: environments without nested module workers throw synchronously on `new Worker(...)`
      void error;
      spawningDisabled = true;
      return undefined;
    }
  };

  const runOnHelper = async (slot: HelperSlot, job: ShapeJob): Promise<BakedShape[]> => {
    if (slot.dead || disposed) return local(job);
    try {
      const shapes = await slot.client.call('shapes', job);
      slot.started = true;
      return shapes;
    } catch (error) {
      // swallow-ok: helper failed or died; evict it and fall back to local execution for this job
      void error;
      if (!slot.started) spawningDisabled = true;
      evict(slot);
      return local(job);
    }
  };

  const run: ShapeRunner = async (jobs) => {
    if (jobs.length === 0) return [];
    if (jobs.length === 1 || disposed || spawningDisabled || maxHelpers === 0) {
      return jobs.map((job) => local(job));
    }

    const wanted = Math.min(maxHelpers, jobs.length - 1);
    while (slots.length < wanted && !spawningDisabled) {
      if (!trySpawn()) break;
    }

    const active = [...slots];
    if (active.length === 0) return jobs.map((job) => local(job));

    const lanes = active.length + 1;
    return Promise.all(jobs.map((job, index) => {
      const lane = index % lanes;
      return lane === active.length ? Promise.resolve().then(() => local(job)) : runOnHelper(active[lane], job);
    }));
  };

  return {
    run,
    get size(): number {
      return slots.length;
    },
    dispose(): void {
      if (disposed) return;
      disposed = true;
      for (const slot of slots.slice()) evict(slot);
    },
  };
}
