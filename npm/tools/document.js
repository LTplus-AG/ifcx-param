/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// What every tool reads first: a document argument within its limits, and the local bundle the
// documents it pins are found in.
import { hintFor } from './hints.js';

/** `limitEmbedded` (spec/limits.md, ADR 0017): UTF-8 bytes of one document, and of a bundle. */
export const MAX_DOCUMENT = 4_194_304;
export const MAX_BUNDLE = 67_108_864;
/** The most bytes of JSON a tool returns besides a document (npm/README.md, Tools). */
export const MAX_RESULT = 1_048_576;

export const isObject = (v) => v !== null && typeof v === 'object' && !Array.isArray(v);
export const own = (o, k) => (isObject(o) && Object.hasOwn(o, k) ? o[k] : undefined);

/** `s` for a message: the first 256 code units of a longer one, and how many it has. */
export const short = (s) => (s.length > 256 ? `${s.slice(0, 256).replace(/[\ud800-\udbff]$/, '')}…(${s.length})` : s);

/** RFC 6901 escaping of one pointer token. */
export const token = (s) => String(s).replaceAll('~', '~0').replaceAll('/', '~1');

/** The tokens of an RFC 6901 JSON Pointer, or undefined when `pointer` is none. */
export function tokens(pointer) {
  if (pointer === '') return [];
  if (!pointer.startsWith('/') || /~(?![01])/.test(pointer)) return undefined;
  return pointer.slice(1).split('/').map((t) => t.replaceAll('~1', '/').replaceAll('~0', '~'));
}

/** Whether token `t` is an array index as RFC 6901 writes one. */
export const isIndex = (t) => /^(0|[1-9][0-9]*)$/.test(t);

/** The member or item of `value` that token `t` names, or undefined. */
export function child(value, t) {
  if (Array.isArray(value)) return isIndex(t) ? value[t] : undefined;
  return own(value, t);
}

/** The UTF-8 bytes of `text`. */
export const bytes = (text) => new TextEncoder().encode(text).length;

/** `value` as JSON text, or the refusal of one that nests or weighs too much. */
export function stringify(value) {
  let text;
  try {
    text = typeof value === 'string' ? value : JSON.stringify(value);
  } catch (e) {
    if (!(e instanceof RangeError)) throw e;
    return { failure: limit('limitJsonDepth', 'load', 'the value nests too deep to write as JSON') };
  }
  // A UTF-16 code unit takes at least one byte, so a long string needs no count.
  if (text.length > MAX_DOCUMENT || bytes(text) > MAX_DOCUMENT) {
    return { failure: limit('limitEmbedded', 'validation', `more than ${MAX_DOCUMENT} bytes of JSON`) };
  }
  return { text };
}

/** The refusal `{ok: false, diagnostics}` of one diagnostic, with its hint. */
export const refuse = (diagnostic, message) => ({ ok: false, diagnostics: hinted([{ diagnostic, message }]) });
const limit = (code, kind, message) => refuse({ kind, code }, message);

/** The refusal of an argument that is wrong in itself, where no registry code applies. */
export const problem = (path, message) => ({ ok: false, problems: [{ path, message }] });

/** Each crate entry with the repair hint of its code and place. */
export const hinted = (entries) => entries.map((e) => {
  const hint = hintFor(e.diagnostic.code, e.diagnostic.path ?? e.diagnostic.check);
  return hint ? { ...e, hint } : e;
});

/** The document argument as text and as parsed JSON, or the failure to return. */
export function parse(evaluator, doc) {
  const { text, failure } = stringify(doc);
  if (failure) return { failure };
  // The evaluator's parser, since JSON.parse keeps the last of two equal member names and
  // takes a lone surrogate.
  const checked = evaluator.digest(text);
  if (!checked.ok) return { failure: { ok: false, diagnostics: hinted(checked.diagnostics) } };
  return { text, json: JSON.parse(text), digest: checked.digest };
}

export const DIGEST = /sha256-[0-9a-f]{64}/g;

/** What is wrong with the members the tools read of a canonical definition or package `json`
 * before the evaluator has loaded it, or undefined. */
function malformed(json) {
  const named = ['id', 'version'].find((k) => typeof own(json, k) !== 'string');
  if (named) return `its ${named} is not a string`;
  if (json.kind !== 'package') return undefined;
  const map = ['columns', 'rows'].find((k) => !isObject(own(json, k)) || !Object.values(json[k]).every(isObject));
  return map && `its ${map} is not an object of objects`;
}

const isMesh = (v) => Array.isArray(own(v, 'points')) && Array.isArray(own(v, 'faceVertexIndices'));

/**
 * The definitions, data packages and supplied meshes a caller gives, indexed by digest. `files`
 * holds JSON texts, `{name, text}`, or `{name, problem}` for one its reader refused; the name only labels an entry in a message. A source
 * definition is indexed by its canonical form. `skipped` lists each file left out, with why.
 * A bundle is what the tools trust as pinned; nothing else is ever read.
 */
export class Bundle {
  #evaluator;
  /** Digest to `{kind: 'definition' | 'package' | 'mesh', name?, text, json, pin?}`. */
  entries = new Map();
  skipped = [];

