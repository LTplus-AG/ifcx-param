/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// The ifcx-param document API (ADR 0020, D1 and D16) over the wasm build of the crate's
// `document` module. Values cross as JSON text; this wrapper parses them.
import initWasm, { digest as digestText, initSync as initWasmSync, missing_materials, ParamDocument } from './pkg/ifcx_param_wasm.js';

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

// The bindings take every argument as the type they declare, and a number or an object in place of a
// string traps in the module. So each string is checked here first.
const string = (name, v) => {
  if (typeof v !== 'string') throw new TypeError(`${name} must be a string`);
  return v;
};

const bound = (v) => (v === undefined || v === null ? undefined : json('context', v));
const optional = (name, v) => (v === undefined || v === null ? undefined : string(name, v));

const strings = (name, list, what = 'JSON strings') => {
  if (!Array.isArray(list) || list.some((d) => typeof d !== 'string')) {
    throw new TypeError(`${name} must be an array of ${what}`);
  }
  return list.slice();
};

/** `v` as JSON text. A function, a symbol or undefined has none. */
const json = (name, v) => {
  const text = JSON.stringify(v);
  if (text === undefined) throw new TypeError(`${name} must be a JSON value`);
  return text;
};

const textOf = (name, doc) => (typeof doc === 'string' ? doc : json(name, doc));

/** The report a binding threw as a JSON string; anything else is thrown again. */
function failed(e) {
  if (typeof e === 'string' && /^(documents|meshes):/.test(e)) throw new TypeError(e);
  if (typeof e === 'string') return { ok: false, ...JSON.parse(e) };
  throw e;
}

/** Loads a definition document, JSON text or a parsed object, in source or canonical form. */
export function load(doc, documents = [], { meshes = [], maxBytes } = {}) {
  const text = textOf('doc', doc);
  const given = [strings('documents', documents), strings('meshes', meshes)];
  let inner;
  try {
    inner = ParamDocument.load_with(text, ...given, maxBytes);
  } catch (e) {
    return failed(e);
  }
  return { ok: true, document: new Document(inner) };
}

/** The document digest of a canonical definition, data package or supplied mesh. */
export function digest(doc) {
  const text = textOf('doc', doc);
  try {
    return { ok: true, digest: digestText(text) };
  } catch (e) {
    return failed(e);
  }
}

/** The stored materials among `nodes`, by path, whose `ref` names none of them. */
export function missingMaterials(nodes) {
  const text = json('nodes', nodes);
  return JSON.parse(call(() => missing_materials(text)));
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

  /** Evaluates with `values` over the defaults, under the bake profile `representations` and
   * the context `handedness`. `context` binds the contexts the definition declares, each to an object of
   * the fields it provides, as typed literals. `part` is `values` or `geometry` for that part only, each of its
   * lists and maps cut at about `maxBytes`. */
  flex(values = {}, { representations = [], handedness, context, part, maxBytes } = {}) {
    const args = [json('values', values), strings('representations', representations, 'strings'), optional('handedness', handedness), optional('part', part)];
    return JSON.parse(call(() => this.#inner.flex(...args, maxBytes, bound(context))));
  }

  /** Checks the generated children among `nodes`, by path, of the instance at `path`, evaluated with
   * `values` as `flex` does: each must store the values its use site gives (`childValue`). The
   * lists of the report are cut at about `maxBytes`. */
  checkChildren(path, nodes, values = {}, { representations = [], handedness, context, maxBytes } = {}) {
    const args = [string('path', path), json('nodes', nodes), json('values', values), strings('representations', representations, 'strings'), optional('handedness', handedness)];
    const result = JSON.parse(call(() => this.#inner.check_children(...args, maxBytes, bound(context))));
    return { ok: !result.diagnostics.length && !result.unsupported.length && !result.pending, ...result };
  }

  /** The type node a writer writes from the row `row`, with `values` as `flex` takes them beside it.
   * `catalog` pins the package the row is in, `{package, digest}`, one of the documents given to
   * `load`. `part: 'values'` gives the values alone, also of a definition without a manufacturer or
   * `uri`. The lists of a refusal are cut at about `maxBytes`. */
  typeNode(row, values = {}, { catalog, part, maxBytes } = {}) {
    const pin = [optional('catalog.package', catalog?.package), optional('catalog.digest', catalog?.digest)];
    const args = [string('row', row), json('values', values), ...pin, optional('part', part)];
    const result = JSON.parse(call(() => this.#inner.type_node(...args, maxBytes)));
    return { ok: result.values !== undefined, ...result };
  }

  /** Checks a data package, JSON text or a parsed object, by itself and for this definition, before
   * anything pins it. The lists of a refusal are cut at about `maxBytes`. */
  checkPackage(pkg, { maxBytes } = {}) {
    const text = textOf('pkg', pkg);
    const result = JSON.parse(call(() => this.#inner.check_package(text, maxBytes)));
    return { ok: result.catalog !== undefined, ...result };
  }

  /** The source form as JSON text with every quantity in SI, or undefined when an expression
   * has no text form. */
  source() {
    return call(() => this.#inner.source());
  }

  /** The number of flex cases the definition holds. */
  get caseCount() {
    return this.#inner.case_count();
  }

  /** Runs flex case `index` and compares it bit for bit, or returns undefined past the last.
   * The comparison is whole; each list and map returned is cut at about `maxBytes`. */
  runCase(index, { maxBytes } = {}) {
    const r = call(() => this.#inner.run_case(index, maxBytes));
    return r === undefined ? undefined : JSON.parse(r);
  }

  /** Frees the wasm memory now, rather than when the object is collected. */
  free() {
    this.#inner.free();
  }
}
