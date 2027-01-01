// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// Frames (spec/transforms-identity.md, Frames). Every sum and product is in the order the text writes.

export type Vec3 = readonly [number, number, number];

/** An evaluated `at`: an axis and a refDirection, or neither. */
export interface FrameValue {
  origin: Vec3;
  axis?: Vec3;
  refDirection?: Vec3;
}

/** A frame as its columns: the three unit axes and the origin. */
export interface Columns {
  o: Vec3;
  x: Vec3;
  y: Vec3;
  z: Vec3;
}

const SMALLEST_NORMAL = 2.2250738585072014e-308;
const ORTHOGONAL = 5.684341886080802e-14; // 2^-44

function dot(a: Vec3, b: Vec3): number {
  return a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
}

/** The first member a frame's validity rule refuses, `axis` before `refDirection`; the pair is at `axis`. */
export function axesFault(axis: Vec3, refDirection: Vec3): { member: "axis" | "refDirection"; reason: string } | undefined {
  const normal = (v: Vec3) => {
    const sum = dot(v, v);
    return sum >= SMALLEST_NORMAL && sum < Infinity;
  };
  if (!normal(axis)) return { member: "axis", reason: "length not normal" };
  if (!normal(refDirection)) return { member: "refDirection", reason: "length not normal" };
  const bound = ORTHOGONAL * (Math.sqrt(dot(axis, axis)) * Math.sqrt(dot(refDirection, refDirection)));
  if (!(Math.abs(dot(axis, refDirection)) <= bound)) return { member: "axis", reason: "not orthogonal" };
  return undefined;
}

function unit(v: Vec3): Vec3 {
  const length = Math.sqrt(dot(v, v));
  return [v[0] / length, v[1] / length, v[2] / length];
}

export function columns(frame: FrameValue): Columns {
  if (!frame.axis || !frame.refDirection) return { o: frame.origin, x: [1, 0, 0], y: [0, 1, 0], z: [0, 0, 1] };
  const z = unit(frame.axis);
  const x = unit(frame.refDirection);
  const y: Vec3 = [z[1] * x[2] - z[2] * x[1], z[2] * x[0] - z[0] * x[2], z[0] * x[1] - z[1] * x[0]];
  return { o: frame.origin, x, y, z };
}

/** A local point in the parent frame: ((o + p0 x) + p1 y) + p2 z, coordinate by coordinate. */
export function place(f: Columns, p: Vec3): Vec3 {
  const at = (i: 0 | 1 | 2) => f.o[i] + p[0] * f.x[i] + p[1] * f.y[i] + p[2] * f.z[i];
  return [at(0), at(1), at(2)];
}

export function turn(f: Columns, v: Vec3): Vec3 {
  const at = (i: 0 | 1 | 2) => v[0] * f.x[i] + v[1] * f.y[i] + v[2] * f.z[i];
  return [at(0), at(1), at(2)];
}

/** Frames, innermost first, carried outwards as one, without renormalising. */
export function compose(frames: readonly FrameValue[]): Columns {
  if (frames.length === 0) return columns({ origin: [0, 0, 0] });
  let carried = columns(frames[0]!);
  for (const frame of frames.slice(1)) {
    const f = columns(frame);
    carried = { o: place(f, carried.o), x: turn(f, carried.x), y: turn(f, carried.y), z: turn(f, carried.z) };
  }
  return carried;
}

/** The stored placement: row vectors, `-0` written `0`. */
export function transform(f: Columns): number[][] {
  const row = (v: Vec3, w: number) => [v[0] + 0, v[1] + 0, v[2] + 0, w];
  return [row(f.x, 0), row(f.y, 0), row(f.z, 0), row(f.o, 1)];
}
