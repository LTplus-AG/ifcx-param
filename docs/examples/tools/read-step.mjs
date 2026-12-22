/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// Reads an ISO 10303-21 file into plain values, as far as an IFC export needs it. A parameter is null (`$`),
// '*' as {derived: true}, a number, a boolean, a string, a list, {enum}, {ref} or {type, value}.

const TOKEN = /\s*(?:\/\*[\s\S]*?\*\/\s*)*(?:'((?:[^']|'')*)'|#(\d+)|\.([A-Z][A-Z0-9_]*)\.|([+-]?\d+(?:\.\d*(?:E[+-]?\d+)?)?)(?![\w.])|([A-Z][A-Z0-9_]*(?:-[A-Z0-9-]+)?)|([$*(),;=]))/y;

/** The text of a string token between its quotes. */
export function decodeString(s) {
  return s.replace(/''|\\\\|\\X2\\((?:[0-9A-F]{4})+)\\X0\\|\\X4\\((?:[0-9A-F]{8})+)\\X0\\|\\/g, (all, x2, x4) => {
    if (all === "''") return "'";
    if (all === '\\\\') return '\\';
    if (all === '\\') throw new Error(`a lone backslash in '${s}'`);
    const width = x2 ? 4 : 8;
    return (x2 ?? x4).match(new RegExp(`.{${width}}`, 'g')).map((h) => (x2 ? String.fromCharCode(parseInt(h, 16)) : String.fromCodePoint(parseInt(h, 16)))).join('');
  });
}

/** `{header: {NAME: parameters}, entities: Map of number to {type, args, integers}}` of the text of a file, `integers` how many of the numbers in each parameter of an instance are written without a point. */
export function readStep(text) {
  if (!text.startsWith('ISO-10303-21;') || !text.trimEnd().endsWith('END-ISO-10303-21;')) throw new Error('not a STEP file');
  let at = 0; let token; let integers = 0;
  const next = () => {
    TOKEN.lastIndex = at; const m = TOKEN.exec(text);
    if (!m) throw new Error(`no token at ${at}: ${JSON.stringify(text.slice(at, at + 40))}`);
    at = TOKEN.lastIndex;
    const [, string, ref, enumeration, number, word, sign] = m; if (number && !number.includes('.')) integers++;
    token = string !== undefined ? { value: decodeString(string) } : ref ? { value: { ref: Number(ref) } } : number ? { value: Number(number) }
      : enumeration ? { value: { T: true, F: false }[enumeration] ?? { enum: enumeration } } : word ? { word } : { sign };
  };
  const expect = (sign) => { next(); if (token.sign !== sign) throw new Error(`no ${sign} before ${at}`); };
  // Reads up to the closing bracket of a list that is open; `each` is called after each parameter.
  const list = (each) => {
    const out = []; next();
    if (token.sign === ')') return out;
    for (;;) {
      out.push(parameter()); each?.(); next();
      if (token.sign === ')') return out;
      if (token.sign !== ',') throw new Error(`no , before ${at}`);
      next();
    }
  };
  const parameter = () => {
    if (token.sign === '$') return null;
    if (token.sign === '*') return { derived: true };
    if (token.sign === '(') return list();
    if (token.word) { const type = token.word; expect('('); const [value, ...rest] = list(); if (rest.length) throw new Error(`${type} holds more than one value`); return { type, value }; }
    if (!Object.hasOwn(token, 'value')) throw new Error(`no parameter before ${at}`);
    return token.value;
  };
  const header = {}; const entities = new Map();
  const word = (w) => { next(); if (token.word !== w) throw new Error(`no ${w} before ${at}`); };
  word('ISO-10303-21'); expect(';'); word('HEADER'); expect(';');
  for (next(); token.word !== 'ENDSEC'; next()) { const name = token.word; expect('('); header[name] = list(); expect(';'); }
  expect(';'); word('DATA'); expect(';');
  for (next(); token.word !== 'ENDSEC'; next()) {
    const id = token.value?.ref; if (id === undefined || entities.has(id)) throw new Error(`no new instance before ${at}`);
    expect('='); next(); const type = token.word; expect('('); const counts = []; integers = 0; const args = list(() => { counts.push(integers); integers = 0; }); entities.set(id, { id, type, args, integers: counts }); expect(';');
  }
  return { header, entities };
}
