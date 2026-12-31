/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

/** Puts the meshes of shapes where their solids stand, part by part, in the renderer's frame. */

import { composed } from './frames.js';
import { Box, type CreasedMesh } from './mesh.js';
import type { PlacedShape } from './shapes.js';
import type { Bounds, PartMesh } from './types.js';

export function assemble(
  partition: Readonly<Record<string, { records: readonly number[] }>>, placed: readonly PlacedShape[], meshOf: (key: string) => CreasedMesh | undefined,
): { parts: PartMesh[]; bounds: Bounds } {
  const box = new Box();
  const parts = Object.entries(partition).map(([name, { records }]): PartMesh => {
    const solids = records.map((index) => {
      const { key, frames } = placed[index];
      const mesh = meshOf(key);
      if (!mesh) throw new Error(`The shape of solid ${index} was not evaluated`);
      return { mesh, placement: composed(frames) };
    });
    const corners = solids.reduce((sum, { mesh }) => sum + mesh.positions.length, 0);
    const part: PartMesh = { name, positions: new Float32Array(corners), normals: new Float32Array(corners), triangles: 0, volume: 0, area: 0 };
    let offset = 0;
    for (const { mesh, placement: [x, y, z, o] } of solids) {
      const { positions: p, normals: n } = mesh;
      for (let at = 0; at < p.length; at += 3) {
        const px = x[0] * p[at] + y[0] * p[at + 1] + z[0] * p[at + 2] + o[0];
        const py = x[1] * p[at] + y[1] * p[at + 1] + z[1] * p[at + 2] + o[1];
        const pz = x[2] * p[at] + y[2] * p[at + 1] + z[2] * p[at + 2] + o[2];
        box.add(px, py, pz);
        const to = offset + at;
        // The file is Z up and the renderer Y up.
        part.positions[to] = px;
        part.positions[to + 1] = pz;
        part.positions[to + 2] = -py;
        part.normals[to] = x[0] * n[at] + y[0] * n[at + 1] + z[0] * n[at + 2];
        part.normals[to + 1] = x[2] * n[at] + y[2] * n[at + 1] + z[2] * n[at + 2];
        part.normals[to + 2] = -(x[1] * n[at] + y[1] * n[at + 1] + z[1] * n[at + 2]);
      }
      offset += p.length;
      part.triangles += mesh.triangles;
      part.volume += mesh.volume;
      part.area += mesh.area;
    }
    return part;
  });
  return { parts: parts.filter((part) => part.triangles > 0), bounds: box.bounds };
}
