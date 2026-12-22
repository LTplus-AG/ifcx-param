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
