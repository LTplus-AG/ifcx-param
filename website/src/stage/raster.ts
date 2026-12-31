/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

/**
 * Triangles into pixels without a graphics device: a depth buffer, a light from the studio's side and a bright strip
 * for metals. It draws the same evaluated meshes with the same camera as the renderer, only plainer.
 */

import type { Vec3 } from '../engine/types.js';
import { FOV } from './orbit.js';

export interface Paint { color: Vec3; opacity: number; metallic: number }
export interface Solid { positions: Float32Array; normals: Float32Array; paint: Paint }
export interface View { camera: Vec3; target: Vec3; shift: { x: number; y: number }; width: number; height: number; /** Hide what is in front of this Z. */ front?: number; /** Pixels of one metre, one metre away; from the height and the lens when it is left out. */ focal?: number; /** Brighter than in the studio, for a drawing on paper. */ exposure?: number }
export interface Picture { pixels: Uint8ClampedArray<ArrayBuffer>; depth: Float32Array }

const KEY: Vec3 = [-0.42, 0.76, 0.5];
const minus = (a: Vec3, b: Vec3): Vec3 => [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
const dot = (a: Vec3, b: Vec3) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
const cross = (a: Vec3, b: Vec3): Vec3 => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
const unit = (a: Vec3): Vec3 => { const length = Math.hypot(...a) || 1; return [a[0] / length, a[1] / length, a[2] / length]; };
const LIGHT = unit(KEY);

/** From a point to the canvas, with the nearness that a depth test compares. */
export function projection({ camera, target, shift, width, height, focal }: Omit<View, 'front'>) {
  const ahead = unit(minus(target, camera));
  const right = unit(cross(ahead, [0, 1, 0]));
  const up = cross(right, ahead);
  const scale = focal ?? height / 2 / Math.tan(FOV / 2);
  const [centreX, centreY] = [(width / 2) * (1 + shift.x), (height / 2) * (1 - shift.y)];
  return (x: number, y: number, z: number): [number, number, number] | undefined => {
    const from: Vec3 = [x - camera[0], y - camera[1], z - camera[2]];
    const depth = dot(from, ahead);
    if (depth <= 1e-4) return undefined;
    return [centreX + (dot(from, right) / depth) * scale, centreY - (dot(from, up) / depth) * scale, 1 / depth];
  };
}

/** How bright a surface is. A metal shows the room, so its light depends on where it reflects the view. */
function brightness(normal: Vec3, toCamera: Vec3, metallic: number): number {
  const diffuse = 0.36 + 0.16 * normal[1] + 0.52 * Math.max(0, dot(normal, LIGHT));
  if (metallic === 0) return diffuse;
  const facing = dot(normal, toCamera);
  const mirrored = 2 * facing * normal[1] - toCamera[1];
  const side = 2 * facing * normal[0] - toCamera[0];
  const room = 0.2 + 0.75 * Math.exp(-(((mirrored - 0.45) / 0.28) ** 2)) + 0.35 * Math.exp(-(((side + 0.6) / 0.25) ** 2));
  return diffuse + (room - diffuse) * metallic;
}

export function drawSolid(solid: Solid, view: View, { pixels, depth }: Picture): void {
  const { positions, normals, paint } = solid;
  const { width, height, camera, front, exposure = 1 } = view;
  const project = projection(view);
  const [red, green, blue] = paint.color.map((value) => value ** 2.2 * exposure);
  const opaque = paint.opacity >= 1;
  for (let at = 0; at < positions.length; at += 9) {
    const a = project(positions[at], positions[at + 1], positions[at + 2]);
    const b = project(positions[at + 3], positions[at + 4], positions[at + 5]);
    const c = project(positions[at + 6], positions[at + 7], positions[at + 8]);
    if (!a || !b || !c) continue;
    const area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    // Counter-clockwise from outside, and the canvas has Y down. A cut shows the inside too.
    const inside = area >= 0;
    if (area === 0 || (inside && front === undefined)) continue;
    const [left, last] = [Math.max(0, Math.ceil(Math.min(a[0], b[0], c[0]) - 0.5)), Math.min(width - 1, Math.floor(Math.max(a[0], b[0], c[0]) - 0.5))];
    const [top, bottom] = [Math.max(0, Math.ceil(Math.min(a[1], b[1], c[1]) - 0.5)), Math.min(height - 1, Math.floor(Math.max(a[1], b[1], c[1]) - 0.5))];
    if (left > last || top > bottom) continue;
    const shade = [0, 3, 6].map((corner) => {
      if (inside) return 0.42;
      const toCamera = unit([camera[0] - positions[at + corner], camera[1] - positions[at + corner + 1], camera[2] - positions[at + corner + 2]]);
      return brightness([normals[at + corner], normals[at + corner + 1], normals[at + corner + 2]], toCamera, paint.metallic);
    });
    const [zA, zB, zC] = [positions[at + 2] * a[2], positions[at + 5] * b[2], positions[at + 8] * c[2]];
    for (let y = top; y <= bottom; y += 1) {
      for (let x = left; x <= last; x += 1) {
        const [px, py] = [x + 0.5, y + 0.5];
        const wB = ((px - a[0]) * (c[1] - a[1]) - (py - a[1]) * (c[0] - a[0])) / area;
        const wC = ((b[0] - a[0]) * (py - a[1]) - (b[1] - a[1]) * (px - a[0])) / area;
        const wA = 1 - wB - wC;
        if (wA < 0 || wB < 0 || wC < 0) continue;
        const near = wA * a[2] + wB * b[2] + wC * c[2];
        const pixel = y * width + x;
        if (near <= depth[pixel]) continue;
        if (front !== undefined && (wA * zA + wB * zB + wC * zC) / near > front) continue;
        const light = wA * shade[0] + wB * shade[1] + wC * shade[2];
        const to = pixel * 4;
        const over = opaque ? 1 : paint.opacity;
        const under = 1 - over;
        const dstA = pixels[to + 3] / 255;
        const outA = over + under * dstA;
        if (outA > 0) {
          const keep = under * dstA;
          pixels[to] = (over * 255 * (red * light) ** (1 / 2.2) + keep * pixels[to]) / outA;
          pixels[to + 1] = (over * 255 * (green * light) ** (1 / 2.2) + keep * pixels[to + 1]) / outA;
          pixels[to + 2] = (over * 255 * (blue * light) ** (1 / 2.2) + keep * pixels[to + 2]) / outA;
          pixels[to + 3] = outA * 255;
        }
        if (opaque) depth[pixel] = near;
      }
    }
  }
}
