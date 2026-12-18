/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// The one bound on what a tool returns, MAX_RESULT. The evaluator cuts its lists as it writes them
// (`maxBytes`), so nothing far past the bound is built; this holds the whole result to it.
import { MAX_RESULT, bytes, isObject, token } from './document.js';

/** The least room a value is cut to. */
const MIN_ROOM = 256;

/** The bytes of `v` as JSON. */
export const size = (v) => bytes(JSON.stringify(v));

/** The start of `s` in at most `room` bytes of JSON, where one code unit takes six at most. */
function head(s, room) {
  const end = Math.floor(room / 6);
  // Not between the halves of a surrogate pair, nor in an escape of a path, `~0` or `~1`.
  return s.slice(0, /[\ud800-\udbff~]/.test(s.charAt(end - 1)) ? end - 1 : end);
}

/** `value`, or the part of it that fits `room` bytes: the first entries of a list, the smallest
 * members of an object, the start of a string. `cut(at, total)` notes each place cut. */
function fit(value, room, at, cut) {
  if (size(value) <= room) return value;
  if (typeof value === 'string') {
    cut(at, value.length);
    return head(value, room);
  }
  let left = room - 2;
  if (Array.isArray(value)) {
    const out = [];
    for (const v of value) {
      const weight = size(v) + 1;
      // A list of one huge entry still shows what it can of that one.
      if (weight > left && out.length) break;
      out.push(weight > left ? fit(v, left, `${at}/0`, cut) : v);
      left -= weight;
    }
    if (out.length < value.length) cut(at, value.length);
    return out;
  }
  return isObject(value) ? members(value, left, at, cut) : value;
}

/** The members of `object` in `room` bytes, in their order: the smallest first, and a list or an
 * object that is too long cut to an even share of what is left. `all` drops no member. */
function members(object, room, at, cut, all = false) {
  const weighed = Object.entries(object).map(([k, v]) => [k, v, size(v ?? null) + size(k) + 2]).sort((a, b) => a[2] - b[2]);
  const kept = new Map();
  let left = room;
  for (const [k, v, weight] of weighed) {
    const share = Math.floor(left / (weighed.length - kept.size));
    const spare = share - size(k) - 2;
    // A string is cut only when it would not fit alone, so a value is whole or left out.
    const long = typeof v === 'string' ? weight > room : weight > share && share >= MIN_ROOM;
    // Past the room, or under a name too long to leave any.
    if (!all && (long ? spare < MIN_ROOM && weight > left : weight > left)) break;
    const part = long || weight > left ? fit(v, Math.max(spare, MIN_ROOM), `${at}/${token(k)}`, cut) : v;
    kept.set(k, part);
    left -= part === v ? weight : size(part) + size(k) + 2;
  }
  if (kept.size < weighed.length) cut(at, weighed.length);
  return Object.fromEntries(Object.keys(object).filter((k) => kept.has(k)).map((k) => [k, kept.get(k)]));
}

/** `totals` as an object of about `room` bytes at most. */
function places(totals, room) {
  if (size([...totals]) <= room) return Object.fromEntries(totals);
  const depth = (at) => at.split('/').length;
  const kept = [['', totals.size]];
  let left = room - 64;
  for (const entry of [...totals].sort((a, b) => depth(a[0]) - depth(b[0]))) {
    left -= size(entry);
    if (left < 0) break;
    kept.push(entry);
  }
  return Object.fromEntries(kept);
}

/**
 * `result` in at most about `room` bytes of JSON. `doc`, which has its own limit, and `check`, a
 * result bounded already, are not counted. No top-level member is dropped, so a verdict stays
 * beside what explains it. `truncated` maps the JSON Pointer of each place cut to its size in all:
 * the entries of a list or an object, the UTF-16 code units of a string. A count the evaluator
 * gave stands, since the list here is already its cut one. Where the places alone are too many, it
 * holds the outermost, and under "" the number of them all.
 */
export function bounded(result, room = MAX_RESULT) {
  const { doc, check, ...whole } = result;
  if (size(whole) <= room) return result;
  const { truncated, ...counted } = whole;
  const reserve = Math.floor(room / 16);
  const totals = new Map(Object.entries(truncated ?? {}));
  const cut = (at, total) => { if (!totals.has(at)) totals.set(at, total); };
  const kept = members(counted, room - reserve, '', cut, true);
  return { ...result, ...kept, truncated: places(totals, reserve) };
}
