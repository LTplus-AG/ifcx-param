/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

import { describe, expect, it } from 'vitest';
import { readDefinition, type PanelInput } from '../definition/definition.js';
import { publicText, testEngine, testGallery } from '../engine/test-engine.js';
import { brokenLimits, typedValue } from './limits.js';

const width: PanelInput = { id: 'width', kind: 'quantity', unit: 'mm', min: '500', max: '2400', optional: false, scope: 'type', order: 0 };
const bowls: PanelInput = { id: 'bowls', kind: 'integer', min: '1', max: '2', optional: false, scope: 'type', order: 1 };

describe('a number that is typed', () => {
  it('is read with a comma and with grouped thousands', () => {
    expect(['950', '950,5', '1 200', '1\u202f200', '1\u2019200', "1'200"].map((text) => typedValue(text, width))).toEqual([0.95, 0.9505, 1.2, 1.2, 1.2, 1.2]);
  });

  it('ends at the limits, like the slider', () => {
    expect([typedValue('99999', width), typedValue('-3', width)]).toEqual([2.4, 0.5]);
    expect(typedValue('99999', { ...width, max: undefined })).toBe(99.999);
  });

  it('is whole where the input is', () => {
    expect(['1.6', '1.2', '-3', '7'].map((text) => typedValue(text, bowls))).toEqual([2, 1, 1, 2]);
  });

  it('is nothing when it is no number', () => {
    expect(['', 'wide', '1 20', '12 0000'].map((text) => typedValue(text, width))).toEqual([undefined, undefined, undefined, undefined]);
  });
});

it('says in words which limits the evaluator found broken', async () => {
  const [basin] = testGallery().models;
  const engine = testEngine();
  const opened = engine.open(publicText(`gallery/${basin.source}`));
  if (!opened.ok) throw new Error('The washbasin does not load');
  const definition = readDefinition(opened.product.canonical);
  const { min, max } = definition.inputs.find(({ id }) => id === 'width')!;
  const refused = await engine.flex(opened.product.digest, { width: 99 });
  if (refused.ok) throw new Error('A washbasin of 99 m evaluates');
  expect(brokenLimits(refused.message, definition)).toBe(`Width can be from ${min} to ${max} mm`);
  expect(brokenLimits('range at #/inputs/unknown', definition)).toBeUndefined();
  expect(brokenLimits('something else', definition)).toBeUndefined();
});
