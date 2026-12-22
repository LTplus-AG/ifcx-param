/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// The unit table, the value types, and exact decimal and quantity conversion to SI doubles.

// The named units of spec/types-numerics.md: exact rational factor to SI and the dimension as
// base-unit exponents. deg has no rational factor (lowering rule 2).
const PA = { kg: 1, m: -1, s: -2 }; const W = { kg: 1, m: 2, s: -3 }; const J = { kg: 1, m: 2, s: -2 };
export const UNITS = new Map(Object.entries({
  m: [1n, 1n, { m: 1 }], cm: [1n, 100n, { m: 1 }], mm: [1n, 1000n, { m: 1 }],
  in: [254n, 10000n, { m: 1 }], ft: [3048n, 10000n, { m: 1 }],
  m2: [1n, 1n, { m: 2 }], cm2: [1n, 10000n, { m: 2 }], mm2: [1n, 1000000n, { m: 2 }],
  m3: [1n, 1n, { m: 3 }], cm3: [1n, 1000000n, { m: 3 }], mm3: [1n, 1000000000n, { m: 3 }], l: [1n, 1000n, { m: 3 }],
  kg: [1n, 1n, { kg: 1 }], g: [1n, 1000n, { kg: 1 }], t: [1000n, 1n, { kg: 1 }],
  s: [1n, 1n, { s: 1 }], min: [60n, 1n, { s: 1 }], h: [3600n, 1n, { s: 1 }], Hz: [1n, 1n, { s: -1 }],
  A: [1n, 1n, { A: 1 }], K: [1n, 1n, { K: 1 }], mol: [1n, 1n, { mol: 1 }], cd: [1n, 1n, { cd: 1 }],
  N: [1n, 1n, { kg: 1, m: 1, s: -2 }], kN: [1000n, 1n, { kg: 1, m: 1, s: -2 }],
  Pa: [1n, 1n, PA], kPa: [1000n, 1n, PA], mbar: [100n, 1n, PA], bar: [100000n, 1n, PA],
  J: [1n, 1n, J], kJ: [1000n, 1n, J], Wh: [3600n, 1n, J], kWh: [3600000n, 1n, J],
  W: [1n, 1n, W], kW: [1000n, 1n, W], V: [1n, 1n, { kg: 1, m: 2, s: -3, A: -1 }],
  rad: [1n, 1n, { rad: 1 }], deg: [null, null, { rad: 1 }],
}));
// The base units a dimension is written in, and the largest exponent of one (limitExponent, spec/limits.md).
export const BASE_UNITS = new Set(['m', 'kg', 's', 'A', 'K', 'mol', 'cd', 'rad']);
export const MAX_EXPONENT = 2 ** 31 - 1;
// limitUnitNames (spec/limits.md): the unit names of one unit string, on both sides of its `/`.
const MAX_UNIT_NAMES = 64;
// A compound unit: named units other than deg joined by `.`, then at most one `/` and one named
// unit or a parenthesised product (kg/m3, W/(m2.K)). Its factor and dimension, or undefined.
const PRODUCT = '[A-Za-z_][A-Za-z0-9_]*(?:\\.[A-Za-z_][A-Za-z0-9_]*)*';
const COMPOUND = new RegExp(`^(${PRODUCT})(?:/(?:([A-Za-z_][A-Za-z0-9_]*)|\\((${PRODUCT})\\)))?$`);
function compound(u) {
  const m = COMPOUND.exec(u);
  if (!m) return undefined;
  let n = 1n; let d = 1n; const dim = {};
  const denominator = m[2] ?? m[3];
  // Each name is a unit before they are counted, so a string of other names is no unit, not too many.
  const all = [...m[1].split('.'), ...(denominator?.split('.') ?? [])];
  if (!all.every((name) => name !== 'deg' && UNITS.has(name))) return undefined;
  if (all.length > MAX_UNIT_NAMES) throw Object.assign(new Error(`a unit of ${all.length} names, past limitUnitNames (${MAX_UNIT_NAMES})`), { code: 'limitUnitNames' });
  const factors = (text, sign) => text.split('.').forEach((name) => {
    const f = UNITS.get(name);
    if (sign > 0) { n *= f[0]; d *= f[1]; } else { n *= f[1]; d *= f[0]; }
    for (const [k, e] of Object.entries(f[2])) { dim[k] = (dim[k] || 0) + sign * e; if (!dim[k]) delete dim[k]; }
  });
  factors(m[1], 1);
  if (denominator !== undefined) factors(denominator, -1);
  return [n, d, dim];
}
// The unit `1` of a dimensionless literal: written only as a whole `u` or `displayUnit`, so it is no
// named unit and joins no compound.
const ONE = [1n, 1n, {}];
// A named or compound unit or `1`: [numerator, denominator, dimension], or undefined. Compounds are cached.
const COMPOUNDS = new Map();
export function unitOf(u) {
  if (typeof u !== 'string') return undefined;
  if (u === '1') return ONE;
  if (UNITS.has(u)) return UNITS.get(u);
  if (!COMPOUNDS.has(u)) COMPOUNDS.set(u, compound(u));
  return COMPOUNDS.get(u);
}
// The value types of the sketch's value-type table: dimension (null for a type that is not a
// quantity), the IFCX dataType and quantity kind of a generated value schema (IFCX has no kind for
// some), and the units an input's literals take: the named units of the dimension unless listed.
const unitsOf = (dim) => [...UNITS].filter(([, u]) => sameDim(u[2], dim)).map(([name]) => name);
export const sameDim = (a, b) => Object.keys(a).length === Object.keys(b).length && Object.entries(a).every(([k, e]) => b[k] === e);
const quantityType = (dim, quantityKind, units = unitsOf(dim)) => ({ dim, dataType: 'Real', ...(quantityKind && { quantityKind }), units });
export const VALUE_TYPES = {
  length: quantityType({ m: 1 }, 'Length'), angle: quantityType({ rad: 1 }, 'Plane angle'),
  area: quantityType({ m: 2 }, 'Area'), volume: quantityType({ m: 3 }, 'Volume'), mass: quantityType({ kg: 1 }, 'Mass'),
  power: quantityType({ kg: 1, m: 2, s: -3 }, 'Power'), temperatureDifference: quantityType({ K: 1 }, 'Thermodynamic temperature'),
  dimensionless: quantityType({}, undefined, ['1']), pressure: quantityType(PA, 'Pressure'), time: quantityType({ s: 1 }, 'Time'),
  volumetricFlow: quantityType({ m: 3, s: -1 }, undefined, ['m3/s', 'm3/h', 'l/s']), voltage: quantityType({ kg: 1, m: 2, s: -3, A: -1 }),
  current: quantityType({ A: 1 }, 'Electric current'),
  integer: { dim: null, dataType: 'Integer' }, boolean: { dim: null, dataType: 'Boolean' }, string: { dim: null, dataType: 'String' },
};
// The fixed double used for degree literals: the binary64 nearest to pi/180.
const DEG = 0.017453292519943295;

