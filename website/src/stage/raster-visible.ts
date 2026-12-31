/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

/**
 * Which triangle each pixel shows, before anything is shaded: overlapping parts then cost almost nothing. A cut solid
 * shows its section: where a line of sight leaves a solid more often than it enters behind the plane, it was inside at
 * the plane.
 */

import { FOV } from './orbit.js';
import type { View } from './raster.js';
import type { Mesh } from './raster-mesh.js';
import { Spans } from './raster-spans.js';

/** The part of the canvas that the product covers. */
export interface Region { x: number; y: number; width: number; height: number }

/** A camera as the numbers that take a point to a pixel and back. */
export interface Lens {
  eye: readonly number[];
  /** Unit vectors into the picture, to its right and to its foot. */
  ahead: readonly number[];
  right: readonly number[];
  down: readonly number[];
  centreX: number;
  centreY: number;
  /** Pixels of one metre, one metre away. */
  scale: number;
}

/** The same picture as `projection` in `raster.ts` gives, moved by a part of a pixel. */
export function lensOf({ camera, target, shift, width, height, focal }: View, jitterX = 0, jitterY = 0): Lens {
  const toward = [0, 1, 2].map((axis) => target[axis] - camera[axis]);
  const far = Math.hypot(...toward) || 1;
  const ahead = toward.map((value) => value / far);
  const flat = Math.hypot(ahead[0], ahead[2]) || 1;
  const side = [-ahead[2] / flat, 0, ahead[0] / flat];
  const up = [side[1] * ahead[2] - side[2] * ahead[1], side[2] * ahead[0] - side[0] * ahead[2], side[0] * ahead[1] - side[1] * ahead[0]];
  return {
    eye: camera, ahead, right: side, down: up.map((value) => -value), scale: focal ?? height / 2 / Math.tan(FOV / 2),
    centreX: (width / 2) * (1 + shift.x) + jitterX, centreY: (height / 2) * (1 - shift.y) + jitterY,
  };
}

const NEAREST = 1e-4;

export class Visible {
  region: Region = { x: 0, y: 0, width: 0, height: 0 };
  lens!: Lens;
  /** The triangle of each pixel, plus one; 0 where there is none, and below 0 the section of the material `-1 - value`. */
  shown = new Int32Array(0);
  /** One over the distance along the line of sight. */
  near = new Float32Array(0);
  /** For each corner of each drawn triangle, its share of a pixel times its nearness: across, down and constant. */
  planes = new Float64Array(0);
  /** Pixel positions and nearness of every corner, with 0 for one behind the camera. */
  corners = new Float64Array(0);
  readonly spans = new Spans();
  private winding = new Int8Array(0);

  private project({ positions, count }: Mesh, view: View): void {
    if (this.corners.length < count * 9) this.corners = new Float64Array(count * 9);
    const { corners, lens: { eye, ahead, right, down, centreX, centreY, scale } } = this;
    const [ex, ey, ez] = eye;
    const [fx, fy, fz] = ahead;
    const [rx, , rz] = right;
    const [dx, dy, dz] = down;
    let left = Infinity;
    let top = Infinity;
    let last = -Infinity;
    let bottom = -Infinity;
    for (let at = 0; at < count * 9; at += 3) {
      const x = positions[at] - ex;
      const y = positions[at + 1] - ey;
      const z = positions[at + 2] - ez;
      const depth = x * fx + y * fy + z * fz;
      if (depth <= NEAREST) { corners[at + 2] = 0; continue; }
      const u = centreX + ((x * rx + z * rz) / depth) * scale;
      const v = centreY + ((x * dx + y * dy + z * dz) / depth) * scale;
      corners[at] = u;
      corners[at + 1] = v;
      corners[at + 2] = 1 / depth;
      if (u < left) left = u;
      if (u > last) last = u;
      if (v < top) top = v;
      if (v > bottom) bottom = v;
    }
    const [x, y] = [Math.max(0, Math.floor(left) - 1), Math.max(0, Math.floor(top) - 1)];
    const [width, height] = [Math.min(Math.ceil(view.width), Math.ceil(last) + 1) - x, Math.min(Math.ceil(view.height), Math.ceil(bottom) + 1) - y];
    this.region = width > 0 && height > 0 ? { x, y, width, height } : { x: 0, y: 0, width: 0, height: 0 };
  }

  /** @param region Keeps the region of an earlier pass, whose picture this one is added to. */
  draw(mesh: Mesh, view: View, lens: Lens, region?: Region): void {
    this.lens = lens;
    this.project(mesh, view);
    if (region) this.region = region;
    const { width, height, x: left, y: top } = this.region;
    const area = width * height;
    if (this.shown.length < area) [this.shown, this.near] = [new Int32Array(area), new Float32Array(area)];
    this.shown.fill(0, 0, area);
    this.near.fill(0, 0, area);
    if (this.planes.length < mesh.count * 9) this.planes = new Float64Array(mesh.count * 9);
    this.spans.size(width, height);
    const { corners } = this;
    for (let at = 0; at < mesh.count * 9; at += 3) { corners[at] -= left; corners[at + 1] -= top; }
    for (let triangle = 0; triangle < mesh.solid; triangle += 1) this.solid(triangle);
    if (mesh.front !== undefined && lens.eye[2] > mesh.front) this.section(mesh, mesh.front);
  }

