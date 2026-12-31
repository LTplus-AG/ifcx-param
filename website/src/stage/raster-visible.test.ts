/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

import { describe, expect, it } from 'vitest';
import { box } from './box.fixture.js';
import { projection, type View } from './raster.js';
import type { Light } from './raster-light.js';
import { behind, buildMesh, type Shape } from './raster-mesh.js';
import { lensOf, Visible } from './raster-visible.js';

const light: Light = { lights: new Float32Array(0), reflections: () => ({ size: 2, rgb: new Float32Array(12) }), diffuse: (normals) => new Float32Array(normals.length).fill(1) };
const view: View = { camera: [1.4, 1.1, 4.2], target: [0.1, 0, 0], shift: { x: 0.1, y: -0.2 }, width: 120, height: 90 };

const drawn = (mesh: ReturnType<typeof buildMesh>, from: View = view) => {
  const visible = new Visible();
  visible.draw(mesh, from, lensOf(from));
  const { region, shown, near } = visible;
  return { visible, at: (x: number, y: number) => {
    const pixel = (Math.floor(y) - region.y) * region.width + Math.floor(x) - region.x;
    return { shown: shown[pixel], near: near[pixel] };
  } };
};

describe('what each pixel shows', () => {
  it('puts every corner where the page projects it', () => {
    const mesh = buildMesh([box([0, 0, 0], 0.5)], light);
    const { visible } = drawn(mesh);
    const project = projection(view);
    for (let corner = 0; corner < mesh.count * 3; corner += 1) {
      const [x, y, z] = project(mesh.positions[corner * 3], mesh.positions[corner * 3 + 1], mesh.positions[corner * 3 + 2])!;
      expect(visible.corners[corner * 3] + visible.region.x).toBeCloseTo(x, 4);
      expect(visible.corners[corner * 3 + 1] + visible.region.y).toBeCloseTo(y, 4);
      expect(visible.corners[corner * 3 + 2]).toBeCloseTo(z, 6);
    }
  });

  it('leaves no gap and no double pixel where triangles meet', () => {
    const mesh = buildMesh([box([0, 0, 0], 0.5)], light);
    const { visible } = drawn(mesh);
    const { region: { width, height }, spans } = visible;
    const hits = new Uint8Array(width * height);
    for (let triangle = 0; triangle < mesh.solid; triangle += 1) {
      if (!visible.open(triangle)) continue;
      for (let row = spans.top; row < spans.bottom; row += 1) for (let x = spans.lo[row]; x < spans.hi[row]; x += 1) hits[row * width + x] += 1;
    }
    expect(Math.max(...hits)).toBe(1);
    for (let row = 0; row < height; row += 1) {
      const line = [...hits.subarray(row * width, (row + 1) * width)];
      expect(line.slice(line.indexOf(1), line.lastIndexOf(1) + 1)).not.toContain(0);
    }
  });

  it('shows the nearer part in any order', () => {
    const parts = [box([0, 0, 0], 0.3), box([0.2, 0.2, 1.2], 0.3)];
    const [x, y] = projection(view)(0.2, 0.2, 1.5)!;
    for (const order of [parts, [...parts].reverse()]) {
      const mesh = buildMesh(order, light);
      expect(order[mesh.material[drawn(mesh).at(x, y).shown - 1]]).toBe(parts[1]);
    }
  });

  it('shows the section of a cut solid on the plane, and a hollow as open', () => {
    const shell = box([0, 0, 0], 0.5);
    const hollow = box([0, 0, 0], 0.25);
    // Turned inside out, the inner box is a hole in the outer one.
    for (let at = 0; at < hollow.positions.length; at += 9) hollow.positions.subarray(at, at + 9).set([6, 7, 8, 3, 4, 5, 0, 1, 2].map((index) => hollow.positions[at + index]));
    const solid: Shape = { ...shell, positions: new Float32Array([...shell.positions, ...hollow.positions]), normals: new Float32Array([...shell.normals, ...hollow.normals.map((value) => -value)]) };
    const straight: View = { ...view, camera: [0, 0, 5], target: [0, 0, 0], shift: { x: 0, y: 0 } };
    const { at } = drawn(buildMesh([solid], light, 0), straight);
    const project = projection(straight);
    const [x, y, z] = project(0.4, 0.01, 0)!;
    expect(at(x, y).shown).toBe(-1);
    expect(at(x, y).near).toBeCloseTo(z, 5);
    const [hollowX, hollowY] = project(0, 0.01, 0)!;
    expect(at(hollowX, hollowY).shown).toBeGreaterThan(0);
    expect(1 / at(hollowX, hollowY).near).toBeCloseTo(5.25, 4);
  });

  it('cuts both triangles of an edge at the same point, and keeps all other corners', () => {
    const [a, b, c, d] = [[0.1, 0.2, -1, 0, 0, 1], [0.7, 0.3, 2, 0, 0, 1], [0, 1, -1, 0, 0, 1], [1, 0, -3, 0, 0, 1]];
    const [one, other] = [behind([a, b, c], 0.3), behind([b, a, d], 0.3)];
    const cut = (corners: readonly (readonly number[])[]) => corners.filter((corner) => corner[2] === 0.3).map((corner) => corner.join());
    expect(cut(one).filter((corner) => cut(other).includes(corner))).toHaveLength(1);
    expect(one).toEqual(expect.arrayContaining([a, c]));
  });

  it('keeps whole-pixel region dimensions when a fractional view clips the right and bottom edges', () => {
    const fractional: View = { camera: [0, 0, 2.2], target: [0.35, -0.35, 0], shift: { x: 0, y: 0 }, width: 40.5, height: 30.5 };
    const mesh = buildMesh([box([0.45, -0.45, 0], 1.2)], light);
    const { visible } = drawn(mesh, fractional);
    const { region: { x, y, width, height }, shown } = visible;
    expect(Number.isInteger(width)).toBe(true);
    expect(Number.isInteger(height)).toBe(true);
    expect(x + width).toBe(Math.ceil(fractional.width));
    expect(y + height).toBe(Math.ceil(fractional.height));
    for (let row = 0; row < height; row += 1) {
      const slice = shown.subarray(row * width, (row + 1) * width);
      expect(slice.some((pixel) => pixel > 0), `row ${row}`).toBe(true);
    }
  });
});