// An exact decimal string: optional minus, digits, optional fraction. No exponent, no plus sign.
const DECIMAL = /^-?[0-9]+(\.[0-9]+)?$/;
// An exact decimal string as a signed rational [n, d], d > 0.
function decimalRational(q) {
  if (typeof q !== 'string' || !DECIMAL.test(q)) throw new Error(`not an exact decimal string: ${JSON.stringify(q)}`);
  const [ip, fp = ''] = q.replace('-', '').split('.');
  const n = BigInt(ip + fp);
  return [q.startsWith('-') ? -n : n, 10n ** BigInt(fp.length)];
}
// The binary64 nearest to the signed rational n / d, ties to even.
const signedToDouble = (n, d) => (n < 0n ? -ratToDouble(-n, d) : ratToDouble(n, d));
// A value that rounds past the largest finite double is an error (Annex C item 85).
export function decimalToDouble(q, num = 1n, den = 1n) {
  const [n, d] = decimalRational(q);
  const v = signedToDouble(n * num, d * den);
  if (!Number.isFinite(v)) throw new Error(`${q} rounds past the largest finite binary64`);
  return v;
}
// The binary64 nearest to n / d (n >= 0, d > 0), ties to even, subnormals included; Infinity
// when it rounds past the largest double.
function ratToDouble(n, d) {
  if (n === 0n) return 0;
  // Both exact in binary64: one IEEE division gives the nearest double.
  if (n <= 2n ** 53n && d <= 2n ** 53n) return Number(n) / Number(d);
  const bits = (x) => BigInt(x.toString(2).length);
  // e with 2^e <= n / d < 2^(e + 1).
  let e = bits(n) - bits(d);
  if ((e >= 0n ? n : n << -e) < (e >= 0n ? d << e : d)) e -= 1n;
  // The weight of the last kept bit: 53 significant bits, or fewer below the normal range.
  const lsb = e - 52n > -1074n ? e - 52n : -1074n;
  const [num, den] = lsb >= 0n ? [n, d << lsb] : [n << -lsb, d];
  let q = num / den; const r = num - q * den;
  if (2n * r > den || (2n * r === den && (q & 1n))) q += 1n;
  // q <= 2^53, so q * 2^lsb is a double or overflows; two exact scalings avoid an underflowing 2 ** lsb.
  const k = Number(lsb); const h = Math.trunc(k / 2);
  return Number(q) * 2 ** h * 2 ** (k - h);
}
// limitDigits (spec/limits.md): a numeral or a q holds at most 400 digits, the sign and the
// point not counted.
const MAX_DIGITS = 400;
export function checkDigits(q) {
  const n = q.length > MAX_DIGITS ? q.replace(/[^0-9]/g, '').length : 0;
  if (n > MAX_DIGITS) throw Object.assign(new Error(`a number of ${n} digits, past limitDigits (${MAX_DIGITS})`), { code: 'limitDigits' });
}
// A quantity literal {q, u} to its SI double and dimension.
export function quantity(lit) {
  if (typeof lit.q === 'string') checkDigits(lit.q);
  const u = unitOf(lit.u);
  if (!u) throw new Error('unknown unit ' + lit.u);
  if (lit.u === 'deg') return { value: norm(decimalToDouble(lit.q) * DEG), dim: u[2] };
  return { value: norm(decimalToDouble(lit.q, u[0], u[1])), dim: u[2] };
}
export const norm = (v) => (v === 0 ? 0 : v);
// The step check of Evaluation step 4, for every stepped type. `step` and `base` (the range's lower
// bound, or null for 0) are literals as written. With k the nearest integer to (v - base) / step, v
// passes when the SI double of the exact decimal base + k * step, in the unit the step is written
// in, equals v. Integer steps compare integers.
export function onStep(v, step, base) {
  if (typeof step === 'number') return Number.isInteger(v) && (BigInt(v) - BigInt(base ?? 0)) % BigInt(step) === 0n;
  const s = unitOf(step.u);
  // A quotient midway between two integers, or a difference or quotient that is not finite, is off the step.
  const quotient = (v - (base ? quantity(base).value : 0)) / quantity(step).value;
  if (!Number.isFinite(quotient) || Math.abs(quotient - Math.trunc(quotient)) === 0.5) return false;
  const k = BigInt(Math.round(quotient));
  let [bn, bd] = base ? decimalRational(base.q) : [0n, 1n];
  if (base && base.u !== step.u) {
    const b = unitOf(base.u);
    if (base.u === 'deg' || step.u === 'deg') throw new Error(`a step in ${step.u} with a base in ${base.u} has no exact decimal`);
    bn *= b[0] * s[1]; bd *= b[1] * s[0];
  }
  const [sn, sd] = decimalRational(step.q);
  const n = bn * sd + k * sn * bd; const d = bd * sd;
  const x = step.u === 'deg' ? signedToDouble(n, d) * DEG : signedToDouble(n * s[0], d * s[1]);
  return norm(x) === v;
}
// Why a stored SI value is rejected by an input's range (inclusive) or step, its `allowed` list or its
// `steps` segments: 'range', 'step', 'allowed' or null. With `steps`, a value in no segment is 'range'.
export const rangeStepError = (inp, v) => valueTest(inp)(v);
// That test for many values of one input: the two lists are read once, not for each value.
export function valueTest(inp) {
  if (inp.allowed) { const values = new Set(inp.allowed.map(si)); return (v) => (values.has(v) ? null : 'allowed'); }
  if (inp.steps) {
    const segments = inp.steps.map((s) => ({ lo: si(s.range[0]), hi: si(s.range[1]), base: s.range[0], step: s.step }));
    return (v) => {
      // In order, so those that hold v stand together: a search finds the first that ends at v or later.
      let first = 0; let end = segments.length;
      while (first < end) { const mid = (first + end) >> 1; if (segments[mid].hi < v) first = mid + 1; else end = mid; }
      if (first === segments.length || segments[first].lo > v) return 'range';
      for (let i = first; i < segments.length && segments[i].lo <= v; i++) if (onStep(v, segments[i].step, segments[i].base)) return null;
      return 'step';
    };
  }
  return (v) => rangeError(inp, v);
}
const rangeError = (inp, v) => {
  const range = Array.isArray(inp.range) ? inp.range : null;
  if (range && (v < si(range[0]) || v > si(range[1]))) return 'range';
  return inp.step !== undefined && !onStep(v, inp.step, range ? range[0] : null) ? 'step' : null;
};
// Any literal cell or default to its evaluation value.
export function si(lit) {
  if (lit === null || lit === undefined) return null;
  if (typeof lit === 'object' && 'q' in lit) return quantity(lit).value;
  if (typeof lit === 'object' && 'enum' in lit) return lit.member;
  return lit;
}
