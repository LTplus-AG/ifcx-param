/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

/**
 * The lines a draughtsman would draw of a solid: its real edges, and the outline of its round sides from where the
 * camera stands. Read from the evaluated triangles, so a cutter is outlined exactly as the kernel cuts with it.
 */

import type { PartMesh, Vec3 } from '../engine/types.js';
import type { Project } from './viewport.js';

interface Edge { from: Vec3; to: Vec3; /** Of the two faces that meet here. */ normals: Vec3[]; sharp: boolean }

/** Faces that meet at less than this turn are one round side. */
const SMOOTH = Math.cos((24 * Math.PI) / 180);
/** Corners closer than this are one corner: the kernel's grid is about 1 µm. */
const GRID = 1e5;
/** More lines than this say nothing about a shape. */
const MOST = 6000;

const minus = (a: Vec3, b: Vec3): Vec3 => [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
const dot = (a: Vec3, b: Vec3) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];

export function edgesOf(parts: readonly PartMesh[]): readonly Edge[] {
  const found = new Map<string, Edge>();
  for (const { positions } of parts) {
    for (let at = 0; at < positions.length; at += 9) {
      const corners = [0, 3, 6].map((corner): Vec3 => [positions[at + corner], positions[at + corner + 1], positions[at + corner + 2]]);
      const [u, v] = [minus(corners[1], corners[0]), minus(corners[2], corners[0])];
      const normal: Vec3 = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
      const length = Math.hypot(...normal);
      if (length < 1e-14) continue;
      const face: Vec3 = [normal[0] / length, normal[1] / length, normal[2] / length];
      const names = corners.map((corner) => corner.map((value) => Math.round(value * GRID)).join());
      for (let side = 0; side < 3; side += 1) {
        const next = (side + 1) % 3;
        if (names[side] === names[next]) continue;
        const key = names[side] < names[next] ? `${names[side]}|${names[next]}` : `${names[next]}|${names[side]}`;
        const edge = found.get(key);
        if (edge) edge.normals.push(face);
        else found.set(key, { from: corners[side], to: corners[next], normals: [face], sharp: false });
      }
    }
  }
  const edges = [...found.values()].flatMap((edge) => {
    const [a, ...rest] = edge.normals;
    // An edge with one face has its other half cut into shorter pieces.
    // With more faces, the sharpest turn from the first face decides.
    const turn = rest.length ? Math.min(...rest.map((b) => dot(a, b))) : -1;
    return turn > 1 - 1e-7 ? [] : [{ ...edge, sharp: turn < SMOOTH }];
  });
  return edges.length > MOST ? edges.filter((edge) => edge.sharp).slice(0, MOST) : edges;
}

/** SVG paths of the lines on the near side and on the far side of the solid. */
export function edgePaths(edges: readonly Edge[], camera: Vec3, project: Project): { near: string; far: string } {
  let [near, far] = ['', ''];
  for (const { from, to, normals, sharp } of edges) {
    const view = minus(camera, from);
    const facing = normals.map((normal) => dot(normal, view) > 0);
    if (!sharp && facing[0] === facing[1]) continue;
    const [a, b] = [project(from), project(to)];
    if (!a || !b) continue;
    const line = `M${a.x.toFixed(1)},${a.y.toFixed(1)}L${b.x.toFixed(1)},${b.y.toFixed(1)}`;
    if (facing.includes(true)) near += line;
    else far += line;
  }
  return { near, far };
}
