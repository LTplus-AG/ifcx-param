/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

/** The frames of ifcx-param (spec/transforms-identity.md): an origin, a Z axis and an X direction, innermost first. */

import type { Vec3 } from './types.js';

export interface Frame { origin?: Vec3; axis?: Vec3; refDirection?: Vec3 }
/** The columns x, y and z of a rotation, then the origin. */
export type Placement = readonly [Vec3, Vec3, Vec3, Vec3];

const IDENTITY: Placement = [[1, 0, 0], [0, 1, 0], [0, 0, 1], [0, 0, 0]];

function unit([x, y, z]: Vec3): Vec3 {
  const length = Math.hypot(x, y, z);
  return [x / length, y / length, z / length];
}

const cross = (a: Vec3, b: Vec3): Vec3 => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];

function placementOf({ origin = [0, 0, 0], axis, refDirection }: Frame): Placement {
  if (!axis || !refDirection) return [IDENTITY[0], IDENTITY[1], IDENTITY[2], origin];
  const [x, z] = [unit(refDirection), unit(axis)];
  return [x, cross(z, x), z, origin];
}

function rotate([x, y, z]: Placement, v: Vec3): Vec3 {
  return [
    x[0] * v[0] + y[0] * v[1] + z[0] * v[2],
    x[1] * v[0] + y[1] * v[1] + z[1] * v[2],
    x[2] * v[0] + y[2] * v[1] + z[2] * v[2],
  ];
}

function through(outer: Placement, inner: Placement): Placement {
  const at = rotate(outer, inner[3]);
  return [rotate(outer, inner[0]), rotate(outer, inner[1]), rotate(outer, inner[2]), [at[0] + outer[3][0], at[1] + outer[3][1], at[2] + outer[3][2]]];
}

export function composed(frames: readonly Frame[]): Placement {
  return frames.reduce<Placement>((inner, frame) => through(placementOf(frame), inner), IDENTITY);
}
