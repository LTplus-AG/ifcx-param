/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

import { describe, expect, it } from 'vitest';
import { Effort } from './effort.js';

/** Draws one movement with these gaps between its frames, and a frame at rest. */
function move(effort: Effort, from: number, gaps: readonly number[]): number {
  let now = from;
  effort.frame(true, now);
  for (const gap of gaps) effort.frame(true, now += gap);
  effort.frame(false, now + 16);
  return now;
}

describe('the effort of the stage', () => {
  it('stays fine while the frames come in time, and through a few late ones', () => {
    const effort = new Effort();
    move(effort, 0, Array.from({ length: 200 }, (_, index) => (index % 6 ? 16.7 : 33.4)));
    expect(effort.fine).toBe(true);
  });

  it('turns coarse on a slow device and never back', () => {
    const effort = new Effort();
    const now = move(effort, 0, Array.from({ length: 12 }, () => 40));
    expect(effort.fine).toBe(false);
    move(effort, now + 5000, Array.from({ length: 300 }, () => 8));
    expect(effort.fine).toBe(false);
  });

  it('counts no pause, neither at rest nor in a hand that holds still', () => {
    const effort = new Effort();
    let now = 0;
    for (let turn = 0; turn < 20; turn += 1) now = move(effort, now + 100, [16.7, 900, 16.7]);
    expect(effort.fine).toBe(true);
  });
});
