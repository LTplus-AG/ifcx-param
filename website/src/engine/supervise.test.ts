/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

import { beforeAll, describe, expect, it, vi } from 'vitest';
import type { RpcWorker } from '@ifc-lite/wasm-lifecycle';
import { createEngineClient, type EngineClient, type EngineInfo } from './client.js';
import type { ProductEngine } from './core.js';
import type { EngineReady, EngineRequest, EngineResponse } from './protocol.js';
import { supervise } from './supervise.js';
import { bakedValues, openText, publicText, testClient, testEngine, testGallery } from './test-engine.js';
import type { EngineCall, EngineCalls, EngineReply } from './types.js';

let realEngine: ProductEngine;
beforeAll(() => {
  realEngine = testEngine();
});

/** In-memory `RpcWorker` backed by a real `ProductEngine`, with hooks to simulate hangs and crashes. */
class FakeEngineWorker implements RpcWorker {
  readonly listeners = new Map<string, Set<EventListenerOrEventListenerObject>>();
  terminated = false;
  readonly seenCalls: EngineCall[] = [];
  hangCalls = new Set<EngineCall>();
  crashOnCall?: EngineCall;
  private readonly engine = testEngine();

  constructor(autoReady = true) {
    if (autoReady) {
      queueMicrotask(() => {
        if (!this.terminated) this.emit('message', new MessageEvent('message', { data: { ready: true, milliseconds: 1, evaluator: 'test' } satisfies EngineReady }));
      });
    }
  }

  addEventListener(type: string, listener: EventListenerOrEventListenerObject): void {
    let set = this.listeners.get(type);
    if (!set) this.listeners.set(type, set = new Set());
    set.add(listener);
  }

  removeEventListener(type: string, listener: EventListenerOrEventListenerObject): void {
    this.listeners.get(type)?.delete(listener);
  }

  emit(type: string, event: Event): void {
    const snapshot = Array.from(this.listeners.get(type) ?? []);
    for (const listener of snapshot) {
      if (typeof listener === 'function') listener(event);
      else listener.handleEvent(event);
    }
  }

  crash(message = 'simulated worker crash'): void {
    this.emit('error', Object.assign(new Event('error'), { message }));
  }

  postMessage(message: unknown): void {
    if (this.terminated) return;
    const { id, call, args } = message as EngineRequest;
    this.seenCalls.push(call);
    if (this.crashOnCall === call) {
      queueMicrotask(() => this.crash(`${call} crashed worker`));
      return;
    }
    if (this.hangCalls.has(call)) return;

    const dispatch = async (): Promise<unknown> => {
      switch (call) {
        case 'open': return this.engine.open(...(args as Parameters<EngineCalls['open']>));
        case 'flex': return this.engine.flex(...(args as Parameters<EngineCalls['flex']>));
        case 'seal': return this.engine.seal(...(args as Parameters<EngineCalls['seal']>));
        case 'shapes': return this.engine.bakeShapes(...(args as Parameters<EngineCalls['shapes']>));
        default: throw new Error(`Unsupported call in fake worker: ${call}`);
      }
    };
    dispatch().then(
      (value) => {
        if (!this.terminated) this.emit('message', new MessageEvent('message', { data: { id, value } satisfies EngineResponse }));
      },
      (error: unknown) => {
        if (!this.terminated) {
          this.emit('message', new MessageEvent('message', { data: { id, error: error instanceof Error ? error.message : String(error) } satisfies EngineResponse }));
        }
      },
    );
  }

  terminate(): void {
    this.terminated = true;
  }
}

