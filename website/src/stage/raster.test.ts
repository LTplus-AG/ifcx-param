/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

import { describe, expect, it } from 'vitest';
import type { Vec3 } from '../engine/types.js';
import { drawSolid, projection, type Solid, type View } from './raster.js';

const view: View = { camera: [0, 0, 5], target: [0, 0, 0], shift: { x: 0, y: 0 }, width: 40, height: 40 };
const picture = () => ({ pixels: new Uint8ClampedArray(40 * 40 * 4), depth: new Float32Array(40 * 40) });
const facing = (z: number, color: Vec3, opacity = 1): Solid => ({
  positions: new Float32Array([-1, -1, z, 1, -1, z, 0, 1, z]), normals: new Float32Array([0, 0, 1, 0, 0, 1, 0, 0, 1]), paint: { color, opacity, metallic: 0 },
});
const centre = ({ pixels }: { pixels: Uint8ClampedArray }) => [...pixels.slice((20 * 40 + 20) * 4, (20 * 40 + 20) * 4 + 4)];

describe('the drawing without WebGPU', () => {
  it('puts the target in the middle, right to the right and up at the top', () => {
    const project = projection(view);
    expect(project(0, 0, 0)).toEqual([20, 20, 0.2]);
    expect(project(1, 0, 0)![0]).toBeGreaterThan(20);
    expect(project(0, 1, 0)![1]).toBeLessThan(20);
    expect(project(0, 0, 9)).toBeUndefined();
  });

  it('shows the nearer solid in any order', () => {
    const [red, blue] = [facing(0, [1, 0, 0]), facing(1, [0, 0, 1])];
    for (const order of [[red, blue], [blue, red]]) {
      const into = picture();
      for (const solid of order) drawSolid(solid, view, into);
      const [r, , b, a] = centre(into);
      expect([r, b > 0, a]).toEqual([0, true, 255]);
    }
  });

  it('lets glass show what is behind it, and hides what a cut takes away', () => {
    const glass = picture();
    drawSolid(facing(0, [1, 0, 0]), view, glass);
    drawSolid(facing(1, [0, 0, 1], 0.5), view, glass);
    const [r, , b] = centre(glass);
    expect(r).toBeGreaterThan(0);
    expect(b).toBeGreaterThan(0);
    const cut = picture();
    drawSolid(facing(1, [0, 0, 1]), { ...view, front: 0.5 }, cut);
    expect(centre(cut)).toEqual([0, 0, 0, 0]);
  });

  it('writes straight-alpha RGB when a translucent solid is drawn over empty space', () => {
    const opaque = picture();
    drawSolid(facing(0, [0.4, 0.7, 0.9], 1), view, opaque);
    const translucent = picture();
    drawSolid(facing(0, [0.4, 0.7, 0.9], 0.34), view, translucent);
    const [or, og, ob] = centre(opaque);
    const [tr, tg, tb, ta] = centre(translucent);
    expect([tr, tg, tb]).toEqual([or, og, ob]);
    expect(ta).toBe(Math.round(0.34 * 255));
  });
});
