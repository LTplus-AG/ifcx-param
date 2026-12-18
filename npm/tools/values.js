/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// What the check says of the values given to inputs, in flex cases and to an evaluation.
import { size } from './bounded.js';
import { MAX_RESULT, hinted, own, token } from './document.js';

/** The unit a bare number of each quantity type is read in, and the one the warning writes. */
const UNITS = {
  length: ['m', 'mm'], angle: ['rad', 'deg'], area: ['m2', 'mm2'], volume: ['m3', 'mm3'],
  mass: ['kg', 'kg'], power: ['W', 'W'], temperatureDifference: ['K', 'K'],
};

/** A list that holds entries up to half a result and counts them all. */
export class Tally {
  entries = [];
  total = 0;
  #left = MAX_RESULT / 2 - 1024;

  add(entry) {
    this.total += 1;
    if (this.#left <= 0) return;
    this.#left -= size(entry) + 1;
    // The first stays however long it is, for `bounded` to cut.
    if (this.#left > 0 || !this.entries.length) this.entries.push(entry);
  }

  /** The total by the list's place, when entries were left out. */
  cut(at) {
    return this.total > this.entries.length ? { [at]: this.total } : {};
  }
}

/** `result` with `warnings`, a tally, when it holds any. */
export function warned(result, warnings) {
  if (!warnings.total) return result;
  const truncated = { ...result.truncated, ...warnings.cut('/warnings') };
  return { ...result, warnings: warnings.entries, ...(Object.keys(truncated).length && { truncated }) };
}

/** Adds to `warnings` each bare number in `values` for a quantity input of `doc`, at `at`. Zero is
 * the same in every unit. A slot value's own `values` are stored ones, in SI, so they are right. */
export function bareNumbers(doc, values, at, warnings) {
  for (const [id, v] of Object.entries(values)) {
    const type = own(own(own(doc, 'inputs'), id), 'type');
    const units = typeof v === 'number' && v !== 0 && typeof type === 'string' && own(UNITS, type);
    if (!units) continue;
    const [si, unit] = units;
    // A quantity takes no exponent, which the text of a very large or small number has.
    const q = /e/.test(v) ? '700' : String(v);
    warnings.add({ path: `${at}/${token(id)}`, message: `a bare number for type ${type} is read in ${si}: this is ${v} ${si}. Write the unit, as in {"q": "${q}", "u": "${unit}"}` });
  }
}

/** The field path below `values` of the flex value that `diagnostic` rejects, or undefined when it
 * is about something else. */
function rejected({ attribute, pointer = '', path = '' }, values) {
  // The id of a declared input needs no escape in a path.
  const id = attribute ?? /^#\/inputs\/([^/]+)$/.exec(path)?.[1];
  return id !== undefined && own(values, id) !== undefined ? `${token(id)}${pointer}` : undefined;
}

/**
 * Runs the flex cases of `loaded`, whose JSON is `doc`, that give values, and adds to
 * `diagnostics` each value evaluation rejects, at its field path, but those with the code the
 * case expects. Returns the index of the first case not run by the time `until`, or undefined.
 */
export function rejectedValues(loaded, doc, until, diagnostics, maxBytes) {
  for (const [i, { values, expect }] of (own(doc, 'flex') ?? []).entries()) {
    if (!Object.keys(values).length) continue;
    if (Date.now() > until) return i;
    const { diagnostics: raised, truncated } = loaded.runCase(i, { maxBytes });
    const before = diagnostics.total;
    for (const { diagnostic, message } of raised) {
      const { kind, code } = diagnostic;
      const at = code === own(expect, 'error') ? undefined : rejected(diagnostic, values);
      if (at !== undefined) diagnostics.add(hinted([{ diagnostic: { kind, code, path: `#/flex/${i}/values/${at}` }, message }])[0]);
    }
    // Only rejected values come in so many that the evaluator cuts the list.
    if (diagnostics.total > before) diagnostics.total += (own(truncated, '/diagnostics') ?? raised.length) - raised.length;
  }
  return undefined;
}
