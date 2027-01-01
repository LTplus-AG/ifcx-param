// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// Typed literals, and the range, step and allowed test of an input (docs/spec-sketch.md, Typed
// literals, Inputs and Step test; spec/evaluation.md, Literals that are objects).

import { add, multiply, parseDecimal, rational, roundEven, toDouble, type Rational } from "./exact.ts";
import type { Value } from "./expression.ts";
import { has, isObject, names, type Json, type JsonObject } from "./json.ts";
import { readQuantity } from "./lower.ts";
import { BOOLEAN, INTEGER, quantity, QUANTITY_TYPES, STRING, UNKNOWN, type Type } from "./types.ts";
import { DEGREE, parseUnit, sameDimension } from "./units.ts";

export type Report = (path: string, code?: string) => void;
export type Enums = ReadonlyMap<string, ReadonlySet<string>>;

/** One step of an RFC 6901 pointer. */
export const step = (name: string | number): string => "/" + String(name).replaceAll("~", "~0").replaceAll("/", "~1");

const ID = /^[A-Za-z][A-Za-z0-9_]*$/;
export const isId = (text: Json | undefined): text is string => typeof text === "string" && ID.test(text) && text !== "true" && text !== "false";
const HTTPS = /^[Hh][Tt][Tt][Pp][Ss]:\/\/[^\s/?#@\\"<>^`{|}]+(?:[/?#][^\s\\]*)?$/;
export const isUri = (text: Json | undefined): text is string => typeof text === "string" && HTTPS.test(text);
const DIGEST = /^sha256-[0-9a-f]{64}$/;
export const isDigest = (text: Json | undefined): text is string => typeof text === "string" && DIGEST.test(text);
const DOC_ID = "[a-z0-9-]+(?:\\.[a-z0-9-]+)*(?:/[a-z0-9][a-z0-9-]*)+";
const NUMERIC = "(?:0|[1-9][0-9]*)";
const PRERELEASE = `(?:${NUMERIC}|[0-9]*[a-zA-Z-][0-9a-zA-Z-]*)`;
const SEMVER = `${NUMERIC}\\.${NUMERIC}\\.${NUMERIC}(?:-${PRERELEASE}(?:\\.${PRERELEASE})*)?(?:\\+[0-9a-zA-Z-]+(?:\\.[0-9a-zA-Z-]+)*)?`;
const PIN = new RegExp(`^${DOC_ID}@${SEMVER}$`);
export const isPin = (text: Json | undefined): text is string => typeof text === "string" && PIN.test(text);

/** The units an input's own literals take (spec/types-numerics.md, Units of an input's literals). */
export const INPUT_UNITS: Readonly<Record<string, readonly string[]>> = {
  length: ["m", "cm", "mm", "in", "ft"],
  angle: ["rad", "deg"],
  area: ["m2", "cm2", "mm2"],
  volume: ["m3", "cm3", "mm3", "l"],
  mass: ["kg", "g", "t"],
  power: ["W", "kW"],
  temperatureDifference: ["K"],
  pressure: ["Pa", "kPa", "mbar", "bar"],
  time: ["s", "min", "h"],
  current: ["A"],
  voltage: ["V"],
  volumetricFlow: ["m3/s", "m3/h", "l/s"],
  dimensionless: ["1"],
};

/** The type a document declares; a malformed one and one of a later release are unknown. */
export function declaredType(value: Json | undefined): Type {
  if (typeof value === "string") {
    if (has(QUANTITY_TYPES as JsonObject, value)) return quantity(QUANTITY_TYPES[value]!);
    if (value === "integer") return INTEGER;
    if (value === "boolean") return BOOLEAN;
    if (value === "string") return STRING;
    if (value === "material") return { k: "material" };
  } else if (isObject(value)) {
    if (typeof value.enum === "string") return { k: "enum", name: value.enum };
    if (isObject(value.slot)) return { k: "slot" };
  }
  return UNKNOWN;
}

const KINDS: Readonly<Record<string, { required: readonly string[]; members: Readonly<Record<string, (v: Json) => boolean>> }>> = {
  quantity: {
    required: ["q", "u"],
    members: { q: (v) => typeof v === "string" && parseDecimal(v) !== undefined, u: (v) => typeof v === "string" && parseUnit(v) !== "load" },
  },
  enum: { required: ["enum", "member"], members: { enum: (v) => typeof v === "string", member: isId } },
  material: { required: ["uri"], members: { uri: isUri } },
  slot: {
    required: ["definition", "digest"],
    members: { definition: isPin, digest: isDigest, values: (v) => isObject(v) },
  },
};
export type LiteralKind = "quantity" | "enum" | "material" | "slot";
export const SCALAR_KINDS: readonly LiteralKind[] = ["quantity", "enum"];
export const ALL_KINDS: readonly LiteralKind[] = ["quantity", "enum", "material", "slot"];

/** Which literal an object is read as, or where it is at fault. */
export function literalObject(value: JsonObject, kinds: readonly LiteralKind[]): { kind: LiteralKind; fault?: string } | undefined {
  const present = names(value);
  const meant = kinds.filter((kind) => present.some((name) => name in KINDS[kind]!.members));
  if (meant.length !== 1) return undefined;
  const kind = meant[0]!;
  const { required, members } = KINDS[kind]!;
  const missing = [...required].sort().find((name) => !has(value, name));
  if (missing !== undefined) return { kind, fault: step(missing) };
  const bad = present.find((name) => !(name in members) || !members[name]!(value[name]!));
  return bad === undefined ? { kind } : { kind, fault: step(bad) };
}

/**
 * Whether a value is a literal of some type, for the places that do not know its type. Gives the
 * pointer of the fault, an empty one for the value itself.
 */
export function anyLiteralFault(value: Json, kinds: readonly LiteralKind[]): string | undefined {
  if (typeof value === "string" || typeof value === "boolean") return undefined;
  if (typeof value === "number") return Number.isSafeInteger(value) ? undefined : "";
  if (!isObject(value)) return "";
  if (has(value, "op") && has(value, "args")) return "";
  const read = literalObject(value, kinds);
  return read ? read.fault : "";
}

export interface ReadOptions {
  enums: Enums;
  /** The units an input's own literals take; without it every unit of the dimension. */
  units?: readonly string[] | undefined;
}

/** A typed literal as a value, in SI. Reports where it is at fault and then gives nothing. */
export function readLiteral(value: Json | undefined, type: Type, options: ReadOptions, report: Report): Value | undefined {
  const fault = (path = "", code = "load"): undefined => void report(path, code);
  const object = (kind: LiteralKind): JsonObject | undefined => {
    if (!isObject(value)) return fault();
    const read = literalObject(value, ALL_KINDS);
    if (read?.kind !== kind) return fault();
    return read.fault === undefined ? value : fault(read.fault);
  };
  switch (type.k) {
    case "unknown":
      return undefined;
    case "integer":
      return Number.isSafeInteger(value) ? (value as number) + 0 : fault();
    case "boolean":
      return typeof value === "boolean" ? value : fault();
    case "string":
      return typeof value === "string" ? value : fault();
    case "quantity": {
      const literal = object("quantity");
      if (!literal) return undefined;
      const read = readQuantity(literal);
      if (typeof read === "string") return fault(read === "limitDigits" ? "/q" : read === "limitUnitNames" ? "/u" : "", read);
      if (!sameDimension(read.dimension, type.dimension)) return fault();
      if (options.units && !options.units.includes(read.unit)) return fault();
      return read.si;
    }
    case "enum": {
      const literal = object("enum");
      if (!literal) return undefined;
      const member = literal.member as string;
      return literal.enum === type.name && options.enums.get(type.name)?.has(member) ? member : fault();
    }
    case "material":
    case "slot":
      return object(type.k);
    case "list":
      return fault();
  }
}

/** A bound or step: its SI value, and its exact value in SI or, for `deg`, in degrees. */
interface Exact {
  si: number;
  exact: Rational;
  degrees: boolean;
}

export interface Constraint {
  range?: [Exact, Exact];
  step?: Exact;
  allowed?: readonly number[];
  steps?: readonly { range: [Exact, Exact]; step: Exact }[];
}

const ZERO: Exact = { si: 0, exact: rational(0n), degrees: false };

/** A number literal that is already known to fit its input's type. */
function exactOf(value: Json): Exact {
  if (typeof value === "number") return { si: value, exact: rational(BigInt(value)), degrees: false };
  const { q, u } = value as { q: string; u: string };
  const unit = parseUnit(u);
  if (typeof unit === "string") throw new Error("checked before");
  const decimal = parseDecimal(q)!;
  const read = readQuantity(value as JsonObject);
  return { si: (read as { si: number }).si, exact: unit.factor ? multiply(decimal, unit.factor) : decimal, degrees: !unit.factor };
}

/** v is the double nearest base + k step, k the integer nearest the double (v - base) / step. */
function onStep(v: number, base: Exact, by: Exact): boolean {
  const offset = v - base.si;
  const quotient = offset / by.si;
  if (!Number.isFinite(offset) || !Number.isFinite(quotient)) return false;
  if (quotient - Math.floor(quotient) === 0.5) return false;
  const exact = add(base.exact, multiply(rational(BigInt(roundEven(quotient))), by.exact));
  return (by.degrees ? toDouble(exact) * DEGREE : toDouble(exact)) === v;
}

const inside = (v: number, [low, high]: [Exact, Exact]) => v >= low.si && v <= high.si;

/** The value test: the code it fails with, or nothing. */
export function testValue(value: Value, constraint: Constraint): "range" | "step" | "allowed" | undefined {
  if (typeof value !== "number") return undefined;
  if (constraint.allowed) return constraint.allowed.includes(value) ? undefined : "allowed";
  if (constraint.steps) {
    const held = constraint.steps.filter((segment) => inside(value, segment.range));
    if (held.length === 0) return "range";
    return held.some((segment) => onStep(value, segment.range[0], segment.step)) ? undefined : "step";
  }
  if (constraint.range && !inside(value, constraint.range)) return "range";
  if (constraint.step && !onStep(value, constraint.range?.[0] ?? ZERO, constraint.step)) return "step";
  return undefined;
}

/** Reads `range`, `step`, `allowed` and `steps` of an input and reports each that breaks a rule. */
export function readConstraint(input: JsonObject, type: Type, options: ReadOptions, report: Report): Constraint {
  const made: Constraint = {};
  const given = ["range", "step", "allowed", "steps"].filter((name) => has(input, name));
  if (given.length === 0) return made;
  const numeric = type.k === "quantity" || type.k === "integer";
  const length = type.k === "quantity" && sameDimension(type.dimension, { m: 1 });
  for (const name of given) {
    if (type.k === "unknown") return made;
    if (!numeric || ((name === "allowed" || name === "steps") && !length)) report(step(name));
    else if (given.length > 1 && (name === "allowed" || name === "steps")) report(step(name));
  }
  if (!numeric) return made;
  const read = (value: Json | undefined, path: string): Exact | undefined =>
    readLiteral(value, type, options, (inner, code) => report(path + inner, code)) === undefined ? undefined : exactOf(value!);
  const readRange = (value: Json | undefined, path: string): [Exact, Exact] | undefined => {
    if (!Array.isArray(value) || value.length !== 2) return void report(path);
    const [low, high] = value.map((bound, i) => read(bound, path + step(i)));
    if (!low || !high) return undefined;
    if (low.si > high.si) return void report(path);
    return [low, high];
  };
  const readStep = (value: Json | undefined, path: string): Exact | undefined => {
    const by = read(value, path);
    if (by && !(by.si > 0)) return void report(path);
    return by;
  };
  const degrees = (bounds: (Exact | undefined)[], path: string) => {
    const known = bounds.filter((bound) => bound !== undefined);
    if (known.some((bound) => bound.degrees) && known.some((bound) => !bound.degrees)) report(path);
  };
  if (has(input, "range")) {
    const range = readRange(input.range, "/range");
    if (range) made.range = range;
  }
  if (has(input, "step")) {
    const by = readStep(input.step, "/step");
    if (by) made.step = by;
  }
  degrees([...(made.range ?? []), made.step], has(input, "step") ? "/step" : "/range");
  if (has(input, "allowed")) {
    if (!Array.isArray(input.allowed) || input.allowed.length === 0) report("/allowed");
    else {
      const allowed: number[] = [];
      input.allowed.forEach((item, i) => {
        const value = read(item, `/allowed/${i}`);
        if (!value) return;
        if (allowed.includes(value.si)) report(`/allowed/${i}`);
        allowed.push(value.si);
      });
      made.allowed = allowed;
    }
  }
  if (has(input, "steps")) {
    if (!Array.isArray(input.steps) || input.steps.length === 0) report("/steps");
    else {
      const steps: { range: [Exact, Exact]; step: Exact }[] = [];
      input.steps.forEach((segment, i) => {
        const path = `/steps/${i}`;
        if (!isObject(segment)) return report(path);
        for (const name of ["range", "step"]) if (!has(segment, name)) report(path + step(name));
        for (const name of names(segment)) if (name !== "range" && name !== "step") report(path + step(name));
        const range = has(segment, "range") ? readRange(segment.range, path + "/range") : undefined;
        const by = has(segment, "step") ? readStep(segment.step, path + "/step") : undefined;
        if (!range || !by) return;
        const before = steps[steps.length - 1];
        if (before && range[0].si < before.range[1].si) report(path + "/range");
        steps.push({ range, step: by });
      });
      // A segment at fault leaves the others no test of the default.
      if (steps.length === input.steps.length) made.steps = steps;
    }
  }
  return made;
}


