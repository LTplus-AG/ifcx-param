/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// The sin and cos of ADR 0004 for an angle in [0, 2π], the angles the mesh rules turn by: a port
// of the fdlibm code the reference library (rust/param/src/math) ports, in the same operations
// and order, so the bits are the same on every JavaScript engine. `Math.sin` and `Math.cos` are
// not pinned: engines, and versions of one engine, may differ in the last bit.
//
// origin: FreeBSD /usr/src/lib/msun/src/ s_sin.c, s_cos.c, k_sin.c, k_cos.c, e_rem_pio2.c
// ====================================================
// Copyright (C) 1993 by Sun Microsystems, Inc. All rights reserved.
//
// Developed at SunPro, a Sun Microsystems, Inc. business.
// Permission to use, copy, modify, and distribute this
// software is freely granted, provided that this notice
// is preserved.
// ====================================================
// The other notices of the code this follows are in rust/param/src/math/NOTICE.md.

import { readFileSync } from 'node:fs';

const view = new DataView(new ArrayBuffer(8));
// The high word of x without its sign: its exponent and the top 20 bits of its mantissa.
const high = (x) => { view.setFloat64(0, x); return view.getUint32(0) & 0x7fffffff; };

const [S1, S2, S3, S4, S5, S6] = [-1.66666666666666324348e-01, 8.33333333332248946124e-03, -1.98412698298579493134e-04,
  2.75573137070700676789e-06, -2.50507602534068634195e-08, 1.58969099521155010221e-10];
const [C1, C2, C3, C4, C5, C6] = [4.16666666666666019037e-02, -1.38888888888741095749e-03, 2.48015872894767294178e-05,
  -2.75573143513906633035e-07, 2.08757232129817482790e-09, -1.13596475577881948265e-11];

// sin and cos of x + y on [-π/4, π/4], y the tail of x. `tail` false: y is 0.
function kSin(x, y, tail) {
  const z = x * x; const w = z * z;
  const r = S2 + z * (S3 + z * S4) + z * w * (S5 + z * S6);
  const v = z * x;
  return tail ? x - ((z * (0.5 * y - v * r) - y) - v * S1) : x + v * (S1 + z * r);
}
function kCos(x, y) {
  const z = x * x; const w2 = z * z;
  const r = z * (C1 + z * (C2 + z * C3)) + w2 * w2 * (C4 + z * (C5 + z * C6));
  const hz = 0.5 * z; const w = 1 - hz;
  return w + (((1 - w) - hz) + (z * r - x * y));
}

const TO_INT = 1.5 / 2.2204460492503131e-16;
const INV_PIO2 = 6.36619772367581382433e-01;
const [P1, P1T] = [1.57079632673412561417e+00, 6.07710050650619224932e-11];
const [P2, P2T] = [6.07710050630396597660e-11, 2.02226624879595063154e-21];
const [P3, P3T] = [2.02226624871116645580e-21, 8.47842766036889956997e-32];

// x - n × π/2 as [n, y0, y1], y0 + y1 in about [-π/4, π/4], for π/4 < x ≤ 9π/4.
function remPio2(x) {
  const ix = high(x);
  const near = (n) => { const z = x - n * P1; const y0 = z - n * P1T; return [n, y0, (z - y0) - n * P1T]; };
  const medium = () => {
    const n = (x * INV_PIO2 + TO_INT) - TO_INT;
    let r = x - n * P1; let w = n * P1T; let y0 = r - w;
    const ex = ix >> 20; const drop = () => ex - (high(y0) >> 20);
    if (drop() > 16) {
      let t = r; w = n * P2; r = t - w; w = n * P2T - ((t - r) - w); y0 = r - w;
      if (drop() > 49) { t = r; w = n * P3; r = t - w; w = n * P3T - ((t - r) - w); y0 = r - w; }
    }
    return [n, y0, (r - y0) - w];
  };
  if (ix <= 0x400f6a7a) {
    if ((ix & 0xfffff) === 0x921fb) return medium(); // near π/2 or π
    return near(ix <= 0x4002d97c ? 1 : 2);
  }
  if (ix === 0x4012d97c || ix === 0x401921fb) return medium(); // near 3π/2 or 2π
  return near(ix <= 0x4015fdbc ? 3 : 4);
}

const inRange = (x) => { if (!(x >= 0 && x <= 2 * Math.PI)) throw new Error(`pinned trig of ${x}, outside [0, 2π]`); };

export function sin(x) {
  inRange(x);
  const ix = high(x);
  if (ix <= 0x3fe921fb) return ix < 0x3e500000 ? x : kSin(x, 0, false);
  const [n, y0, y1] = remPio2(x);
  return [() => kSin(y0, y1, true), () => kCos(y0, y1), () => -kSin(y0, y1, true), () => -kCos(y0, y1)][n & 3]();
}

export function cos(x) {
  inRange(x);
  const ix = high(x);
  if (ix <= 0x3fe921fb) return ix < 0x3e46a09e ? 1 : kCos(x, 0);
  const [n, y0, y1] = remPio2(x);
  return [() => kCos(y0, y1), () => -kSin(y0, y1, true), () => -kCos(y0, y1), () => kSin(y0, y1, true)][n & 3]();
}

// Every sin and cos vector of the reference library in [0, 2π], bit for bit
// (types-numerics.md, Elementary functions). Returns how many it checked.
export function checkTrig() {
  const url = new URL('../../rust/param/tests/vectors/math.txt', import.meta.url);
  const double = (hex) => { view.setBigUint64(0, BigInt(`0x${hex}`)); return view.getFloat64(0); };
  let checked = 0;
  for (const line of readFileSync(url, 'utf8').split('\n')) {
    const [fn, arg, want] = line.trim().split(' ');
    if (fn !== 'sin' && fn !== 'cos') continue;
    const x = double(arg);
    if (!(x >= 0 && x <= 2 * Math.PI) || Object.is(x, -0)) continue;
    const got = (fn === 'sin' ? sin : cos)(x);
    if (!Object.is(got, double(want))) throw new Error(`pinned ${fn}(${x}) gives ${got}, not ${double(want)}`);
    checked++;
  }
  if (checked < 100) throw new Error(`only ${checked} trig vectors in [0, 2π]`);
  return checked;
}