  constructor(evaluator, files = []) {
    this.#evaluator = evaluator;
    let total = 0;
    let sources = [];
    for (const file of files) {
      const { name, text, problem: unread } = typeof file === 'string' ? { text: file } : file;
      if (unread) {
        this.#skip(name, unread);
        continue;
      }
      total += bytes(text);
      if (total > MAX_BUNDLE) throw new RangeError(`limitEmbedded: the bundle holds more than ${MAX_BUNDLE} bytes`);
      const { json, digest, failure } = parse(evaluator, text);
      if (failure) this.#skip(name, failure.diagnostics[0].message);
      else if (isMesh(json)) this.#add(digest, { kind: 'mesh', name, text, json });
      else if (!['definition', 'package'].includes(own(json, 'kind'))) this.#skip(name, 'no definition, data package or mesh');
      else if (json.form === 'source') sources.push({ kind: json.kind, name, text, json });
      else this.#add(digest, { kind: json.kind, name, text, json });
    }
    // A source definition has a digest once what it pins is in the bundle, so each round adds
    // those whose pins the rounds before it added.
    const pending = new Set();
    for (let left = Infinity; sources.length && sources.length < left;) {
      left = sources.length;
      sources = sources.filter((s) => {
        const loaded = s.kind === 'definition' ? this.load(s.text) : { ok: false };
        if (!loaded.ok) {
          if (loaded.pending) pending.add(s);
          else pending.delete(s);
          return true;
        }
        const text = loaded.document.canonical;
        loaded.document.free();
        this.#add(this.#evaluator.digest(text).digest, { ...s, text, json: JSON.parse(text) });
        return false;
      });
    }
    for (const s of sources) this.#skip(s.name, pending.has(s) ? 'a source document too large to load in the memory there is has no digest' : 'a source document that does not load has no digest');
  }

  #skip(name, message) {
    this.skipped.push({ ...(name !== undefined && { name }), message });
  }

  #add(digest, entry) {
    const reason = entry.kind === 'mesh' ? this.#refusedMesh(entry.text) : malformed(entry.json);
    if (reason) {
      this.#skip(entry.name, reason);
      return;
    }
    const pin = entry.kind === 'mesh' ? {} : { pin: `${entry.json.id}@${entry.json.version}` };
    this.entries.set(digest, { ...entry, ...pin });
  }

  /** Why the evaluator throws on the mesh `text`, as on one whose canonical bytes pass
   * `limitEmbedded`, or undefined. */
  #refusedMesh(text) {
    try {
      this.#evaluator.load('{}', [], { meshes: [text] });
      return undefined;
    } catch (e) {
      if (!(e instanceof TypeError)) throw e;
      return e.message;
    }
  }

  /** Loads `text` with the documents and meshes whose digests it or a document it reaches holds. */
  load(text, given = '') {
    const found = new Map();
    const queue = [text, given];
    while (queue.length) {
      for (const [digest] of queue.pop().matchAll(DIGEST)) {
        const entry = this.entries.get(digest);
        if (!entry || found.has(digest)) continue;
        found.set(digest, entry);
        if (entry.kind !== 'mesh') queue.push(entry.text);
      }
    }
    const texts = (mesh) => [...found.values()].filter((e) => (e.kind === 'mesh') === mesh).map((e) => e.text);
    return this.#evaluator.load(text, texts(false), { meshes: texts(true), maxBytes: MAX_RESULT });
  }
}

/** The JSON of a report's entries as a tool returns them: `unsupported` only when it holds one. */
export function reported({ diagnostics, unsupported = [], pending, truncated }) {
  return {
    diagnostics: hinted(diagnostics),
    ...(unsupported.length && { unsupported: hinted(unsupported) }),
    ...(pending && { pending }),
    // The cut lists, by their place, which a tool keeps at the top of its result.
    ...(truncated && { truncated }),
  };
}

/**
 * Loads the definition `doc`: calls `use` with the loaded document, its JSON and its text and
 * returns its result, or returns the refusal. A document that holds a member past the evaluator's
 * scope is refused with `unsupported`.
 */
export function withDocument(env, doc, use) {
  const parsed = parse(env.evaluator, doc);
  return parsed.failure ?? withParsed(env, parsed, use);
}

/** As `withDocument`, for a document `parse` read. `given` is the JSON text of the values it is
 * evaluated with, whose pins are loaded too. */
export function withParsed({ bundle }, { text, json }, use, given) {
  if (own(json, 'kind') === 'package') {
    const diagnostic = { code: 'unsupported', path: '#/kind' };
    return { ok: false, ...reported({ diagnostics: [], unsupported: [{ diagnostic, message: 'a data package is read through the definition that pins it, not on its own; param_check checks one' }] }) };
  }
  const loaded = bundle().load(text, given);
  if (!loaded.ok) return { ok: false, ...reported(loaded) };
  return freeing(loaded.document, (document) => use(document, json, text));
}

/** The result of `use(document)`, with the document freed after it. */
export function freeing(document, use) {
  let result;
  try {
    result = use(document);
  } catch (e) {
    // After a trap inside a method the document counts as borrowed, so freeing it throws too.
    // The first exception is the one that says what happened.
    try { document.free(); } catch { /* as above */ }
    throw e;
  }
  document.free();
  return result;
}
