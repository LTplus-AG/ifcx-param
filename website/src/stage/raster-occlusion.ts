/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

/**
 * How much of the studio light each pixel gets. A pixel asks four of the lights, and its neighbours in a square of
 * sixteen ask the others, so the mean of the square knows them all. With each pass the pixels change their turns.
 */

import type { Mesh } from './raster-mesh.js';
import { PLACE, type ShadowMaps } from './raster-shadow.js';
import type { Visible } from './raster-visible.js';

const SLOTS = 16;
/** Neighbours ask lights that are far apart. */
const ORDER = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];

export class Occlusion {
  /** The share of its light that each pixel gets, from 0 to 1. */
  light = new Float32Array(0);
  private lost = new Float32Array(0);
  private asked = new Float32Array(0);
  private lostRow = new Float32Array(0);
  private askedRow = new Float32Array(0);

  measure(mesh: Mesh, visible: Visible, maps: ShadowMaps, pass = 0): void {
    const { region: { width, height } } = visible;
    const area = width * height;
    if (this.light.length < area) {
      [this.light, this.lost, this.asked] = [new Float32Array(area), new Float32Array(area), new Float32Array(area)];
      [this.lostRow, this.askedRow] = [new Float32Array(area), new Float32Array(area)];
    }
    this.ask(mesh, visible, maps, pass);
    this.share(mesh, visible);
  }

  private ask({ normals, faces, radius }: Mesh, visible: Visible, { places, maps, valid, size }: ShadowMaps, turn: number): void {
    const { shown, near, planes, region: { width, height, x: left, y: top }, lens: { eye, ahead, right, down, centreX, centreY, scale } } = visible;
    const { light, lost, asked } = this;
    const [ex, ey, ez] = eye;
    const count = valid.length;
    // A surface must not shade itself: ask a little above it, as far as a pixel of the map reaches.
    const lift = (radius / size) * 3.2;
    const bias = 32000 / size;
    // The pixels of a map are larger than those of the picture, and this spreads their steps.
    const shiftAcross = (((turn + 0.5) * 0.7548776662466927) % 1) * 2 - 1;
    const shiftAlong = (((turn + 0.5) * 0.5698402909980532) % 1) * 2 - 1;
    const [rx, rz] = [right[0] / scale, right[2] / scale];
    const [dx, dy, dz] = [down[0] / scale, down[1] / scale, down[2] / scale];
    for (let row = 0; row < height; row += 1) {
      const v = top + row + 0.5 - centreY;
      const u = left + 0.5 - centreX;
      const [wx, wy, wz] = [ahead[0] + v * dx + u * rx, ahead[1] + v * dy, ahead[2] + v * dz + u * rz];
      for (let column = 0; column < width; column += 1) {
        const pixel = row * width + column;
        const triangle = shown[pixel] - 1;
        if (triangle < 0) { light[pixel] = 1; continue; }
        const plane = triangle * 9;
        const face = triangle * 3;
        const cx = column + 0.5;
        const cy = row + 0.5;
        const depth = 1 / near[pixel];
        const b = (planes[plane + 3] * cx + planes[plane + 4] * cy + planes[plane + 5]) * depth;
        const c = (planes[plane + 6] * cx + planes[plane + 7] * cy + planes[plane + 8]) * depth;
        const a = 1 - b - c;
        const nx = normals[plane] * a + normals[plane + 3] * b + normals[plane + 6] * c;
        const ny = normals[plane + 1] * a + normals[plane + 4] * b + normals[plane + 7] * c;
        const nz = normals[plane + 2] * a + normals[plane + 5] * b + normals[plane + 8] * c;
        const x = ex + (wx + column * rx) * depth + faces[face] * lift;
        const y = ey + wy * depth + faces[face + 1] * lift;
        const z = ez + (wz + column * rz) * depth + faces[face + 2] * lift;
        let hidden = 0;
        let all = 0;
        for (let index = (ORDER[(row & 3) * 4 + (column & 3)] + turn) & (SLOTS - 1); index < count; index += SLOTS) {
          if (valid[index] === 0) continue;
          const at = index * PLACE;
          const deep = x * places[at + 8] + y * places[at + 9] + z * places[at + 10];
          // The map's third axis is the direction of its light times a scale, and only a ratio is wanted here.
          const facing = nx * places[at + 8] + ny * places[at + 9] + nz * places[at + 10];
          if (facing <= 0) continue;
          const strength = facing * places[at + 12];
          all += strength;
          const across = x * places[at] + z * places[at + 2] + places[at + 3] + shiftAcross;
          const along = x * places[at + 4] + y * places[at + 5] + z * places[at + 6] + places[at + 7] + shiftAlong;
          if (across < 0 || along < 0 || across >= size || along >= size) continue;
          if (maps[index][(along | 0) * size + (across | 0)] > deep + places[at + 11] + bias) hidden += strength;
        }
        lost[pixel] = hidden;
        asked[pixel] = all;
      }
    }
  }

  /** The mean over the square around each pixel, of the pixels on the same or a like surface. */
  private share({ faces }: Mesh, { shown, near, region: { width, height } }: Visible): void {
    const { light, lost, asked, lostRow, askedRow } = this;
    const alike = (one: number, other: number, nearness: number, otherNearness: number): boolean => {
      if (one === other) return true;
      if (other <= 0) return false;
      const gap = nearness - otherNearness;
      if (gap > nearness * 0.012 || gap < nearness * -0.012) return false;
      const a = (one - 1) * 3;
      const b = (other - 1) * 3;
      return faces[a] * faces[b] + faces[a + 1] * faces[b + 1] + faces[a + 2] * faces[b + 2] > 0.8;
    };
    for (let row = 0; row < height; row += 1) {
      for (let column = 0; column < width; column += 1) {
        const pixel = row * width + column;
        const own = shown[pixel];
        if (own <= 0) continue;
        let hidden = 0;
        let all = 0;
        const from = column > 0 ? pixel - 1 : pixel;
        const to = column + 2 < width ? pixel + 2 : (row + 1) * width - 1;
        for (let other = from; other <= to; other += 1) {
          if (shown[other] !== own && !alike(own, shown[other], near[pixel], near[other])) continue;
          hidden += lost[other];
          all += asked[other];
        }
        lostRow[pixel] = hidden;
        askedRow[pixel] = all;
      }
    }
    for (let row = 0; row < height; row += 1) {
      const [first, last] = [Math.max(0, row - 1), Math.min(height - 1, row + 2)];
      for (let column = 0; column < width; column += 1) {
        const pixel = row * width + column;
        const own = shown[pixel];
        if (own <= 0) continue;
        let hidden = 0;
        let all = 0;
        for (let other = first * width + column; other <= last * width + column; other += width) {
          if (shown[other] !== own && !alike(own, shown[other], near[pixel], near[other])) continue;
          hidden += lostRow[other];
          all += askedRow[other];
        }
        light[pixel] = all > 0 ? 1 - hidden / all : 1;
      }
    }
  }
}
