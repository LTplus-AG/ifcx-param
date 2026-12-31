/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

/**
 * From a baked mesh to one the renderer draws. A baked mesh shares its points across sharp edges and carries no
 * normals, so each corner gets its own: the area-weighted mean of the faces around its point that lie within the
 * crease angle of its own face. Points are matched by position, since separate solids of one part may touch.
 */

import type { Bounds, Measures, Vec3 } from './types.js';

/** Curves are tessellated in 32 segments, 11.25 degrees apart: they stay smooth and a real edge stays crisp. */
const CREASE = Math.cos((30 * Math.PI) / 180);

export interface BakedMesh { positions: ArrayLike<number>; indices: ArrayLike<number> }
/** Three corners for each triangle, in the frame of the baked mesh. */
export interface CreasedMesh extends Measures { positions: Float64Array; normals: Float32Array }

/** For each index, the first index of a point at the same place. */
function weld(positions: ArrayLike<number>): Uint32Array {
  const first = new Map<string, number>();
  const same = new Uint32Array(positions.length / 3);
  for (let point = 0; point < same.length; point += 1) {
    const at = point * 3;
    const key = `${positions[at]},${positions[at + 1]},${positions[at + 2]}`;
    const known = first.get(key);
    if (known === undefined) first.set(key, point);
    same[point] = known ?? point;
  }
  return same;
}

/** The normal of each triangle, as long as twice its area, and the sums over all of them. */
function facesOf({ positions: p, indices }: BakedMesh): Measures & { normals: Float64Array } {
  const triangles = indices.length / 3;
  const normals = new Float64Array(indices.length);
  let [volume, area] = [0, 0];
  for (let face = 0; face < triangles; face += 1) {
    const [a, b, c] = [indices[face * 3] * 3, indices[face * 3 + 1] * 3, indices[face * 3 + 2] * 3];
    const [ux, uy, uz] = [p[b] - p[a], p[b + 1] - p[a + 1], p[b + 2] - p[a + 2]];
    const [vx, vy, vz] = [p[c] - p[a], p[c + 1] - p[a + 1], p[c + 2] - p[a + 2]];
    const [x, y, z] = [uy * vz - uz * vy, uz * vx - ux * vz, ux * vy - uy * vx];
    normals[face * 3] = x;
    normals[face * 3 + 1] = y;
    normals[face * 3 + 2] = z;
    area += Math.hypot(x, y, z) / 2;
    volume += (p[a] * x + p[a + 1] * y + p[a + 2] * z) / 6;
  }
  return { normals, triangles, area, volume: Math.abs(volume) };
}

export function measure(mesh: BakedMesh): Measures {
  const { triangles, area, volume } = facesOf(mesh);
  return { triangles, area, volume };
}

export function crease(mesh: BakedMesh): CreasedMesh {
  const { positions: p, indices } = mesh;
  const { normals: faces, triangles, area, volume } = facesOf(mesh);
  const same = weld(p);
  const lengths = Float64Array.from({ length: triangles }, (_, face) => Math.hypot(faces[face * 3], faces[face * 3 + 1], faces[face * 3 + 2]));
  const around = new Map<number, number[]>();
  for (let corner = 0; corner < indices.length; corner += 1) {
    const point = same[indices[corner]];
    const list = around.get(point);
    const face = Math.floor(corner / 3);
    if (list) list.push(face);
    else around.set(point, [face]);
  }
  const positions = new Float64Array(indices.length * 3);
  const normals = new Float32Array(indices.length * 3);
  for (let corner = 0; corner < indices.length; corner += 1) {
    const own = Math.floor(corner / 3);
    const index = indices[corner];
    let [x, y, z] = [0, 0, 0];
    for (const face of around.get(same[index]) ?? []) {
      const [a, b] = [own * 3, face * 3];
      const dot = faces[a] * faces[b] + faces[a + 1] * faces[b + 1] + faces[a + 2] * faces[b + 2];
      if (dot < CREASE * lengths[own] * lengths[face]) continue;
      x += faces[b];
      y += faces[b + 1];
      z += faces[b + 2];
    }
    const length = Math.hypot(x, y, z) || 1;
    const at = corner * 3;
    for (let axis = 0; axis < 3; axis += 1) positions[at + axis] = p[index * 3 + axis];
    normals[at] = x / length;
    normals[at + 1] = y / length;
    normals[at + 2] = z / length;
  }
  return { positions, normals, triangles, area, volume };
}

/** Grows a box point by point. */
export class Box {
  private readonly min = [Infinity, Infinity, Infinity];
  private readonly max = [-Infinity, -Infinity, -Infinity];

  add(x: number, y: number, z: number): void {
    const { min, max } = this;
    if (x < min[0]) min[0] = x;
    if (y < min[1]) min[1] = y;
    if (z < min[2]) min[2] = z;
    if (x > max[0]) max[0] = x;
    if (y > max[1]) max[1] = y;
    if (z > max[2]) max[2] = z;
  }

  get bounds(): Bounds {
    const point = (values: number[]): Vec3 => [values[0], values[1], values[2]];
    return Number.isFinite(this.min[0]) ? { min: point(this.min), max: point(this.max) } : { min: [0, 0, 0], max: [0, 0, 0] };
  }
}
