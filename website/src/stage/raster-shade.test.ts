/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

import { beforeAll, describe, expect, it } from 'vitest';
import type { View } from './raster.js';
import { LIGHTS, prepareLight, type Light } from './raster-light.js';
import { buildMesh, type Shape, type Surface } from './raster-mesh.js';
import { Occlusion } from './raster-occlusion.js';
import { glaze, hatch, shade } from './raster-shade.js';
import { ShadowMaps } from './raster-shadow.js';
import { develop, display } from './raster-tone.js';
import { lensOf, Visible } from './raster-visible.js';
import { studioLight } from './studio.js';

const surface = (color: Surface['color'], more: Partial<Surface> = {}): Surface => ({ color, opacity: 1, metallic: 0, roughness: 0.5, ...more });
/** A square that faces the camera, or up when it lies on the ground. */
function plate(half: number, at: number, paint: Surface, lying = false): Shape {
  const corners = [[-1, -1], [1, -1], [1, 1], [-1, -1], [1, 1], [-1, 1]].map(([x, y]) => (lying ? [x * half, at, -y * half] : [x * half, y * half, at]));
  return { positions: new Float32Array(corners.flat()), normals: new Float32Array(corners.flatMap(() => (lying ? [0, 1, 0] : [0, 0, 1]))), paint };
}
const view: View = { camera: [0, 0, 5], target: [0, 0, 0], shift: { x: 0, y: 0 }, width: 80, height: 80 };

let light: Light;
beforeAll(() => { light = prepareLight(studioLight()); });

function photograph(shapes: readonly Shape[], from: View = view, front?: number) {
  const mesh = buildMesh(shapes, light, front);
  const maps = new ShadowMaps(light.lights, 128);
  maps.invalidate({ min: [-1, -1, -1], max: [1, 1, 1] }, false);
  maps.refresh(mesh, Infinity);
  const [visible, occlusion] = [new Visible(), new Occlusion()];
  visible.draw(mesh, from, lensOf(from));
  occlusion.measure(mesh, visible, maps);
  const { region } = visible;
  const picture = new Float32Array(region.width * region.height * 4);
  shade(mesh, visible, occlusion.light, picture);
  glaze(mesh, visible, picture);
  const at = (x: number, y: number) => (Math.floor(y) - region.y) * region.width + Math.floor(x) - region.x;
  return { picture, maps, region, shadow: (x: number, y: number) => occlusion.light[at(x, y)], color: (x: number, y: number) => [...picture.subarray(at(x, y) * 4, at(x, y) * 4 + 4)] };
}

