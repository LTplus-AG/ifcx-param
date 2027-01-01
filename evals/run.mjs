/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// Runs the eval and writes its results as JSON; see README.md.
import { createHash } from 'node:crypto';
import { mkdirSync, mkdtempSync, readFileSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { parseArgs } from 'node:util';

import * as evaluator from '../npm/index.js';
import { cliVersion, errorKind, isLimit, isOwn, messagesOnly, run } from './claude.mjs';
import { parseReply, score, scorer } from './score.mjs';
import { buildTasks } from './tasks.mjs';

const { values: options } = parseArgs({
  options: {
    out: { type: 'string' }, tasks: { type: 'string', default: '' }, raw: { type: 'string' }, attempts: { type: 'string' },
    model: { type: 'string', default: 'claude-opus-5-5' }, effort: { type: 'string', default: 'medium' },
    minutes: { type: 'string', default: '40' }, parallel: { type: 'string', default: '4' },
  },
});
const positive = (text) => Number(text) > 0 && Number.isFinite(Number(text));
const whole = (text) => positive(text) && Number.isInteger(Number(text));
if (!options.out || (options.attempts !== undefined && !whole(options.attempts)) || !positive(options.minutes) || !whole(options.parallel)) {
  console.error('usage: node evals/run.mjs --out <file.json> [--tasks <prefix,...>] [--attempts <of each task>] [--model <id>] [--effort <level>] [--minutes 40] [--parallel 4] [--raw <directory>]');
  process.exit(2);
}
// The sandbox is bubblewrap's, and the harness names its socket through /proc.
if (process.platform !== 'linux') {
  console.error(`a run of the evals needs Linux with bubblewrap, and this is ${process.platform}; the scorer's tests run here: node --test evals/test/*.test.mjs`);
  process.exit(2);
}

evaluator.initSync(readFileSync(new URL('../npm/pkg/ifcx_param_wasm_bg.wasm', import.meta.url)));
const skill = readFileSync(new URL('../npm/skills/ifcx-param/SKILL.md', import.meta.url), 'utf8');
const { version } = JSON.parse(readFileSync(new URL('../npm/package.json', import.meta.url), 'utf8'));
const { tasks, bundle } = buildTasks(evaluator);
const scoring = scorer(evaluator, bundle);

const prefixes = options.tasks.split(',');
const queue = tasks.filter((t) => prefixes.some((p) => t.id.startsWith(p)))
  .flatMap((task) => Array.from({ length: Number(options.attempts ?? task.attempts) }, (_, i) => ({ task, attempt: i + 1 })));
const started = Date.now();
const deadline = started + Number(options.minutes) * 60_000;
/** The longest one attempt may take, in seconds. */
const ATTEMPT = 600;
const results = [];
const notRun = [];
let stopped;

const cli = cliVersion();
mkdirSync(dirname(options.out), { recursive: true });
if (options.raw) mkdirSync(options.raw, { recursive: true });
const socket = mkdtempSync(join(tmpdir(), 'ifcx-eval-api-'));
const api = await messagesOnly(join(socket, 'api.sock'));

/** Writes what there is so far to `--out`, so that a run that breaks off keeps it; returns the totals. */
function save() {
  const order = new Map(tasks.map((t, i) => [t.id, i]));
  results.sort((a, b) => order.get(a.task) - order.get(b.task) || a.attempt - b.attempt);
  const left = [...notRun, ...queue.map(({ task, attempt }) => ({ task: task.id, attempt }))];
  const sum = (f) => results.reduce((n, r) => n + f(r), 0);
  const total = {
    attempts: results.length, passed: sum((r) => Number(r.pass)), calls: sum((r) => Object.values(r.calls).reduce((a, b) => a + b, 0)),
    tokens: Object.fromEntries(['input', 'cacheWrite', 'cacheRead', 'output'].map((k) => [k, sum((r) => r.tokens[k])])),
    minutes: Math.round((Date.now() - started) / 6000) / 10,
  };
  // Whole or not at all: a write that fails leaves the last one.
  writeFileSync(`${options.out}.part`, `${JSON.stringify({
    date: new Date(started).toISOString().slice(0, 10), model: options.model, effort: options.effort, cli,
    package: version, skill: createHash('sha256').update(skill).digest('hex'), parallel: Number(options.parallel),
    ...(stopped && { stopped }),
    ...(left.length && { notRun: left }),
    total, results,
  }, null, 1)}\n`);
  renameSync(`${options.out}.part`, options.out);
  return total;
}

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
      session = await run(task, { system: skill, tools: Object.keys(scoring.tools), bundle, model: options.model, effort: options.effort, seconds: Math.min(left, ATTEMPT), api: api.path });
    } catch (e) {
      // The message may name local paths, and the file is published.
      console.error(`${task.id} ${attempt}: ${e.message}`);
      stopped ??= `${task.id} could not be run`;
      notRun.push({ task: task.id, attempt, error: 'the session could not be run; the console says why' });
      return;
    }
    const { reply, events, error, timedOut: _, answered: __, ...measured } = session;
    if (options.raw) writeFileSync(join(options.raw, `${task.id}-${attempt}.jsonl`), events.map((e) => `${JSON.stringify(e)}\n`).join(''));
    const kind = error && errorKind(session);
    if (error) console.error(`${task.id} ${attempt}: ${error}`);
    if (error && !isOwn(session, left >= ATTEMPT)) {
      notRun.push({ task: task.id, attempt, error: kind });
      save();
      if (!isLimit(error)) continue;
      stopped ??= 'the CLI reported a usage limit';
      return;
    }
    const parsed = parseReply(reply ?? '');
    const { pass, parts, notes, own } = score(scoring, task, parsed);
    results.push({
      task: task.id, attempt, pass, parts, ...(notes.length && { notes }), ...(own && { ownCases: own }), ...measured,
      ...(error && { error: kind }), ...(!pass && reply !== undefined && { reply }),
    });
    save();
    console.log(`${pass ? 'pass' : 'FAIL'} ${task.id} ${attempt} ${measured.seconds} s ${JSON.stringify(parts)}`);
  }
}

try {
  await Promise.all(Array.from({ length: Number(options.parallel) }, worker));
} finally {
  api.close();
  rmSync(socket, { recursive: true, force: true });
}
const total = save();
console.log(JSON.stringify(total), stopped ?? '');
// Some attempt has no verdict.
if (stopped || notRun.length) process.exitCode = 1;
