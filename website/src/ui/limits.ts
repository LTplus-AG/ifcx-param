/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

/** The limits of an input: what becomes of a number that is typed, and how a value outside them is explained. */

import { localised, type PanelDefinition, type PanelInput } from '../definition/definition.js';
import { readDecimal, toSi } from '../definition/quantity.js';
import { UNIT_NAMES } from './format.js';

/** `1 200` and `1’200`, as thousands are often written. */
const GROUPS = /(?<=\d)[\s'\u2019](?=\d{3}(?!\d))/g;

/**
 * The value of a number typed for an input. Like the slider it ends at the limits, and a whole-number input gets a
 * whole number. Undefined when the text is no number.
 */
export function typedValue(text: string, { kind, unit = '1', min, max }: PanelInput): number | undefined {
  const typed = readDecimal(text.replace(GROUPS, ''));
  if (typed === undefined) return undefined;
  const decimal = min !== undefined && Number(typed) < Number(min) ? min : max !== undefined && Number(typed) > Number(max) ? max : typed;
  return kind === 'integer' ? Math.round(Number(decimal)) : toSi({ q: decimal, u: unit });
}

/** The evaluator names a limit by its place in the document: `range at #/inputs/width`. */
const OUT_OF_RANGE = /^range at #\/inputs\/([^/]+)$/;

/** The limits that a value broke, in words. An edit of the definition can leave a value outside them. */
export function brokenLimits(message: string, definition: PanelDefinition | undefined): string | undefined {
  const id = OUT_OF_RANGE.exec(message)?.[1];
  const input = id === undefined ? undefined : definition?.inputs.find((entry) => entry.id === id);
  if (!input || (input.min === undefined && input.max === undefined)) return undefined;
  const unit = UNIT_NAMES[input.unit ?? '1'] ?? input.unit;
  const name = localised(input.label, 'en') ?? input.id;
  const limits = input.min === undefined ? `at most ${input.max}` : input.max === undefined ? `at least ${input.min}` : `from ${input.min} to ${input.max}`;
  return `${name} can be ${limits}${unit === '\u00b0' || !unit ? unit : ` ${unit}`}`;
}
