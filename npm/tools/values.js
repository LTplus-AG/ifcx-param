/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// What the tools say of the values given to inputs, in flex cases and to an evaluation.
import { child, hinted, isObject, own, token, tokens } from './document.js';

/** The unit a bare number of each quantity type is read in, and the other one often meant. A
 * dimensionless input is not here: a bare number is its right form. */
const UNITS = {
  length: ['m', 'mm'], angle: ['rad', 'deg'], area: ['m2', 'mm2'], volume: ['m3', 'mm3'],
  mass: ['kg', 'g'], power: ['W'], temperatureDifference: ['K'],
  pressure: ['Pa', 'bar'], time: ['s', 'min'], volumetricFlow: ['m3/s', 'm3/h'], voltage: ['V'], current: ['A'],
};

/** The most rejected values listed, more than a result holds. The rest are counted. */
const MOST = 10_000;

/** The shortest decimal of `v`, written without an exponent, as the `q` of a quantity. */
function decimal(v) {
  const [, sign, whole, part = '', e] = /^(-?)(\d+)(?:\.(\d+))?(?:e(.+))?$/.exec(String(v));
  if (!e) return String(v);
  const at = whole.length + Number(e);
  const digits = whole + part;
  return sign + (at > 0 ? digits.padEnd(at, '0') : `0.${'0'.repeat(-at)}${digits}`);
}

/** A warning for each bare number in `values` for a quantity input of `doc`. Zero is the same in
 * every unit. A slot value's own `values` are stored ones, in SI, so they are right. */
export function bareNumbers(doc, values) {
  return Object.entries(values).flatMap(([id, v]) => {
    const type = own(own(own(doc, 'inputs'), id), 'type');
    const units = typeof v === 'number' && v !== 0 && typeof type === 'string' && own(UNITS, type);
    if (!units) return [];
    const [si, other] = units;
    const literal = (u) => `{"q": "${decimal(v)}", "u": "${u}"}`;
    const meant = other ? `, or ${literal(other)} if ${other} was meant` : '';
    return [{ path: `/values/${token(id)}`, message: `a bare number for type ${type} is read in ${si}: this is ${v} ${si}. Write the unit: ${literal(si)}${meant}` }];
  });
}

/** A warning for each string in the slot values of `values` that is not in NFC. The evaluator puts
 * the other strings in NFC, but compares these as they are stored (spec/value-resolution.md, Stored
 * values), so one may miss a row or a key that looks the same. */
export function notNfc(values) {
  const stored = (v, at) => {
    if (typeof v !== 'string') return Object.entries(own(v, 'values') ?? {}).flatMap(([id, held]) => stored(held, `${at}/values/${token(id)}`));
    return v === v.normalize('NFC') ? [] : [{ path: at, message: 'the text is not in NFC, so it equals no text of a definition or a table, even one that looks the same. Store it in NFC' }];
  };
  return Object.entries(values).flatMap(([id, v]) => (isObject(v) ? stored(v, `/values/${token(id)}`) : []));
}

/** A warning for each value of the failed flex case `result` that is expected as a bare number and
 * differs though the evaluated number is the same: the value is a quantity, and a bare number is an
 * integer. */
export function bareExpected({ index, mismatches = [], expected, actual }) {
  return mismatches.flatMap((at) => {
    const [want, got] = [expected, actual].map((o) => tokens(at).reduce(child, o));
    if (typeof want !== 'number' || want !== got) return [];
    const literal = (u) => `{"q": "${decimal(want)}", "u": "${u}"}`;
    return [{ path: `#/flex/${index}/expect${at}`, message: `the value is a quantity, and a bare number is an integer. Write its unit: ${literal('1')} if it is dimensionless, or its SI unit, as ${literal('m')} for a length` }];
  });
}

/** The field path below `values` of the flex value that `diagnostic` rejects, or undefined when it
 * is about something else. */
function rejected({ attribute, pointer = '', path = '' }, values) {
  // The id of a declared input needs no escape in a path.
  const id = attribute ?? /^#\/inputs\/([^/]+)$/.exec(path)?.[1];
  return id !== undefined && own(values, id) !== undefined ? `${token(id)}${pointer}` : undefined;
}

/**
 * Runs the flex cases of `loaded`, whose JSON is `doc`, that give values, until the time `until`.
 * Returns `diagnostics`, the values evaluation rejects, each at its field path, but the one an
 * evaluation error the case expects is about; `total`, their number; and `left`, the index of the
 * first case not run, if any.
 */
export function rejectedValues(loaded, doc, until, maxBytes) {
  const diagnostics = [];
  let total = 0;
  for (const [i, { values, expect }] of (own(doc, 'flex') ?? []).entries()) {
    if (!Object.keys(values).length) continue;
    if (Date.now() > until) return { diagnostics, total, left: i };
    const { diagnostics: raised, truncated } = loaded.runCase(i, { maxBytes });
    const found = raised.flatMap(({ diagnostic, message }) => {
      const { kind, code } = diagnostic;
      // A case can expect an evaluation error only (spec/error-codes.md, Rules).
      const at = kind === 'evaluation' && code === own(expect, 'error') ? undefined : rejected(diagnostic, values);
      return at === undefined ? [] : hinted([{ diagnostic: { kind, code, path: `#/flex/${i}/values/${at}` }, message }]);
    });
    // Only rejected values come in so many that the evaluator cuts the list.
    if (found.length) total += found.length + (own(truncated, '/diagnostics') ?? raised.length) - raised.length;
    diagnostics.push(...found.slice(0, MOST - diagnostics.length));
  }
  return { diagnostics, total };
}
