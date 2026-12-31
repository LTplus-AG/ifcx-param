/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

/**
 * Supervises an `EngineClient` across worker timeouts and crashes. When a call takes too long or the worker dies,
 * the stuck worker is terminated, the call rejects with a clear message, and a fresh worker starts in its place.
 * Opened definitions are remembered by digest and lazily reopened on the fresh worker when a later `flex` needs them;
 * a definition or call that hung is never retried on its own.
 */

import type { EngineClient, EngineInfo } from './client.js';
import type { EngineCall, EngineCalls, EngineReply } from './types.js';

export interface SuperviseOptions {
  /** Deadline of a call in milliseconds, counted once the worker is ready. A longer call restarts the worker. Default: 15_000. */
  timeoutMs?: number;
  /** Maximum number of opened canonical definitions kept for lazy reopen after a restart. Default: 32. */
  rememberLimit?: number;
  /** Called whenever a dead or timed-out worker is replaced with a fresh one. */
  onRestart?: (reason: Error) => void;
}

const DEFAULT_TIMEOUT_MS = 15_000;
const DEFAULT_REMEMBER_LIMIT = 32;
/** Largest delay `setTimeout` accepts on a 32-bit signed timer without wrapping to 1 ms. */
const MAX_TIMER_MS = 0x7fff_ffff;

interface Generation {
  readonly id: number;
  readonly client: EngineClient;
  readonly opened: Set<string>;
  readonly opening: Map<string, Promise<void>>;
  readonly waiters: Set<(reason: Error) => void>;
  dead: boolean;
}

function toError(value: unknown): Error {
  return value instanceof Error ? value : new Error(String(value));
}

function clampTimeout(ms: number | undefined): number {
  const value = ms ?? DEFAULT_TIMEOUT_MS;
  if (!Number.isFinite(value) || value <= 0) return 0;
  return Math.min(Math.floor(value), MAX_TIMER_MS);
}

/**
 * Drop-in supervisor for `EngineClient` (and `pageEngines()`).
 * Terminates hung or crashed workers, restarts cleanly, and lazily reopens previously opened definitions on `flex`.
 */
