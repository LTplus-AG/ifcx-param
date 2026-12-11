/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// The intake limits a vector file's supplied meshes pass (spec/evaluation.md, Vectors): every
// `meshes` value, pinned or not, within `limitEmbedded` and `limitJsonDepth`, the numbers read
// from the table of spec/limits.md. The crate's conformance runner applies the same two through
// `Meshes::insert`.
import { readFileSync } from 'node:fs';

const number = (code) => {
  const text = readFileSync(new URL('../limits.md', import.meta.url), 'utf8');
  const row = text.split('\n').find((l) => l.split('|')[2]?.trim() === `\`${code}\``);
  return Number(/^[\d,]+/.exec(row.split('|')[4].trim())[0].replaceAll(',', ''));
};
export const LIMIT_EMBEDDED = number('limitEmbedded');
export const LIMIT_JSON_DEPTH = number('limitJsonDepth');

// The deepest nesting of the JSON text `s`: a scalar 0, an array or object one more than its
// deepest member. Brackets inside strings do not count.
export function jsonDepth(s) {
  let depth = 0; let max = 0; let quoted = false;
  for (let i = 0; i < s.length; i++) {
    const c = s[i];
    if (quoted) { if (c === '\\') i++; else if (c === '"') quoted = false; }
    else if (c === '"') quoted = true;
    else if (c === '[' || c === '{') max = Math.max(max, ++depth);
    else if (c === ']' || c === '}') depth--;
  }
  return max;
}

// The intake limit a `meshes` value exceeds, or null. A string is the bytes as they stand; any
// other value stands for its RFC 8785 bytes, which JSON.stringify matches in length and nesting.
export function intakeError(value) {
  const bytes = typeof value === 'string' ? value : JSON.stringify(value);
  if (Buffer.byteLength(bytes, 'utf8') > LIMIT_EMBEDDED) return 'limitEmbedded';
  if (jsonDepth(bytes) > LIMIT_JSON_DEPTH) return 'limitJsonDepth';
  return null;
}
