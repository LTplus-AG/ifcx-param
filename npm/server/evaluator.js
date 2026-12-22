/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// Runs the tools in a thread of their own. A call is synchronous wasm, so only ending its thread
// can stop it.
import { Worker } from 'node:worker_threads';

import { problem } from '../tools/document.js';

/** The most time the flex cases of one call get, as the tools have it by default. */
const CASES_MS = 120_000;

/** The next message of `worker`. Rejects when the thread ends first. */
const next = (worker) => new Promise((resolve, reject) => {
  const ended = (code) => { worker.off('message', given); reject(new Error(`the evaluator thread ended with code ${code}`)); };
  const given = (message) => { worker.off('exit', ended); resolve(message); };
  worker.once('message', given).once('exit', ended);
});

export class Evaluator {
  #script;
  #data;
  #limitMs;
  #log;
  /** The thread, from the first call until one fails or takes too long. */
  #worker;
  #noted = false;

  /** `script` is the URL of the thread's code (worker.js), `data` its `workerData` but for
   * `casesMs`, `limitMs` the time one call may take, and `log` a function that takes a line for the
   * operator. */
  constructor(script, data, limitMs, log) {
    this.#script = script;
    // Flex cases stop by themselves before the limit, which would lose the results so far.
    this.#data = { ...data, casesMs: Math.min(CASES_MS, Math.round((limitMs * 2) / 3)) };
    this.#limitMs = limitMs;
    this.#log = log;
  }

  /**
   * The result of the tool `name` for the `tools/call` request with the JSON text `request`, one
   * call at a time. The text crosses, not its arguments: a clone of them overflows the stack at a
   * nesting that the tools answer with a diagnostic. A call past the limit gives `problems`. One
   * that throws, or loses its thread, rejects. Both end the thread, whose evaluator may be broken
   * or busy, and the next call starts a new one.
   */
  async call(name, request) {
    const started = this.#worker;
    const worker = this.#worker ??= this.#start();
    let timer;
    try {
      // The process may end while a thread is idle, not during a call.
      worker.ref();
      // Starting is not the document's doing, so the limit does not count it.
      if (!started) await next(worker);
      const answered = next(worker);
      worker.postMessage({ name, request });
      const late = new Promise((resolve) => { timer = setTimeout(resolve, this.#limitMs); });
      const answer = await Promise.race([answered, late]);
      if (!answer) {
        await this.#end(worker);
        return problem('', `${name} did not finish within ${this.#limitMs / 1000} s and was stopped. Make the definition or the bundle smaller, or give it fewer flex cases. Whoever runs this server can change the limit with --time-limit.`);
      }
      this.#note(answer.skipped);
      if (answer.error !== undefined) throw new Error(answer.error);
      worker.unref();
      return JSON.parse(answer.result);
    } catch (e) {
      await this.#end(worker);
      throw e;
    } finally {
      clearTimeout(timer);
    }
  }

  #start() {
    // The evaluator reads no environment, and flags of this process are not for it. The
    // default stack of 4 MB is larger than that of this thread, which could then not write a result
    // that the tool there takes. With 1 MB the tool refuses such a result itself.
    const worker = new Worker(this.#script, { workerData: this.#data, execArgv: [], env: {}, resourceLimits: { stackSizeMb: 1 } });
    // Without a listener an error would end the process. The thread exits after it.
    worker.on('error', (e) => this.#log(`the evaluator thread failed: ${e?.stack ?? e}`));
    worker.on('exit', () => { if (this.#worker === worker) this.#worker = undefined; });
    return worker;
  }

  async #end(worker) {
    if (this.#worker === worker) this.#worker = undefined;
    await worker.terminate();
  }

  /** Notes the files left out of the bundle once, though each new thread reads the bundle again. */
  #note(skipped) {
    if (this.#noted || !skipped.length) return;
    this.#noted = true;
    // JSON.stringify: a file name may hold control characters, and a message text of the file.
    for (const { name, message } of skipped) this.#log(`left out ${JSON.stringify(name)} of the bundle: ${JSON.stringify(message)}`);
  }
}
