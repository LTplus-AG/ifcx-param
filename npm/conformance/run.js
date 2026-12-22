/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// `ifcx-param conformance`: the vector files of the specification, against the evaluator of this
// package or against another one. The Python wheel has the same runner.
import { spawnSync } from 'node:child_process';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

import { initSync, run_vectors as runVectors } from '../pkg/conformance/ifcx_param_wasm.js';

const USAGE = `Usage: ifcx-param conformance [--data] [<file> ...] [-- <command> ...]

Runs the vector files of the ifcx-param specification and prints the counts of each, then the cases
that did not run and those that failed.

  <file> ...      only these files, such as lowering.json
  --data          print the directory of the vector files and end
  -- <command>    test another implementation: run the command once for each file, with the path of
                  the file as its last argument, and read the outcome of each case from its standard
                  output, as JSON:
                  {"cases": [{"id": "...", "outcome": "pass" | "fail" | "notYet", "why": "..."}]}
                  The outcomes are the implementation's own claim: the runner does not check its
                  results, only that every case has an outcome. A case left out fails.

Some hash and record cases name definitions that are only in two example files of the repository. The
package leaves these files out, because the licence of the stock schemas in them is unclear. The cases do
not run.

Exit codes: 0 when every case that ran passed, 1 when a case failed, 2 for wrong arguments, 3 when there
are no vector files or no case ran.
`;

const LEFT_OUT = `The definitions these cases need are in two example files that the package leaves out, because the
licence of the stock schemas in them is unclear: https://github.com/LTplus-AG/ifcx-param/tree/main/docs/examples`;

const VECTORS = fileURLToPath(new URL('../pkg/suite/vectors/', import.meta.url));

/** The outcomes in `text`: a list of `{ id, outcome, why }`. */
function casesOf(text) {
  let cases;
  try {
    ({ cases } = JSON.parse(text));
  } catch (e) {
    throw new Error(`the output does not hold the outcomes: ${e.message}`);
  }
  if (!Array.isArray(cases)) throw new Error('the output does not hold the outcomes: no list "cases"');
  for (const c of cases) {
    if (typeof c?.id !== 'string' || !['pass', 'fail', 'notYet'].includes(c.outcome)) {
      throw new Error(`case ${JSON.stringify(c?.id)} has the outcome ${JSON.stringify(c?.outcome)}`);
    }
  }
  return cases;
}

let ready = false;
/** The outcomes of the vector file at `path`, named `name`, with the evaluator of this package. */
function run(path, name) {
  if (!ready) {
    initSync({ module: readFileSync(new URL('../pkg/conformance/ifcx_param_wasm_bg.wasm', import.meta.url)) });
    ready = true;
  }
  return casesOf(runVectors(name, readFileSync(path, 'utf8'), []));
}

/** The outcomes that `command` gives for every case of the vector file at `path`, named `name`. */
function ask([program, ...args], path, name) {
  const options = { encoding: 'utf8', stdio: ['inherit', 'pipe', 'inherit'], maxBuffer: 1 << 28 };
  const done = spawnSync(program, [...args, path], options);
  if (done.error) throw done.error;
  if (done.status !== 0) throw new Error(`the command ended with ${done.signal ?? `code ${done.status}`}`);
  const given = new Map();
  for (const c of casesOf(done.stdout)) {
    if (given.has(c.id)) throw new Error(`case ${JSON.stringify(c.id)} has two outcomes`);
    given.set(c.id, c);
  }
  // The evaluator of this package names the cases.
  const known = new Set(run(path, name).map((c) => c.id));
  const unknown = [...given.keys()].find((id) => !known.has(id));
  if (unknown !== undefined) throw new Error(`the file has no case ${JSON.stringify(unknown)}`);
  return [...known].map((id) => given.get(id) ?? { id, outcome: 'fail', why: 'the command gave no outcome' });
}

const line = ({ pass, fail, notYet }) => `run ${pass + fail}, pass ${pass}, fail ${fail}, not yet ${notYet}`;

/** Runs the suite in `vectors` as `args` say, prints to the console and gives the exit code. */
export function main(args, vectors = VECTORS) {
  const at = args.indexOf('--');
  const options = at < 0 ? args : args.slice(0, at);
  const command = at < 0 ? undefined : args.slice(at + 1);
  if (options.includes('--help') || options.includes('-h')) {
    process.stdout.write(USAGE);
    return 0;
  }
  const names = existsSync(vectors) ? readdirSync(vectors).filter((name) => name.endsWith('.json')).sort() : [];
  if (names.length === 0) {
    console.error(`there are no vector files in ${vectors}`);
    return 3;
  }
  if (options.includes('--data')) {
    console.log(vectors);
    return 0;
  }
  const unknown = options.find((name) => !names.includes(name));
  if (unknown !== undefined || command?.length === 0) {
    process.stderr.write(`${unknown === undefined ? '-- needs a command' : `there is no vector file ${unknown}`}\n\n${USAGE}`);
    return 2;
  }

  const total = { pass: 0, fail: 0, notYet: 0 };
  const waiting = [];
  const failures = [];
  for (const name of options.length ? options : names) {
    const path = join(vectors, name);
    let cases;
    try {
      cases = command ? ask(command, path, name) : run(path, name);
    } catch (e) {
      const why = typeof e === 'string' ? e : e.message;
      console.log(`${name.padEnd(18)} ${why}`);
      failures.push(`${name}: ${why}`);
      continue;
    }
    const counts = { pass: 0, fail: 0, notYet: 0 };
    for (const { id, outcome, why } of cases) {
      counts[outcome] += 1;
      total[outcome] += 1;
      if (outcome === 'notYet') waiting.push(`${name} ${id}: ${why ?? ''}`);
      if (outcome === 'fail') failures.push(`${name} ${id}: ${why ?? ''}`);
    }
    console.log(`${name.padEnd(18)} ${line(counts)}`);
  }
  console.log(`${'total'.padEnd(18)} ${line(total)}`);
  if (command) console.log('These counts are what the command says of itself. The runner did not check its results.');
  if (waiting.length) console.log(`\nnot yet:\n${waiting.join('\n')}`);
  if (!command && waiting.some((why) => why.includes(': needs a definition '))) console.log(LEFT_OUT);
  if (failures.length) {
    console.log(`\nfailed:\n${failures.join('\n')}`);
    return 1;
  }
  if (total.pass === 0) {
    console.error('no case ran');
    return 3;
  }
  return 0;
}