describe('supervise', () => {
  const coatRailSource = publicText('examples/coat-rail.json');
  const gallery = testGallery();
  const [basin] = gallery.models;
  const basinSource = publicText(`gallery/${basin.source}`);

  it('restarts after a hung call, rejects that call clearly, and does not retry the hung definition on its own', async () => {
    const workers: FakeEngineWorker[] = [];
    const restarts: Error[] = [];
    const client = supervise(() => {
      const worker = new FakeEngineWorker();
      if (workers.length === 0) worker.hangCalls.add('open');
      workers.push(worker);
      return createEngineClient(worker);
    }, { timeoutMs: 80, onRestart: (reason) => restarts.push(reason) });

    await expect(client.call('open', '{"hung":true}')).rejects.toThrow(/timed out after 80 ms/i);

    expect(workers).toHaveLength(2);
    expect(workers[0].terminated).toBe(true);
    expect(workers[1].terminated).toBe(false);
    expect(restarts).toHaveLength(1);
    // The replacement worker must not automatically retry the hung definition.
    expect(workers[1].seenCalls).toEqual([]);

    // A fresh valid definition works immediately on the replacement worker.
    const opened = await client.call('open', coatRailSource);
    expect(opened.ok).toBe(true);
    client.dispose();
  });

  it('remembers opened definitions and lazily reopens them on flex after a worker crash', async () => {
    const workers: FakeEngineWorker[] = [];
    const client = supervise(() => {
      const worker = new FakeEngineWorker();
      workers.push(worker);
      return createEngineClient(worker);
    }, { timeoutMs: 10_000 });

    const opened = await client.call('open', basinSource);
    if (!opened.ok) throw new Error('expected washbasin-station to open');
    const values = bakedValues(basin, {});

    const beforeCrash = await client.call('flex', opened.product.digest, values);
    expect(beforeCrash.ok).toBe(true);
    expect(workers).toHaveLength(1);

    // Crash worker #1 during a flex call.
    workers[0].crashOnCall = 'flex';
    await expect(client.call('flex', opened.product.digest, values)).rejects.toThrow(/worker restarted/i);

    expect(workers).toHaveLength(2);
    expect(workers[0].terminated).toBe(true);
    // The fresh worker does NOT eagerly replay anything until a new call arrives.
    expect(workers[1].seenCalls).toEqual([]);

    // A new flex with only the digest lazily reopens the canonical definition and succeeds.
    const afterCrash = await client.call('flex', opened.product.digest, values);
    if (!beforeCrash.ok || !afterCrash.ok) throw new Error('expected flex to succeed');
    expect(afterCrash.sourceHash).toBe(beforeCrash.sourceHash);
    expect(workers[1].seenCalls).toEqual(['open', 'flex']);

    // A second flex on the same healthy worker does not reopen again.
    const again = await client.call('flex', opened.product.digest, values);
    expect(again.ok).toBe(true);
    expect(workers[1].seenCalls).toEqual(['open', 'flex', 'flex']);
    client.dispose();
  });

  it('coalesces concurrent flex calls into a single reopen after a restart', async () => {
    const workers: FakeEngineWorker[] = [];
    const client = supervise(() => {
      const worker = new FakeEngineWorker();
      workers.push(worker);
      return createEngineClient(worker);
    }, { timeoutMs: 60 });

    const opened = await client.call('open', coatRailSource);
    if (!opened.ok) throw new Error('expected coat-rail to open');
    const values = { wood: { ref: 'material-wood' }, metal: { ref: 'material-metal' } };

    // Hang worker #1 during flex so the supervisor terminates and replaces it.
    workers[0].hangCalls.add('flex');
    await expect(client.call('flex', opened.product.digest, values)).rejects.toThrow(/timed out/i);

    const replacement = workers[1];
    expect(workers[0].terminated).toBe(true);
    expect(replacement.seenCalls).toEqual([]);

    const [first, second] = await Promise.all([
      client.call('flex', opened.product.digest, { ...values, pegs: 4 }),
      client.call('flex', opened.product.digest, { ...values, pegs: 6 }),
    ]);
    expect(first.ok).toBe(true);
    expect(second.ok).toBe(true);
    expect(replacement.seenCalls.filter((name) => name === 'open')).toHaveLength(1);
    expect(replacement.seenCalls.filter((name) => name === 'flex')).toHaveLength(2);
    client.dispose();
  });

  it('restarts after a hung flex without retrying it, while another opened definition still flexes', async () => {
    const workers: FakeEngineWorker[] = [];
    const client = supervise(() => {
      const worker = new FakeEngineWorker();
      workers.push(worker);
      return createEngineClient(worker);
    }, { timeoutMs: 80 });

    const openedBasin = await client.call('open', basinSource);
    const openedRail = await client.call('open', coatRailSource);
    if (!openedBasin.ok || !openedRail.ok) throw new Error('expected both definitions to open');

    workers[0].hangCalls.add('flex');
    await expect(client.call('flex', openedBasin.product.digest, bakedValues(basin, {}))).rejects.toThrow(/timed out/i);

    expect(workers).toHaveLength(2);
    expect(workers[1].seenCalls).toEqual([]);

    const railFlex = await client.call('flex', openedRail.product.digest, { wood: { ref: 'material-wood' }, metal: { ref: 'material-metal' } });
    expect(railFlex.ok).toBe(true);
    expect(workers[1].seenCalls).toEqual(['open', 'flex']);
    client.dispose();
  });

  it('does not treat a valid definition refusal or load error as a worker crash', async () => {
    const workers: FakeEngineWorker[] = [];
    const client = supervise(() => {
      const worker = new FakeEngineWorker();
      workers.push(worker);
      return createEngineClient(worker);
    }, { timeoutMs: 10_000 });

    const invalid = await client.call('open', '{ broken json');
    expect(invalid.ok).toBe(false);
    expect(workers).toHaveLength(1);
    expect(workers[0].terminated).toBe(false);

    const opened = await client.call('open', basinSource);
    if (!opened.ok) throw new Error('expected basin to open');
    const refused = await client.call('flex', opened.product.digest, bakedValues(basin, { bowls: 2 }));
    expect(refused.ok).toBe(false);
    expect(workers).toHaveLength(1);
    expect(workers[0].terminated).toBe(false);
    client.dispose();
  });

  it('gives a slow start its time, then holds the call to the deadline, and stops cleanly on dispose', async () => {
    const disposed = vi.fn();
    let starts = 0;
    let becomeReady: (info: EngineInfo) => void = () => {};
    const client = supervise((): EngineClient => {
      starts += 1;
      if (starts === 1) {
        return {
          ready: new Promise((resolve) => { becomeReady = resolve; }),
          call: <K extends EngineCall>() => new Promise<EngineReply<K>>(() => {}),
          dispose: disposed,
        };
      }
      return testClient(realEngine);
    }, { timeoutMs: 50 });

    const opening = client.call('open', coatRailSource);
    const outcome = opening.then(() => 'answered', (error: unknown) => String(error));
    // Three deadlines pass while the worker still downloads its modules.
    await new Promise((resolve) => { setTimeout(resolve, 150); });
    expect(starts).toBe(1);
    expect(disposed).not.toHaveBeenCalled();

    becomeReady({ milliseconds: 150, evaluator: 'test' });
    expect(await outcome).toMatch(/timed out after 50 ms/i);
    expect(disposed).toHaveBeenCalledTimes(1);
    expect(starts).toBe(2);

    const recovered = await client.call('open', coatRailSource);
    expect(recovered.ok && recovered.product.digest).toBe(openText(realEngine, coatRailSource).digest);

    client.dispose();
    await expect(client.call('open', coatRailSource)).rejects.toThrow(/disposed/i);
    expect(starts).toBe(2);
  });
});
