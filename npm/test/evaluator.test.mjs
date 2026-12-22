/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// How the server's evaluator thread is stopped and replaced, with a stand-in for worker.js whose
// tools loop, trap and end their thread. The clock is a mock, so no test depends on the speed of
// the machine. Needs no build.
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { setImmediate } from 'node:timers/promises';

import { Evaluator } from '../server/evaluator.js';
import { Server } from '../server/mcp.js';

const THREAD = new URL(`data:text/javascript,${encodeURIComponent(`
  import { parentPort, workerData } from 'node:worker_threads';
  const { running, threads, trap, casesMs, skipped = [] } = workerData;
  Atomics.add(threads, 0, 1);
  let calls = 0;
  const tools = {
    count: (args) => ({ ok: true, thread: Atomics.load(threads, 0), calls: ++calls, ...(args && { args }) }),
    casesMs: () => ({ ok: true, casesMs }),
    spin: () => { Atomics.store(running, 0, 1); for (;;); },
    trap: () => new WebAssembly.Instance(trap).exports.trap(),
    leave: () => process.exit(3),
  };
  parentPort.on('message', ({ name, request }) => {
    let answer;
    try {
      answer = { result: JSON.stringify(tools[name](JSON.parse(request).params.arguments)) };
    } catch (e) {
      answer = { error: String(e.stack) };
    }
    parentPort.postMessage({ ...answer, skipped });
  });
  parentPort.postMessage('ready');
`)}`);
// (module (func (export "trap") unreachable))
const TRAP = new WebAssembly.Module(Uint8Array.from([0, 97, 115, 109, 1, 0, 0, 0, 1, 4, 1, 96, 0, 0, 3, 2, 1, 0, 7, 8, 1, 4, 116, 114, 97, 112, 0, 0, 10, 5, 1, 3, 0, 0, 11]));

/** A server over the stand-in with a limit of `limitMs` on a clock that only `tick` moves. */
function start({ mock }, data = {}, limitMs = 30_000) {
  mock.timers.enable({ apis: ['setTimeout'] });
  const running = new Int32Array(new SharedArrayBuffer(4));
  const threads = new Int32Array(new SharedArrayBuffer(4));
  const logged = [];
  const log = (line) => logged.push(line);
  const evaluator = new Evaluator(THREAD, { running, threads, trap: TRAP, ...data }, limitMs, log);
  const tools = ['count', 'casesMs', 'spin', 'trap', 'leave'].map((name) => ({ name, call: (_, request) => evaluator.call(name, request) }));
  const server = new Server(tools, {}, '', log);
  let id = 0;
  const ask = async (method, params) => JSON.parse(await server.answer({ text: JSON.stringify({ jsonrpc: '2.0', id: ++id, method, params }) }));
  return {
    logged, ask,
    call: (name, args) => ask('tools/call', { name, arguments: args }),
    tick: (ms) => mock.timers.tick(ms),
    /** Resolves once the thread is in its endless loop, by when the limit of that call counts. */
    async spinning() {
      while (!Atomics.load(running, 0)) await setImmediate();
      Atomics.store(running, 0, 0);
    },
    initialize: () => ask('initialize', { protocolVersion: '2025-11-25' }),
  };
}

const content = ({ result }) => result.structuredContent;

test('a call past the time limit is stopped with an error, and the next call is answered', async (t) => {
  const s = start(t);
  await s.initialize();
  assert.deepEqual(content(await s.call('count')), { ok: true, thread: 1, calls: 1 });
  // Twice: a thread started after a stop is stopped in turn.
  for (const thread of [2, 3]) {
    let done = false;
    const stopped = s.call('spin').finally(() => { done = true; });
    await s.spinning();
    s.tick(29_999);
    for (let i = 0; i < 10; i++) await setImmediate();
    assert.equal(done, false);
    s.tick(1);
    const { result } = await stopped;
    assert.equal(result.isError, true);
    assert.equal(result.structuredContent.ok, false);
    assert.deepEqual(result.structuredContent.problems.map((p) => p.path), ['']);
    assert.match(result.structuredContent.problems[0].message, /^spin did not finish within 30 s and was stopped\. .*--time-limit/);
    assert.deepEqual(JSON.parse(result.content[0].text), result.structuredContent);
    assert.deepEqual((await s.ask('ping')).result, {});
    assert.deepEqual(content(await s.call('count')), { ok: true, thread, calls: 1 });
  }
  assert.deepEqual(s.logged, []);
});

test('the limit is that of one call, and calls in time share a thread', async (t) => {
  const s = start(t);
  await s.initialize();
  for (const calls of [1, 2, 3]) {
    assert.deepEqual(content(await s.call('count', { calls: 0 })), { ok: true, thread: 1, calls, args: { calls: 0 } });
    // No limit of a call that ended is left to run out on the next one.
    s.tick(29_999);
  }
});

test('flex cases get two thirds of the limit, at most 120 s', async (t) => {
  for (const [limitMs, casesMs] of [[30_000, 20_000], [180_000, 120_000], [86_400_000, 120_000]]) {
    const s = start(t, {}, limitMs);
    await s.initialize();
    assert.deepEqual(content(await s.call('casesMs')), { ok: true, casesMs });
    t.mock.timers.reset();
  }
});

test('a trap and a thread that ends are internal errors of one call', async (t) => {
  const s = start(t);
  await s.initialize();
  for (const [name, note] of [['trap', /RuntimeError: unreachable/], ['leave', /ended with code 3/]]) {
    assert.deepEqual((await s.call(name)).error, { code: -32603, message: 'Internal error' });
    assert.match(s.logged.pop(), note);
    assert.equal(content(await s.call('count')).calls, 1);
  }
  assert.deepEqual(s.logged, []);
});

test('files left out of the bundle are noted once, whatever thread reads them', async (t) => {
  const s = start(t, { skipped: [{ name: 'a\n.json', message: 'it is no file' }] });
  await s.initialize();
  await s.call('count');
  await s.call('trap');
  await s.call('count');
  assert.deepEqual(s.logged.filter((l) => l.startsWith('left out')), ['left out "a\\n.json" of the bundle: "it is no file"']);
});
