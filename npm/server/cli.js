#!/usr/bin/env node
/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// The standalone MCP server over stdio: one JSON-RPC message a line on stdin and stdout, and
// notes for the operator on stderr. It opens no connection and writes no file; it reads this
// package and, once at start, the directory --bundle names.
import { once } from 'node:events';
import { readFileSync } from 'node:fs';
import { parseArgs } from 'node:util';

import * as evaluator from '../index.js';
import { INSTRUCTIONS, createTools } from '../tools/index.js';
import { readBundle } from './bundle.js';
import { lines } from './lines.js';
import { Server } from './mcp.js';

const USAGE = `Usage: ifcx-param-mcp [--bundle <directory>]

An MCP server over stdio with read-only tools for IFCX parametric definitions.

  --bundle <directory>  read the definitions, data packages and meshes a document may pin from
                        the .json files directly in this directory, once at start
  --version             print the version
  --help                print this text
`;

const log = (line) => process.stderr.write(`ifcx-param-mcp: ${line}\n`);

function stop(message) {
  log(message);
  process.exit(2);
}

function options() {
  try {
    return parseArgs({ options: { bundle: { type: 'string' }, version: { type: 'boolean' }, help: { type: 'boolean' } } }).values;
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

/** A server over the tools and the bundle in `dir`, whose texts only the tools then hold. */
function serverOver(dir, info) {
  const bundle = bundleAt(dir);
  evaluator.initSync(readFileSync(new URL('../pkg/ifcx_param_wasm_bg.wasm', import.meta.url)));
  // JSON.stringify: a file name may hold control characters, and a message text of the file.
  const skipped = ({ name, message }) => log(`left out ${JSON.stringify(name)} of the bundle: ${JSON.stringify(message)}`);
  return new Server(createTools(evaluator, { bundle, skipped }), info, INSTRUCTIONS, log);
}

async function main() {
  const { bundle: dir, version, help } = options();
  const info = { name: 'ifcx-param-mcp', version: JSON.parse(readFileSync(new URL('../package.json', import.meta.url), 'utf8')).version };
  if (help || version) {
    process.stdout.write(help ? USAGE : `${info.version}\n`);
    return;
  }
  const server = serverOver(dir, info);

  // The client is gone.
  process.stdout.on('error', () => process.exit(0));
  for await (const line of lines(process.stdin)) {
    const response = server.handle(line);
    if (response && !process.stdout.write(`${JSON.stringify(response)}\n`)) await once(process.stdout, 'drain');
    if (server.broken) {
      log('stopping: the evaluator may be left in a broken state');
      process.stdout.write('', () => process.exit(1));
      return;
    }
  }
}

await main();
