/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

/**
 * Whether the graphics device keeps up with the fine contact shading. When it does not, the stage goes over to the
 * coarse one and stays there: shading that leaves with each movement and comes back at rest shows as a jump.
 */

/** Milliseconds between two frames of a movement that count as late: less than 36 frames a second. */
const LATE = 28;
/** A longer gap is a pause, not a frame. */
const PAUSE = 250;
const WINDOW = 24;
const TOO_MANY = 8;

export class Effort {
  fine = true;
  private last?: number;
  private late: boolean[] = [];

  /** Once for each frame, with its time. */
  frame(moving: boolean, now: number): void {
    const gap = this.last === undefined ? Infinity : now - this.last;
    this.last = moving ? now : undefined;
    if (!moving || gap > PAUSE || !this.fine) return;
    this.late = [...this.late, gap > LATE].slice(-WINDOW);
    if (this.late.filter(Boolean).length >= TOO_MANY) this.fine = false;
  }
}
