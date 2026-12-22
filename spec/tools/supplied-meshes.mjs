/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// A vector file's `pins` and supplied `meshes` (spec/evaluation.md, Vectors): `pins` a list of mesh
// digests, `meshes` an object whose every value, pinned or not, is within `limitEmbedded` and
// `limitJsonDepth`, the numbers read from the table of spec/limits.md. The crate's conformance
// runner applies the same checks through `Meshes::insert`.
import { readFileSync } from 'node:fs';

const LIMITS = readFileSync(new URL('../limits.md', import.meta.url), 'utf8').split('\n');
const number = (code) => {
  const row = LIMITS.find((l) => l.split('|')[2]?.trim() === `\`${code}\``);
  return Number(/^[\d,]+/.exec(row.split('|')[4].trim())[0].replaceAll(',', ''));
};
const LIMIT_EMBEDDED = number('limitEmbedded');
const LIMIT_JSON_DEPTH = number('limitJsonDepth');

// Whether the text `s`, JSON or not, nests deeper than `limit`: `[` and `{` count up and `]` and
// `}` down outside strings, and a backslash in a string skips the next character. For JSON this is
// its nesting: a scalar has depth 0, an array or object one more than its deepest member.
function deeperThan(s, limit) {
  let depth = 0; let quoted = false;
  for (let i = 0; i < s.length; i++) {
    const c = s[i];
    if (quoted) { if (c === '\\') i++; else if (c === '"') quoted = false; }
    else if (c === '"') quoted = true;
    else if (c === '[' || c === '{') { if (++depth > limit) return true; }
    else if (c === ']' || c === '}') depth--;
  }
  return false;
}

// The intake limit a `meshes` value exceeds, or null. A string is the bytes as they stand; any
// other value stands for its RFC 8785 bytes, which JSON.stringify matches in length and nesting.
export function intakeError(value, embedded = LIMIT_EMBEDDED, depth = LIMIT_JSON_DEPTH) {
  const bytes = typeof value === 'string' ? value : JSON.stringify(value);
  if (Buffer.byteLength(bytes, 'utf8') > embedded) return 'limitEmbedded';
  if (deeperThan(bytes, depth)) return 'limitJsonDepth';
  return null;
}

// Checks the file's `pins` and `meshes` through `ok`, mesh digests matching `DIGEST`, and returns
// the pin list as a Set and the meshes; either is empty when it fails its check.
export function supplied(bundle, ok, DIGEST) {
  ok(Number.isInteger(LIMIT_EMBEDDED) && Number.isInteger(LIMIT_JSON_DEPTH)
    && intakeError('[]', 9, 1) === null && intakeError('[[]]', 9, 1) === 'limitJsonDepth'
    && intakeError('"[["', 9, 1) === null && intakeError({ a: [] }, 9, 1) === 'limitJsonDepth'
    && intakeError('éa', 3, 9) === null && intakeError('éé', 3, 9) === 'limitEmbedded'
    && [['x', true], [']', false], ['"a\\\\"', true], ['\\"', false], ['"\\é"', true], ['"\\😀"', true], ['"\\"', false]]
      .every(([prefix, deep]) => (intakeError(prefix + '['.repeat(LIMIT_JSON_DEPTH + 1)) === 'limitJsonDepth') === deep),
  'self-check: the intake limits are read from limits.md and count nesting outside strings, in bytes that are not JSON too, and UTF-8 bytes');
  const list = Object.hasOwn(bundle, 'pins') ? bundle.pins : [];
  const pinsOk = ok(Array.isArray(list) && list.every((p) => typeof p === 'string' && DIGEST.test(p)), 'pins is a list of mesh digests');
  const held = Object.hasOwn(bundle, 'meshes') ? bundle.meshes : {};
  const meshesOk = ok(held !== null && typeof held === 'object' && !Array.isArray(held), 'meshes is an object');
  const meshes = meshesOk ? held : {};
  for (const [d, v] of Object.entries(meshes)) {
    const e = intakeError(v);
    ok(e === null, `meshes ${d}: within the intake limits, not ${e}`);
  }
  return { pins: new Set(pinsOk ? list : []), meshes };
}
