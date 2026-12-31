/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

/** How a picture at rest gets better: a fixed number of passes, each seen from a slightly different place in its pixels. */

/** Two turns through the sixteen groups of lights. */
export const PASSES = 32;
/** Passes over which the moving picture gives way to the one at rest. */
const FADE = 14;

export interface Pass { index: number; x: number; y: number }

export class Refinement {
  private made = 0;

  get done(): boolean { return this.made >= PASSES; }
  get passes(): number { return this.made; }

  /** Something moved: what was summed up is of another picture. */
  restart(): void { this.made = 0; }

  /** The next pass and its offset in pixels, from -0.5 to 0.5; undefined once the picture is finished. */
  next(): Pass | undefined {
    if (this.done) return undefined;
    const index = this.made;
    this.made += 1;
    // Every second pass mirrors the one before, so that the finished picture stands exactly where the moving one did.
    const place = (index >> 1) + 0.5;
    const side = index % 2 ? -1 : 1;
    return { index, x: side * ((place * 0.7548776662466927) % 1 - 0.5), y: side * ((place * 0.5698402909980532) % 1 - 0.5) };
  }

  /** How much of the picture at rest is seen, from 0 to 1. */
  get share(): number {
    const t = Math.min(1, this.made / FADE);
    return t * t * (3 - 2 * t);
  }
}

/** Finds how many pixels a device can shade in the time there is. */
export class Pace {
  /** Milliseconds for one pixel, of the last frames. */
  private each?: number;

  /** @param pixels To begin with. */
  constructor(public pixels: number, private readonly milliseconds: number, private readonly least: number, private readonly most: number) {}

  /** @param fixed Milliseconds of the frame that fewer pixels would not have saved. */
  took(fixed: number, shading: number, pixels: number): void {
    if (pixels <= 0) return;
    const now = shading / pixels;
    this.each = this.each === undefined ? now : this.each * 0.7 + now * 0.3;
    const wanted = Math.min(this.most, Math.max(this.least, (this.milliseconds - fixed) / Math.max(1e-9, this.each)));
    // Small differences are left alone, so that a moving picture keeps its size.
    if (Math.abs(wanted / this.pixels - 1) > 0.25) this.pixels += (wanted - this.pixels) * 0.5;
  }
}