export function supervise(start: () => EngineClient, options: SuperviseOptions = {}): EngineClient {
  const timeoutMs = clampTimeout(options.timeoutMs);
  const rememberLimit = Math.max(1, options.rememberLimit ?? DEFAULT_REMEMBER_LIMIT);
  const onRestart = options.onRestart;

  /** Canonical JSON of opened definitions, in LRU order (oldest first). */
  const canonicals = new Map<string, string>();
  let nextId = 0;
  let disposed = false;

  const remember = (digest: string, canonical: string): void => {
    canonicals.delete(digest);
    canonicals.set(digest, canonical);
    while (canonicals.size > rememberLimit) {
      const oldest = canonicals.keys().next().value;
      if (oldest === undefined) break;
      canonicals.delete(oldest);
    }
  };

  const disposeQuietly = (client: EngineClient): void => {
    try {
      client.dispose();
    } catch (error) {
      // swallow-ok: terminating an already-crashed worker must not block replacement or rejection
      void error;
    }
  };

  const spawn = (): Generation => {
    const client = start();
    const gen: Generation = {
      id: ++nextId,
      client,
      opened: new Set(),
      opening: new Map(),
      waiters: new Set(),
      dead: false,
    };
    // Prevent unhandled rejections if the worker fails during startup before a caller awaits `ready`.
    client.ready.catch((error: unknown) => {
      if (!gen.dead && !disposed) {
        gen.dead = true;
        const reason = new Error(`Evaluation worker failed to start: ${toError(error).message}`);
        notifyWaiters(gen, reason);
        disposeQuietly(gen.client);
      }
    });
    return gen;
  };

  const notifyWaiters = (gen: Generation, reason: Error): void => {
    const pending = [...gen.waiters];
    gen.waiters.clear();
    for (const reject of pending) reject(reason);
  };

  /** The worker starts with the first call, or when someone waits for it. */
  let current: Generation | undefined;

  const ensureAlive = (): Generation => {
    if (disposed) throw new Error('Evaluation engine is disposed');
    if (!current || current.dead) current = spawn();
    return current;
  };

  const recycle = (gen: Generation, reason: Error): void => {
    if (gen.dead) return;
    gen.dead = true;
    notifyWaiters(gen, reason);
    disposeQuietly(gen.client);
    if (current === gen) current = undefined;
    if (!disposed) {
      onRestart?.(reason);
      try {
        current = spawn();
      } catch (error) {
        // swallow-ok: next call will attempt to spawn or surface the start error
        void error;
      }
    }
  };

  /** Runs `work` on `gen` guarded by the generation's liveness and the configured timeout. */
  const runGuarded = <T>(gen: Generation, work: () => Promise<T>): Promise<T> => new Promise<T>((resolve, reject) => {
    if (disposed) {
      reject(new Error('Evaluation engine is disposed'));
      return;
    }
    if (gen.dead) {
      reject(new Error('Evaluation worker died before the call ran'));
      return;
    }
    let settled = false;
    let timer: ReturnType<typeof setTimeout> | undefined;

    const cleanup = (): void => {
      if (timer !== undefined) clearTimeout(timer);
      timer = undefined;
      gen.waiters.delete(onDeath);
    };

    const finishResolve = (value: T): void => {
      if (settled) return;
      settled = true;
      cleanup();
      resolve(value);
    };

    const finishReject = (error: Error): void => {
      if (settled) return;
      settled = true;
      cleanup();
      reject(error);
    };

    const onDeath = (reason: Error): void => {
      finishReject(reason);
    };

    gen.waiters.add(onDeath);

    // A slow connection is not a hang: the deadline counts from the worker being ready, and a worker that never
    // starts is the client's own limit, which rejects `work`.
    if (timeoutMs > 0) {
      gen.client.ready.then(() => {
        if (settled) return;
        timer = setTimeout(() => {
          const reason = new Error(`Evaluation timed out after ${timeoutMs} ms; worker restarted`);
          recycle(gen, reason);
          finishReject(reason);
        }, timeoutMs);
      }, () => undefined);
    }

    work().then(
      (value) => finishResolve(value),
      (error: unknown) => {
        if (settled) return;
        const cause = toError(error);
        if (disposed) {
          finishReject(new Error('Evaluation engine is disposed'));
          return;
        }
        const reason = gen.dead
          ? cause
          : new Error(`Evaluation worker failed (${cause.message}); worker restarted`);
        recycle(gen, reason);
        finishReject(reason);
      },
    );
  });

  /** Ensures `digest` is open on `gen`, coalescing concurrent reopens for the same digest. */
  const ensureOpened = (gen: Generation, digest: string): Promise<void> => {
    if (gen.opened.has(digest)) return Promise.resolve();
    const canonical = canonicals.get(digest);
    if (canonical === undefined) return Promise.resolve();
    const inflight = gen.opening.get(digest);
    if (inflight) return inflight;

    const reopened = (async () => {
      const result = await gen.client.call('open', canonical);
      if (!result.ok) {
        const detail = result.check.messages[0]?.message ?? 'The reopened definition did not load';
        throw new Error(`Could not reopen definition ${digest}: ${detail}`);
      }
      if (!gen.dead) {
        gen.opened.add(digest);
        gen.opened.add(result.product.digest);
        remember(result.product.digest, result.product.canonical);
      }
    })();

    gen.opening.set(digest, reopened);
    const clear = () => {
      if (gen.opening.get(digest) === reopened) gen.opening.delete(digest);
    };
    reopened.then(clear, clear);
    return reopened;
  };

  const call = <K extends EngineCall>(name: K, ...args: Parameters<EngineCalls[K]>): Promise<EngineReply<K>> => {
    if (disposed) return Promise.reject(new Error('Evaluation engine is disposed'));
    let gen: Generation;
    try {
      gen = ensureAlive();
    } catch (error) {
      return Promise.reject(toError(error));
    }
    return runGuarded<EngineReply<K>>(gen, async (): Promise<EngineReply<K>> => {
      if (name === 'flex') {
        const [digest] = args as Parameters<EngineCalls['flex']>;
        await ensureOpened(gen, digest);
      }
      const reply: EngineReply<K> = await gen.client.call(name, ...args);
      if (!gen.dead) {
        if (name === 'open') {
          const opened = reply as EngineReply<'open'>;
          if (opened.ok) {
            remember(opened.product.digest, opened.product.canonical);
            gen.opened.add(opened.product.digest);
          }
        } else if (name === 'seal') {
          const [digest, canonical] = args as Parameters<EngineCalls['seal']>;
          const sealed = reply as EngineReply<'seal'>;
          if (sealed.ok) remember(digest, canonical);
        }
      }
      return reply;
    });
  };

  return {
    get ready(): Promise<EngineInfo> {
      if (disposed) return Promise.reject(new Error('Evaluation engine is disposed'));
      return ensureAlive().client.ready;
    },
    call,
    dispose(): void {
      if (disposed) return;
      disposed = true;
      const gen = current;
      current = undefined;
      if (gen && !gen.dead) {
        gen.dead = true;
        notifyWaiters(gen, new Error('Evaluation engine is disposed'));
        disposeQuietly(gen.client);
      }
    },
  };
}
