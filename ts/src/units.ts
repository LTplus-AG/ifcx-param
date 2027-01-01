// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// Dimensions and units (spec/types-numerics.md, Units).

import { digitCount, multiply, parseDecimal, rational, toDouble, type Rational } from "./exact.ts";

/** Non-zero integer exponents by base unit. */
export type Dimension = Readonly<Record<string, number>>;

export const BASE_UNITS = ["m", "kg", "s", "A", "K", "mol", "cd", "rad"];
export const LIMIT_DIGITS = 400;
export const LIMIT_UNIT_NAMES = 64;
export const DEGREE = 0.017453292519943295;

export function sameDimension(a: Dimension, b: Dimension): boolean {
  return BASE_UNITS.every((base) => (a[base] ?? 0) === (b[base] ?? 0));
}

/** a + times * b, zero exponents left out. */
export function combine(a: Dimension, b: Dimension, times: number): Dimension {
  const made: Record<string, number> = {};
  for (const base of BASE_UNITS) {
    const exponent = (a[base] ?? 0) + times * (b[base] ?? 0);
    if (exponent !== 0) made[base] = exponent;
  }
  return made;
}

export function scaleDimension(a: Dimension, times: number): Dimension {
  return combine({}, a, times);
}

interface NamedUnit {
  factor: Rational;
  dimension: Dimension;
}

const NAMED = new Map<string, NamedUnit>();
function define(dimension: Dimension, units: Record<string, [bigint, bigint]>): void {
  for (const [name, [n, d]] of Object.entries(units)) NAMED.set(name, { factor: rational(n, d), dimension });
}
const PRESSURE = { kg: 1, m: -1, s: -2 };
const ENERGY = { kg: 1, m: 2, s: -2 };
const POWER = { kg: 1, m: 2, s: -3 };
const VOLTAGE = { kg: 1, m: 2, s: -3, A: -1 };
define({ m: 1 }, { m: [1n, 1n], cm: [1n, 100n], mm: [1n, 1000n], in: [254n, 10000n], ft: [3048n, 10000n] });
define({ m: 2 }, { m2: [1n, 1n], cm2: [1n, 10000n], mm2: [1n, 1000000n] });
define({ m: 3 }, { m3: [1n, 1n], cm3: [1n, 1000000n], mm3: [1n, 1000000000n], l: [1n, 1000n] });
define({ kg: 1 }, { kg: [1n, 1n], g: [1n, 1000n], t: [1000n, 1n] });
define({ s: 1 }, { s: [1n, 1n], min: [60n, 1n], h: [3600n, 1n] });
define({ s: -1 }, { Hz: [1n, 1n] });
define({ A: 1 }, { A: [1n, 1n] });
define({ K: 1 }, { K: [1n, 1n] });
define({ mol: 1 }, { mol: [1n, 1n] });
define({ cd: 1 }, { cd: [1n, 1n] });
define({ kg: 1, m: 1, s: -2 }, { N: [1n, 1n], kN: [1000n, 1n] });
define(PRESSURE, { Pa: [1n, 1n], kPa: [1000n, 1n], mbar: [100n, 1n], bar: [100000n, 1n] });
define(ENERGY, { J: [1n, 1n], kJ: [1000n, 1n], Wh: [3600n, 1n], kWh: [3600000n, 1n] });
define(POWER, { W: [1n, 1n], kW: [1000n, 1n] });
define(VOLTAGE, { V: [1n, 1n] });
define({ rad: 1 }, { rad: [1n, 1n] });

export function isNamedUnit(name: string): boolean {
  return name === "deg" || NAMED.has(name);
}

export interface Unit {
  /** Nothing for `deg`, which has no rational factor. */
  factor: Rational | undefined;
  dimension: Dimension;
}

const COMPOUND = /^([A-Za-z0-9]+(?:\.[A-Za-z0-9]+)*)(?:\/(?:([A-Za-z0-9]+)|\(([A-Za-z0-9]+(?:\.[A-Za-z0-9]+)*)\)))?$/;

/** A unit string, or the code of the load error it is. */
export function parseUnit(text: string): Unit | "load" | "limitUnitNames" {
  if (text === "1") return { factor: rational(1n), dimension: {} };
  if (text === "deg") return { factor: undefined, dimension: { rad: 1 } };
  const match = COMPOUND.exec(text);
  if (!match) return "load";
  const above = match[1]!.split(".");
  const below = (match[2] ?? match[3])?.split(".") ?? [];
  const units = [...above, ...below].map((name) => NAMED.get(name));
  if (units.some((unit) => unit === undefined)) return "load";
  if (units.length > LIMIT_UNIT_NAMES) return "limitUnitNames";
  let factor = rational(1n);
  let dimension: Dimension = {};
  units.forEach((unit, i) => {
    const up = i < above.length;
    factor = multiply(factor, up ? unit!.factor : rational(unit!.factor.d, unit!.factor.n));
    dimension = combine(dimension, unit!.dimension, up ? 1 : -1);
  });
  return { factor, dimension };
}

/** The SI double of a signed decimal in a unit (lowering rules 1 and 2), or a load error's code. */
export function convert(decimal: string, unit: Unit): number | "load" | "limitDigits" {
  if (digitCount(decimal) > LIMIT_DIGITS) return "limitDigits";
  const exact = parseDecimal(decimal);
  if (!exact) return "load";
  const si = unit.factor ? toDouble(multiply(exact, unit.factor)) : toDouble(exact) * DEGREE;
  return Number.isFinite(si) ? si + 0 : "load";
}
