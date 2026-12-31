/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

/**
 * The pixels of a triangle, row by row. An edge is always walked downwards, whichever triangle asks, so two triangles
 * that share it get the same crossing: no pixel between them is missed or counted twice.
 */
export class Spans {
  /** The first pixel of each row, and the one after the last. */
  lo = new Int32Array(0);
  hi = new Int32Array(0);
  top = 0;
  /** The row after the last. */
  bottom = 0;
  private width = 0;
  private height = 0;

  size(width: number, height: number): void {
    [this.width, this.height] = [width, height];
    if (this.lo.length < height) [this.lo, this.hi] = [new Int32Array(height), new Int32Array(height)];
  }

  /** False when the triangle covers no row. */
  fill(ax: number, ay: number, bx: number, by: number, cx: number, cy: number): boolean {
    const low = ay < by ? (ay < cy ? ay : cy) : (by < cy ? by : cy);
    const high = ay > by ? (ay > cy ? ay : cy) : (by > cy ? by : cy);
    const top = low <= 0.5 ? 0 : Math.ceil(low - 0.5);
    const bottom = high >= this.height + 0.5 ? this.height : Math.ceil(high - 0.5);
    this.top = top;
    this.bottom = bottom;
    if (top >= bottom) return false;
    const { lo, hi, width } = this;
    for (let row = top; row < bottom; row += 1) { lo[row] = width; hi[row] = 0; }
    this.edge(ax, ay, bx, by);
    this.edge(bx, by, cx, cy);
    this.edge(cx, cy, ax, ay);
    return true;
  }

  private edge(ax: number, ay: number, bx: number, by: number): void {
    if (ay === by) return;
    if (ay > by) { this.edge(bx, by, ax, ay); return; }
    const { lo, hi, top, bottom, width } = this;
    const first = ay <= 0.5 ? 0 : Math.ceil(ay - 0.5);
    const last = by >= bottom + 0.5 ? bottom : Math.ceil(by - 0.5);
    const slope = (bx - ax) / (by - ay);
    for (let row = first > top ? first : top; row < last; row += 1) {
      const x = ax + (row + 0.5 - ay) * slope;
      const pixel = x <= 0.5 ? 0 : x >= width + 0.5 ? width : Math.ceil(x - 0.5);
      if (pixel < lo[row]) lo[row] = pixel;
      if (pixel > hi[row]) hi[row] = pixel;
    }
  }
}
