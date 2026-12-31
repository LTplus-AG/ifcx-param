/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

import assert from 'node:assert/strict';
import { it } from 'vitest';
import { CABINET } from './fixtures/cabinet.js';
import { localised, readDefinition, resolved, sameValue } from './definition.js';

const definition = readDefinition(CABINET);
const input = (id: string) => definition.inputs.find((candidate) => candidate.id === id)!;

it('ifcx-param#95 reads the inputs of a definition with units, limits, choices and scope', () => {
  const width = input('width');
  assert.deepEqual(
    [width.kind, width.unit, width.min, width.max, width.step, width.fallback, width.scope, width.optional],
    ['quantity', 'mm', '300', '1200', '50', 0.6, 'instance', false],
  );
  assert.equal(input('depth').scope, 'type', 'an input without a scope belongs to the type');
  assert.deepEqual([input('gap').optional, input('gap').unit, input('gap').fallback], [true, 'm', undefined]);
  assert.deepEqual([input('shelves').kind, input('shelves').unit, input('shelves').max], ['integer', undefined, '6']);
  assert.equal(input('doorKind').fallback, 'wood');
  assert.deepEqual(input('doorKind').options, [{ value: 'glass', label: { en: 'Glass', de: 'Glas' } }, { value: 'wood', label: 'wood' }]);
  assert.deepEqual(['de-CH', 'fr'].map((locale) => localised(width.label, locale)), ['Breite', 'Width']);
});

it('ifcx-param#95 finds the inputs a check reads through derived values', () => {
  assert.deepEqual(definition.checks.map(({ id, severity, reads }) => [id, severity, [...reads].sort()]), [
    ['shelfSpace', 'error', ['shelves', 'width']], ['wide', 'warning', ['width']],
  ]);
});

it('uses the default of an input that is not set, and compares references by what they name', () => {
  assert.deepEqual([resolved(input('width'), {}), resolved(input('width'), { width: 0.9 }), resolved(input('gap'), {})], [0.6, 0.9, undefined]);
  assert.deepEqual([sameValue({ ref: 'oak' }, { ref: 'oak' }), sameValue({ ref: 'oak' }, { ref: 'ash' }), sameValue(0.6, undefined)], [true, false, false]);
});
