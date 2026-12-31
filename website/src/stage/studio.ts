/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

/**
 * The light of the photo studio the products stand in: softboxes on a dark cyclorama, computed as an equirectangular
 * image instead of loaded as one. Rows run from +Y to -Y, with +X at longitude zero, as the renderer reads a probe.
 */

import { projectRasterDiffuseIrradiance, type RasterDiffuseIrradiance } from '@ifc-lite/renderer/core';

/** The size and the number of levels that the renderer takes. */
const WIDTH = 256;
const HEIGHT = 128;
const LEVELS = 7;

type Rgb = readonly [number, number, number];
interface Softbox { longitude: number; latitude: number; width: number; height: number; color: Rgb }

/** Angles in degrees. A long strip gives a cylinder its highlight line; the broad key gives form. */
const SOFTBOXES: readonly Softbox[] = [
  { longitude: 128, latitude: 48, width: 62, height: 34, color: [7.4, 7.1, 6.7] },
  { longitude: 12, latitude: 30, width: 16, height: 66, color: [6.2, 6.4, 6.8] },
  { longitude: -92, latitude: 26, width: 78, height: 20, color: [3.1, 2.7, 2.2] },
  { longitude: -150, latitude: 58, width: 34, height: 18, color: [3.4, 3.5, 3.8] },
  { longitude: 70, latitude: 80, width: 360, height: 16, color: [1.6, 1.6, 1.6] },
];

const edge = (distance: number, half: number, soft: number) => {
  const t = Math.min(1, Math.max(0, (half + soft - Math.abs(distance)) / (2 * soft)));
  return t * t * (3 - 2 * t);
};

/**
 * Light that falls through a tall window onto the studio floor, in two leaning panes. A mirror and a polished tap look
 * down at the floor from most views, and without it they would show one even grey. The edges are soft because a flat mirror
 * sees only some ten texels of the probe, and spreads a harder edge into blots.
 */
function window(longitude: number, latitude: number): number {
  const across = ((longitude - (117 + (latitude + 24) * 1.1) + 540) % 360) - 180;
  const panes = edge(across + 15, 10, 5) + edge(across - 15, 10, 5);
  return panes * edge(latitude + 25, 14, 6);
}

function radiance(longitude: number, latitude: number): [number, number, number] {
  // The room: a floor that is lit around the product, a dark horizon, a slow grey lift towards the ceiling.
  const lift = Math.max(0, Math.sin((latitude * Math.PI) / 180));
  const floor = 0.05 + 0.24 * edge(latitude + 62, 30, 26) + 1.15 * window(longitude, latitude);
  const base = latitude < 0 ? floor : 0.1 + 0.4 * lift;
  const color: [number, number, number] = [base * 1.02, base, base * 0.97];
  for (const box of SOFTBOXES) {
    const across = ((longitude - box.longitude + 540) % 360) - 180;
    const cover = edge(across, box.width / 2, 3) * edge(latitude - box.latitude, box.height / 2, 3);
    if (cover > 0) for (let channel = 0; channel < 3; channel += 1) color[channel] += box.color[channel] * cover;
  }
  return color;
}

function equirect(): Float32Array {
  const rgb = new Float32Array(WIDTH * HEIGHT * 3);
  for (let y = 0; y < HEIGHT; y += 1) {
    const latitude = 90 - ((y + 0.5) * 180) / HEIGHT;
    for (let x = 0; x < WIDTH; x += 1) rgb.set(radiance(((x + 0.5) * 360) / WIDTH - 180, latitude), (y * WIDTH + x) * 3);
  }
  return rgb;
}

const buffer = new DataView(new ArrayBuffer(4));
/** IEEE half float of a finite, non-negative number up to 65504. */
export function halfFloat(value: number): number {
  buffer.setFloat32(0, Math.min(65504, Math.max(0, value)));
  const bits = buffer.getUint32(0);
  const exponent = ((bits >> 23) & 0xff) - 112;
  if (exponent <= 0) return Math.round(value * 2 ** 24);
  return Math.min(0x7bff, (exponent << 10) + (((bits & 0x7fffff) + 0x1000) >> 13));
}

/** One roughness level: GGX half vectors around the reflection, weighted by the cosine. */
function filtered(rgb: Float32Array, level: number): Uint16Array {
  const [width, height] = [WIDTH >> level, HEIGHT >> level];
  const out = new Uint16Array(width * height * 4);
  const alpha = (level / (LEVELS - 1)) ** 4;
  const count = level ? 96 : 1;
  const samples = Array.from({ length: count }, (_, index) => {
    const u = level ? (index + 0.5) / count : 0;
    const z = (2 * (1 - u)) / (1 + (alpha - 1) * u) - 1;
    const radius = Math.sqrt(Math.max(0, 1 - z * z));
    const phi = index * Math.PI * (3 - Math.sqrt(5));
    return { x: radius * Math.cos(phi), y: radius * Math.sin(phi), z };
  }).filter((sample) => sample.z > 0);
  const weight = samples.reduce((sum, sample) => sum + sample.z, 0);
  for (let y = 0; y < height; y += 1) {
    const theta = ((y + 0.5) * Math.PI) / height;
    const [sin, cos] = [Math.sin(theta), Math.cos(theta)];
    for (let x = 0; x < width; x += 1) {
      let [red, green, blue] = [0, 0, 0];
      for (const sample of samples) {
        const longitude = (x + 0.5) / width + Math.atan2(sample.x, sin * sample.z + cos * sample.y) / (2 * Math.PI);
        const latitude = Math.acos(Math.max(-1, Math.min(1, cos * sample.z - sin * sample.y))) / Math.PI;
        const at = (Math.min(HEIGHT - 1, Math.floor(latitude * HEIGHT)) * WIDTH + (Math.floor(longitude * WIDTH) & (WIDTH - 1))) * 3;
        red += rgb[at] * sample.z;
        green += rgb[at + 1] * sample.z;
        blue += rgb[at + 2] * sample.z;
      }
      out.set([halfFloat(red / weight), halfFloat(green / weight), halfFloat(blue / weight), 0x3c00], (y * width + x) * 4);
    }
  }
  return out;
}

export interface StudioLight { diffuseIrradiance: RasterDiffuseIrradiance; specularMipmaps: Uint16Array[] }

export function studioLight(): StudioLight {
  const rgb = equirect();
  return {
    diffuseIrradiance: projectRasterDiffuseIrradiance(WIDTH, HEIGHT, rgb),
    specularMipmaps: Array.from({ length: LEVELS }, (_, level) => filtered(rgb, level)),
  };
}
