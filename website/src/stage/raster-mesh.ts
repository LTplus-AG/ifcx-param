/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

/**
 * The parts of a product in one list of triangles, with what does not depend on the camera worked out once. A cut takes
 * away what is in front of its plane: a triangle that crosses it ends exactly there, and no other corner moves.
 */

import type { Vec3 } from '../engine/types.js';
import type { Light, Reflections } from './raster-light.js';

export interface Surface { color: Vec3; opacity: number; metallic: number; roughness: number }
export interface Shape { positions: Float32Array; normals: Float32Array; paint: Surface; /** A volume to show, not a thing in the studio: it throws no shadow. */ ghost?: boolean }

export interface Material {
  /** Linear light. */
  albedo: Vec3;
  /** What the surface reflects when seen straight on. */
  base: Vec3;
  opacity: number;
  metallic: number;
  roughness: number;
  reflections: Reflections;
  ghost: boolean;
}


export interface Mesh {
  /** Triangles; the first `solid` of them let no light through. */
  count: number;
  solid: number;
  positions: Float32Array;
  normals: Float32Array;
  /** Diffuse light at each corner, before any shadow. */
  lit: Float32Array;
  /** The unit normal of each face, from its corners. */
  faces: Float32Array;
  material: Uint16Array;
  materials: Material[];
  /** Each part's triangles, for the faces of a cut. */
  ranges: { from: number; to: number }[];
  front: number | undefined;
  /** Diffuse light on the plane of a cut, which faces +Z. */
  frontLight: Float32Array;
  centre: Vec3;
  radius: number;
}

export const linear = (value: number) => (value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4);

/** The six numbers of a corner. */
type Corner = readonly number[];

/** What is left of a triangle behind the plane, as corners in the same order. */
export function behind(corners: readonly Corner[], front: number): Corner[] {
  return corners.flatMap((corner, index) => {
    const next = corners[(index + 1) % 3];
    const kept = corner[2] <= front ? [corner] : [];
    if ((corner[2] <= front) === (next[2] <= front)) return kept;
    // Always from the kept side, so that both triangles of an edge get the same point.
    const [from, to] = corner[2] <= front ? [corner, next] : [next, corner];
    const share = (front - from[2]) / (to[2] - from[2]);
    return [...kept, from.map((value, axis) => (axis === 2 ? front : value + (to[axis] - value) * share))];
  });
}

/** Copies the triangles of a shape, cut at the plane, and gives the number of triangles there are then. */
function append({ positions, normals }: Shape, front: number | undefined, into: Pick<Mesh, 'positions' | 'normals'>, count: number): number {
  if (front === undefined) {
    into.positions.set(positions, count * 9);
    into.normals.set(normals, count * 9);
    return count + positions.length / 9;
  }
  for (let at = 0; at < positions.length; at += 9) {
    const depths = [positions[at + 2], positions[at + 5], positions[at + 8]];
    if (Math.min(...depths) >= front) continue;
    if (Math.max(...depths) <= front) {
      into.positions.set(positions.subarray(at, at + 9), count * 9);
      into.normals.set(normals.subarray(at, at + 9), count * 9);
      count += 1;
      continue;
    }
    const corners = [0, 3, 6].map((corner) => [...positions.subarray(at + corner, at + corner + 3), ...normals.subarray(at + corner, at + corner + 3)]);
    const left = behind(corners, front);
    for (let second = 1; second + 1 < left.length; second += 1) {
      [left[0], left[second], left[second + 1]].forEach((corner, index) => {
        into.positions.set(corner.slice(0, 3), count * 9 + index * 3);
        into.normals.set(corner.slice(3), count * 9 + index * 3);
      });
      count += 1;
    }
  }
  return count;
}

function materialOf({ paint, ghost = false }: Shape, light: Light): Material {
  const [red, green, blue] = paint.color.map(linear);
  const base = (value: number) => 0.04 + (value - 0.04) * paint.metallic;
  return {
    albedo: [red, green, blue], base: [base(red), base(green), base(blue)], opacity: paint.opacity, metallic: paint.metallic, roughness: paint.roughness,
    reflections: light.reflections(paint.roughness), ghost,
  };
}

function faceNormals(positions: Float32Array): Float32Array {
  const faces = new Float32Array(positions.length / 3);
  for (let at = 0, face = 0; at < positions.length; at += 9, face += 3) {
    const ux = positions[at + 3] - positions[at];
    const uy = positions[at + 4] - positions[at + 1];
    const uz = positions[at + 5] - positions[at + 2];
    const vx = positions[at + 6] - positions[at];
    const vy = positions[at + 7] - positions[at + 1];
    const vz = positions[at + 8] - positions[at + 2];
    const x = uy * vz - uz * vy;
    const y = uz * vx - ux * vz;
    const z = ux * vy - uy * vx;
    const length = Math.sqrt(x * x + y * y + z * z) || 1;
    faces[face] = x / length;
    faces[face + 1] = y / length;
    faces[face + 2] = z / length;
  }
  return faces;
}

/** A ball around the box of all corners: every light sees the whole product inside it. */
function ballAround(positions: Float32Array): { centre: Vec3; radius: number } {
  if (!positions.length) return { centre: [0, 0, 0], radius: 1 };
  const [min, max] = [[Infinity, Infinity, Infinity], [-Infinity, -Infinity, -Infinity]];
  for (let axis = 0; axis < 3; axis += 1) {
    for (let at = axis; at < positions.length; at += 3) {
      if (positions[at] < min[axis]) min[axis] = positions[at];
      if (positions[at] > max[axis]) max[axis] = positions[at];
    }
  }
  const centre: Vec3 = [(min[0] + max[0]) / 2, (min[1] + max[1]) / 2, (min[2] + max[2]) / 2];
  return { centre, radius: Math.hypot(max[0] - min[0], max[1] - min[1], max[2] - min[2]) / 2 || 1 };
}

export function buildMesh(shapes: readonly Shape[], light: Light, front?: number): Mesh {
  const ordered = [...shapes.filter(({ paint }) => paint.opacity >= 1), ...shapes.filter(({ paint }) => paint.opacity < 1)];
  const total = ordered.reduce((sum, { positions }) => sum + positions.length / 9, 0);
  // A triangle that a plane crosses leaves two at most.
  const room = total * 9 * (front === undefined ? 1 : 2);
  const into = { positions: new Float32Array(room), normals: new Float32Array(room) };
  const material = new Uint16Array(room / 9);
  const ranges: Mesh['ranges'] = [];
  let [count, solid] = [0, 0];
  ordered.forEach((shape, index) => {
    const from = count;
    count = append(shape, front, into, count);
    material.fill(index, from, count);
    ranges.push({ from, to: count });
    if (shape.paint.opacity >= 1) solid = count;
  });
  const positions = into.positions.subarray(0, count * 9);
  const normals = into.normals.subarray(0, count * 9);
  return {
    positions, normals, count, frontLight: light.diffuse(new Float32Array([0, 0, 1])), solid, material, ranges, front, ...ballAround(positions),
    materials: ordered.map((shape) => materialOf(shape, light)), faces: faceNormals(positions), lit: light.diffuse(normals),
  };
}