describe('the studio light on a processor', () => {
  it('gives no more light than there is', () => {
    for (const paint of [surface([1, 1, 1]), surface([1, 1, 1], { metallic: 1, roughness: 0.05 }), surface([0, 0, 0]), surface([0.8, 0.9, 1], { opacity: 0.3, roughness: 0.04 })]) {
      const { picture } = photograph([plate(0.8, 0, paint)]);
      expect(Math.min(...picture)).toBeGreaterThanOrEqual(0);
      expect(Math.max(...picture)).toBeLessThanOrEqual(1.7);
      expect(picture.every(Number.isFinite)).toBe(true);
    }
  });

  it('shows a colour as itself', () => {
    const [red, green, blue, cover] = photograph([plate(0.8, 0, surface([0.8, 0.2, 0.1]))]).color(40, 40);
    expect(red).toBeGreaterThan(green * 3);
    expect(green).toBeGreaterThan(blue);
    expect(cover).toBe(1);
  });

  it('keeps the hue of a warm white in the brightest light', () => {
    const [red, green, blue] = photograph([plate(1, 0, surface([0.99, 0.96, 0.9], { roughness: 0.2 }), true)], { ...view, camera: [0, 3, 4] }).color(40, 40);
    expect(red).toBeGreaterThan(1);
    expect(green).toBeLessThan(red);
    expect(blue).toBeLessThan(green * 0.99);
  });

  it('lets glass show what is behind it, and the page where nothing is', () => {
    const glass = plate(0.8, 1, surface([0.8, 0.9, 0.9], { opacity: 0.3, roughness: 0.04 }));
    const [red, , blue, cover] = photograph([glass, plate(0.4, 0, surface([0.9, 0.05, 0.05]))]).color(40, 40);
    expect(red).toBeGreaterThan(blue * 2);
    expect(cover).toBe(1);
    expect(photograph([glass]).color(40, 40)[3]).toBeLessThan(0.6);
  });

  it('marks a section with lines that fade in a coarse picture', () => {
    const range = (pixel: number) => { const all = Array.from({ length: 100 }, (_, at) => hatch(at / 37, pixel)); return Math.max(...all) - Math.min(...all); };
    expect(range(0.05)).toBeCloseTo(0.28, 5);
    expect(range(2)).toBeLessThan(0.03);
    expect(hatch(0.4, 1)).toBeCloseTo(1 - 0.28 * 0.16, 5);
  });

  it('gives the back of a pane its tint and no reflection', () => {
    const paint = surface([0.2, 0.7, 0.9], { opacity: 0.4, roughness: 0.04 });
    const turned = (shape: Shape): Shape => ({
      ...shape, normals: shape.normals.map((value) => -value),
      positions: new Float32Array(Array.from({ length: shape.positions.length / 9 }, (_, face) => [0, 6, 3].flatMap((corner) => [...shape.positions.subarray(face * 9 + corner, face * 9 + corner + 3)])).flat()),
    });
    const [front, back] = [plate(0.8, 1, paint), turned(plate(0.8, 0.99, paint))];
    const [one, both, only] = [[front], [front, back], [back]].map((shapes) => photograph(shapes).color(40, 40));
    expect(both[2]).toBeGreaterThan(one[2]);
    expect(both[3]).toBeGreaterThan(one[3]);
    expect(only[3]).toBeCloseTo(0.28, 2);
  });

  it('darkens a surface under another, and leaves an open one alone', () => {
    const above: View = { ...view, camera: [0, 3, 5] };
    const ground = plate(1, 0, surface([0.8, 0.8, 0.8]), true);
    expect(photograph([ground], above).shadow(40, 40)).toBeCloseTo(1, 5);
    // Low enough to look in below the upper plate, at the middle of the ground.
    const below = photograph([ground, plate(0.9, 0.2, surface([0.8, 0.8, 0.8]), true)], { ...view, camera: [0, 0.15, 5] });
    expect(below.color(40, 40)[3]).toBe(1);
    expect(below.shadow(40, 40)).toBeLessThan(0.5);
  });

  it('shades the floor below a product and not beside it', () => {
    const { maps } = photograph([plate(0.4, -0.9, surface([1, 1, 1]), true)]);
    const floor = maps.soften(new Float32Array(maps.floor.length));
    const size = Math.sqrt(floor.length);
    expect(floor[(size / 2) * size + size / 2]).toBeGreaterThan(0.7);
    expect(floor[size * 4 + 4]).toBeCloseTo(0, 5);
    expect(Math.max(...floor)).toBeLessThanOrEqual(1.0001);
  });

  it('has as many lights in every sixteenth of a set for the key as for the room', () => {
    expect(light.lights.length % (LIGHTS * 4)).toBe(0);
    for (let at = 0; at < light.lights.length; at += 4) expect(Math.hypot(...light.lights.subarray(at, at + 3))).toBeCloseTo(1, 5);
  });
});

describe('the canvas', () => {
  it('keeps colours below the roll-off and brings bright light under white', () => {
    const pixels = new Uint8ClampedArray(8);
    develop(new Float32Array([0.5, 0.25, 0.1, 2, 6, 6, 6, 2]), 2, 2, 1, pixels);
    expect(Math.abs(pixels[0] - display(0.25))).toBeLessThanOrEqual(1);
    expect(pixels[3]).toBe(255);
    expect(pixels[4]).toBeGreaterThan(240);
    expect(pixels[4]).toBeLessThan(255);
  });
});
