/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

/**
 * Products drawn at one scale, as on a sheet: each from the same direction and the same distance, on a canvas that is
 * just as large as the product. The processor draws them, so five of them cost no graphics device.
 */

import type { Bounds, PartMesh, Vec3 } from '../engine/types.js';
import type { Finish } from './finishes.js';
import { positionOf } from './orbit.js';
import { drawSolid, projection, type View } from './raster.js';
import { centreOf } from './scene.js';

/** Metres from the camera to every product: far enough for a drawing, near enough for depth. */
const AWAY = 16;
const ELEVATION = 0.13;
const EXPOSURE = 1.45;
/** Metres around the drawing, for the edges of its outermost pixels. */
const MARGIN = 0.02;

/** What a product covers on the sheet, in metres from its centre. X to the right, Y down. */
export interface Extent { left: number; right: number; top: number; bottom: number }

const cornersOf = ({ min, max }: Bounds): Vec3[] =>
  [0, 1, 2, 3, 4, 5, 6, 7].map((corner) => [corner & 1 ? max[0] : min[0], corner & 2 ? max[1] : min[1], corner & 4 ? max[2] : min[2]]);

/** @param bounds In the renderer's frame, Y up. */
export function extentOf(bounds: Bounds, azimuth: number): Extent {
  const target = centreOf(bounds);
  const camera = positionOf({ azimuth, elevation: ELEVATION, distance: AWAY, target });
  const project = projection({ camera, target, shift: { x: 0, y: 0 }, width: 0, height: 0, focal: AWAY });
  const points = cornersOf(bounds).flatMap((corner) => { const at = project(...corner); return at ? [at] : []; });
  const [across, down] = [points.map(([x]) => x), points.map(([, y]) => y)];
  return { left: Math.min(...across) - MARGIN, right: Math.max(...across) + MARGIN, top: Math.min(...down) - MARGIN, bottom: Math.max(...down) + MARGIN };
}

/** The view that puts an extent exactly on a canvas, at `scale` pixels for a metre. */
export function elevationView(bounds: Bounds, azimuth: number, scale: number): View {
  const { left, right, top, bottom } = extentOf(bounds, azimuth);
  const target = centreOf(bounds);
  const [width, height] = [Math.max(1, Math.round((right - left) * scale)), Math.max(1, Math.round((bottom - top) * scale))];
  return {
    camera: positionOf({ azimuth, elevation: ELEVATION, distance: AWAY, target }), target, width, height, focal: AWAY * scale,
    shift: { x: (-2 * left * scale) / width - 1, y: 1 + (2 * top * scale) / height },
  };
}

export interface Subject { parts: readonly PartMesh[]; bounds: Bounds; finishOf(part: PartMesh): Finish }

/** @param samples Along each side of a pixel: less than one while the product moves, more for smooth edges once it stands. */
export function drawElevation(canvas: HTMLCanvasElement, { parts, bounds, finishOf }: Subject, azimuth: number, scale: number, samples = 1): void {
  const { width, height } = elevationView(bounds, azimuth, scale);
  const view: View = { ...elevationView(bounds, azimuth, scale * samples), exposure: EXPOSURE };
  const picture = new ImageData(view.width, view.height);
  const depth = new Float32Array(view.width * view.height);
  const solids = parts.map((part) => ({ ...part, paint: finishOf(part) })).sort((a, b) => b.paint.opacity - a.paint.opacity);
  for (const solid of solids) drawSolid(solid, view, { pixels: picture.data, depth });
  Object.assign(canvas, { width, height });
  const context = canvas.getContext('2d');
  if (!context) return;
  if (samples === 1) { context.putImageData(picture, 0, 0); return; }
  const drawn = document.createElement('canvas');
  Object.assign(drawn, { width: view.width, height: view.height });
  drawn.getContext('2d')?.putImageData(picture, 0, 0);
  context.imageSmoothingQuality = 'high';
  context.drawImage(drawn, 0, 0, width, height);
}
