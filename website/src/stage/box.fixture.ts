/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

import type { Shape } from './raster-mesh.js';

const paint = { color: [0.5, 0.5, 0.5], opacity: 1, metallic: 0, roughness: 0.5 } as const;

/** A closed box, each side as two triangles that face outwards. */
export function box([x, y, z]: readonly number[], half: number): Shape {
  const positions: number[] = [];
  const normals: number[] = [];
  for (const axis of [0, 1, 2]) {
    for (const side of [-1, 1]) {
      const corner = (u: number, v: number) => {
        const at = [x, y, z];
        at[axis] += side * half;
        at[(axis + 1) % 3] += u * side * half;
        at[(axis + 2) % 3] += v * half;
        return at;
      };
      const [a, b, c, d] = [corner(-1, -1), corner(1, -1), corner(1, 1), corner(-1, 1)];
      positions.push(...a, ...b, ...c, ...a, ...c, ...d);
      const normal = [0, 0, 0];
      normal[axis] = side;
      for (let index = 0; index < 6; index += 1) normals.push(...normal);
    }
  }
  return { positions: new Float32Array(positions), normals: new Float32Array(normals), paint };
}
