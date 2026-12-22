/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// The command that `npx ifcx-param` runs.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';

const manifest = JSON.parse(readFileSync(new URL('../package.json', import.meta.url), 'utf8'));

/** The script `npx <name>` runs, chosen as npm does (libnpmexec, get-bin-from-manifest.js). */
function script({ name, bin }) {
  const paths = Object.values(bin);
  if (new Set(paths).size === 1) return paths[0];
  const own = bin[name.replace(/^@[^/]+\//, '')];
  assert.ok(own, 'npm could not determine executable to run');
  return own;
}

const npx = (...args) => {
  const path = fileURLToPath(new URL(`../${script(manifest)}`, import.meta.url));
  return spawnSync(process.execPath, [path, ...args], { input: '', encoding: 'utf8' });
};

test('npx finds the command, whatever other names it has', () => {
  assert.equal(manifest.bin[manifest.name], script(manifest));
  assert.throws(() => script({ name: 'a', bin: { b: 'b.js', c: 'c.js' } }), /could not determine/);
  assert.equal(npx('--version').stdout, `${manifest.version}\n`);
});

test('the command of the README starts the server', () => {
  const readme = readFileSync(new URL('../README.md', import.meta.url), 'utf8');
  const [, json] = /^```json\n(\{\n  "mcpServers".*?)^```$/ms.exec(readme);
  const { command, args } = JSON.parse(json).mcpServers['ifcx-param'];
  assert.deepEqual([command, ...args.slice(0, 3)], ['npx', '-y', manifest.name, '--bundle']);
  const examples = fileURLToPath(new URL('../../docs/examples', import.meta.url));
  const { status, stdout, stderr } = npx('--bundle', examples);
  assert.deepEqual([status, stdout, stderr], [0, '', '']);
});

test('the command has the conformance suite', () => {
  const { status, stdout } = npx('conformance', '--help');
  assert.equal(status, 0);
  assert.match(stdout, /^Usage: ifcx-param conformance /);
});
