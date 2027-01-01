// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// sin, cos, tan and atan2 as fdlibm computes them (spec/types-numerics.md, Elementary functions).
//
// The specification defines these functions by reference to a module of this repository and gives no
// algorithm. This file is written from the published fdlibm algorithms, without reading that module.
// ====================================================
// Copyright (C) 1993, 2004 by Sun Microsystems, Inc. All rights reserved.
// Developed at SunSoft, a Sun Microsystems, Inc. business.
// Permission to use, copy, modify, and distribute this
// software is freely granted, provided that this notice
// is preserved.
// ====================================================

import { pow2 } from "./exact.ts";

const view = new DataView(new ArrayBuffer(8));
function high(x: number): number {
  view.setFloat64(0, x);
  return view.getUint32(0);
}
function withoutLow(x: number): number {
  view.setFloat64(0, x);
  view.setUint32(4, 0);
  return view.getFloat64(0);
}

const S1 = -1.66666666666666324348e-1, S2 = 8.33333333332248946124e-3, S3 = -1.98412698298579493134e-4;
const S4 = 2.75573137070700676789e-6, S5 = -2.50507602534068634195e-8, S6 = 1.58969099521155010221e-10;

function kernelSin(x: number, y: number, hasTail: boolean): number {
  const z = x * x;
  const w = z * z;
  const r = S2 + z * (S3 + z * S4) + z * w * (S5 + z * S6);
  const v = z * x;
  return hasTail ? x - (z * (0.5 * y - v * r) - y - v * S1) : x + v * (S1 + z * r);
}

const C1 = 4.16666666666666019037e-2, C2 = -1.38888888888741095749e-3, C3 = 2.48015872894767294178e-5;
const C4 = -2.75573143513906633035e-7, C5 = 2.08757232129817482790e-9, C6 = -1.13596475577881948265e-11;

function kernelCos(x: number, y: number): number {
  const z = x * x;
  const zz = z * z;
  const r = z * (C1 + z * (C2 + z * C3)) + zz * zz * (C4 + z * (C5 + z * C6));
  const hz = 0.5 * z;
  const w = 1 - hz;
  return w + (1 - w - hz + (z * r - x * y));
}

const T = [
  3.33333333333334091986e-1, 1.33333333333201242699e-1, 5.39682539762260521377e-2, 2.18694882948595424599e-2,
  8.86323982359930005737e-3, 3.59207910759131235356e-3, 1.45620945432529025516e-3, 5.88041240820264096874e-4,
  2.46463134818469906812e-4, 7.81794442939557092300e-5, 7.14072491382608190305e-5, -1.85586374855275456654e-5,
  2.59073051863633712884e-5,
] as const;
const PIO4 = 7.85398163397448278999e-1, PIO4_LOW = 3.06161699786838301793e-17;

function kernelTan(x: number, y: number, odd: boolean): number {
  const hx = high(x);
  const big = (hx & 0x7fffffff) >= 0x3fe59428;
  const negative = hx >>> 31 === 1;
  if (big) {
    if (negative) {
      x = -x;
      y = -y;
    }
    x = PIO4 - x + (PIO4_LOW - y);
    y = 0;
  }
  const z = x * x;
  const zz = z * z;
  const r0 = T[1] + zz * (T[3] + zz * (T[5] + zz * (T[7] + zz * (T[9] + zz * T[11]))));
  const v0 = z * (T[2] + zz * (T[4] + zz * (T[6] + zz * (T[8] + zz * (T[10] + zz * T[12])))));
  const s = z * x;
  const r = y + z * (s * (r0 + v0) + y) + s * T[0];
  const w = x + r;
  if (big) {
    const sign = odd ? -1 : 1;
    const v = sign - 2 * (x + (r - (w * w) / (w + sign)));
    return negative ? -v : v;
  }
  if (!odd) return w;
  // -1 / (x + r), with the error of the division taken back.
  const w0 = withoutLow(w);
  const v = r - (w0 - x);
  const a = -1 / w;
  const a0 = withoutLow(a);
  return a0 + a * (1 + a0 * w0 + a0 * v);
}

