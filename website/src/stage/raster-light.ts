/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

/**
 * The studio light in the forms that a processor reads quickly. The same probe, the same sun and the same strengths as
 * the renderer gets in `stage.ts`: a table of reflections for each roughness, the diffuse light on a normal, and a set
 * of directions that stand for the whole studio when shadows are measured.
 */

import type { Vec3 } from '../engine/types.js';
import type { StudioLight } from './studio.js';

const AMBIENT = 0.62;
const SUN: Vec3 = [-0.4192, 0.7585, 0.499];
const SUN_COLOR: Vec3 = [1, 0.965, 0.91];
const SUN_STRENGTH = 0.42;
const SUN_WRAP = 0.12;
/** The renderer's fill comes from across the sun and its rim light from behind, both a little from above. */
const FILL_SHARE = 0.04 / Math.hypot(SUN[0], 0.25, SUN[2]);
const RIM_SHARE = 0.1 / Math.hypot(0.2, 1) ** 4;
/** The renderer's exposure for this stage, and its calibration from light to a display. */
const GAIN = 0.92 * 1.82;
/** Radians from the middle of the key light to its edge: a large softbox near the product. */
const SUN_RADIUS = 0.15;

/** How many directions stand for the studio at one time. */
export const LIGHTS = 64;
/** How many such sets there are. A picture at rest goes through them, and its shadows lose their last steps. */
const SETS = 3;
/** Every other direction belongs to the key light, also among each sixteenth of a set. */
export const isKey = (index: number) => ((index >> 4) + index) % 2 === 1;
const LEVELS = 7;

/** Directions on the unit sphere as a square: Y is the axis, so that its folds lie in the dark below. */
export interface Reflections { size: number; rgb: Float32Array }

export interface Light {
  reflections(roughness: number): Reflections;
  /** Diffuse light on unit normals: red, green and blue for each. */
  diffuse(normals: Float32Array): Float32Array;
  /** For each direction towards a light: X, Y, Z and its strength. The sets of `LIGHTS` follow each other. */
  lights: Float32Array;
}

function fromHalf(bits: number): number {
  const [exponent, fraction] = [(bits >> 10) & 31, bits & 1023];
  return exponent === 0 ? fraction * 2 ** -24 : (1 + fraction / 1024) * 2 ** (exponent - 15);
}

const luminance = (red: number, green: number, blue: number) => 0.2126 * red + 0.7152 * green + 0.0722 * blue;

/** Adds a share of one level of the probe, read between its pixels. */
function sampler(half: Uint16Array, level: number) {
  const width = 256 >> level;
  const height = 128 >> level;
  const linear = Float32Array.from(half, fromHalf);
  return (longitude: number, latitude: number, share: number, out: Float32Array, at: number): void => {
    const across = longitude * width - 0.5;
    const down = Math.min(height - 1, Math.max(0, latitude * height - 0.5));
    const left = Math.floor(across);
    const top = Math.floor(down);
    const fx = across - left;
    const fy = down - top;
    const below = Math.min(height - 1, top + 1) * width;
    const one = (left + width) % width;
    const next = (left + 1) % width;
    for (let channel = 0; channel < 3; channel += 1) {
      const above = linear[(top * width + one) * 4 + channel] * (1 - fx) + linear[(top * width + next) * 4 + channel] * fx;
      const under = linear[(below + one) * 4 + channel] * (1 - fx) + linear[(below + next) * 4 + channel] * fx;
      out[at + channel] += (above * (1 - fy) + under * fy) * share;
    }
  };
}

/** The unit direction of a place on the square, from -1 to 1 each way. */
export function unfold(u: number, v: number): [number, number, number] {
  const y = 1 - Math.abs(u) - Math.abs(v);
  const [x, z] = y >= 0 ? [u, v] : [(1 - Math.abs(v)) * Math.sign(u || 1), (1 - Math.abs(u)) * Math.sign(v || 1)];
  const length = Math.hypot(x, y, z);
  return [x / length, y / length, z / length];
}

/** The highlight of the sun itself, as the renderer's lobe has it when the surface faces the light and the eye alike. */
function sunLobe(cosine: number, roughness: number): number {
  // A sharper lobe than this is smaller than a pixel of the table.
  const alpha = Math.max(0.13, roughness) ** 2;
  const half = (1 + cosine) / 2;
  const spread = half * (alpha * alpha - 1) + 1;
  return (alpha * alpha) / (spread * spread) / 4;
}

function reflectionTable(levels: readonly ReturnType<typeof sampler>[], roughness: number): Reflections {
  const size = roughness < 0.2 ? 256 : 96;
  const rgb = new Float32Array(size * size * 3);
  const level = Math.min(LEVELS - 1.001, roughness * (LEVELS - 1));
  const [fine, share] = [levels[Math.floor(level)], level % 1];
  const coarse = levels[Math.floor(level) + 1];
  for (let row = 0; row < size; row += 1) {
    for (let column = 0; column < size; column += 1) {
      const [x, y, z] = unfold(((column + 0.5) * 2) / size - 1, ((row + 0.5) * 2) / size - 1);
      const at = (row * size + column) * 3;
      const longitude = 0.5 + Math.atan2(z, x || 1e-9) / (2 * Math.PI);
      const latitude = Math.acos(Math.min(1, Math.max(-1, y))) / Math.PI;
      fine(longitude, latitude, 1 - share, rgb, at);
      coarse(longitude, latitude, share, rgb, at);
      const sun = sunLobe(x * SUN[0] + y * SUN[1] + z * SUN[2], roughness) * SUN_STRENGTH;
      for (let channel = 0; channel < 3; channel += 1) rgb[at + channel] = GAIN * (rgb[at + channel] * AMBIENT + sun * SUN_COLOR[channel]);
    }
  }
  return { size, rgb };
}

