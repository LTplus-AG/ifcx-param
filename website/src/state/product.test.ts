/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

import { beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import { latestOnly } from '../engine/client.js';
import type { ProductEngine } from '../engine/core.js';
import { publicText, testClient, testEngine, testGallery } from '../engine/test-engine.js';
import { FINISHES } from '../stage/finishes.js';
import { COAT_RAIL, applyEdit } from './examples.js';
import { materialsOf } from './gallery.js';
import { morphFrames } from './morph.js';
import { createProduct, currentValue, type ProductStore } from './product.js';

let engine: ProductEngine;
let product: ProductStore;
const [basin, vessel] = testGallery().models;
const text = (model: typeof basin) => publicText(`gallery/${model.source}`);
beforeAll(() => { engine = testEngine(); });
beforeEach(() => {
  vi.stubGlobal('requestAnimationFrame', (run: () => void) => setTimeout(run, 0));
  const client = testClient(engine);
  product = createProduct({ live: client, seal: client });
});
const settled = () => vi.waitFor(() => { expect(product.getState().sealed).toBeDefined(); }, { timeout: 15_000 });

describe('a product on the bench', () => {
  it('changes to another one in a single step', async () => {
    await product.open(text(basin), materialsOf(basin));
    const seen: string[] = [];
    product.subscribe(({ definition, flexed, finishes }) => {
      const parts = flexed?.parts.map(({ name }) => name.replace('Body.', '')) ?? [];
      // Every part on the stage has a finish of the product it belongs to.
      seen.push(`${definition?.id} ${parts.every((part) => part in finishes)}`);
    });
    await product.open(text(vessel), materialsOf(vessel));
    expect(seen.length).toBeGreaterThan(0);
    expect(seen.every((state) => state.endsWith('true'))).toBe(true);
    expect(product.getState().definition?.id).toBe(vessel.definitionId!.split('@')[0]);
  });

  it('gives a preset the values and digests that the gallery baked, whatever was set before', async () => {
    await product.open(text(basin), materialsOf(basin));
    const [first, second] = basin.presets;
    product.reset(first.values);
    product.reset(second.values);
    await vi.waitFor(() => { for (const [input, value] of Object.entries(second.values)) expect(currentValue(product.getState(), input)).toBe(value); }, { timeout: 15_000 });
    await settled();
    expect(Object.fromEntries(product.getState().sealed!.parts.map((part) => [part.name, part.outputDigest]))).toEqual(second.stats!.outputDigests);
  });

  it('keeps the last product that evaluates while a check refuses the values', async () => {
    await product.open(text(basin), materialsOf(basin));
    await settled();
    const before = product.getState().flexed;
    product.set('bowls', 2);
    await vi.waitFor(() => { expect(product.getState().refused?.failedCheck).toBe('bowlsFit'); });
    expect(product.getState().flexed).toBe(before);
    product.set('bowls', 1);
    await vi.waitFor(() => { expect(product.getState().refused).toBeUndefined(); });
  });

  it('changes a finish without evaluating anything', async () => {
    await product.open(text(basin), materialsOf(basin));
    await settled();
    const { flexed, sealed } = product.getState();
    product.setFinish('chrome', FINISHES.brass);
    expect(product.getState()).toMatchObject({ finishes: { chrome: { id: 'brass' } }, own: { chrome: { id: 'chrome' } } });
    expect(product.getState().flexed).toBe(flexed);
    expect(product.getState().sealed).toBe(sealed);
    product.resetFinishes();
    expect(product.getState().finishes).toEqual(product.getState().own);
  });
});

it('walks numbers along their steps and switches everything else at once', async () => {
  await product.open(text(basin), materialsOf(basin));
  const { inputs } = product.getState().definition!;
  const at = morphFrames(inputs, {}, { width: 1.6, bowlForm: 'round' });
  expect(at(0.3)).toMatchObject({ bowlForm: 'round' });
  const { width } = at(0.3) as { width: number };
  expect(width).toBeGreaterThan(0.9);
  expect(width).toBeLessThan(1.6);
  expect(at(1)).toEqual({ width: 1.6, bowlForm: 'round' });
});

it('runs the newest job and drops the ones between', async () => {
  const ran: number[] = [];
  let release = () => {};
  const gate = new Promise<void>((resolve) => { release = resolve; });
  const run = latestOnly(async (input: number) => { ran.push(input); if (input === 1) await gate; return input; });
  const results = [run(1), run(2), run(3)];
  release();
  expect(await Promise.all(results)).toEqual([1, undefined, 3]);
  expect(ran).toEqual([1, 3]);
});

it('goes on after a job that fails', async () => {
  const run = latestOnly(async (input: number) => { if (input === 1) throw new Error('no'); return input; });
  const [first, second] = [run(1), run(2)];
  await expect(first).rejects.toThrow('no');
  expect(await second).toBe(2);
});

describe('the guided edits of the playground', () => {
  const source = publicText(COAT_RAIL.path);
  it.each(COAT_RAIL.edits)('$id', (edit) => {
    const changed = applyEdit(source, edit)!;
    expect(changed.text).not.toBe(source);
    expect(engine.open(changed.text).ok).toBe(edit.id !== 'typo');
    // Pressed once, it has nothing left to do.
    expect(applyEdit(changed.text, edit)).toBeUndefined();
  });
});
