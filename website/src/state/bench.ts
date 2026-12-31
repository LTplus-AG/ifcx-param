/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

/**
 * The product on the bench: the one that the hero shows and every section below reads.
 *
 * The first one comes from a stored evaluation, so that a visitor sees it before the evaluator has loaded. The page
 * evaluates it itself once it is on the screen, or with the first change if that comes sooner.
 */

import { create } from 'zustand';
import { useStore } from 'zustand';
import { pageEngines } from '../engine/client.js';
import type { Values } from '../engine/types.js';
import { FIRST, materialsOf, loadGallery, loadSource, type Gallery, type GalleryModel } from './gallery.js';
import { loadOpening, type Opening } from './opening.js';
import { createProduct, type ProductState, type ProductStore } from './product.js';

interface BenchState {
  gallery?: Gallery;
  model?: GalleryModel;
  /** Chosen, and not on the bench yet. */
  coming?: GalleryModel;
  error?: string;
  /** This device has evaluated a product, or cannot. What a visitor does not see yet waits for it. */
  evaluated: boolean;
}

export const useBench = create<BenchState>(() => ({ evaluated: false }));

let store: ProductStore | undefined;
/** Created on first use, so that a test can import a component without starting a worker. */
export function benchProduct(): ProductStore {
  store ??= createProduct(pageEngines());
  return store;
}
export const useProduct = <T,>(select: (state: ProductState) => T): T => useStore(benchProduct(), select);

const report = (error: unknown): void => useBench.setState({ coming: undefined, evaluated: true, error: error instanceof Error ? error.message : String(error) });

/** The stored evaluation of a product, for as long as the evaluator has not run here. */
async function stored(model: GalleryModel): Promise<Opening | undefined> {
  if (useBench.getState().evaluated) return undefined;
  return loadOpening(model.slug).catch((error: unknown) => {
    console.warn(`${model.title} waits for its evaluation:`, error);
    return undefined;
  });
}

async function show(model: GalleryModel, values?: Values): Promise<void> {
  const bench = useBench.getState();
  if (bench.model === model && !bench.coming && !bench.error) {
    if (values) benchProduct().reset(values);
    return;
  }
  const changed = values && Object.keys(values).length > 0;
  useBench.setState({ coming: model, error: undefined });
  const opening = await stored(model);
  if (useBench.getState().coming !== model) return;
  if (opening) {
    benchProduct().preview(opening, materialsOf(model));
    useBench.setState({ model, coming: undefined });
    if (changed) benchProduct().reset(values);
    else if (wanted) evaluateNow();
    return;
  }
  const source = await loadSource(`gallery/${model.source}`);
  if (useBench.getState().coming !== model) return;
  const opened = await benchProduct().open(source, materialsOf(model), () => useBench.setState({ model, coming: undefined }));
  if (opened && !opened.ok) throw new Error(`${model.title} does not load: ${opened.check.messages[0]?.message}`);
  if (opened && changed) benchProduct().reset(values);
}

/** Puts a product on the bench, with other values than its defaults if there are any. */
export function choose(model: GalleryModel, values?: Values): void { show(model, values).catch(report); }

const asked = new URLSearchParams(typeof location === 'object' ? location.search : '').get('product');
/** The product whose poster the hero shows, as soon as it is known. */
export const useComing = (): string | undefined => useBench(({ coming, model }) => (coming ?? model)?.slug ?? (asked ? undefined : FIRST));

let wanted = false;
/** Evaluates the first product. It is called when the product is on the screen, or when a section needs its results. */
export function evaluateBench(): void {
  if (wanted) return;
  wanted = true;
  if (useBench.getState().model) evaluateNow();
}

function evaluateNow(): void {
  const { worked, product } = benchProduct().getState();
  if (!product || worked) return;
  // The second worker loads meanwhile.
  pageEngines().seal.ready.catch(() => { /* swallow-ok: the first call to it fails with the same error, which the page shows */ });
  benchProduct().evaluate().catch(report);
}

async function first(): Promise<void> {
  const gallery = await loadGallery();
  useBench.setState({ gallery });
  await show(gallery.models.find(({ slug }) => slug === asked) ?? gallery.models[0]);
}

let started = false;
export function startBench(): void {
  if (started) return;
  started = true;
  const stop = benchProduct().subscribe(({ worked, refused, error }) => {
    if (!worked && !refused && !error) return;
    stop();
    useBench.setState({ evaluated: true });
  });
  first().catch(report);
}
