/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

import { beforeAll, describe, expect, it } from 'vitest';
import { FINISHES } from '../stage/finishes.js';
import type { ProductEngine } from './core.js';
import { decimal } from './shapes.js';
import { constructionSteps, planSteps } from './steps.js';
import { bakedValues, materialsIn, openText, publicText, testEngine, testGallery } from './test-engine.js';

let engine: ProductEngine;
beforeAll(() => { engine = testEngine(); });

const gallery = testGallery();
const states = gallery.models.flatMap((model) => [
  { name: `${model.slug}, defaults`, model, values: {}, native: model.stats?.outputDigests },
  ...model.presets.map((preset) => ({ name: `${model.slug}, ${preset.id}`, model, values: preset.values, native: preset.stats?.outputDigests })),
]);

/** Where a surface lies: its box and the centre of its area, both of which move with any solid in it. `edges` is the length of them all. */
function whereabouts(positions: ArrayLike<number>, corners: ArrayLike<number>): { low: number[]; high: number[]; centre: number[]; edges: number } {
  const [low, high, centre] = [[Infinity, Infinity, Infinity], [-Infinity, -Infinity, -Infinity], [0, 0, 0]];
  let [total, edges] = [0, 0];
  for (let face = 0; face < corners.length; face += 3) {
    const [a, b, c] = [0, 1, 2].map((corner) => [0, 1, 2].map((axis) => positions[corners[face + corner] * 3 + axis]));
    const [u, v] = [b, c].map((point) => point.map((value, axis) => value - a[axis]));
    const area = Math.hypot(u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]) / 2;
    total += area;
    edges += Math.hypot(...u) + Math.hypot(...v) + Math.hypot(...u.map((value, axis) => value - v[axis]));
    for (let axis = 0; axis < 3; axis += 1) {
      low[axis] = Math.min(low[axis], a[axis], b[axis], c[axis]);
      high[axis] = Math.max(high[axis], a[axis], b[axis], c[axis]);
      centre[axis] += area * (a[axis] + b[axis] + c[axis]) / 3;
    }
  }
  return { low, high, centre: centre.map((value) => value / total), edges };
}

/** The kernel keeps coordinates on a grid of 1 µm, and the stage holds them as 32-bit floats. */
const GRID = 1e-6;

describe('what the page shows is what it hashes', () => {
  // The stage gets shapes reused from earlier drags; the digests come from the whole product evaluated from nothing.
  it.each(states)('$name', async ({ model, values, native }) => {
    const { digest, canonical } = openText(engine, publicText(`gallery/${model.source}`));
    const given = bakedValues(model, values);
    const [shown, sealed] = [await engine.flex(digest, given), engine.seal(digest, canonical, given)];
    if (!shown.ok || !sealed.ok) throw new Error('The preset does not evaluate');
    expect(shown.sourceHash).toBe(sealed.sourceHash);
    expect(shown.parts.map(({ name }) => name).sort()).toEqual(sealed.parts.map(({ name }) => name).sort());
    for (const part of sealed.parts) {
      const drawn = shown.parts.find(({ name }) => name === part.name)!;
      // A solid rounded to the grid before it is placed can differ by the grid over its surface.
      expect(Math.abs(drawn.volume - part.volume), `${part.name} volume`).toBeLessThan(GRID * part.area);
    }
    const whole = engine.bake(digest, given);
    if (whole.status !== 'ok') throw new Error(whole.message);
    for (const { name, mesh, invisible } of whole.children) {
      if (invisible) continue;
      const { positions, area } = shown.parts.find((part) => part.name === name)!;
      // The stage is Y up and has three corners of its own for each triangle.
      const upright = Float64Array.from(positions, (_, at) => (at % 3 === 0 ? positions[at] : at % 3 === 1 ? -positions[at + 1] : positions[at - 1]));
      const [here, there] = [whereabouts(upright, Uint32Array.from({ length: positions.length / 3 }, (_, at) => at)), whereabouts(mesh.positions, mesh.indices)];
      // A corner that moves by the grid changes a triangle by at most that times its edges.
      expect(Math.abs(area - sealed.parts.find((part) => part.name === name)!.area), `${name} area`).toBeLessThan(GRID * there.edges);
      // The centre weighs the areas, whose rounding adds to that of the corners.
      for (const [measure, slack] of [['low', 3], ['high', 3], ['centre', 10]] as const) {
        for (const axis of [0, 1, 2]) expect(Math.abs(here[measure][axis] - there[measure][axis]), `${name} ${measure} ${'xyz'[axis]}`).toBeLessThan(slack * GRID);
      }
    }
    expect(Object.fromEntries(sealed.parts.map(({ name, outputDigest }) => [name, outputDigest]))).toEqual(native);
  });

  it.each(gallery.models.flatMap((model) => (model.breaks ?? []).map((broken) => ({ model, broken, name: `${model.slug}, ${broken.id}` }))))('$name is refused', async ({ model, broken }) => {
    const { digest } = openText(engine, publicText(`gallery/${model.source}`));
    const refused = await engine.flex(digest, bakedValues(model, broken.values));
    expect(refused).toMatchObject({ ok: false, failedCheck: broken.check });
  });
});