  /** Whether the eye sees a triangle from its back. */
  away(triangle: number): boolean {
    const { corners } = this;
    const at = triangle * 9;
    return (corners[at + 3] - corners[at]) * (corners[at + 7] - corners[at + 1]) - (corners[at + 4] - corners[at + 1]) * (corners[at + 6] - corners[at]) > 0;
  }

  /** Works out the shares of a triangle and its rows; false when it is turned away or covers nothing. */
  open(triangle: number, both = false): boolean {
    const { corners, planes, spans } = this;
    const at = triangle * 9;
    const ax = corners[at];
    const ay = corners[at + 1];
    const az = corners[at + 2];
    const bx = corners[at + 3];
    const by = corners[at + 4];
    const bz = corners[at + 5];
    const cx = corners[at + 6];
    const cy = corners[at + 7];
    const cz = corners[at + 8];
    const area = (bx - ax) * (cy - ay) - (by - ay) * (cx - ax);
    // Counter-clockwise from outside, and the canvas has Y down.
    if ((both ? area === 0 : area >= 0) || az === 0 || bz === 0 || cz === 0) return false;
    if (!spans.fill(ax, ay, bx, by, cx, cy)) return false;
    const b0 = ((cy - ay) / area) * bz;
    const b1 = ((ax - cx) / area) * bz;
    const c0 = ((ay - by) / area) * cz;
    const c1 = ((bx - ax) / area) * cz;
    const a0 = ((by - cy) / area) * az;
    const a1 = ((cx - bx) / area) * az;
    planes[at] = a0; planes[at + 1] = a1; planes[at + 2] = az - ax * a0 - ay * a1;
    planes[at + 3] = b0; planes[at + 4] = b1; planes[at + 5] = -ax * b0 - ay * b1;
    planes[at + 6] = c0; planes[at + 7] = c1; planes[at + 8] = -ax * c0 - ay * c1;
    return true;
  }

  private solid(triangle: number): void {
    if (!this.open(triangle)) return;
    const { planes, spans: { lo, hi, top, bottom }, shown, near, region: { width } } = this;
    const at = triangle * 9;
    const right = planes[at] + planes[at + 3] + planes[at + 6];
    const down = planes[at + 1] + planes[at + 4] + planes[at + 7];
    const start = planes[at + 2] + planes[at + 5] + planes[at + 8];
    for (let row = top; row < bottom; row += 1) {
      const end = row * width + hi[row];
      let nearness = start + (row + 0.5) * down + (lo[row] + 0.5) * right;
      for (let pixel = row * width + lo[row]; pixel < end; pixel += 1, nearness += right) {
        if (nearness > near[pixel]) { near[pixel] = nearness; shown[pixel] = triangle + 1; }
      }
    }
  }

  private section(mesh: Mesh, front: number): void {
    const { corners, region: { width, height, x: left, y: top }, lens: { eye, ahead, down, centreY, scale, right, centreX }, shown, near, spans } = this;
    if (this.winding.length < width * height) this.winding = new Int8Array(width * height);
    const { winding } = this;
    mesh.ranges.forEach(({ from, to }, part) => {
      if (mesh.materials[part].ghost) return;
      let [first, last] = [height, 0];
      for (let at = from * 9; at < to * 9; at += 9) {
        if (corners[at + 2] === 0 || corners[at + 5] === 0 || corners[at + 8] === 0) continue;
        const area = (corners[at + 3] - corners[at]) * (corners[at + 7] - corners[at + 1]) - (corners[at + 4] - corners[at + 1]) * (corners[at + 6] - corners[at]);
        if (area === 0 || !spans.fill(corners[at], corners[at + 1], corners[at + 3], corners[at + 4], corners[at + 6], corners[at + 7])) continue;
        const turn = area > 0 ? 1 : -1;
        if (spans.top < first) first = spans.top;
        if (spans.bottom > last) last = spans.bottom;
        for (let row = spans.top; row < spans.bottom; row += 1) for (let pixel = row * width + spans.lo[row]; pixel < row * width + spans.hi[row]; pixel += 1) winding[pixel] += turn;
      }
      for (let row = first; row < last; row += 1) {
        for (let column = 0; column < width; column += 1) {
          const pixel = row * width + column;
          if (winding[pixel] === 0) continue;
          const inside = winding[pixel] > 0;
          winding[pixel] = 0;
          if (!inside) continue;
          const rise = ahead[2] + ((left + column + 0.5 - centreX) * right[2] + (top + row + 0.5 - centreY) * down[2]) / scale;
          shown[pixel] = -1 - part;
          near[pixel] = rise / (front - eye[2]);
        }
      }
    });
  }
}
