/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

/**
 * The faces that a cut across the product opens, so that a solid looks solid. The renderer takes away what is in front
 * of its plane and leaves the shell; these are the areas between, one mesh for each part.
 */

import type { PartMesh } from '../engine/types.js';

/** Where the surface of a part meets the plane, upwards. `side` is 1 where the solid begins to the right, -1 where it ends. */
interface Crossing { x0: number; y0: number; x1: number; y1: number; side: number }

/** Metres below which two heights are one. */
const SAME = 1e-7;

function crossingsOf({ positions }: PartMesh, depth: number): Crossing[] {
  const found: Crossing[] = [];
  for (let at = 0; at < positions.length; at += 9) {
    const inFront = [positions[at + 2] > depth, positions[at + 5] > depth, positions[at + 8] > depth];
    if (inFront[0] === inFront[1] && inFront[1] === inFront[2]) continue;
    const points: number[] = [];
    for (let corner = 0; corner < 3; corner += 1) {
      const next = (corner + 1) % 3;
      if (inFront[corner] === inFront[next]) continue;
      // Always from the front to the back, so that two triangles with this edge get the same point.
      const [from, to] = inFront[corner] ? [at + corner * 3, at + next * 3] : [at + next * 3, at + corner * 3];
      const share = (positions[from + 2] - depth) / (positions[from + 2] - positions[to + 2]);
      points.push(positions[from] + (positions[to] - positions[from]) * share, positions[from + 1] + (positions[to + 1] - positions[from + 1]) * share);
    }
    const [ax, ay, bx, by] = points;
    if (Math.abs(ay - by) < SAME) continue;
    // The triangle faces to the left where the solid begins.
    const [uy, uz] = [positions[at + 4] - positions[at + 1], positions[at + 5] - positions[at + 2]];
    const [vy, vz] = [positions[at + 7] - positions[at + 1], positions[at + 8] - positions[at + 2]];
    const side = uy * vz - uz * vy < 0 ? 1 : -1;
    found.push(ay < by ? { x0: ax, y0: ay, x1: bx, y1: by, side } : { x0: bx, y0: by, x1: ax, y1: ay, side });
  }
  return found.sort((a, b) => a.y0 - b.y0);
}

const across = ({ x0, y0, x1, y1 }: Crossing, y: number) => x0 + ((x1 - x0) * Math.min(1, Math.max(0, (y - y0) / (y1 - y0))));

/** Heights from `low` to `high`, with those between them at which two solids' outlines cross. */
function levelsOf(active: readonly Crossing[], low: number, high: number): number[] {
  const levels = [low, high];
  active.forEach((one, index) => {
    for (const other of active.slice(index + 1)) {
      const [below, above] = [across(one, low) - across(other, low), across(one, high) - across(other, high)];
      if (below * above < 0) levels.push(low + ((high - low) * below) / (below - above));
    }
  });
  return levels.sort((a, b) => a - b);
}

/** Adds what is solid between two heights where no crossing begins, ends or meets another: trapezoids only. */
function fill(active: readonly Crossing[], low: number, high: number, depth: number, corners: number[]): void {
  const middle = (low + high) / 2;
  const row = active.map((crossing) => ({ crossing, x: across(crossing, middle) })).sort((a, b) => a.x - b.x);
  let inside = 0;
  let left: Crossing | undefined;
  for (const { crossing } of row) {
    const before = inside;
    inside += crossing.side;
    if (before <= 0 && inside > 0) left = crossing;
    else if (before > 0 && inside <= 0 && left) {
      const [a, b, c, d] = [across(left, low), across(crossing, low), across(crossing, high), across(left, high)];
      corners.push(a, low, depth, b, low, depth, c, high, depth, a, low, depth, c, high, depth, d, high, depth);
    }
  }
}

/** @param depth The plane, along the renderer's Z. The face looks towards +Z. Undefined where the plane misses the part. */
export function capOf(part: PartMesh, depth: number): PartMesh | undefined {
  const crossings = crossingsOf(part, depth);
  const heights = crossings.flatMap(({ y0, y1 }) => [y0, y1]).sort((a, b) => a - b).filter((y, index, all) => index === 0 || y - all[index - 1] > SAME);
  const corners: number[] = [];
  let active: Crossing[] = [];
  let next = 0;
  for (let index = 0; index + 1 < heights.length; index += 1) {
    const [low, high] = [heights[index], heights[index + 1]];
    const middle = (low + high) / 2;
    while (next < crossings.length && crossings[next].y0 < middle) { active.push(crossings[next]); next += 1; }
    active = active.filter(({ y1 }) => y1 > middle);
    const levels = levelsOf(active, low, high);
    for (let level = 0; level + 1 < levels.length; level += 1) {
      if (levels[level + 1] - levels[level] > SAME) fill(active, levels[level], levels[level + 1], depth, corners);
    }
  }
  if (!corners.length) return undefined;
  const positions = new Float32Array(corners);
  return { ...part, triangles: positions.length / 9, positions, normals: positions.map((_, index) => (index % 3 === 2 ? 1 : 0)) };
}
