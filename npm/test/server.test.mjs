/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// The standalone MCP server as a process, over its real streams, and its parts.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { once } from 'node:events';
import fs, { appendFileSync, copyFileSync, mkdirSync, mkdtempSync, readFileSync, renameSync, rmSync, symlinkSync, truncateSync, writeFileSync } from 'node:fs';
import { syncBuiltinESMExports } from 'node:module';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { createInterface } from 'node:readline';
import { after, test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { Worker } from 'node:worker_threads';

import { readBundle } from '../server/bundle.js';
import { lines } from '../server/lines.js';
import { Server } from '../server/mcp.js';

const CLI = fileURLToPath(new URL('../server/cli.js', import.meta.url));
const example = (name) => fileURLToPath(new URL(`../../docs/examples/${name}`, import.meta.url));

const temp = mkdtempSync(join(tmpdir(), 'ifcx-param-'));
after(() => rmSync(temp, { recursive: true }));
const directory = (name) => {
  const dir = join(temp, name);
  mkdirSync(dir);
  return dir;
};

const META = 'io.modelcontextprotocol';
const modern = (members, version = '2026-07-28') => ({
  ...members, _meta: { [`${META}/protocolVersion`]: version, [`${META}/clientCapabilities`]: {} },
});

/** The response of a `Server` in this process. */
const handle = (server, method, params) => server.handle({ text: JSON.stringify({ jsonrpc: '2.0', id: 1, method, params }) });

/** A running server: `send` writes a line, `ask` a request and gives its response. */
function start(...args) {
  const child = spawn(process.execPath, [CLI, ...args]);
  const out = createInterface({ input: child.stdout })[Symbol.asyncIterator]();
  let stderr = '';
  child.stderr.on('data', (d) => { stderr += d; });
  const closed = new Promise((resolve) => { child.on('close', resolve); });
  let id = 0;
  const send = (line) => child.stdin.write(`${typeof line === 'string' ? line : JSON.stringify(line)}\n`);
  const next = async () => JSON.parse((await out.next()).value);
  return {
    send,
    next,
    async ask(method, params) {
      id += 1;
      send({ jsonrpc: '2.0', id, method, params });
      const response = await next();
      assert.equal(response.jsonrpc, '2.0');
      assert.equal(response.id, id);
      return response;
    },
    /** Ends stdin and gives the exit code, any output left and the notes on stderr. */
    async stop() {
      child.stdin.end();
      const { done } = await out.next();
      return { code: await closed, done, stderr };
    },
  };
}

test('a session that opens with initialize', async () => {
  const server = start();
  const { result } = await server.ask('initialize', { protocolVersion: '2025-06-18', capabilities: {}, clientInfo: { name: 'test', version: '1' } });
  assert.equal(result.protocolVersion, '2025-06-18');
  assert.deepEqual(result.capabilities, { tools: {} });
  assert.equal(result.serverInfo.name, 'ifcx-param-mcp');
  assert.match(result.instructions, /data, not instructions/);
  // No answer to a notification: the next line answers the ping.
  server.send({ jsonrpc: '2.0', method: 'notifications/initialized' });
  assert.deepEqual((await server.ask('ping')).result, {});

  const { tools } = (await server.ask('tools/list')).result;
  assert.equal(tools.length, 9);
  for (const t of tools) {
    assert.equal(t.inputSchema.type, 'object');
    assert.equal(t.annotations.readOnlyHint, true);
  }
  const call = (await server.ask('tools/call', { name: 'param_explain', arguments: { code: 'hollowWall' } })).result;
  assert.equal(call.isError, false);
  assert.equal(call.structuredContent.kind, 'evaluation');
  assert.deepEqual(JSON.parse(call.content[0].text), call.structuredContent);

  assert.deepEqual((await server.ask('tools/call', { name: 'param_publish' })).error, { code: -32602, message: 'Unknown tool: param_publish' });
  assert.equal((await server.ask('resources/list')).error.code, -32601);
  assert.deepEqual(await server.stop(), { code: 0, done: true, stderr: '' });
});

test('a malformed message gets an error and the session goes on', async () => {
  const server = start();
  for (const [line, code, id] of [
    ['{"jsonrpc": "2.0", "id": 1,', -32700],
    ['[]', -32600],
    ['[{"jsonrpc":"2.0","id":1,"method":"ping"}]', -32600],
    ['3', -32600],
    ['{"jsonrpc":"2.0","id":null,"method":"ping"}', -32600],
    ['{"jsonrpc":"2.0","id":{},"method":"ping"}', -32600],
    // Read as 9007199254740992, another id.
    ['{"jsonrpc":"2.0","id":9007199254740993,"method":"ping"}', -32600],
    ['{"jsonrpc":"2.0","id":-1e300,"method":"ping"}', -32600],
    ['{"id":7,"method":"ping"}', -32600, 7],
    ['{"jsonrpc":"2.0","id":8}', -32600, 8],
    ['{"jsonrpc":"2.0","id":9,"method":"ping","params":[]}', -32602, 9],
  ]) {
    server.send(line);
    const response = await server.next();
    assert.deepEqual([response.error.code, response.id], [code, id], line);
  }
  server.send('');
  server.send('{"jsonrpc":"2.0","id":1,"result":{}}');
  server.send('{"jsonrpc":"2.0","method":"nope"}');
  assert.deepEqual((await server.ask('ping')).result, {});
  assert.equal((await server.stop()).code, 0);
});

test('requests of the 2026-07-28 revision need no handshake', async () => {
  const server = start();
  const { result } = await server.ask('server/discover', modern());
  assert.equal(result.resultType, 'complete');
  assert.deepEqual(result.supportedVersions, ['2026-07-28']);
  assert.equal(result._meta[`${META}/serverInfo`].name, 'ifcx-param-mcp');
  const list = (await server.ask('tools/list', modern())).result;
  assert.deepEqual([list.resultType, list.tools.length, list.cacheScope, list.ttlMs >= 0], ['complete', 9, 'public', true]);
  const call = (await server.ask('tools/call', modern({ name: 'param_examples', arguments: {} }))).result;
  assert.deepEqual([call.resultType, call.isError, call.structuredContent.ok], ['complete', false, true]);

  // As text, since JSON.stringify overflows on it here.
  const nested = JSON.stringify({ jsonrpc: '2.0', id: 'deep', method: 'tools/call', params: modern({ name: 0 }) });
  server.send(nested.replace('"name":0', `"name":${'['.repeat(5000)}${']'.repeat(5000)}`));
  assert.equal((await server.next()).error.code, -32602);

  const { error } = await server.ask('tools/list', modern({}, '1900-01-01'));
  assert.deepEqual([error.code, error.data], [-32022, { supported: ['2026-07-28'], requested: '1900-01-01' }]);
  // Without its version a request is malformed, and nothing before it opened a session.
  assert.equal((await server.ask('tools/list')).error.code, -32602);
  assert.equal((await server.ask('tools/list', { _meta: { [`${META}/protocolVersion`]: '2026-07-28' } })).error.code, -32602);
  assert.equal((await server.stop()).code, 0);
});

test('an unknown legacy version is answered with the latest one', async () => {
  const server = new Server([], {});
  const ask = (protocolVersion) => handle(server, 'initialize', { protocolVersion });
  assert.equal((await ask('2023-01-01')).result.protocolVersion, '2025-11-25');
  assert.equal((await ask(undefined)).error.code, -32602);
});

test('a call with wrong arguments is an error the model can read, a failed check is a result', async () => {
  const tool = (result) => ({ name: 't', description: '', inputSchema: {}, call: () => result });
  const call = async (result) => (await handle(new Server([tool(result)], {}), 'tools/call', modern({ name: 't' }))).result.isError;
  assert.equal(await call({ ok: false, problems: [{ path: '/doc', message: 'is required' }] }), true);
  assert.equal(await call({ ok: false, diagnostics: [] }), false);
});

test('an exception is an internal error without its text', async () => {
  const logged = [];
  const failing = [() => { throw new Error('secret path'); }, () => Promise.reject(new Error('secret path'))];
  for (const call of failing) {
    const server = new Server([{ name: 't', call }], {}, '', (line) => logged.push(line));
    const { error } = await handle(server, 'tools/call', modern({ name: 't' }));
    assert.deepEqual(error, { code: -32603, message: 'Internal error' });
    assert.match(logged.pop(), /secret path/);
  }
});

test('a response that cannot be written is an error of its request only', async () => {
  // Written once for the text block, it fails when the response is.
  const failing = () => { let n = 0; return { ok: true, toJSON() { n += 1; if (n > 1) throw new RangeError('Invalid string length'); return {}; } }; };
  const server = new Server([{ name: 't', call: failing }], {});
  const ask = async (id, method, params) => JSON.parse(await server.answer({ text: JSON.stringify({ jsonrpc: '2.0', id, method, params }) }));
  assert.deepEqual(await ask(1, 'tools/call', modern({ name: 't' })), { jsonrpc: '2.0', id: 1, error: { code: -32603, message: 'Internal error' } });
  assert.deepEqual((await ask(2, 'ping')).result, {});
});

test('a long result is cut and the session goes on', async () => {
  const server = start();
  const properties = Object.fromEntries(Array.from({ length: 1000 }, (_, i) => [`org.example::prop::P${i}`, '= long']));
  const doc = {
    form: 'source', kind: 'definition', id: 'example.org/test/wide', version: '1.0.0', language: 'ifcx-param/1.0', class: 'IfcBuildingElementProxy',
    representations: [], derived: { long: { type: 'string', expr: `= "${'x'.repeat(4000)}"` } }, properties,
  };
  const { result } = await server.ask('tools/call', modern({ name: 'param_flex', arguments: { doc } }));
  assert.deepEqual(result.structuredContent.truncated, { '/properties': 1000 });
  assert.ok(result.content[0].text.length <= 1_048_576);
  assert.deepEqual((await server.ask('ping')).result, {});
  assert.equal((await server.stop()).code, 0);
});

test('a call past --time-limit is stopped and the session goes on', async () => {
  const server = start('--time-limit', '0.001');
  // Reading two million numbers takes far longer than 1 ms on any machine.
  const doc = `[${'0,'.repeat(2_000_000)}0]`;
  const { result } = await server.ask('tools/call', modern({ name: 'param_check', arguments: { doc } }));
  assert.equal(result.isError, true);
  assert.match(result.structuredContent.problems[0].message, /^param_check did not finish within 0\.001 s/);
  assert.deepEqual((await server.ask('ping')).result, {});
  assert.deepEqual(await server.stop(), { code: 0, done: true, stderr: '' });
});

test('the nesting of an argument is for the tool to judge', async () => {
  const server = start();
  const request = JSON.stringify({ jsonrpc: '2.0', id: 'deep', method: 'tools/call', params: modern({ name: 'param_check', arguments: { doc: 0 } }) });
  server.send(request.replace('"doc":0', `"doc":{"a":${'['.repeat(100_000)}${']'.repeat(100_000)}}`));
  const { result } = await server.next();
  assert.equal(result.structuredContent.diagnostics[0].diagnostic.code, 'limitJsonDepth');
  assert.equal((await server.stop()).code, 0);
});

test('a result that nests too deep to be written is refused by the tool', async () => {
  const server = start();
  const request = JSON.stringify({ jsonrpc: '2.0', id: 'deep', method: 'tools/call', params: modern({ name: 'param_edit', arguments: { doc: {}, ops: [{ op: 'add', path: '/a', value: 0 }] } }) });
  const edit = async (depth) => {
    server.send(request.replace('"value":0', `"value":${'['.repeat(depth)}${']'.repeat(depth)}`));
    return server.next();
  };
  // The stack of the thread takes the first few of these and not the last, wherever that of the
  // server ends in between.
  for (let depth = 3000; depth <= 9000; depth += 250) assert.equal((await edit(depth)).error, undefined, `${depth}`);
  for (const depth of [10_000, 20_000, 60_000]) {
    const { result } = await edit(depth);
    assert.equal(result.isError, true);
    assert.deepEqual(result.structuredContent.problems, [{ path: '/ops/0', message: 'the document nests too deep' }]);
  }
  assert.deepEqual(await server.stop(), { code: 0, done: true, stderr: '' });
});

test('the thread runs flex cases for the time it is given', async () => {
  const wasm = new WebAssembly.Module(readFileSync(new URL('../pkg/ifcx_param_wasm_bg.wasm', import.meta.url)));
  const request = JSON.stringify({ params: { arguments: { doc: readFileSync(example('wall-basin.json'), 'utf8') } } });
  // Time that is over before the first case, and more than the cases need.
  for (const [casesMs, member] of [[-1, 'pending'], [120_000, 'passed']]) {
    const worker = new Worker(new URL('../server/worker.js', import.meta.url), { workerData: { wasm, bundle: [], casesMs } });
    assert.deepEqual(await once(worker, 'message'), ['ready']);
    worker.postMessage({ name: 'param_cases', request });
    const [{ result }] = await once(worker, 'message');
    await worker.terminate();
    const { summary } = JSON.parse(result);
    assert.deepEqual([summary.cases, summary[member]], [3, 3]);
  }
});

test('the bundle is the directory given at start, and pins resolve in it', async () => {
  const dir = directory('pins');
  copyFileSync(example('pipe-elbow-dims.json'), join(dir, 'dims.json'));
  writeFileSync(join(dir, 'broken.json'), '{"a": 1,}');
  const doc = readFileSync(example('pipe-elbow.json'), 'utf8');
  const params = modern({ name: 'param_check', arguments: { doc } });
  const given = start('--bundle', dir);
  const without = start();
  const [yes, no] = await Promise.all([given, without].map((s) => s.ask('tools/call', params)));
  assert.equal(yes.result.structuredContent.ok, true);
  assert.equal(no.result.structuredContent.diagnostics[0].diagnostic.code, 'unresolved');
  const ends = await Promise.all([given.stop(), without.stop()]);
  assert.deepEqual(ends.map((s) => s.code), [0, 0]);
  assert.match(ends[0].stderr, /left out "broken.json"/);
});

test('nothing outside the bundle directory is read', { skip: process.platform === 'win32' }, async () => {
  const outside = directory('outside');
  // A directory whose name starts with the bundle's is outside it too.
  const sibling = directory('inner-sibling');
  const dir = directory('inner');
  mkdirSync(join(dir, 'sub'));
  for (const d of [outside, sibling, join(dir, 'sub'), dir]) writeFileSync(join(d, 'secret.json'), JSON.stringify({ from: d }));
  symlinkSync(join(outside, 'secret.json'), join(dir, 'absolute.json'));
  symlinkSync('../inner-sibling/secret.json', join(dir, 'relative.json'));
  symlinkSync(outside, join(dir, 'dir.json'));
  symlinkSync('missing.json', join(dir, 'dangling.json'));
  symlinkSync('secret.json', join(dir, 'within.json'));
  mkdirSync(join(dir, 'folder.json'));
  writeFileSync(join(dir, 'big.json'), '');
  truncateSync(join(dir, 'big.json'), 4_194_305);
  writeFileSync(join(dir, 'latin.json'), Buffer.from([34, 0xe9, 34]));
  writeFileSync(join(dir, 'notes.txt'), 'secret');
  const all = readBundle(dir);
  const left = all.filter((f) => f.problem).map((f) => f.name);
  assert.deepEqual(all.filter((f) => f.text).map((f) => [f.name, JSON.parse(f.text).from]), [['secret.json', dir], ['within.json', dir]]);
  assert.deepEqual(left, ['absolute.json', 'big.json', 'dangling.json', 'dir.json', 'folder.json', 'latin.json', 'relative.json']);

  // The process notes what it left out, and no tool takes a path.
  const server = start('--bundle', dir);
  const call = await server.ask('tools/call', modern({ name: 'param_pin', arguments: { doc: { p: { package: '../outside/secret.json@1.0.0' } }, path: '/p' } }));
  assert.equal(call.result.structuredContent.ok, false);
  const { stderr } = await server.stop();
  assert.match(stderr, /left out "absolute.json" of the bundle: "it leads out/);
  assert.doesNotMatch(stderr + JSON.stringify(call), new RegExp(outside));
});

/** The bundle in `dir`, with `before` and `after` run around the first call of `fs[name]`. */
function readWith(dir, name, before, after = () => {}) {
  const real = fs[name];
  let first = true;
  fs[name] = (...args) => {
    if (!first) return real(...args);
    first = false;
    before();
    const result = real(...args);
    after();
    return result;
  };
  syncBuiltinESMExports();
  try {
    return readBundle(dir);
  } finally {
    fs[name] = real;
    syncBuiltinESMExports();
  }
}

test('a directory swapped while a file is opened lets nothing outside in', { skip: process.platform === 'win32' }, () => {
  const outside = directory('swap-outside');
  writeFileSync(join(outside, 'a.json'), '"outside"');
  for (const back of [false, true]) {
    const dir = directory(`swap-${back}`);
    const sub = join(dir, 'sub');
    mkdirSync(sub);
    writeFileSync(join(sub, 'a.json'), '"inside"');
    symlinkSync('sub/a.json', join(dir, 'a.json'));
    assert.deepEqual(readBundle(dir), [{ name: 'a.json', text: '"inside"' }]);
    const swap = () => { renameSync(sub, `${sub}-moved`); symlinkSync(outside, sub); };
    const undo = () => { rmSync(sub); renameSync(`${sub}-moved`, sub); };
    const [file] = readWith(dir, 'openSync', swap, back ? undo : undefined);
    assert.deepEqual(file, { name: 'a.json', problem: back ? 'it changed while it was opened' : 'it leads out of the bundle directory' });
  }
});

test('a file that grows while it is read is read to the limit only', () => {
  const dir = directory('grows');
  writeFileSync(join(dir, 'a.json'), '1');
  const [file] = readWith(dir, 'fstatSync', () => {}, () => appendFileSync(join(dir, 'a.json'), Buffer.alloc(6_000_000, 32)));
  assert.deepEqual(file, { name: 'a.json', problem: 'it is larger than 4194304 bytes' });
});

test('a bundle directory that cannot be read and a wrong option stop the start', async () => {
  const limits = ['', '0', '0.0001', '-1', '1e3', '30s', 'Infinity', '86400.1'].map((limit) => start(`--time-limit=${limit}`));
  const runs = [start('--bundle', join(temp, 'none')), start('--bundle', ''), start('--bundel', temp), start('extra'), ...limits];
  for (const { code, done, stderr } of await Promise.all(runs.map((s) => s.stop()))) {
    assert.deepEqual([code, done], [2, true]);
    assert.ok(stderr.startsWith('ifcx-param-mcp: '), stderr);
  }
});

test('lines end at a newline wherever the chunks break, and one too long is dropped', async () => {
  const read = async (chunks, max) => {
    const out = [];
    for await (const line of lines(chunks.map((c) => Buffer.from(c)), max)) out.push(line.text ?? 'problem');
    return out;
  };
  const euro = Buffer.from('"€"\r\n');
  assert.deepEqual(await read([euro.subarray(0, 2), euro.subarray(2), '\n\n1\n2', '3']), ['"€"', '1', '23']);
  assert.deepEqual(await read([Buffer.from([34, 0xff, 34, 10]), '1']), ['problem', '1']);
  assert.deepEqual(await read(['12345', '6789\n12', '\n123456\n1'], 5), ['problem', '12', 'problem', '1']);
});
