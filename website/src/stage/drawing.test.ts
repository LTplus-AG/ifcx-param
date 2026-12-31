/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { PartMesh } from '../engine/types.js';
import { Drawing } from './drawing.js';
import { Pace, PASSES, Refinement, type Pass } from './drawing-refine.js';
import { FINISHES } from './finishes.js';
import { studioLight } from './studio.js';
import type { StageModel } from './viewport.js';

vi.mock('./light.js', () => ({ sharedLight: () => Promise.resolve(studioLight()) }));

describe('a picture at rest', () => {
  it('gets better a fixed number of times, and starts again when something moves', () => {
    const refinement = new Refinement();
    const seen: Pass[] = [];
    for (let pass = refinement.next(); pass; pass = refinement.next()) seen.push(pass);
    expect(seen).toHaveLength(PASSES);
    expect(refinement.done).toBe(true);
    expect(refinement.share).toBe(1);
    for (const { x, y } of seen) expect(Math.max(Math.abs(x), Math.abs(y))).toBeLessThanOrEqual(0.5);
    const middle = (axis: 'x' | 'y') => seen.reduce((sum, pass) => sum + pass[axis], 0) / seen.length;
    expect(Math.hypot(middle('x'), middle('y'))).toBeLessThan(1e-9);
    refinement.restart();
    expect([refinement.done, refinement.share]).toEqual([false, 0]);
  });

  it('draws fewer pixels on a slower device, and keeps its size otherwise', () => {
    const pace = new Pace(100_000, 20, 30_000, 400_000);
    pace.took(5, 14, 100_000);
    expect(pace.pixels).toBe(100_000);
    for (let frame = 0; frame < 30; frame += 1) pace.took(10, pace.pixels * 2e-4, pace.pixels);
    expect(pace.pixels).toBeGreaterThan(40_000);
    expect(pace.pixels).toBeLessThan(65_000);
    for (let frame = 0; frame < 30; frame += 1) pace.took(500, 1, pace.pixels);
    expect(pace.pixels).toBeLessThan(40_000);
    expect(pace.pixels).toBeGreaterThanOrEqual(30_000);
  });
});

/** A canvas that counts what is drawn on it. */
function fakeCanvas() {
  const context = { drawImage: vi.fn(), clearRect: vi.fn(), putImageData: vi.fn() };
  return { width: 0, height: 0, context, getContext: () => context };
}

const part: PartMesh = {
  name: 'Body.a', triangles: 1, volume: 0, area: 1,
  positions: new Float32Array([-0.5, 0, 0.5, 0.5, 0, 0.5, 0, 1, 0.5]), normals: new Float32Array([0, 0, 1, 0, 0, 1, 0, 0, 1]),
};
const model: StageModel = { parts: [part], bounds: { min: [-0.5, -0.5, 0], max: [0.5, 0.5, 1] }, finishOf: () => FINISHES.ceramic };

describe('the drawing', () => {
  let queue: FrameRequestCallback[] = [];
  let clock = 0;
  beforeEach(() => {
    queue = [];
    vi.spyOn(performance, 'now').mockImplementation(() => clock);
    vi.stubGlobal('devicePixelRatio', 1);
    vi.stubGlobal('document', { createElement: fakeCanvas });
    vi.stubGlobal('ImageData', class { data: Uint8ClampedArray; constructor(readonly width: number, readonly height: number) { this.data = new Uint8ClampedArray(width * height * 4); } });
    vi.stubGlobal('requestAnimationFrame', (callback: FrameRequestCallback) => queue.push(callback));
    vi.stubGlobal('cancelAnimationFrame', () => { queue = []; });
  });
  afterEach(() => { vi.unstubAllGlobals(); vi.restoreAllMocks(); });

  /** Runs frames until none is asked for, and gives their number. */
  const rest = (most = 500): number => {
    let frames = 0;
    while (queue.length && frames < most) { frames += 1; clock += 16; queue.shift()?.(clock); }
    return frames;
  };

  it('refines at rest, stops, draws nothing more, and starts anew with a change', async () => {
    const canvas = fakeCanvas();
    const drawing = new Drawing(canvas as unknown as HTMLCanvasElement);
    await Promise.resolve();
    drawing.resize(120, 90);
    drawing.show(model, { direction: [0, 0.2, 1], now: true });
    const first = rest();
    expect(first).toBeGreaterThanOrEqual(PASSES);
    expect(first).toBeLessThan(500);
    const drawn = canvas.context.drawImage.mock.calls.length;
    drawing.wake();
    rest();
    expect(canvas.context.drawImage.mock.calls.length).toBe(drawn);

    drawing.orbit.drag(40, 0);
    drawing.wake();
    expect(rest()).toBeGreaterThan(PASSES);
    drawing.show(model);
    rest(12);
    // In the middle of the passes, a change begins them again.
    drawing.show({ ...model, finishOf: () => FINISHES.brass });
    expect(rest()).toBeGreaterThanOrEqual(PASSES);
    drawing.destroy();
    drawing.wake();
    expect(queue).toHaveLength(0);
  });
});
