/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// The MCP messages of the standalone server, apart from any stream: one message in, at most one
// out. It serves revision 2026-07-28, whose requests each carry their version, and the revisions
// before it, which open with `initialize`.
import { isObject } from '../tools/document.js';

/** The revision served without a handshake. */
const MODERN = '2026-07-28';
/** The revisions served after `initialize`, the latest first. 2025-03-26 is left out: it makes a
 * server take batches. */
const LEGACY = ['2025-11-25', '2025-06-18', '2024-11-05'];

const META = 'io.modelcontextprotocol';

class RpcError extends Error {
  constructor(code, message, data) {
    super(message);
    this.code = code;
    this.data = data;
  }
}
const invalidParams = (message) => new RpcError(-32602, message);

const failure = (id, code, message, data) => (
  { jsonrpc: '2.0', ...(id !== undefined && { id }), error: { code, message, ...(data && { data }) } });

/** Whether an exception may have left the wasm instance in a broken state: a trap, or the stack
 * running out inside the module, which V8 throws as a RangeError with a wasm frame. Any other
 * RangeError, such as a string too long, is one request's. */
const isFatal = (e) => e instanceof WebAssembly.RuntimeError
  || (e instanceof RangeError && /wasm-function\[/.test(e.stack));

export class Server {
  #tools;
  #info;
  #instructions;
  #log;
  /** Whether the client opened with `initialize`. */
  #legacy = false;
  /** Set once an exception may have left the evaluator broken: answer, then stop. */
  broken = false;

  /** `tools` as `createTools` returns them, `info` the server's `{name, version}`,
   * `instructions` the text for its model, and `log` a function that takes a line for the
   * operator. */
  constructor(tools, info, instructions, log = () => {}) {
    this.#tools = new Map(tools.map((t) => [t.name, t]));
    this.#info = info;
    this.#instructions = instructions;
    this.#log = log;
  }

  /** As `handle`, the response as JSON text. One that cannot be written is an error of its own
   * request only. */
  answer(line) {
    const response = this.handle(line);
    if (!response) return undefined;
    try {
      return JSON.stringify(response);
    } catch (e) {
      this.#log(`a response could not be written: ${e?.stack ?? e}`);
      return JSON.stringify(failure(response.id, -32603, 'Internal error'));
    }
  }

  /** The response to one message as `lines` gives it, or undefined where none is due. */
  handle({ text, problem }) {
    if (problem) {
      // Its id is not known, so the client cannot tell which request failed: note it here too.
      this.#log(problem);
      return failure(undefined, -32600, `Invalid Request: ${problem}`);
    }
    let message;
    try {
      message = JSON.parse(text);
    } catch {
      return failure(undefined, -32700, 'Parse error');
    }
    if (!isObject(message)) return failure(undefined, -32600, 'Invalid Request');
    const { id, method } = message;
    // This server sends no requests, so a response answers nothing.
    if (method === undefined && ('result' in message || 'error' in message)) return undefined;
    // An integer past 2^53 - 1 is already another number here, and its answer would match nothing.
    const known = typeof id === 'string' || Number.isSafeInteger(id);
    if (message.jsonrpc !== '2.0' || typeof method !== 'string' || ('id' in message && !known)) {
      return failure(known ? id : undefined, -32600, 'Invalid Request');
    }
    // A notification is never answered. One request runs to its end before the next message is
    // read, so `notifications/cancelled` always comes too late to act on.
    if (!('id' in message)) return undefined;
    try {
      return { jsonrpc: '2.0', id, result: this.#request(method, message.params ?? {}) };
    } catch (e) {
      if (e instanceof RpcError) return failure(id, e.code, e.message, e.data);
      this.#log(`${method} failed: ${e?.stack ?? e}`);
      this.broken ||= isFatal(e);
      return failure(id, -32603, 'Internal error');
    }
  }

  #request(method, params) {
    if (!isObject(params)) throw invalidParams('params must be an object');
    const meta = isObject(params._meta) ? params._meta : {};
    const version = meta[`${META}/protocolVersion`];
    if (version === undefined) {
      if (method === 'initialize') return this.#initialize(params);
      if (method === 'ping') return {};
      if (this.#legacy) return this.#serve(method, params, {});
    }
    if (typeof version !== 'string') throw invalidParams(`_meta must hold ${META}/protocolVersion, or the client must initialize first`);
    if (version !== MODERN) throw new RpcError(-32022, 'Unsupported protocol version', { supported: [MODERN], requested: version });
    if (!isObject(meta[`${META}/clientCapabilities`])) throw invalidParams(`_meta must hold ${META}/clientCapabilities`);

    // The tools are the same for every client as long as this version of the package runs.
    const cache = { ttlMs: 3_600_000, cacheScope: 'public' };
    const result = method === 'server/discover'
      ? { supportedVersions: [MODERN], capabilities: { tools: {} }, instructions: this.#instructions, ...cache }
      : this.#serve(method, params, cache);
    return { resultType: 'complete', ...result, _meta: { [`${META}/serverInfo`]: this.#info } };
  }

  #initialize({ protocolVersion }) {
    if (typeof protocolVersion !== 'string') throw invalidParams('protocolVersion must be a string');
    this.#legacy = true;
    return {
      protocolVersion: LEGACY.includes(protocolVersion) ? protocolVersion : LEGACY[0],
      capabilities: { tools: {} },
      serverInfo: this.#info,
      instructions: this.#instructions,
    };
  }

  /** The methods every revision has; `cache` holds the members a list carries. */
  #serve(method, params, cache) {
    if (method === 'tools/list') {
      if (params.cursor !== undefined) throw invalidParams('unknown cursor: the list is one page');
      const tools = [...this.#tools.values()].map(({ name, description, inputSchema }) => (
        { name, description, inputSchema, annotations: { readOnlyHint: true, openWorldHint: false } }));
      return { tools, ...cache };
    }
    if (method === 'tools/call') {
      if (typeof params.name !== 'string') throw invalidParams('name must be a string');
      const tool = this.#tools.get(params.name);
      if (!tool) throw invalidParams(`Unknown tool: ${params.name}`);
      const result = tool.call(params.arguments);
      return {
        content: [{ type: 'text', text: JSON.stringify(result) }],
        structuredContent: result,
        // A document that fails its check is a result. A call that could not be carried out is not.
        isError: result.problems !== undefined,
      };
    }
    throw new RpcError(-32601, 'Method not found');
  }
}
