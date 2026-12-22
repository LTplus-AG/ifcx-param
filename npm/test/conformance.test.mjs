/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// The conformance suite in the package: its data and its runner.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdtempSync, readFileSync, readdirSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';

import { initSync, run_vectors as runVectors } from '../pkg/conformance/ifcx_param_wasm.js';
import { main } from '../conformance/run.js';

const CLI = fileURLToPath(new URL('../server/cli.js', import.meta.url));
const suite = (...args) => spawnSync(process.execPath, [CLI, 'conformance', ...args], { encoding: 'utf8', maxBuffer: 1 << 26 });
/** The files of a directory whose names end in `end`, by name. */
const files = (path, end) => {
  const directory = new URL(path, import.meta.url);
  const names = readdirSync(directory).filter((name) => name.endsWith(end)).sort();
  return names.map((name) => [name, readFileSync(new URL(name, directory), 'utf8')]);
};

test('the suite is that of the repository, without the example files', () => {
  assert.deepEqual(readdirSync(new URL('../pkg/suite/', import.meta.url)), ['vectors']);
  assert.deepEqual(files('../pkg/suite/vectors/', ''), files('../../spec/vectors/', '.json'));
});

test('every case passes or waits for what the package leaves out', () => {
  const { status, stdout } = suite();
  console.log(stdout);
  assert.equal(status, 0);
  const vectors = files('../../spec/vectors/', '.json');
  const lines = stdout.split('\n').slice(0, vectors.length + 1);
  assert.deepEqual(lines.map((l) => l.split(' ')[0]), [...vectors.map(([name]) => name), 'total']);
  assert.ok(lines.every((l) => l.includes(', fail 0,')), stdout);

  // With the example files the same cases run and pass.
  initSync({ module: readFileSync(new URL('../pkg/conformance/ifcx_param_wasm_bg.wasm', import.meta.url)) });
  const examples = files('../../docs/examples/', '.ifcx').map(([, text]) => text);
  let left = 0;
  for (const [name, text] of vectors) {
    const cases = (carriers) => JSON.parse(runVectors(name, text, carriers)).cases;
    const whole = new Map(cases(examples).map((c) => [c.id, c.outcome]));
    for (const c of cases([])) {
      if (c.outcome === whole.get(c.id)) continue;
      assert.deepEqual([c.outcome, whole.get(c.id)], ['notYet', 'pass'], c.id);
      assert.ok(stdout.includes(`\n${name} ${c.id}: needs a definition `), c.id);
      left += 1;
    }
  }
  assert.ok(left > 0);
  assert.match(stdout, /two example files that the package leaves out/);
});

test('a command is judged', () => {
  const command = (code) => suite('identity.json', '--', process.execPath, '-e', code);
  // Every case it leaves out fails, and so does a file it says nothing about.
  const nothing = command(`console.log('{"cases": []}')`);
  assert.equal(nothing.status, 1);
  assert.match(nothing.stdout, /^identity.json +run (\d+), pass 0, fail \1, not yet 0$/m);
  const ids = [...nothing.stdout.matchAll(/^identity.json (.+): the command gave no outcome$/gm)].map((m) => m[1]);
  assert.ok(ids.length > 0);
  const answer = (outcome) => JSON.stringify(JSON.stringify({ cases: ids.map((id) => ({ id, outcome })) }));
  const passed = command(`console.log(${answer('pass')})`);
  assert.equal(passed.status, 0, passed.stdout);
  const claim = 'These counts are what the command says of itself. The runner did not check its results.\n';
  assert.equal(passed.stdout, suite('identity.json').stdout + claim);
  // No case ran, which is no pass.
  const waits = command(`console.log(${answer('notYet')})`);
  assert.match(waits.stdout, /run 0, pass 0, fail 0, not yet \d+/);
  assert.deepEqual([waits.status, waits.stderr], [3, 'no case ran\n']);
  for (const silent of ['', "console.log('{}')", 'process.exit(3)']) assert.equal(command(silent).status, 1, silent);
  const other = command(`console.log('{"cases": [{"id": "none", "outcome": "pass"}]}')`);
  assert.equal(other.status, 1);
  assert.match(other.stdout, /the file has no case "none"/);
});

test('a suite without files is no pass', () => {
  const empty = mkdtempSync(join(tmpdir(), 'ifcx-param-'));
  try {
    for (const args of [[], ['identity.json'], ['--data']]) {
      assert.equal(main(args, empty), 3);
      assert.equal(main(args, join(empty, 'none')), 3);
    }
  } finally {
    rmSync(empty, { recursive: true });
  }
});

test('wrong arguments are refused', () => {
  assert.equal(suite('none.json').status, 2);
  assert.equal(suite('--').status, 2);
  assert.equal(suite('--data').stdout.trim(), fileURLToPath(new URL('../pkg/suite/vectors/', import.meta.url)));
});
