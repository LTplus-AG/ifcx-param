// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// Exact decimals and rationals, rounded once to binary64 (spec/grammar-and-lowering.md, lowering rule 1).

const bytes = new DataView(new ArrayBuffer(8));

/** 2^e for -1074 <= e <= 1023, built from its bits: `**` is not promised to be exact. */
export function pow2(e: number): number {
  if (e >= -1022) bytes.setBigUint64(0, BigInt(e + 1023) << 52n);
  else bytes.setBigUint64(0, 1n << BigInt(e + 1074));
  return bytes.getFloat64(0);
}

export interface Rational {
  n: bigint;
  /** Positive. */
  d: bigint;
}

export function rational(n: bigint, d = 1n): Rational {
  return { n, d };
}

export const add = (a: Rational, b: Rational): Rational => ({ n: a.n * b.d + b.n * a.d, d: a.d * b.d });
export const multiply = (a: Rational, b: Rational): Rational => ({ n: a.n * b.n, d: a.d * b.d });
export const compare = (a: Rational, b: Rational): number => {
  const left = a.n * b.d;
  const right = b.n * a.d;
  return left < right ? -1 : left > right ? 1 : 0;
};

const DECIMAL = /^-?[0-9]+(?:\.[0-9]+)?$/;

/** The exact value of `-?digits(.digits)?`, or nothing for other text. */
export function parseDecimal(text: string): Rational | undefined {
  if (!DECIMAL.test(text)) return undefined;
  const point = text.indexOf(".");
  if (point < 0) return rational(BigInt(text));
  return rational(BigInt(text.slice(0, point) + text.slice(point + 1)), 10n ** BigInt(text.length - point - 1));
}

/** The digits of a decimal, its sign and point left out. */
export function digitCount(text: string): number {
  let count = 0;
  for (let i = 0; i < text.length; i++) if (text[i] !== "-" && text[i] !== ".") count++;
  return count;
}

export function bitLength(n: bigint): number {
  const hex = n.toString(16);
  return hex.length * 4 - Math.clz32(parseInt(hex[0]!, 16)) + 28;
}

/** n / d rounded to an integer, ties to even; both non-negative. */
export function divideEven(n: bigint, d: bigint): bigint {
  const q = n / d;
  const twice = (n - q * d) * 2n;
  return twice > d || (twice === d && (q & 1n) === 1n) ? q + 1n : q;
}

/** The nearest binary64, ties to even, subnormals included; an infinity past the largest. Never -0. */
export function toDouble({ n, d }: Rational): number {
  if (n === 0n) return 0;
  const negative = n < 0n;
  const a = negative ? -n : n;
  let log = bitLength(a) - bitLength(d);
  if (log >= 0 ? a < d << BigInt(log) : a << BigInt(-log) < d) log--;
  if (log > 1023) return negative ? -Infinity : Infinity;
  const ulp = Math.max(log - 52, -1074);
  const q = ulp >= 0 ? divideEven(a, d << BigInt(ulp)) : divideEven(a << BigInt(-ulp), d);
  const value = Number(q) * pow2(ulp);
  return negative && value !== 0 ? -value : value;
}

/** The exact value of a finite binary64. */
export function fromDouble(x: number): Rational {
  bytes.setFloat64(0, x);
  const bits = bytes.getBigUint64(0);
  const biased = Number((bits >> 52n) & 0x7ffn);
  const fraction = bits & 0xfffffffffffffn;
  const mantissa = biased === 0 ? fraction : fraction | 0x10000000000000n;
  const exponent = (biased === 0 ? 1 : biased) - 1075;
  const signed = bits >> 63n ? -mantissa : mantissa;
  return exponent >= 0 ? rational(signed << BigInt(exponent)) : rational(signed, 1n << BigInt(-exponent));
}

/** Rounds to an integral double, ties to even. */
export function roundEven(x: number): number {
  if (!(Math.abs(x) < 4503599627370496)) return x;
  const floor = Math.floor(x);
  const rest = x - floor;
  if (rest < 0.5) return floor;
  if (rest > 0.5) return floor + 1;
  return floor % 2 === 0 ? floor : floor + 1;
}
