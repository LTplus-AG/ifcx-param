/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// RFC 6902 JSON Patch on a document (ADR 0020, D6): a batch applies in order, all or nothing.
import { MAX_DOCUMENT, child, isIndex, isObject, own, tokens } from './document.js';

/** The most operations one batch may hold. */
export const MAX_OPS = 1000;

const MEMBERS = { add: ['value'], replace: ['value'], test: ['value'], remove: [], move: ['from'], copy: ['from'] };

class PatchError extends Error {}
const fail = (message) => { throw new PatchError(message); };

function pointer(op, name) {
  const at = own(op, name);
  if (typeof at !== 'string') fail(`\`${name}\` must be a JSON Pointer string`);
  return tokens(at) ?? fail(at.startsWith('#')
    ? `${at} is a field path: drop the leading # for a patch pointer`
    : `${at} is not a JSON Pointer: it starts with / and writes ~ as ~0 and / as ~1`);
}

/** The container of the last token of `path` in `root.value`, and that token. The whole document
 * is the member `value` of `root`. */
function locate(root, path) {
  if (!path.length) return [root, 'value'];
  let at = root.value;
  for (const t of path.slice(0, -1)) {
    at = child(at, t);
    if (at === undefined) fail(`nothing is at ${t}`);
  }
  if (at === null || typeof at !== 'object') fail('the parent is neither an object nor an array');
  return [at, path.at(-1)];
}

function read(root, path) {
  const [at, t] = locate(root, path);
  const v = child(at, t);
  return v === undefined ? fail(`nothing is at ${t}`) : v;
}

// A plain assignment to `__proto__` would set the prototype instead of a member.
const put = (o, k, value) => Object.defineProperty(o, k, { value, writable: true, enumerable: true, configurable: true });

function add(root, path, value) {
  const [at, t] = locate(root, path);
  if (!Array.isArray(at)) { put(at, t, value); return; }
  const i = t === '-' ? at.length : isIndex(t) ? Number(t) : NaN;
  if (!(i <= at.length)) fail(`${t} is no index of an array of ${at.length} items`);
  at.splice(i, 0, value);
}

/** Replaces the value that is at `path`, in place, so an object keeps its order of members. */
function replace(root, path, value) {
  read(root, path);
  const [at, t] = locate(root, path);
  put(at, t, value);
}

function remove(root, path) {
  const old = read(root, path);
  if (!path.length) fail('the whole document cannot be removed');
  const [at, t] = locate(root, path);
  if (Array.isArray(at)) at.splice(Number(t), 1);
  else delete at[t];
  return old;
}

/** RFC 6902, 4.6: equal JSON values, whatever the order of members. */
function equal(a, b) {
  if (Array.isArray(a)) return Array.isArray(b) && a.length === b.length && a.every((v, i) => equal(v, b[i]));
  if (!isObject(a)) return a === b;
  const keys = Object.keys(a);
  return isObject(b) && keys.length === Object.keys(b).length && keys.every((k) => Object.hasOwn(b, k) && equal(a[k], b[k]));
}

/** The JSON text of a value about to be inserted, counted so that copies cannot double a
 * document at every step: one batch inserts at most one document's bytes. */
function budget() {
  let left = MAX_DOCUMENT;
  return (value) => {
    const text = JSON.stringify(value);
    left -= text.length;
    if (left < 0) fail(`the batch inserts more than ${MAX_DOCUMENT} bytes`);
    return JSON.parse(text);
  };
}

/** `{value}`, the patched copy of `doc`, or `{problems}`, the operation that did not apply. */
export function patch(doc, ops) {
  if (ops.length > MAX_OPS) return { problems: [{ path: '/ops', message: `more than ${MAX_OPS} operations` }] };
  const root = { value: JSON.parse(JSON.stringify(doc)) };
  const inserted = budget();
  for (const [i, op] of ops.entries()) {
    try {
      const kind = own(op, 'op');
      const needs = own(MEMBERS, kind) ?? fail('`op` must be add, remove, replace, move, copy or test');
      const path = pointer(op, 'path');
      const from = needs.includes('from') ? pointer(op, 'from') : undefined;
      if (needs.includes('value') && own(op, 'value') === undefined) fail(`${kind} needs a \`value\``);
      if (kind === 'test') {
        if (!equal(read(root, path), op.value)) fail('the value differs from the one tested');
      } else if (kind === 'add') add(root, path, inserted(op.value));
      else if (kind === 'copy') add(root, path, inserted(read(root, from)));
      else if (kind === 'remove') remove(root, path);
      else if (kind === 'replace') replace(root, path, inserted(op.value));
      else {
        if (path.length > from.length && from.every((t, k) => t === path[k])) fail('a value cannot move into itself');
        if (from.length) add(root, path, remove(root, from));
      }
    } catch (e) {
      if (e instanceof RangeError) return { problems: [{ path: `/ops/${i}`, message: 'the document nests too deep' }] };
      if (!(e instanceof PatchError)) throw e;
      return { problems: [{ path: `/ops/${i}`, message: e.message }] };
    }
  }
  return root;
}
