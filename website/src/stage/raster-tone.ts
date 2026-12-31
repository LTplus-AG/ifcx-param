/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

/** From light to the canvas: the renderer's roll-off of highlights, the sRGB curve and a fine grain against bands. */

const STEPS = 8191;
const CURVE = Float32Array.from({ length: STEPS + 1 }, (_, index) => {
  const value = index / STEPS;
  return 255 * (value <= 0.0031308 ? value * 12.92 : 1.055 * value ** (1 / 2.4) - 0.055);
});

const GRAIN = 64;
/** Less than one step of eight bits, and the same in every frame, so that nothing flickers. */
const grain = Float32Array.from({ length: GRAIN * GRAIN }, (_, index) => {
  const value = 52.9829189 * ((0.06711056 * (index % GRAIN) + 0.00583715 * Math.floor(index / GRAIN)) % 1);
  return value % 1;
});
export const grainAt = (x: number, y: number) => grain[(y & (GRAIN - 1)) * GRAIN + (x & (GRAIN - 1))];

const ROLL_OFF = 0.76;
const REST = 1 - ROLL_OFF;

/** The display value of light, 0 to 255 with its fraction. */
export const display = (light: number) => CURVE[light <= 0 ? 0 : light >= 1 ? STEPS : (light * STEPS + 0.5) | 0];

/**
 * Writes a sum of pictures as one. The light is multiplied by its coverage, as sums need it, and the canvas wants the
 * two apart.
 */
export function develop(sum: Float32Array, pictures: number, width: number, height: number, pixels: Uint8ClampedArray): void {
  for (let row = 0; row < height; row += 1) {
    for (let column = 0; column < width; column += 1) {
      const at = (row * width + column) * 4;
      const cover = sum[at + 3];
      if (cover <= 0) { pixels[at + 3] = 0; continue; }
      const share = 1 / cover;
      let red = sum[at] * share;
      let green = sum[at + 1] * share;
      let blue = sum[at + 2] * share;
      const peak = red > green ? (red > blue ? red : blue) : (green > blue ? green : blue);
      if (peak > ROLL_OFF) {
        const rolled = 1 - (REST * REST) / (peak + REST - ROLL_OFF);
        const pale = 1 - 1 / (0.15 * (peak - rolled) + 1);
        const keep = (rolled / peak) * (1 - pale);
        const white = rolled * pale;
        red = red * keep + white;
        green = green * keep + white;
        blue = blue * keep + white;
      }
      // The array rounds, so the grain is centred on zero.
      const dust = grainAt(column, row) - 0.5;
      pixels[at] = display(red) + dust;
      pixels[at + 1] = display(green) + dust;
      pixels[at + 2] = display(blue) + dust;
      pixels[at + 3] = (cover / pictures) * 255;
    }
  }
}
