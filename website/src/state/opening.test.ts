/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

/** `UPDATE_OPENINGS=1` writes the stored evaluations of the gallery; without it they are compared with the engine. */

import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { gunzipSync, gzipSync } from 'node:zlib';
import { beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import type { EngineClient } from '../engine/client.js';
import type { ProductEngine } from '../engine/core.js';
import type { EngineCall, EngineCalls, EngineReply } from '../engine/types.js';
import { bakedValues, openText, publicText, testClient, testEngine, testGallery } from '../engine/test-engine.js';
import { FIRST, materialsOf, type GalleryModel } from './gallery.js';
import { decodeOpening, encodeOpening, openingPath, type Opening } from './opening.js';
import { createProduct } from './product.js';

const { models } = testGallery();
const [basin, vessel] = models;
const file = (slug: string) => new URL(`../../public/${openingPath(slug)}`, import.meta.url);
const stored = ({ slug }: GalleryModel) => decodeOpening(gunzipSync(readFileSync(file(slug))));

let engine: ProductEngine;
beforeAll(() => { engine = testEngine(); });

async function evaluated(model: GalleryModel): Promise<Opening> {
  const source = publicText(`gallery/${model.source}`);
  const opened = openText(engine, source);
  const flexed = await engine.flex(opened.digest, bakedValues(model));
  if (!flexed.ok) throw new Error(`${model.slug} does not evaluate`);
  // What the evaluation took belongs to the machine and the engine that stored it, not to the product.
  const { solids: { total } } = flexed;
  return { opened, source, flexed: { ...flexed, milliseconds: 0, solids: { ...flexed.solids, evaluated: total } } };
}

describe.each(models)('the stored evaluation of $slug', (model) => {
  it('is what the engine gives', async () => {
    const bytes = encodeOpening(await evaluated(model));
    if (process.env.UPDATE_OPENINGS) {
      mkdirSync(new URL('.', file(model.slug)), { recursive: true });
      writeFileSync(file(model.slug), gzipSync(bytes, { level: 9 }));
    }
    expect(gunzipSync(readFileSync(file(model.slug))).equals(bytes)).toBe(true);
  });

  it('has every corner within a micrometre and every normal', async () => {
    const { flexed } = await evaluated(model);
    const { flexed: read } = stored(model);
    expect(read.parts.map(({ name, triangles }) => [name, triangles])).toEqual(flexed.parts.map(({ name, triangles }) => [name, triangles]));
    let [apart, turned] = [0, 0];
    flexed.parts.forEach((part, index) => {
      const { positions, normals } = read.parts[index];
      expect(positions.length).toBe(part.positions.length);
      part.positions.forEach((value, at) => { apart = Math.max(apart, Math.abs(value - positions[at])); });
      part.normals.forEach((value, at) => { turned = Math.max(turned, Math.abs(value - normals[at])); });
    });
    expect(apart).toBeLessThan(1e-6);
    expect(turned).toBeLessThan(1e-3);
  });
});

it('is preloaded for the product that opens the gallery', () => {
  expect(models[0].slug).toBe(FIRST);
});

describe('a product shown from its stored evaluation', () => {
  let release: () => void;
  let client: EngineClient;
  const calls: string[] = [];
  /** An evaluator that answers only after `release`. */
  beforeEach(() => {
    const ready = new Promise<void>((resolve) => { release = resolve; });
    const engineClient = testClient(engine);
    calls.length = 0;
    client = {
      ...engineClient,
      async call<K extends EngineCall>(name: K, ...args: Parameters<EngineCalls[K]>): Promise<EngineReply<K>> {
        calls.push(name);
        await ready;
        return engineClient.call(name, ...args);
      },
    };
  });
  const digests = (product: ReturnType<typeof createProduct>) => Object.fromEntries(product.getState().sealed!.parts.map((part) => [part.name, part.outputDigest]));
  const settled = (product: ReturnType<typeof createProduct>) => vi.waitFor(() => { expect(product.getState().sealed).toBeDefined(); }, { timeout: 15_000 });

  it('stands there without the evaluator, which then puts its own result in the same view', async () => {
    const product = createProduct({ live: client, seal: client });
    product.preview(stored(basin), materialsOf(basin));
    const before = product.getState();
    expect(before.flexed!.parts.length).toBeGreaterThan(0);
    expect(before.definition!.inputs.length).toBeGreaterThan(0);
    expect([before.worked, before.sealed, calls]).toEqual([undefined, undefined, []]);
    release();
    await product.evaluate();
    await settled(product);
    const after = product.getState();
    expect(after.flexed).not.toBe(before.flexed);
    expect(after.worked).toMatchObject({ first: true });
    expect(after.opening).toBe(before.opening);
    expect(digests(product)).toEqual(basin.stats!.outputDigests);
  });

  it('takes a change before the evaluator is there', async () => {
    const product = createProduct({ live: client, seal: client });
    product.preview(stored(basin), materialsOf(basin));
    const before = product.getState().flexed!.bounds.max[0];
    product.set('width', 1.2);
    product.set('width', 1.4);
    release();
    await settled(product);
    expect(product.getState().values).toEqual({ width: 1.4 });
    expect(product.getState().flexed!.bounds.max[0]).not.toBe(before);
    expect(calls.filter((name) => name === 'open')).toHaveLength(1);
  });

  it('gives way to another one that comes before the evaluator', async () => {
    const product = createProduct({ live: client, seal: client });
    product.preview(stored(basin), materialsOf(basin));
    const first = product.evaluate();
    product.preview(stored(vessel), materialsOf(vessel));
    const second = product.evaluate();
    release();
    await Promise.all([first, second]);
    await settled(product);
    expect(product.getState().error).toBeUndefined();
    expect(digests(product)).toEqual(vessel.stats!.outputDigests);
  });
});
