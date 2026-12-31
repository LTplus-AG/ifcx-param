/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

/**
 * Which faces of a solid a cutter made. An exact cut leaves each new face in a plane of the cutter, facing the other
 * way, so the faces can be told apart from the result alone.
 */

import type { PartMesh, Vec3 } from '../engine/types.js';
import { boxOf } from './scene.js';

interface Plane { normal: Vec3; distance: number }

/** The kernel puts corners on a grid of about 1 µm, and the page reads them as 32-bit floats. */
const NEAR = 6e-6;

function planesOf(parts: readonly PartMesh[]): Plane[] {
  const planes = new Map<string, Plane>();
  for (const { positions: p } of parts) {
    for (let at = 0; at < p.length; at += 9) {
      const [ux, uy, uz] = [p[at + 3] - p[at], p[at + 4] - p[at + 1], p[at + 5] - p[at + 2]];
      const [vx, vy, vz] = [p[at + 6] - p[at], p[at + 7] - p[at + 1], p[at + 8] - p[at + 2]];
      const [nx, ny, nz] = [uy * vz - uz * vy, uz * vx - ux * vz, ux * vy - uy * vx];
      const length = Math.hypot(nx, ny, nz);
      if (length < 1e-12) continue;
      const normal: Vec3 = [nx / length, ny / length, nz / length];
      const distance = normal[0] * p[at] + normal[1] * p[at + 1] + normal[2] * p[at + 2];
      const key = [...normal.map((value) => Math.round(value * 1e4)), Math.round(distance * 1e5)].join();
      if (!planes.has(key)) planes.set(key, { normal, distance });
    }
  }
  return [...planes.values()];
}

/** Each part in two: what was there, and the faces the cutter made. A part without new faces comes back as it is. */
export function splitCut(parts: readonly PartMesh[], tool: readonly PartMesh[]): { old: PartMesh[]; cut: PartMesh[] } {
  const box = boxOf(tool);
  if (!box) return { old: [...parts], cut: [] };
  const planes = planesOf(tool);
  const { min, max } = box;
  const isCut = (p: Float32Array, at: number): boolean => {
    for (let index = at; index < at + 9; index += 1) {
      const axis = (index - at) % 3;
      if (p[index] < min[axis] - NEAR || p[index] > max[axis] + NEAR) return false;
    }
    const [ux, uy, uz] = [p[at + 3] - p[at], p[at + 4] - p[at + 1], p[at + 5] - p[at + 2]];
    const [vx, vy, vz] = [p[at + 6] - p[at], p[at + 7] - p[at + 1], p[at + 8] - p[at + 2]];
    const [nx, ny, nz] = [uy * vz - uz * vy, uz * vx - ux * vz, ux * vy - uy * vx];
    return planes.some(({ normal: [a, b, c], distance }) => nx * a + ny * b + nz * c < 0
      && [0, 3, 6].every((corner) => Math.abs(a * p[at + corner] + b * p[at + corner + 1] + c * p[at + corner + 2] - distance) < NEAR));
  };
  const [old, cut]: [PartMesh[], PartMesh[]] = [[], []];
  for (const part of parts) {
    const marks: boolean[] = [];
    for (let at = 0; at < part.positions.length; at += 9) marks.push(isCut(part.positions, at));
    const made = marks.filter(Boolean).length;
    if (made === 0) { old.push(part); continue; }
    if (made < marks.length) old.push(pick(part, marks, false));
    cut.push(pick(part, marks, true));
  }
  return { old, cut };
}

function pick(part: PartMesh, marks: readonly boolean[], wanted: boolean): PartMesh {
  const count = marks.filter((mark) => mark === wanted).length;
  const [positions, normals] = [new Float32Array(count * 9), new Float32Array(count * 9)];
  let to = 0;
  marks.forEach((mark, triangle) => {
    if (mark !== wanted) return;
    positions.set(part.positions.subarray(triangle * 9, triangle * 9 + 9), to);
    normals.set(part.normals.subarray(triangle * 9, triangle * 9 + 9), to);
    to += 9;
  });
  return { ...part, triangles: count, positions, normals };
}
