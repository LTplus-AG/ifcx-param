/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// Writes an ISO 10303-21 file: strings, reals, parameters and instances (export-ifc4.md, Strings and Reals).

const hex = (n, width) => n.toString(16).toUpperCase().padStart(width, '0');
// A run of characters that share an encoding: printable ASCII, the rest of the BMP, or beyond it.
const RUN = /[\x20-\x7e]+|[\0-\x1f\x7f-\uffff]+|[\u{10000}-\u{10ffff}]+/gu;
/** A string as a STEP string token: NFC, then printable ASCII with `'` and `\` doubled, else `\X2\` or `\X4\` runs. */
export function stepString(s) {
  if (!s.isWellFormed()) throw new Error('a string holds a lone surrogate');
  const runs = s.normalize('NFC').match(RUN) ?? [];
  return `'${runs.map((run) => {
    const code = run.codePointAt(0);
    if (code >= 0x20 && code <= 0x7e) return run.replaceAll("'", "''").replaceAll('\\', '\\\\');
    const [open, width] = code > 0xffff ? ['\\X4\\', 8] : ['\\X2\\', 4];
    return `${open}${[...run].map((c) => hex(c.codePointAt(0), width)).join('')}\\X0\\`;
  }).join('')}'`;
}

/** A real as the digits of its canonical JSON form with a point and an upper-case exponent: `0.`, `0.45`, `1.E-7`. */
export function stepReal(x) {
  if (!Number.isFinite(x)) throw new Error('a real is not finite');
  const [mantissa, exponent] = JSON.stringify(x).split('e');
  return `${mantissa.includes('.') ? mantissa : `${mantissa}.`}${exponent === undefined ? '' : `E${exponent}`}`;
}

// Parameters that are not a plain string, number, boolean, null or list.
class Token { constructor(text) { this.text = text; } }
export const DERIVED = new Token('*');
export const int = (n) => { if (!Number.isSafeInteger(n)) throw new Error(`${n} is not an integer`); return new Token(String(n)); };
export const enumeration = (name) => { if (!/^[A-Z][A-Z0-9_]*$/.test(name)) throw new Error(`${name} is not an enumeration value`); return new Token(`.${name}.`); };
/** A value of a defined type, such as `IFCLABEL('a')`. */
export const typed = (type, value) => new Token(`${type.toUpperCase()}(${parameter(value)})`);

export function parameter(v) {
  if (v === null || v === undefined) return '$';
  if (v instanceof Token) return v.text;
  if (typeof v === 'string') return stepString(v);
  if (typeof v === 'number') return stepReal(v);
  if (typeof v === 'boolean') return v ? '.T.' : '.F.';
  if (Array.isArray(v)) return `(${v.map(parameter).join(',')})`;
  throw new Error('not a STEP parameter');
}

/** The instances of a file in the order they are added. `add` returns the reference to use as a parameter. */
export class StepFile {
  #lines = [];
  get size() { return this.#lines.length; }
  /** Takes back every instance after the first `size`. */
  cut(size) { this.#lines.length = size; }
  add(entity, ...parameters) {
    const ref = new Token(`#${this.#lines.length + 1}`);
    this.#lines.push(`${ref.text}=${entity.toUpperCase()}(${parameters.map(parameter).join(',')});`);
    return ref;
  }
  text({ description, name, author = '', timeStamp, preprocessor, system, schema }) {
    return ['ISO-10303-21;', 'HEADER;',
      `FILE_DESCRIPTION(${parameter([description])},'2;1');`,
      `FILE_NAME(${[name, timeStamp, [author], [''], preprocessor, system, ''].map(parameter).join(',')});`,
      `FILE_SCHEMA(${parameter([schema])});`, 'ENDSEC;', 'DATA;', ...this.#lines, 'ENDSEC;', 'END-ISO-10303-21;', ''].join('\n');
  }
}