describe('the gallery', () => {
  it.each(gallery.models)('$slug names each material once and only finishes that the stage has', (model) => {
    const { canonical } = openText(engine, publicText(`gallery/${model.source}`));
    expect(model.materials.map(({ input }) => input).sort()).toEqual(materialsIn(canonical).sort());
    for (const { finish } of model.materials) expect(Object.keys(FINISHES)).toContain(finish);
  });
});

it('writes a number as the decimal that reads back as the same number, without an exponent', () => {
  for (const value of [0, 1, -0.5, 1e21, 1.25e22, 2.121150477449814e-18, -3.5e-7, 5e-324, 1.7976931348623157e308, 0.1 + 0.2]) {
    expect(decimal(value)).toMatch(/^-?[0-9]+(\.[0-9]+)?$/);
    expect(Number(decimal(value))).toBe(value);
  }
});

describe('the construction', () => {
  it('takes a boolean apart, one cutter for each step', () => {
    const op = (id: string, kind: string, more = {}) => ({ id, op: kind, ...more });
    const plan = planSteps([op('body', 'block'), op('hole', 'extrude'), op('slot', 'extrude'), op('done', 'difference', { of: ['body', 'hole', 'slot'], material: '= m' }), op('foot', 'block')]);
    expect(plan.map(({ id, kind }) => [id, kind])).toEqual([['body', 'solid'], ['hole', 'cut'], ['slot', 'cut'], ['foot', 'solid']]);
    expect(plan[1].ops.find(({ id }) => id === 'done')).toMatchObject({ of: ['body', 'hole'] });
  });

  it('avoids duplicate op ids when a definition names <id>Shown or shares a boolean operand', () => {
    const op = (id: string, kind: string, more = {}) => ({ id, op: kind, ...more });
    const plan = planSteps([
      op('bodyShown', 'block', { material: '= m' }),
      op('body', 'block'),
      op('cutter', 'extrude'),
      op('first', 'difference', { of: ['body', 'cutter'], material: '= m' }),
      op('second', 'difference', { of: ['body', 'cutter'], material: '= m' }),
    ]);
    for (const step of plan) {
      const ids = step.ops.map(({ id }) => id);
      expect(new Set(ids).size).toBe(ids.length);
    }
  });

  it('evaluates spiral-stair across the full baluster range without hitting repeatCount', async () => {
    const stair = gallery.models.find(({ slug }) => slug === 'spiral-stair')!;
    const { digest } = openText(engine, publicText(`gallery/${stair.source}`));
    const flexed = await engine.flex(digest, bakedValues(stair, {
      turn: (360 * Math.PI) / 180,
      diameter: 2.6,
      height: 2.2,
      maxRiser: 0.22,
    }));
    expect(flexed.ok).toBe(true);
  });

  it('ends with the whole product', async () => {
    const { digest, canonical } = openText(engine, publicText('examples/coat-rail.json'));
    const values = Object.fromEntries(materialsIn(canonical).map((input) => [input, { ref: `material-${input}` }]));
    const steps = await constructionSteps(engine, canonical, values);
    const whole = await engine.flex(digest, values);
    if (!whole.ok) throw new Error(whole.message);
    expect(steps.length).toBeGreaterThan(2);
    const volumes = (parts: readonly { name: string; volume: number }[]) => Object.fromEntries(parts.map(({ name, volume }) => [name, volume.toFixed(9)]));
    expect(volumes(steps.at(-1)!.parts)).toEqual(volumes(whole.parts));
  });
});
