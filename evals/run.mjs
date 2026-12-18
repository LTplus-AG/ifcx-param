/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// Runs the eval and writes its results as JSON; see README.md.
import { createHash } from 'node:crypto';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { parseArgs } from 'node:util';

import * as evaluator from '../npm/index.js';
import { createTools } from '../npm/tools/index.js';
import { cliVersion, isLimit, messagesOnly, run } from './claude.mjs';
import { parseReply, score } from './score.mjs';
import { buildTasks } from './tasks.mjs';

const { values: options } = parseArgs({
  options: {
    out: { type: 'string' }, tasks: { type: 'string', default: '' }, raw: { type: 'string' },
    model: { type: 'string', default: 'claude-opus-5-5' }, effort: { type: 'string', default: 'medium' },
    minutes: { type: 'string', default: '40' }, parallel: { type: 'string', default: '4' },
  },
});
if (!options.out) {
  console.error('usage: node evals/run.mjs --out <file.json> [--tasks <prefix,...>] [--model <id>] [--effort <level>] [--minutes 40] [--parallel 4] [--raw <directory>]');
  process.exit(2);
}

evaluator.initSync(readFileSync(new URL('../npm/pkg/ifcx_param_wasm_bg.wasm', import.meta.url)));
const skill = readFileSync(new URL('../npm/skills/ifcx-param/SKILL.md', import.meta.url), 'utf8');
const { version } = JSON.parse(readFileSync(new URL('../npm/package.json', import.meta.url), 'utf8'));
const { tasks, bundle } = buildTasks(evaluator);
const tools = Object.fromEntries(createTools(evaluator, { bundle }).map((t) => [t.name, t.call]));

const prefixes = options.tasks.split(',');
const queue = tasks.filter((t) => prefixes.some((p) => t.id.startsWith(p)))
  .flatMap((task) => Array.from({ length: task.attempts }, (_, i) => ({ task, attempt: i + 1 })));
const started = Date.now();
const deadline = started + Number(options.minutes) * 60_000;
const results = [];
let stopped;

const api = await messagesOnly();

async function worker() {
  while (queue.length && !stopped) {
    const left = (deadline - Date.now()) / 1000;
    if (left <= 0) {
      stopped ??= `${options.minutes} minutes were up`;
      return;
    }
    const { task, attempt } = queue.shift();
    let session;
    try {
      session = await run(task, { system: skill, tools: Object.keys(tools), bundle, model: options.model, effort: options.effort, seconds: Math.min(left, 600), api: api.url });
    } catch (e) {
      stopped ??= `${task.id} could not be run: ${e.message}`;
      return;
    }
    const { reply, events, error, ...measured } = session;
    if (options.raw) writeFileSync(join(options.raw, `${task.id}-${attempt}.jsonl`), events.map((e) => `${JSON.stringify(e)}\n`).join(''));
    if (isLimit(error)) {
      stopped ??= `the CLI reported a limit: ${error}`;
      return;
    }
    const parsed = parseReply(reply ?? '');
    const { pass, parts, notes, own } = score(tools, task, parsed);
    results.push({
      task: task.id, attempt, pass, parts, ...(notes.length && { notes }), ...(own && { ownCases: own }), ...measured,
      ...(error && { error }), ...(!pass && reply !== undefined && { reply }),
    });
    console.log(`${pass ? 'pass' : 'FAIL'} ${task.id} ${attempt} ${measured.seconds} s ${JSON.stringify(parts)}`);
  }
}

if (options.raw) mkdirSync(options.raw, { recursive: true });
await Promise.all(Array.from({ length: Number(options.parallel) }, worker));
api.close();

const order = new Map(tasks.map((t, i) => [t.id, i]));
results.sort((a, b) => order.get(a.task) - order.get(b.task) || a.attempt - b.attempt);
const sum = (f) => results.reduce((n, r) => n + f(r), 0);
const total = {
  attempts: results.length, passed: sum((r) => Number(r.pass)), calls: sum((r) => Object.values(r.calls).reduce((a, b) => a + b, 0)),
  tokens: Object.fromEntries(['input', 'cacheWrite', 'cacheRead', 'output'].map((k) => [k, sum((r) => r.tokens[k])])),
  minutes: Math.round((Date.now() - started) / 6000) / 10,
};
writeFileSync(options.out, `${JSON.stringify({
  date: new Date(started).toISOString().slice(0, 10), model: options.model, effort: options.effort, cli: cliVersion(),
  package: version, skill: createHash('sha256').update(skill).digest('hex'), parallel: Number(options.parallel),
  ...(stopped && { stopped, notRun: queue.map(({ task, attempt }) => `${task.id} ${attempt}`) }),
  total, results,
}, null, 1)}\n`);
console.log(JSON.stringify(total), stopped ?? '');