const INV_PIO2 = 6.36619772367581382433e-1;
const PIO2_1 = 1.57079632673412561417, PIO2_1T = 6.07710050650619224932e-11;
const PIO2_2 = 6.07710050630396597660e-11, PIO2_2T = 2.02226624879595063154e-21;
const PIO2_3 = 2.02226624871116645580e-21, PIO2_3T = 8.47842766036889956997e-32;
const TO_INT = 6755399441055744;

/** x less n times pi/2 in two parts, and n modulo at least 4. */
function reduce(x: number): [n: number, y0: number, y1: number] {
  const hx = high(x);
  const negative = hx >>> 31 === 1;
  const ix = hx & 0x7fffffff;
  const near = (n: number): [number, number, number] => {
    const k = negative ? -n : n;
    const z = negative ? x + n * PIO2_1 : x - n * PIO2_1;
    const tail = negative ? -(n * PIO2_1T) : n * PIO2_1T;
    const y0 = z - tail;
    return [k, y0, z - y0 - tail];
  };
  if (ix <= 0x400f6a7a) {
    if ((ix & 0xfffff) === 0x921fb) return medium(x, ix);
    return near(ix <= 0x4002d97c ? 1 : 2);
  }
  if (ix <= 0x401c463b) {
    if (ix <= 0x4015fdbc) return ix === 0x4012d97c ? medium(x, ix) : near(3);
    return ix === 0x401921fb ? medium(x, ix) : near(4);
  }
  if (ix < 0x413921fb) return medium(x, ix);

  // |x| scaled to [2^23, 2^24), cut into 24-bit pieces.
  const e0 = (ix >>> 20) - (0x3ff + 23);
  view.setFloat64(0, x);
  view.setUint32(0, (view.getUint32(0) & 0x000fffff) | ((0x3ff + 23) << 20));
  let z = view.getFloat64(0);
  const parts: number[] = [];
  for (let i = 0; i < 2; i++) {
    parts.push(Math.trunc(z));
    z = (z - parts[i]!) * 16777216;
  }
  parts.push(z);
  while (parts.length > 1 && parts[parts.length - 1] === 0) parts.pop();
  const [n, y0, y1] = reduceLarge(parts, e0);
  return negative ? [-n, -y0, -y1] : [n, y0, y1];
}

function medium(x: number, ix: number): [number, number, number] {
  const fn = x * INV_PIO2 + TO_INT - TO_INT;
  let r = x - fn * PIO2_1;
  let w = fn * PIO2_1T;
  let y0 = r - w;
  const ex = ix >>> 20;
  const lost = () => ex - ((high(y0) >>> 20) & 0x7ff);
  if (lost() > 16) {
    let t = r;
    w = fn * PIO2_2;
    r = t - w;
    w = fn * PIO2_2T - (t - r - w);
    y0 = r - w;
    if (lost() > 49) {
      t = r;
      w = fn * PIO2_3;
      r = t - w;
      w = fn * PIO2_3T - (t - r - w);
      y0 = r - w;
    }
  }
  return [fn, y0, r - y0 - w];
}

/** 2/pi in 66 pieces of 24 bits, from Machin's formula with guard bits. */
const TWO_OVER_PI: readonly number[] = (() => {
  const scale = 1n << 1700n;
  const arctan = (inverse: bigint): bigint => {
    let power = scale / inverse;
    let sum = power;
    for (let k = 3n, sign = -1n; power > 0n; k += 2n, sign = -sign) {
      power /= inverse * inverse;
      sum += (sign * power) / k;
    }
    return sum;
  };
  const pi = 4n * (4n * arctan(5n) - arctan(239n));
  let rest = (2n * scale * scale) / pi;
  const pieces: number[] = [];
  for (let i = 0; i < 66; i++) {
    rest <<= 24n;
    pieces.push(Number(rest >> 1700n));
    rest &= scale - 1n;
  }
  return pieces;
})();

const PIO2_PIECES = [
  1.57079625129699707031, 7.54978941586159635335e-8, 5.39030252995776476554e-15, 3.28200341580791294123e-22,
  1.27065575308067607349e-29, 1.22933308981111328932e-36, 2.73370053816464559624e-44, 2.16741683877804819444e-51,
];

