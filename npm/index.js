/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// The ifcx-param document API (ADR 0020, D1 and D16) over the wasm build of the crate's
// `document` module. Values cross as JSON text; this wrapper parses them.
import initWasm, { initSync as initWasmSync, ParamDocument } from './pkg/ifcx_param_wasm.js';

/** The version of the `ifcx-param` crate in the wasm module. */
export { version } from './pkg/ifcx_param_wasm.js';

/** Loads the wasm module: from `source` (a URL, a Response, bytes or a WebAssembly.Module), or
 * by default from `pkg/ifcx_param_wasm_bg.wasm` next to this file through `fetch`. */
export async function init(source) {
  await initWasm(source === undefined ? undefined : { module_or_path: source });
}

/** Loads the wasm module synchronously from its bytes or a WebAssembly.Module, as in Node:
 * `initSync(readFileSync(new URL(import.meta.resolve('ifcx-param/wasm'))))`. */
export function initSync(module) {
  initWasmSync({ module });
}

/** Loads a definition document, JSON text or a parsed object, in source or canonical form. */
export function load(doc, documents = []) {
  if (!Array.isArray(documents) || documents.some((d) => typeof d !== 'string')) {
    throw new TypeError('documents must be an array of JSON strings');
  }
  const text = typeof doc === 'string' ? doc : JSON.stringify(doc);
  let inner;
  try {
    inner = ParamDocument.load_with(text, documents.slice());
  } catch (e) {
    if (typeof e === 'string' && e.startsWith('documents:')) throw new TypeError(e);
    if (typeof e === 'string') return { ok: false, ...JSON.parse(e) };
    throw e;
  }
  return { ok: true, document: new Document(inner) };
}

/** Runs a binding call, turning the message string it throws into an Error. */
function call(f) {
  try {
    return f();
  } catch (e) {
    throw typeof e === 'string' ? new Error(e) : e;
  }
}

/** A loaded definition document. */
export class Document {
  #inner;

  constructor(inner) {
    this.#inner = inner;
  }

  /** `source` or `canonical`: the form the document was written in. */
  get form() {
    return this.#inner.form();
  }

  /** The canonical form, in the bytes a writer stores. */
  get canonical() {
    return this.#inner.canonical();
  }

  /** The inputs, derived values, checks and representations. */
  describe() {
    return JSON.parse(call(() => this.#inner.describe()));
  }

  /** Evaluates with `values` over the defaults, under the bake profile `representations`. */
  flex(values = {}, { representations = [] } = {}) {
    return JSON.parse(call(() => this.#inner.flex(JSON.stringify(values), representations)));
  }

  /** Frees the wasm memory now, rather than when the object is collected. */
  free() {
    this.#inner.free();
  }
}
