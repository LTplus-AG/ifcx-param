/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

import { beforeAll, describe, expect, it, vi } from 'vitest';
import type { EngineClient } from './client.js';
import type { ProductEngine } from './core.js';
import { createHelperPool } from './helpers.js';
import { placedShape, shapeJob, type SolidRecord } from './shapes.js';
import { publicText, testClient, testEngine } from './test-engine.js';
import type { BakedShape, EngineCall, EngineReply, ShapeJob } from './types.js';

let engine: ProductEngine;
let sampleJobs: ShapeJob[];

beforeAll(() => {
  engine = testEngine();
  const opened = engine.open(publicText('examples/coat-rail.json'));
  if (!opened.ok) throw new Error('expected coat-rail to open');
  const loaded = engine.evaluator.load(opened.product.canonical);
  if (!loaded.ok) throw new Error('expected coat-rail canonical to load');
  try {
    const flexed = loaded.document.flex(
      { wood: { ref: 'material-wood' }, metal: { ref: 'material-metal' } },
      { representations: ['Body'] },
    );
    const records = (flexed.records as { representations?: { Body?: SolidRecord[] } } | undefined)?.representations?.Body ?? [];
    const unique = [...new Map(records.map(placedShape).map((shape) => [shape.key, shape])).values()];
    sampleJobs = unique.map((shape) => shapeJob([shape]));
  } finally {
    loaded.document.free();
  }
});

describe('createHelperPool', () => {
  it('runs every job locally when Worker is unavailable without ever calling spawn', async () => {
    const spawn = vi.fn(() => testClient(engine));
    const local = vi.fn((job: ShapeJob) => engine.bakeShapes(job));
    const pool = createHelperPool({ count: 3, local, spawn, available: () => false });

    const results = await pool.run(sampleJobs);
    expect(spawn).not.toHaveBeenCalled();
    expect(local).toHaveBeenCalledTimes(sampleJobs.length);
    expect(pool.size).toBe(0);
    expect(results.flat().every((shape) => shape.positions.length > 0)).toBe(true);
    pool.dispose();
  });

  it('falls back to local execution when spawn throws synchronously and stops retrying spawn', async () => {
    const spawn = vi.fn(() => { throw new Error('Nested workers are not supported'); });
    const local = vi.fn((job: ShapeJob) => engine.bakeShapes(job));
    const pool = createHelperPool({ count: 2, local, spawn, available: () => true });

    const first = await pool.run(sampleJobs);
    const second = await pool.run(sampleJobs);
    expect(spawn).toHaveBeenCalledTimes(1);
    expect(local).toHaveBeenCalledTimes(sampleJobs.length * 2);
    expect(first.map((list) => list.map(({ key }) => key))).toEqual(second.map((list) => list.map(({ key }) => key)));
    pool.dispose();
  });

  it('falls back to local execution when a helper fails to start', async () => {
    const disposed = vi.fn();
    const spawn = vi.fn((): EngineClient => {
      const ready = Promise.reject(new Error('wasm fetch failed'));
      ready.catch(() => {
        // swallow-ok: rejected startup promise is handled by helper pool
      });
      return {
        ready,
        call: <K extends EngineCall>() => ready as Promise<EngineReply<K>>,
        dispose: disposed,
      };
    });
    const local = vi.fn((job: ShapeJob) => engine.bakeShapes(job));
    const pool = createHelperPool({ count: 2, local, spawn, available: () => true });

    const results = await pool.run(sampleJobs);
    expect(results).toHaveLength(sampleJobs.length);
    expect(results.flat().every((shape) => shape.indices.length > 0)).toBe(true);
    expect(local).toHaveBeenCalledTimes(sampleJobs.length);
    expect(disposed).toHaveBeenCalled();
    expect(pool.size).toBe(0);

    // Subsequent batches do not keep spawning broken helpers.
    const spawnsAfterFirst = spawn.mock.calls.length;
    await pool.run(sampleJobs);
    expect(spawn).toHaveBeenCalledTimes(spawnsAfterFirst);
    pool.dispose();
  });

  it('evicts a helper that dies mid-job, falls back locally for that job, and keeps order intact', async () => {
    const disposed = vi.fn();
    let dead = false;
    const spawn = vi.fn((): EngineClient => ({
      ready: Promise.resolve({ milliseconds: 0, evaluator: 'helper' }),
      call: async <K extends EngineCall>(): Promise<EngineReply<K>> => {
        dead = true;
        throw new Error('helper worker crashed mid-boolean');
      },
      dispose: () => {
        dead = true;
        disposed();
      },
    }));
    const local = vi.fn((job: ShapeJob) => engine.bakeShapes(job));
    const pool = createHelperPool({ count: 1, local, spawn, available: () => true });

    const results = await pool.run(sampleJobs);
    const expectedKeys = sampleJobs.map((job) => job.keys);
    expect(results.map((batch: BakedShape[]) => batch.map(({ key }) => key))).toEqual(expectedKeys);
    expect(dead).toBe(true);
    expect(disposed).toHaveBeenCalledTimes(1);
    expect(pool.size).toBe(0);
    expect(local).toHaveBeenCalledTimes(sampleJobs.length);
    pool.dispose();
  });

  it('distributes jobs across helpers and local lane when healthy, and disposes helpers cleanly', async () => {
    const disposed = vi.fn();
    let helperCalls = 0;
    const spawn = vi.fn((): EngineClient => ({
      ready: Promise.resolve({ milliseconds: 0, evaluator: 'helper' }),
      call: async <K extends EngineCall>(_name: K, ...args: unknown[]): Promise<EngineReply<K>> => {
        helperCalls += 1;
        return engine.bakeShapes(args[0] as ShapeJob) as EngineReply<K>;
      },
      dispose: disposed,
    }));
    const local = vi.fn((job: ShapeJob) => engine.bakeShapes(job));
    const pool = createHelperPool({ count: 2, local, spawn, available: () => true });

    const results = await pool.run(sampleJobs);
    expect(results).toHaveLength(sampleJobs.length);
    expect(helperCalls).toBeGreaterThan(0);
    expect(local.mock.calls.length).toBeGreaterThan(0);
    expect(helperCalls + local.mock.calls.length).toBe(sampleJobs.length);
    expect(pool.size).toBeGreaterThan(0);

    const active = pool.size;
    pool.dispose();
    expect(disposed).toHaveBeenCalledTimes(active);
    expect(pool.size).toBe(0);
  });
});
