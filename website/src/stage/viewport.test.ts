/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { Viewport, type Project, type StageModel } from './viewport.js';

const model: StageModel = {
  parts: [], bounds: { min: [0, 0, 0], max: [1, 1, 1] },
  finishOf: () => ({ id: 'plain', name: 'Plain', color: [1, 1, 1], opacity: 1, metallic: 0, roughness: 1 }),
};

/** Draws two frames after a change and then gets better for as many passes as it is given. */
class Refined extends Viewport {
  painted = 0;
  constructor(private passes: number) { super(2); }
  protected override paint(): Project { this.stale = false; this.painted += 1; this.passes -= 1; return () => null; }
  protected override wantsFrame(): boolean { return this.passes > 0; }
  protected override close(): void { this.passes = 0; }
}

let queue: { id: number; run: FrameRequestCallback }[] = [];
let ids = 0;

/** Runs up to `most` animation frames. */
const frames = (most: number) => {
  for (let count = 0; count < most && queue.length; count += 1) queue.shift()?.run(performance.now());
};

const shown = (passes: number) => {
  const viewport = new Refined(passes);
  viewport.setStill(true);
  viewport.resize(100, 100);
  viewport.show(model, { direction: [0, 0, 1], now: true });
  return viewport;
};

describe('a viewport that scrolls away and comes back', () => {
  beforeEach(() => {
    queue = [];
    vi.stubGlobal('requestAnimationFrame', (run: FrameRequestCallback) => { ids += 1; queue.push({ id: ids, run }); return ids; });
    vi.stubGlobal('cancelAnimationFrame', (id: number) => { queue = queue.filter((entry) => entry.id !== id); });
  });
  afterEach(() => { vi.unstubAllGlobals(); });

  it('goes on with a picture that was still getting better', () => {
    const viewport = shown(20);
    frames(8);
    viewport.setVisible(false);
    frames(5);
    expect(viewport.painted).toBe(8);
    viewport.setVisible(true);
    frames(100);
    expect(viewport.painted).toBe(20);
  });

  it('draws nothing more when the picture was finished', () => {
    const viewport = shown(20);
    frames(100);
    viewport.setVisible(false);
    viewport.setVisible(true);
    expect(queue).toHaveLength(0);
    expect(viewport.painted).toBe(20);
  });

  it('draws a change that came while it was away', () => {
    const viewport = shown(0);
    frames(100);
    const before = viewport.painted;
    viewport.setVisible(false);
    viewport.show(model);
    expect(queue).toHaveLength(0);
    viewport.setVisible(true);
    frames(100);
    expect(viewport.painted).toBeGreaterThan(before);
  });
});
