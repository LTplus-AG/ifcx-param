/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

/** Pictures of their own size, each with its place on the canvas of the page. */

import type { Region } from './raster-visible.js';

/** In pixels of the page. */
export interface Place { x: number; y: number; width: number; height: number }

const NOWHERE = { x: 0, y: 0, width: 0, height: 0 };

export class Layer {
  readonly canvas = document.createElement('canvas');
  region: Region = NOWHERE;
  place: Place = NOWHERE;
  private image?: ImageData;

  /** @param scale Pixels of the picture for one of the page. */
  write(region: Region, scale: number, draw: (pixels: Uint8ClampedArray<ArrayBuffer>) => void): void {
    const { x, y, width, height } = region;
    this.region = region;
    this.place = { x: x / scale, y: y / scale, width: width / scale, height: height / scale };
    if (!width || !height) return;
    if (this.image?.width !== width || this.image.height !== height) this.image = new ImageData(width, height);
    else this.image.data.fill(0);
    draw(this.image.data);
    this.resize(width, height);
    this.canvas.getContext('2d')?.putImageData(this.image, 0, 0);
  }

  resize(width: number, height: number): void {
    if (this.canvas.width !== width || this.canvas.height !== height) Object.assign(this.canvas, { width, height });
  }
}

/** Two pictures as one between them. Drawn over each other they would let the floor through on the way. */
export function mixed(into: Layer, from: Layer, to: Layer, share: number, ratio: number): Layer {
  const [x, y] = [Math.min(from.place.x, to.place.x), Math.min(from.place.y, to.place.y)];
  const width = Math.max(from.place.x + from.place.width, to.place.x + to.place.width) - x;
  const height = Math.max(from.place.y + from.place.height, to.place.y + to.place.height) - y;
  into.resize(Math.ceil(width * ratio), Math.ceil(height * ratio));
  into.place = { x, y, width: into.canvas.width / ratio, height: into.canvas.height / ratio };
  const context = into.canvas.getContext('2d');
  if (!context) return to;
  context.globalAlpha = 1;
  context.globalCompositeOperation = 'source-over';
  context.clearRect(0, 0, into.canvas.width, into.canvas.height);
  context.imageSmoothingQuality = 'high';
  context.globalCompositeOperation = 'lighter';
  for (const [layer, alpha] of [[from, 1 - share], [to, share]] as const) {
    if (!layer.place.width) continue;
    context.globalAlpha = alpha;
    context.drawImage(layer.canvas, (layer.place.x - x) * ratio, (layer.place.y - y) * ratio, layer.place.width * ratio, layer.place.height * ratio);
  }
  return into;
}
