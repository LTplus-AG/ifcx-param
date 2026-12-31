/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

import { describe, expect, it } from 'vitest';
import { constructionSteps } from '../engine/steps.js';
import { bakedValues, openText, publicText, testEngine, testGallery } from '../engine/test-engine.js';
import type { PartMesh } from '../engine/types.js';
import { box } from './box.fixture.js';
import { capOf } from './caps.js';
import { boxOf } from './scene.js';

const part = (...shapes: { positions: Float32Array; normals: Float32Array }[]): PartMesh => ({
  name: 'Body', triangles: 0, volume: 0, area: 0,
  positions: Float32Array.from(shapes.flatMap(({ positions }) => [...positions])), normals: Float32Array.from(shapes.flatMap(({ normals }) => [...normals])),
});

/** The same surface seen from inside: a cavity. */
const cavity = (shape: { positions: Float32Array; normals: Float32Array }) => {
  const positions = shape.positions.slice();
  for (let at = 0; at < positions.length; at += 9) {
    positions.set(shape.positions.subarray(at + 3, at + 6), at + 6);
    positions.set(shape.positions.subarray(at + 6, at + 9), at + 3);
  }
  return { positions, normals: shape.normals.map((value) => -value) };
};

const areaOf = (cap: PartMesh | undefined) => {
  let area = 0;
  const p = cap?.positions ?? new Float32Array(0);
  for (let at = 0; at < p.length; at += 9) area += ((p[at + 3] - p[at]) * (p[at + 7] - p[at + 1]) - (p[at + 4] - p[at + 1]) * (p[at + 6] - p[at])) / 2;
  return area;
};

describe('the face of a cut', () => {
  it('closes a solid exactly, in its plane and towards the viewer', () => {
    const cap = capOf(part(box([0.3, 0.2, 0], 0.5)), 0.1);
    expect(areaOf(cap)).toBeCloseTo(1, 6);
    expect(cap?.positions.filter((_, index) => index % 3 === 2).every((z) => Math.abs(z - 0.1) < 1e-6)).toBe(true);
  });

  it('leaves a cavity open', () => {
    expect(areaOf(capOf(part(box([0, 0, 0], 0.5), cavity(box([0.1, 0, 0], 0.2))), 0.05))).toBeCloseTo(1 - 0.16, 6);
  });

  it('covers two solids that overlap once', () => {
    expect(areaOf(capOf(part(box([0, 0, 0], 0.5), box([0.5, 0, 0], 0.5)), 0.05))).toBeCloseTo(1.5, 6);
  });

  it('covers two solids whose outlines cross between their corners', () => {
    const leaning = (by: number) => {
      const bar = box([0, 0, 0], 0.5);
      // One metre high and 0.2 wide, leaning to one side.
      return { ...bar, positions: bar.positions.map((value, index, all) => (index % 3 === 0 ? value * 0.2 + all[index + 1] * by : value)) };
    };
    // They share a diamond, 0.2 wide and 0.4 high.
    expect(areaOf(capOf(part(leaning(0.5), leaning(-0.5)), 0.05))).toBeCloseTo(0.4 - 0.04, 6);
  });

  it('is absent where the plane misses the part', () => {
    expect(capOf(part(box([0, 0, 0], 0.5)), 0.7)).toBeUndefined();
  });
});

/** Planes through each part. */
const CUTS = 7;
/** Metres to each side of an edge: more than the rounding of a corner, less than any wall. */
const BESIDE = 1e-5;

/** Where the surface meets the plane, with the solid on the left of each line. */
function outline({ positions: p }: PartMesh, depth: number): number[][] {
  const lines: number[][] = [];
  for (let at = 0; at < p.length; at += 9) {
    const line: number[] = [0, 0, 0, 0];
    let crossed = false;
    for (let corner = 0; corner < 3; corner += 1) {
      const [from, to] = [at + corner * 3, at + ((corner + 1) % 3) * 3];
      if (p[from + 2] > depth === p[to + 2] > depth) continue;
      const share = (depth - p[from + 2]) / (p[to + 2] - p[from + 2]);
      line.splice(p[from + 2] > depth ? 0 : 2, 2, p[from] + (p[to] - p[from]) * share, p[from + 1] + (p[to + 1] - p[from + 1]) * share);
      crossed = true;
    }
    if (crossed) lines.push(line);
  }
  return lines;
}

/** How many solids hold a point, counted along a line upwards. The code under test goes across. */
const solidsAt = (lines: readonly number[][], x: number, y: number) => lines.reduce((count, [x0, y0, x1, y1]) => {
  if (x0 > x === x1 > x || y0 + ((y1 - y0) * (x - x0)) / (x1 - x0) <= y) return count;
  return count + (x1 < x0 ? 1 : -1);
}, 0);

function covers({ positions: p }: PartMesh, x: number, y: number): boolean {
  const left = (from: number, to: number) => (p[to] - p[from]) * (y - p[from + 1]) - (p[to + 1] - p[from + 1]) * (x - p[from]) >= 0;
  for (let at = 0; at < p.length; at += 9) if (left(at, at + 3) && left(at + 3, at + 6) && left(at + 6, at)) return true;
  return false;
}

describe('the faces of a cut through the exact kernel', () => {
  it('cover what is solid and nothing else, on both sides of every edge of every part', async () => {
    const engine = testEngine();
    const wrong: string[] = [];
    let [parts, solid, open] = [0, 0, 0];
    for (const model of testGallery().models) {
      const { canonical } = openText(engine, publicText(`gallery/${model.source}`));
      const steps = await constructionSteps(engine, canonical, bakedValues(model));
      for (const one of steps[steps.length - 1].parts) {
        const bounds = boxOf([one]);
        if (!bounds) continue;
        parts += 1;
        for (let cut = 0; cut < CUTS; cut += 1) {
          const depth = bounds.min[2] + ((bounds.max[2] - bounds.min[2]) * (cut + 0.53)) / CUTS;
          const [lines, cap] = [outline(one, depth), capOf(one, depth)];
          for (const [x0, y0, x1, y1] of lines) {
            const length = Math.hypot(x1 - x0, y1 - y0);
            // Too short to have sides.
            if (length < 4 * BESIDE) continue;
            for (const side of [BESIDE / length, -BESIDE / length]) {
              const [x, y] = [(x0 + x1) / 2 - (y1 - y0) * side, (y0 + y1) / 2 + (x1 - x0) * side];
              const inside = solidsAt(lines, x, y) > 0;
              if (inside) solid += 1; else open += 1;
              if (inside !== (cap !== undefined && covers(cap, x, y))) wrong.push(`${model.slug} ${one.name} at ${x}, ${y}, ${depth}`);
            }
          }
        }
      }
    }
    expect(wrong).toEqual([]);
    expect(parts).toBeGreaterThan(20);
    expect(Math.min(solid, open)).toBeGreaterThan(1000);
  }, 60_000);
});