/** Payne and Hanek's reduction, as fdlibm's __kernel_rem_pio2 does it for a 53-bit result. */
function reduceLarge(x: readonly number[], e0: number): [number, number, number] {
  const jk = 4;
  const jx = x.length - 1;
  const jv = Math.max(0, Math.trunc((e0 - 3) / 24));
  let q0 = e0 - 24 * (jv + 1);
  const f: number[] = [];
  for (let i = 0, j = jv - jx; i <= jx + jk; i++, j++) f[i] = j < 0 ? 0 : TWO_OVER_PI[j]!;
  const product = (i: number) => {
    let sum = 0;
    for (let j = 0; j <= jx; j++) sum += x[j]! * f[jx + i - j]!;
    return sum;
  };
  const q: number[] = [];
  for (let i = 0; i <= jk; i++) q[i] = product(i);
  const iq: number[] = [];
  let jz = jk;
  let z: number, n: number, ih: number;
  for (;;) {
    z = q[jz]!;
    for (let i = 0, j = jz; j > 0; i++, j--) {
      const fw = Math.trunc(5.9604644775390625e-8 * z);
      iq[i] = Math.trunc(z - 16777216 * fw);
      z = q[j - 1]! + fw;
    }
    z *= pow2(q0);
    z -= 8 * Math.floor(z * 0.125);
    n = Math.trunc(z);
    z -= n;
    ih = 0;
    if (q0 > 0) {
      const i = iq[jz - 1]! >> (24 - q0);
      n += i;
      iq[jz - 1]! -= i << (24 - q0);
      ih = iq[jz - 1]! >> (23 - q0);
    } else if (q0 === 0) ih = iq[jz - 1]! >> 23;
    else if (z >= 0.5) ih = 2;
    if (ih > 0) {
      n++;
      let carry = false;
      for (let i = 0; i < jz; i++) {
        const piece = iq[i]!;
        if (carry) iq[i] = 0xffffff - piece;
        else if (piece !== 0) {
          carry = true;
          iq[i] = 0x1000000 - piece;
        }
      }
      if (q0 === 1) iq[jz - 1]! &= 0x7fffff;
      else if (q0 === 2) iq[jz - 1]! &= 0x3fffff;
      if (ih === 2) {
        z = 1 - z;
        if (carry) z -= pow2(q0);
      }
    }
    if (z !== 0) break;
    let rest = 0;
    for (let i = jz - 1; i >= jk; i--) rest |= iq[i]!;
    if (rest !== 0) break;
    let k = 1;
    while (iq[jk - k] === 0) k++;
    for (let i = jz + 1; i <= jz + k; i++) {
      f[jx + i] = TWO_OVER_PI[jv + i]!;
      q[i] = product(i);
    }
    jz += k;
  }
  if (z === 0) {
    jz--;
    q0 -= 24;
    while (iq[jz] === 0) {
      jz--;
      q0 -= 24;
    }
  } else {
    z *= pow2(-q0);
    if (z >= 16777216) {
      const fw = Math.trunc(5.9604644775390625e-8 * z);
      iq[jz] = Math.trunc(z - 16777216 * fw);
      jz++;
      q0 += 24;
      iq[jz] = Math.trunc(fw);
    } else iq[jz] = Math.trunc(z);
  }
  let scale = pow2(q0);
  for (let i = jz; i >= 0; i--) {
    q[i] = scale * iq[i]!;
    scale *= 5.9604644775390625e-8;
  }
  const fq: number[] = [];
  for (let i = jz; i >= 0; i--) {
    let sum = 0;
    for (let k = 0; k <= jk && k <= jz - i; k++) sum += PIO2_PIECES[k]! * q[i + k]!;
    fq[jz - i] = sum;
  }
  let sum = 0;
  for (let i = jz; i >= 0; i--) sum += fq[i]!;
  let tail = fq[0]! - sum;
  for (let i = 1; i <= jz; i++) tail += fq[i]!;
  return ih === 0 ? [n & 7, sum, tail] : [n & 7, -sum, -tail];
}

const QUARTER = 0x3fe921fb;

