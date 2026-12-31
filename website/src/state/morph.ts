/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

/** From some values to others: numbers travel along the steps their input allows, and everything else switches first. */

import { resolved, type PanelInput } from '../definition/definition.js';
import { toSi } from '../definition/quantity.js';
import type { Values } from '../engine/types.js';

const ease = (t: number) => 1 - (1 - t) ** 3;

/** The nearest value on the input's step, exactly as a file stores it. */
export function snapped(input: PanelInput, value: number): number {
  if (input.kind === 'integer') return Math.round(value);
  const unit = input.unit ?? '1';
  const one = toSi({ q: '1', u: unit }) ?? 1;
  const step = input.step === undefined ? undefined : Number(input.step);
  const shown = value / one;
  const base = input.min === undefined ? 0 : Number(input.min);
  const places = Math.max(...[input.step, input.min].map((text) => text?.split('.')[1]?.length ?? 0), step === undefined ? 6 : 0);
  const near = step ? base + Math.round((shown - base) / step) * step : shown;
  const limited = Math.min(input.max === undefined ? Infinity : Number(input.max), Math.max(input.min === undefined ? -Infinity : base, near));
  return toSi({ q: limited.toFixed(places), u: unit }) ?? value;
}

export function morphFrames(inputs: readonly PanelInput[], from: Values, target: Values): (share: number) => Values {
  const moving = inputs.flatMap((input) => {
    const [start, end] = [resolved(input, from), target[input.id]];
    return typeof start === 'number' && typeof end === 'number' && start !== end && !input.options ? [{ input, start, end }] : [];
  });
  return (share) => ({
    ...from, ...target,
    ...(share >= 1 ? {} : Object.fromEntries(moving.map(({ input, start, end }) => [input.id, snapped(input, start + (end - start) * ease(share))]))),
  });
}