/** Evenly spread pairs in the unit square: any number of the first ones covers it. */
const spread = (index: number): [number, number] => [(0.5 + index * 0.7548776662466927) % 1, (0.5 + index * 0.5698402909980532) % 1];

/** Directions chosen where the studio is bright, each as strong as the part of the studio it stands for. */
function studioDirections(half: Uint16Array, count: number): number[][] {
  const [width, height] = [32, 16];
  const pixels = Array.from({ length: width * height }, (_, pixel) => {
    const theta = ((Math.floor(pixel / width) + 0.5) * Math.PI) / height;
    const bright = luminance(fromHalf(half[pixel * 4]), fromHalf(half[pixel * 4 + 1]), fromHalf(half[pixel * 4 + 2]));
    return { theta, bright, angle: Math.sin(theta) * (Math.PI / height) * ((2 * Math.PI) / width) };
  });
  const total = pixels.reduce((sum, { bright, angle }) => sum + bright * angle, 0);
  // Half of the directions by brightness and half by angle, so that dark corners are measured from all around.
  const chance = pixels.map(({ bright, angle }) => (bright * angle) / total / 2 + angle / (8 * Math.PI));
  const rows = Array.from({ length: height }, (_, row) => chance.slice(row * width, (row + 1) * width).reduce((sum, value) => sum + value, 0));
  const whole = rows.reduce((sum, value) => sum + value, 0);
  const pick = (weights: readonly number[], share: number): [number, number] => {
    let left = share * weights.reduce((sum, value) => sum + value, 0);
    for (let index = 0; index < weights.length; index += 1) {
      if (left < weights[index] || index === weights.length - 1) return [index, Math.min(1, left / weights[index])];
      left -= weights[index];
    }
    return [0, 0];
  };
  return Array.from({ length: count }, (_, index) => {
    const [u, v] = spread(index);
    const [row, down] = pick(rows, u);
    const [column, across] = pick(chance.slice(row * width, (row + 1) * width), v);
    const pixel = row * width + column;
    const [theta, longitude] = [((row + down) * Math.PI) / height, ((column + across) * 2 * Math.PI) / width - Math.PI];
    const strength = (AMBIENT * pixels[pixel].bright * pixels[pixel].angle * whole) / (chance[pixel] * Math.PI * count);
    return [Math.sin(theta) * Math.cos(longitude), Math.cos(theta), Math.sin(theta) * Math.sin(longitude), strength];
  });
}

function sunDirections(count: number): number[][] {
  const side = [SUN[2] / Math.hypot(SUN[0], SUN[2]), 0, -SUN[0] / Math.hypot(SUN[0], SUN[2])];
  const up = [SUN[1] * side[2], SUN[2] * side[0] - SUN[0] * side[2], -SUN[1] * side[0]];
  return Array.from({ length: count }, (_, index) => {
    const [u, v] = spread(index);
    const [radius, turn] = [Math.sqrt(u) * SUN_RADIUS, v * 2 * Math.PI];
    const at = [0, 1, 2].map((axis) => SUN[axis] + radius * (Math.cos(turn) * side[axis] + Math.sin(turn) * up[axis]));
    const length = Math.hypot(...at);
    return [...at.map((value) => value / length), (SUN_STRENGTH * luminance(...SUN_COLOR)) / count];
  });
}

export function prepareLight({ diffuseIrradiance: probe, specularMipmaps }: StudioLight): Light {
  const levels = specularMipmaps.map(sampler);
  const tables = new Map<number, Reflections>();
  const count = (LIGHTS * SETS) / 2;
  const [room, sun] = [studioDirections(specularMipmaps[3], count), sunDirections(count)];
  const lights = Float32Array.from(Array.from({ length: LIGHTS * SETS }, (_, index) => (isKey(index) ? sun : room)[index >> 1]).flat());
  return {
    lights,
    reflections(roughness) {
      const known = tables.get(roughness);
      if (known) return known;
      const table = reflectionTable(levels, roughness);
      tables.set(roughness, table);
      return table;
    },
    diffuse(normals) {
      const out = new Float32Array(normals.length);
      for (let at = 0; at < normals.length; at += 3) {
        const x = normals[at];
        const y = normals[at + 1];
        const z = normals[at + 2];
        const direct = (Math.max(0, x * SUN[0] + y * SUN[1] + z * SUN[2] + SUN_WRAP) / (1 + SUN_WRAP)) * SUN_STRENGTH;
        const fill = Math.max(0, y * 0.25 - x * SUN[0] - z * SUN[2]) * FILL_SHARE;
        const edge = Math.max(0, y * 0.2 - z);
        const added = fill + edge * edge * edge * edge * RIM_SHARE;
        for (let channel = 0; channel < 3; channel += 1) {
          const room = probe[channel] + probe[3 + channel] * x + probe[6 + channel] * y + probe[9 + channel] * z + probe[12 + channel] * x * y
            + probe[15 + channel] * y * z + probe[18 + channel] * (3 * y * y - 1) + probe[21 + channel] * x * z + probe[24 + channel] * (x * x - z * z);
          out[at + channel] = GAIN * ((room > 0 ? room : 0) * AMBIENT + direct * SUN_COLOR[channel] + added);
        }
      }
      return out;
    },
  };
}
