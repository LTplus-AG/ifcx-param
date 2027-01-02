/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// The validity tests of a frame's directions, `frameAxis` (spec/transforms-identity.md, Validity). The
// frames of an evaluation (spec/tools/geometry.mjs) and of a stored port (ports.mjs) both take them.
export const squares = (a) => a[0] * a[0] + a[1] * a[1] + a[2] * a[2];
// The sum of squares is a normal finite binary64.
export const normalAxis = (a) => { const q = squares(a); return q >= 2.2250738585072014e-308 && q < Infinity; };
export const length = (a) => Math.sqrt(squares(a));
export const dot = (a, r) => a[0] * r[0] + a[1] * r[1] + a[2] * r[2];
// 256 ulps of 1: Annex C item 35.
export const AXIS_BOUND = 2 ** -44;
// |a · r| is at most 2^-44 × (|a| × |r|).
export const orthogonal = (a, r) => Math.abs(dot(a, r)) <= AXIS_BOUND * (length(a) * length(r));

const norm = (a) => {
  if (!normalAxis(a)) throw new Error('length not normal');
  const l = length(a);
  return [a[0] / l, a[1] / l, a[2] / l];
};

// An evaluated frame {origin?, axis?, refDirection?}, numbers in SI, to {o, x, y, z}.
export function frame(f) {
  const o = f.origin ?? [0, 0, 0];
  if (!Array.isArray(o) || o.length !== 3 || !o.every(Number.isFinite)) throw new Error('frame origin not finite');
  if ((f.axis === undefined) !== (f.refDirection === undefined)) throw new Error('axis without refDirection, or the reverse');
  if (f.axis === undefined) return { o, x: [1, 0, 0], y: [0, 1, 0], z: [0, 0, 1] };
  const a = f.axis; const r = f.refDirection;
  const z = norm(a); const x = norm(r);
  if (!orthogonal(a, r)) throw new Error('not orthogonal');
  const y = [z[1] * x[2] - z[2] * x[1], z[2] * x[0] - z[0] * x[2], z[0] * x[1] - z[1] * x[0]];
  return { o, x, y, z };
}

export function mirrorPlane(axis, c) {
  if (!Number.isFinite(c)) throw new Error('mirror plane not finite');
  const F = { ...frame({}), o: [0, 0, 0], mirrors: true }; const i = 'xyz'.indexOf(axis);
  F.o[i] = 2 * c; F[axis] = F[axis].map((v) => (v === 1 ? -1 : 0));
  return F;
}

export const reflects = (frames) => frames.filter((F) => F.mirrors).length % 2 === 1;
const apply = (F, p) => [0, 1, 2].map((i) => F.o[i] + p[0] * F.x[i] + p[1] * F.y[i] + p[2] * F.z[i]);
const rotate = (F, v) => [0, 1, 2].map((i) => v[0] * F.x[i] + v[1] * F.y[i] + v[2] * F.z[i]);

// Frames innermost first; negates local x when reflecting so the stored transform stays rigid.
export const compose = (frames) => {
  const [inner = frame({}), ...outer] = frames;
  const C = outer.reduce((D, F) => ({ o: apply(F, D.o), x: rotate(F, D.x), y: rotate(F, D.y), z: rotate(F, D.z) }), inner);
  return reflects(frames) ? { ...C, x: C.x.map((v) => -v) } : C;
};

const noNegZero = (v) => (v === 0 ? 0 : v);
export const xformop = (C) => [[...C.x, 0], [...C.y, 0], [...C.z, 0], [...C.o, 1]].map((r) => r.map(noNegZero));
