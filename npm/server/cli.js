#!/usr/bin/env node
/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// The command of the package: `ifcx-param conformance` runs the conformance suite (../conformance/run.js).
// Without it, the standalone MCP server over stdio: one JSON-RPC message a line on stdin and stdout, and
// notes for the operator on stderr. It opens no connection and writes no file; it reads this
// package and, once at start, the directory --bundle names.
import { once } from 'node:events';
import { readFileSync } from 'node:fs';
import { parseArgs } from 'node:util';

import { INSTRUCTIONS, createTools } from '../tools/index.js';
import { readBundle } from './bundle.js';
import { Evaluator } from './evaluator.js';
import { lines } from './lines.js';
import { Server } from './mcp.js';

const USAGE = `Usage: ifcx-param [--bundle <directory>] [--time-limit <seconds>]
       ifcx-param conformance [--help | ...]

An MCP server over stdio with read-only tools for IFCX parametric definitions.

  --bundle <directory>  read the definitions, data packages and meshes a document may pin from
                        the .json files directly in this directory, once at start
  --time-limit <seconds>
                        stop a tool call that takes longer (default 30, at most 86400)
  --version             print the version
  --help                print this text

ifcx-param conformance runs the conformance suite of the specification instead.
`;

const log = (line) => process.stderr.write(`ifcx-param-mcp: ${line}\n`);

function stop(message) {
  log(message);
  process.exit(2);
}

function options() {
  try {
    return parseArgs({
      options: { bundle: { type: 'string' }, 'time-limit': { type: 'string', default: '30' }, version: { type: 'boolean' }, help: { type: 'boolean' } },
    }).values;
  } catch (e) {
    return stop(e.message);
  }
}

function bundleAt(dir) {
  // Resolved as a path, an empty name would be the working directory.
  if (dir === '') return stop('--bundle needs a directory');
  try {
    return dir === undefined ? [] : readBundle(dir);
  } catch (e) {
    return stop(`cannot read the bundle directory: ${e.message}`);
  }
}

/** The time limit of a call in milliseconds, from `text` in seconds. */
function limitOf(text) {
  const ms = /^\d+(\.\d+)?$/.test(text) ? Number(text) * 1000 : NaN;
  // A timer has whole milliseconds and takes a delay below one as one.
  return ms >= 1 && ms <= 86_400_000 ? Math.round(ms) : stop('--time-limit needs a number of seconds from 0.001 to 86400');
}

/** A server over the tools, which run in a thread with the bundle in `dir` for at most `limitMs`. */
function serverOver(dir, limitMs, info) {
  const data = {
    bundle: bundleAt(dir),
    // Compiled here once, so a wasm that is missing stops the start and a new thread starts fast.
    wasm: new WebAssembly.Module(readFileSync(new URL('../pkg/ifcx_param_wasm_bg.wasm', import.meta.url))),
  };
  const evaluator = new Evaluator(new URL('./worker.js', import.meta.url), data, limitMs, log);
  // Without an evaluator the tools can be listed, not called.
  const tools = createTools().map(({ name, description, inputSchema }) => (
    { name, description, inputSchema, call: (_, request) => evaluator.call(name, request) }));
  return new Server(tools, info, INSTRUCTIONS, log);
}

async function main() {
  const { bundle: dir, 'time-limit': limit, version, help } = options();
  const info = { name: 'ifcx-param-mcp', version: JSON.parse(readFileSync(new URL('../package.json', import.meta.url), 'utf8')).version };
  if (help || version) {
    process.stdout.write(help ? USAGE : `${info.version}\n`);
    return;
  }
  const server = serverOver(dir, limitOf(limit), info);

  // The client is gone.
  process.stdout.on('error', () => process.exit(0));
  for await (const line of lines(process.stdin)) {
    const response = await server.answer(line);
    if (response && !process.stdout.write(`${response}\n`)) await once(process.stdout, 'drain');
  }
}

if (process.argv[2] === 'conformance') {
  const { main: conformance } = await import('../conformance/run.js');
  process.exitCode = conformance(process.argv.slice(3));
} else {
  await main();
}
