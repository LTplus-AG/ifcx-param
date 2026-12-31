/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

/** What the renderer is given for a product: its parts in their finishes, the floor it stands on, and a cutter's ghost. */

import type { MeshData } from '@ifc-lite/geometry';
import type { Bounds, PartMesh, Vec3 } from '../engine/types.js';
import type { Finish } from './finishes.js';

export const FLOOR_ID = 9001;
export const GHOST_ID = 9000;
export const CAP_ID = 9002;

/** The box in the renderer's frame, Y up, from the file's, Z up. */
export function sceneBounds({ min, max }: Bounds): Bounds {
  return { min: [min[0], min[2], -max[1]], max: [max[0], max[2], -min[1]] };
}

/** The box around some parts, in the renderer's frame; undefined when they are empty. */
export function boxOf(parts: readonly PartMesh[]): Bounds | undefined {
  const [min, max] = [[Infinity, Infinity, Infinity], [-Infinity, -Infinity, -Infinity]];
  for (const { positions } of parts) {
    for (let at = 0; at < positions.length; at += 1) {
      const axis = at % 3;
      if (positions[at] < min[axis]) min[axis] = positions[at];
      if (positions[at] > max[axis]) max[axis] = positions[at];
    }
  }
  return min[0] <= max[0] ? { min: [min[0], min[1], min[2]], max: [max[0], max[1], max[2]] } : undefined;
}

export const centreOf = ({ min, max }: Bounds): Vec3 => [(min[0] + max[0]) / 2, (min[1] + max[1]) / 2, (min[2] + max[2]) / 2];
export const radiusOf = ({ min, max }: Bounds): number => Math.hypot(max[0] - min[0], max[1] - min[1], max[2] - min[2]) / 2;

const sequence = (count: number) => Uint32Array.from({ length: count }, (_, index) => index);

export function partMesh(part: PartMesh, finish: Finish, expressId: number): MeshData {
  return {
    expressId, positions: part.positions, normals: part.normals, indices: sequence(part.positions.length / 3),
    color: [...finish.color, finish.opacity],
    material: { metallic: finish.metallic, roughness: finish.roughness, smoothNormals: true },
  } as MeshData;
}

/** Rings of the floor: enough of them that no step between two is a whole level of an 8-bit canvas. */
const RINGS = 40;
const SEGMENTS = 96;
/** How far the light on the floor reaches, in radii of the product. */
const REACH = 2.9;
const POOL: Vec3 = [0.225, 0.229, 0.236];
/** Under the studio light this comes out as the colour of the page. */
const DARK: Vec3 = [0.063, 0.072, 0.082];

/** The light the product stands in: brightest below it, and gone into the page before the floor ends. */
export function floorMeshes(bounds: Bounds): MeshData[] {
  const [x, , z] = centreOf(bounds);
  const y = bounds.min[1] - 0.0004;
  const reach = radiusOf(bounds) * REACH;
  return Array.from({ length: RINGS }, (_, ring) => {
    const [inner, outer] = [ring, ring + 1].map((step) => (reach * step) / RINGS);
    const share = Math.cos(((ring + 0.5) / RINGS) * (Math.PI / 2)) ** 2;
    const color = DARK.map((dark, channel) => dark + (POOL[channel] - dark) * share);
    const [positions, normals] = [new Float32Array(SEGMENTS * 18), new Float32Array(SEGMENTS * 18)];
    for (let segment = 0; segment < SEGMENTS; segment += 1) {
      const [a, b] = [segment, segment + 1].map((step) => (step * 2 * Math.PI) / SEGMENTS);
      const at = (angle: number, radius: number) => [x + Math.sin(angle) * radius, y, z + Math.cos(angle) * radius];
      const [p, q, r, s] = [at(a, inner), at(a, outer), at(b, outer), at(b, inner)];
      positions.set([...p, ...q, ...r, ...p, ...r, ...s], segment * 18);
      for (let corner = 0; corner < 6; corner += 1) normals[segment * 18 + corner * 3 + 1] = 1;
    }
    return {
      expressId: FLOOR_ID, positions, normals, indices: sequence(SEGMENTS * 6), color: [color[0], color[1], color[2], 1],
      // Mostly metallic: a dielectric's own reflection of the softboxes would be brighter than the page.
      material: { metallic: 0.8, roughness: 1, smoothNormals: true },
    } as MeshData;
  });
}
