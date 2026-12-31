/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

import { describe, expect, it } from 'vitest';
import type { ConstructionStep, PartMesh, Vec3 } from '../engine/types.js';
import { bakedValues, openText, publicText, testEngine, testGallery } from '../engine/test-engine.js';
import { constructionSteps } from '../engine/steps.js';
import { isCutFace, sizeOf, stepView, volume } from './build-up.js';
import { edgePaths, edgesOf } from './edges.js';
import { cornerTicks, markOf, notePlace } from './marks.js';

type Quad = [Vec3, Vec3, Vec3, Vec3];
/** The sides of a box, facing out, or in for a hole. */
function box([x0, y0, z0]: Vec3, [x1, y1, z1]: Vec3, hole = false): Quad[] {
  const quads: Quad[] = [
    [[x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]], [[x1, y0, z0], [x0, y0, z0], [x0, y1, z0], [x1, y1, z0]],
    [[x1, y0, z1], [x1, y0, z0], [x1, y1, z0], [x1, y1, z1]], [[x0, y0, z0], [x0, y0, z1], [x0, y1, z1], [x0, y1, z0]],
    [[x0, y1, z1], [x1, y1, z1], [x1, y1, z0], [x0, y1, z0]], [[x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1]],
  ];
  return hole ? quads.map(([a, b, c, d]): Quad => [d, c, b, a]) : quads;
}
const part = (name: string, quads: Quad[], cubicMetres = 1): PartMesh => {
  const positions = new Float32Array(quads.flatMap(([a, b, c, d]) => [a, b, c, a, c, d].flat()));
  return { name, positions, normals: new Float32Array(positions.length), triangles: positions.length / 9, volume: cubicMetres, area: 0 };
};

const block = part('Body.stone', box([0, 0, 0], [4, 1, 2]), 8);
// The cutter stands above the block and stops inside it, so its lid makes no face.
const tool = part('Body.stone', box([1, 0.5, 0.5], [3, 1.5, 1.5]), 2);
const walls = box([1, 0.5, 0.5], [3, 1, 1.5], true).filter((_, side) => side !== 4);
const pocketed = part('Body.stone', [...box([0, 0, 0], [4, 1, 2]), ...walls], 7);
const steps: ConstructionStep[] = [
  { id: 'block', op: 'extrude', kind: 'solid', parts: [block] },
  { id: 'pocket', op: 'difference', kind: 'cut', parts: [pocketed], tool: [tool] },
  { id: 'peg', op: 'extrude', kind: 'solid', parts: [part('Body.stone', [...box([0, 0, 0], [4, 1, 2]), ...walls, ...box([5, 0, 0], [6, 1, 1])], 8)] },
];

describe('a construction step on the stage', () => {
  it('shows the cutter where it will cut, on what it will cut', () => {
    const view = stepView(steps, 1, 'before');
    expect(view.parts).toEqual([block]);
    expect(view.ghost).toEqual([tool]);
  });

  it('marks exactly the faces that the cut made', () => {
    const { parts, change, ghost } = stepView(steps, 1, 'after');
    expect(ghost).toBeUndefined();
    expect(change).toBe(-1);
    const made = parts.filter(({ name }) => isCutFace(name));
    expect(made.map(({ triangles }) => triangles)).toEqual([walls.length * 2]);
    expect(parts.reduce((sum, { triangles }) => sum + triangles, 0)).toBe(pocketed.triangles);
    expect(sizeOf(made)).toEqual([2, 1, 0.5]);
  });

  it('points at what a new solid added, not at what was there', () => {
    const { marked } = stepView(steps, 2, 'after');
    expect(marked.map(({ triangles }) => triangles)).toEqual([12]);
    expect(sizeOf(marked)).toEqual([1, 1, 1]);
    expect(stepView(steps, 0, 'before')).toMatchObject({ parts: [], marked: [block] });
  });

  it('writes volumes in a unit that keeps them readable', () => {
    expect([0, 2.4e-7, 0.000_123, 0.0126, 0.214, 1.5].map(volume)).toEqual(['0 cm³', '0.240 cm³', '123 cm³', '12.6 dm³', '214 dm³', '1.50 m³']);
  });
});

describe('the faces of the exact kernel', () => {
  it('are found for every cut of every product, and no triangle is lost', async () => {
    const engine = testEngine();
    const { models } = testGallery();
    let cuts = 0;
    for (const model of models) {
      const { canonical } = openText(engine, publicText(`gallery/${model.source}`));
      const found = await constructionSteps(engine, canonical, bakedValues(model));
      found.forEach((step, index) => {
        if (step.kind !== 'cut') return;
        cuts += 1;
        const { parts, change } = stepView(found, index, 'after');
        const where = `${model.slug} ${step.id}`;
        expect(change, where).toBeLessThan(0);
        expect(parts.some(({ name }) => isCutFace(name)), where).toBe(true);
        const total = (list: readonly PartMesh[]) => list.reduce((sum, { positions }) => sum + positions.length, 0);
        expect(total(parts), where).toBe(total(step.parts));
      });
    }
    expect(cuts).toBeGreaterThan(5);
  }, 60_000);
});

describe('the lines of a solid', () => {
  const flat = ([x, y]: Vec3) => ({ x: x * 100, y: -y * 100 });
  const count = (path: string) => path.split('M').length - 1;

  it('are its twelve edges, without the diagonals of its triangles', () => {
    const edges = edgesOf([block]);
    expect(edges).toHaveLength(12);
    const { near, far } = edgePaths(edges, [9, 6, 9], flat);
    expect([count(near), count(far)]).toEqual([9, 3]);
  });

  it('outline a round side only where it turns away', () => {
    const ring = Array.from({ length: 32 }, (_, index) => (index * Math.PI) / 16);
    const side = ring.map((angle, index): Quad => {
      const next = ring[(index + 1) % 32];
      const at = (a: number, y: number): Vec3 => [Math.sin(a), y, Math.cos(a)];
      return [at(angle, 0), at(next, 0), at(next, 1), at(angle, 1)];
    });
    const edges = edgesOf([part('Body.pipe', side)]);
    const upright = edges.filter(({ from, to }) => from[1] !== to[1]);
    expect(upright.every(({ sharp }) => !sharp)).toBe(true);
    const { near } = edgePaths(upright, [0, 0.5, 40], flat);
    expect(count(near)).toBe(2);
  });

  it('come with the corners of their box, and nothing for no solid', () => {
    expect(count(cornerTicks(markOf([block])!.box, flat))).toBe(24);
    expect(markOf([])).toBeUndefined();
  });
});

describe('the note on a leader', () => {
  it('stands above the product, on the side with room, and never leaves the canvas', () => {
    expect(notePlace({ x: 300, y: 300 }, 200, { width: 1000 })).toMatchObject({ side: 1, end: { y: 156 } });
    expect(notePlace({ x: 900, y: 300 }, 200, { width: 1000 }).side).toBe(-1);
    for (const width of [340, 1000]) {
      for (const [x, y] of [[10, 5], [width - 10, 590], [width / 2, 20], [width * 0.4, 300]]) {
        const { bend, end, side } = notePlace({ x, y }, y - 40, { width });
        const [left, right] = [end.x + side * 8, end.x + side * 248].sort((a, b) => a - b);
        expect(left).toBeGreaterThanOrEqual(0);
        expect(right).toBeLessThanOrEqual(width);
        expect(end.y).toBeGreaterThan(42);
        // The leader rises to the bend, and never through the text.
        expect(bend.x < left || bend.x > right || bend.y >= end.y + 42).toBe(true);
      }
    }
  });
});