export function sin(x: number): number {
  const ix = high(x) & 0x7fffffff;
  if (ix <= QUARTER) return ix < 0x3e500000 ? x : kernelSin(x, 0, false);
  const [n, y0, y1] = reduce(x);
  switch (n & 3) {
    case 0: return kernelSin(y0, y1, true);
    case 1: return kernelCos(y0, y1);
    case 2: return -kernelSin(y0, y1, true);
    default: return -kernelCos(y0, y1);
  }
}

export function cos(x: number): number {
  const ix = high(x) & 0x7fffffff;
  if (ix <= QUARTER) return ix < 0x3e46a09e ? 1 : kernelCos(x, 0);
  const [n, y0, y1] = reduce(x);
  switch (n & 3) {
    case 0: return kernelCos(y0, y1);
    case 1: return -kernelSin(y0, y1, true);
    case 2: return -kernelCos(y0, y1);
    default: return kernelSin(y0, y1, true);
  }
}

export function tan(x: number): number {
  const ix = high(x) & 0x7fffffff;
  if (ix <= QUARTER) return ix < 0x3e400000 ? x : kernelTan(x, 0, false);
  const [n, y0, y1] = reduce(x);
  return kernelTan(y0, y1, (n & 1) === 1);
}

const ATAN_HIGH = [4.63647609000806093515e-1, 7.85398163397448278999e-1, 9.82793723247329054082e-1, 1.57079632679489655800];
const ATAN_LOW = [2.26987774529616870924e-17, 3.06161699786838301793e-17, 1.39033110312309984516e-17, 6.12323399573676603587e-17];
const AT = [
  3.33333333333329318027e-1, -1.99999999998764832476e-1, 1.42857142725034663711e-1, -1.11111104054623557880e-1,
  9.09088713343650656196e-2, -7.69187620504482999495e-2, 6.66107313738753120669e-2, -5.83357013379057348645e-2,
  4.97687799461593236017e-2, -3.65315727442169155270e-2, 1.62858201153657823623e-2,
] as const;

/** The arc tangent of a non-negative number. */
function atanPositive(x: number): number {
  const ix = high(x);
  if (ix >= 0x44100000) return ATAN_HIGH[3]! + 7.52316384526264e-37;
  let id = -1;
  if (ix < 0x3fdc0000) {
    if (ix < 0x3e400000) return x;
  } else if (ix < 0x3ff30000) {
    if (ix < 0x3fe60000) {
      id = 0;
      x = (2 * x - 1) / (2 + x);
    } else {
      id = 1;
      x = (x - 1) / (x + 1);
    }
  } else if (ix < 0x40038000) {
    id = 2;
    x = (x - 1.5) / (1 + 1.5 * x);
  } else {
    id = 3;
    x = -1 / x;
  }
  const z = x * x;
  const w = z * z;
  const s1 = z * (AT[0] + w * (AT[2] + w * (AT[4] + w * (AT[6] + w * (AT[8] + w * AT[10])))));
  const s2 = w * (AT[1] + w * (AT[3] + w * (AT[5] + w * (AT[7] + w * AT[9]))));
  if (id < 0) return x - x * (s1 + s2);
  return ATAN_HIGH[id]! - (x * (s1 + s2) - ATAN_LOW[id]! - x);
}

const PI = 3.1415926535897931160, PI_LOW = 1.2246467991473531772e-16;

export function atan2(y: number, x: number): number {
  const below = y < 0 || Object.is(y, -0);
  const atan = (v: number) => (v < 0 ? -atanPositive(-v) : atanPositive(v));
  if (x === 1) return atan(y);
  const left = x < 0 || Object.is(x, -0);
  if (y === 0) return left ? (below ? -PI : PI) : y;
  if (x === 0) return below ? -PI / 2 : PI / 2;
  const ix = high(x) & 0x7fffffff;
  const iy = high(y) & 0x7fffffff;
  if (ix + (64 << 20) < iy) return below ? -PI / 2 : PI / 2;
  const z = left && iy + (64 << 20) < ix ? 0 : atanPositive(Math.abs(y / x));
  if (!left) return below ? -z : z;
  return below ? z - PI_LOW - PI : PI - (z - PI_LOW);
}
