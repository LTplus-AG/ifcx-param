/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

/**
 * Makes the still pictures of the site from the products themselves: the poster that stands in for a stage until it is
 * live, and the image that a shared link shows. Run after a definition, a finish or the light changed.
 */

import '@ifc-lite/brand/fonts.css';
import '@ifc-lite/brand/tokens.css';
import '../styles/base.css';
import { pageEngines } from '../engine/client.js';
import type { Vec3 } from '../engine/types.js';
import { loadGallery, loadSource, materialsOf, type GalleryModel } from '../state/gallery.js';
import { createProduct, finishOfPart } from '../state/product.js';
import { sharedLight } from '../stage/light.js';
import { POSTER_FILL } from '../stage/poster.js';
import { Stage } from '../stage/stage.js';
import type { FrameInfo, Insets, StageModel } from '../stage/viewport.js';
import { CARD, drawCard } from './card.js';

/** Frames until everything that the renderer prepares meanwhile is in the picture. */
const SETTLED = 64;
const NO_INSETS: Insets = { left: 0, right: 0, top: 0, bottom: 0 };
const POSTER = 720;

async function still(model: StageModel, camera: Vec3, size: { width: number; height: number }, fill: number, insets = NO_INSETS): Promise<{ picture: HTMLCanvasElement; frame: FrameInfo }> {
  const canvas = document.createElement('canvas');
  canvas.style.cssText = `position:fixed;left:0;top:0;width:${size.width}px;height:${size.height}px`;
  document.body.append(canvas);
  const stage = await Stage.create(canvas, await sharedLight());
  stage.setInsets(insets);
  stage.resize(size.width, size.height);
  const [x, y, z] = camera;
  return new Promise((resolve, reject) => {
    let frames = 0;
    stage.onLost = () => {
      stage.onFrame = undefined;
      stage.destroy();
      canvas.remove();
      reject(new Error('The graphics device was lost before the picture was drawn'));
    };
    stage.onFrame = (frame) => {
      frames += 1;
      if (frames < SETTLED) { stage.wake(); return; }
      // The picture of a graphics device can only be read in the frame that drew it.
      const picture = document.createElement('canvas');
      Object.assign(picture, { width: canvas.width, height: canvas.height });
      picture.getContext('2d')?.drawImage(canvas, 0, 0);
      stage.onFrame = undefined;
      setTimeout(() => { stage.destroy(); canvas.remove(); resolve({ picture, frame }); });
    };
    stage.show(model, { direction: [x, z, -y], now: true, fill });
  });
}

const blobOf = (canvas: HTMLCanvasElement, type: string, quality: number): Promise<Blob> => new Promise((resolve, reject) => {
  canvas.toBlob((blob) => (blob ? resolve(blob) : reject(new Error('The picture could not be written'))), type, quality);
});

/** Shows a finished picture with a link that saves it under its name in `public/`. */
async function offer(name: string, canvas: HTMLCanvasElement, type: 'image/webp' | 'image/jpeg', quality: number): Promise<void> {
  const link = document.createElement('a');
  const image = document.createElement('img');
  image.src = link.href = URL.createObjectURL(await blobOf(canvas, type, quality));
  image.alt = link.download = name;
  image.style.cssText = 'display:block;width:600px;margin:20px';
  link.dataset.picture = name;
  link.append(image, name);
  document.getElementById('pictures')?.append(link);
}

async function picturesOf(gallery: GalleryModel, first: boolean): Promise<void> {
  const product = createProduct(pageEngines());
  const opened = await product.open(await loadSource(`gallery/${gallery.source}`), materialsOf(gallery));
  const { flexed, finishes } = product.getState();
  if (!opened?.ok || !flexed) throw new Error(`${gallery.title} did not evaluate`);
  const model: StageModel = { parts: flexed.parts, bounds: flexed.bounds, finishOf: (part) => finishOfPart({ finishes }, part.name) };
  const direction = gallery.camera?.direction ?? [0.75, -1.35, 0.6];
  const poster = await still(model, direction, { width: POSTER, height: POSTER }, POSTER_FILL);
  await offer(`gallery/posters/${gallery.slug}.webp`, poster.picture, 'image/webp', 0.88);
  const card = await still(model, direction, CARD, 0.92, { left: 0.42, right: 0.03, top: 0.04, bottom: 0.04 });
  await offer(first ? 'og.jpg' : `og-${gallery.slug}.jpg`, await drawCard(card.picture, card.frame), 'image/jpeg', 0.92);
}

async function run(): Promise<void> {
  const { models } = await loadGallery();
  for (const model of models) await picturesOf(model, model === models[0]);
  document.body.dataset.done = 'true';
}

run().catch((error: unknown) => {
  document.body.dataset.done = 'failed';
  document.body.append(error instanceof Error ? error.message : String(error));
  throw error;
});
