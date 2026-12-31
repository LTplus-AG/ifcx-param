/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

/** The floor under a product: a pool of light on the colour of the page, and the shadow that stands in it. */

import type { ShadowMaps } from './raster-shadow.js';
import { FLOOR } from './raster-shadow.js';
import { display, grainAt } from './raster-tone.js';
import type { Lens } from './raster-visible.js';

/** `#16181a`, the page, in linear light. */
const PAGE = [0.00802, 0.00913, 0.01033];
/** What the light adds to it in the middle, and the radii of the product at which the floor has become the page. As in `scene.ts`. */
const POOL = [0.0277, 0.0272, 0.0266];
const FADE = 2.9;

/** That light by the square of the distance from the middle, as a share of the reach. */
const STEPS = 4096;
const FALL = Float32Array.from({ length: STEPS }, (_, step) => Math.cos(Math.sqrt(step / STEPS) * (Math.PI / 2)) ** 2);

const soft = new Float32Array(FLOOR * FLOOR);
const clamp = (value: number, most: number) => (value < 0 ? 0 : value > most ? most : value);

export function drawFloor(maps: ShadowMaps, { eye, ahead, right, down, centreX, centreY, scale }: Lens, width: number, height: number, pixels: Uint8ClampedArray): void {
  const { floorAt: { x, y, z, reach }, pool: middle } = maps;
  const drop = y - eye[1];
  // Seen from below there is no floor, so that the camera can look at an underside.
  if (drop >= 0) return;
  const floor = maps.soften(soft);
  const [aside, back] = [x - middle.x, z - middle.z];
  const fade = (middle.radius * FADE) ** 2;
  const cells = FLOOR / (2 * reach);
  for (let row = 0; row < height; row += 1) {
    const v = (row + 0.5 - centreY) / scale;
    const wy = ahead[1] + v * down[1];
    if (wy >= -1e-4) continue;
    const far = drop / wy;
    const stepX = (right[0] / scale) * far;
    const stepZ = (right[2] / scale) * far;
    let px = eye[0] + (ahead[0] + v * down[0] + ((0.5 - centreX) / scale) * right[0]) * far - x;
    let pz = eye[2] + (ahead[2] + v * down[2] + ((0.5 - centreX) / scale) * right[2]) * far - z;
    for (let column = 0; column < width; column += 1, px += stepX, pz += stepZ) {
      const away = ((px + aside) * (px + aside) + (pz + back) * (pz + back)) / fade;
      if (away >= 1) continue;
      const most = FLOOR - 1.001;
      const across = clamp((px + reach) * cells - 0.5, most);
      const along = clamp((pz + reach) * cells - 0.5, most);
      const left = across | 0;
      const top = along | 0;
      const fx = across - left;
      const fy = along - top;
      const cell = top * FLOOR + left;
      const dark = (floor[cell] * (1 - fx) + floor[cell + 1] * fx) * (1 - fy) + (floor[cell + FLOOR] * (1 - fx) + floor[cell + FLOOR + 1] * fx) * fy;
      const light = 1 - dark;
      const pool = FALL[(away * STEPS) | 0];
      const at = (row * width + column) * 4;
      const dust = grainAt(column, row) - 0.5;
      pixels[at] = display((PAGE[0] + POOL[0] * pool) * light) + dust;
      pixels[at + 1] = display((PAGE[1] + POOL[1] * pool) * light) + dust;
      pixels[at + 2] = display((PAGE[2] + POOL[2] * pool) * light) + dust;
      pixels[at + 3] = Math.min(1, pool * 12) * 255;
    }
  }
}
