// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// Typing and evaluation of a checked AST (spec/types-numerics.md, spec/builtins.md).
//
// `compile` types a node and returns a function that evaluates it. Typing collects its faults, so one
// expression can report two codes; evaluation throws the first failure, in AST order.

import { codePoints, LIMIT_EXPONENT, literalOf } from "./check-ast.ts";
import { divideEven, fromDouble, roundEven } from "./exact.ts";
import { isObject, type Json, type JsonObject } from "./json.ts";
import { BUILTINS, MAX_INTEGER } from "./lower.ts";
import * as math from "./math.ts";
import type { Scope } from "./scope.ts";
import {
  ANGLE, BOOLEAN, dimensionOf, DIMENSIONLESS, INTEGER, isNumber, quantity, STRING, unify, UNKNOWN, type Type,
} from "./types.ts";
import { combine, sameDimension, scaleDimension, type Dimension } from "./units.ts";

/**
 * A value: a number for an integer or a quantity in SI, an enum member as its id, a list as an
 * array, a material as `{ref}` or `{uri}` and a slot value as its object.
 */
export type Value = number | boolean | string | readonly Value[] | JsonObject;

/** An evaluation error, by its registry code. Whoever evaluates a member adds where it is. */
export class EvaluationFault extends Error {
  readonly code: string;
  path: string | undefined;
  at: string | undefined;
  constructor(code: string, path?: string, at?: string) {
    super(code);
    this.code = code;
    this.path = path;
    this.at = at;
  }
}

export interface TableRows {
  /** The rows whose key cells are all set, in the table's key order. */
  keyed: readonly { keys: readonly Value[]; cells: ReadonlyMap<string, Value | null> }[];
}

export interface Environment {
  /** An input, a derived value, a repeat index or `handedness`; unset is `unsetInput`. */
  read(name: string): Value;
  isSet(name: string): boolean;
  /** All rows of a table, those without a key too. */
  rowCount(table: string): number;
  /** The rows, read after the lookup is charged. */
  rows(table: string): TableRows;
  chargeLookup(units: number): void;
  chargeList(bytes: number): void;
}

export const LIMIT_STRING = 4096;

export function checkString(text: string): string {
  if (text.length > LIMIT_STRING && codePoints(text) > LIMIT_STRING) throw new EvaluationFault("limitString");
  return text;
}

type Run = (env: Environment) => Value;
export interface Compiled {
  type: Type;
  run: Run;
}

const NOTHING: Compiled = {
  type: UNKNOWN,
  run: () => {
    throw new Error("an expression with a load error is never evaluated");
  },
};

function integer(x: number): number {
  if (!(Math.abs(x) <= MAX_INTEGER)) throw new EvaluationFault("integerOverflow");
  return x + 0;
}
function finite(x: number): number {
  if (!Number.isFinite(x)) throw new EvaluationFault("nonFinite");
  return x + 0;
}
const checked = (type: Type) => (type.k === "integer" ? integer : finite);

/** Types and compiles a node that `checkAst` found no fault in. */
export function compile(root: JsonObject, scope: Scope, codes: Set<string>): Compiled {
  const fault = (code = "load"): Compiled => {
    codes.add(code);
    return NOTHING;
  };
  const known = (dimension: Dimension): Type => {
    for (const exponent of Object.values(dimension)) {
      if (Math.abs(exponent) > LIMIT_EXPONENT) {
        codes.add("limitExponent");
        return UNKNOWN;
      }
    }
    return quantity(dimension);
  };

  const visit = (value: Json): Compiled => {
    const { op, args } = value as unknown as { op: string; args: Json[] };
    if (op === "lit") return literal(args);
    if (op === "ref") return reference(args as string[]);
    if (op === "isSet") {
      const name = simpleRef(args[0]!);
      return name !== undefined && scope.name(name)?.kind === "input"
        ? { type: BOOLEAN, run: (env) => env.isSet(name) }
        : fault();
    }
    if (op === "lookup") return lookup(args);
    if (op === "lambda" || op === "get" || (BUILTINS.get(op) ?? 0) > 0) {
      // Names a later release, whose signature no v1.0 text gives; the release rule speaks to it.
      return NOTHING;
    }
    const parts = args.map(visit);
    const types = parts.map((part) => part.type);
    const runs = parts.map((part) => part.run);
    const [a, b] = types as [Type, Type];
    const [x, y] = runs as [Run, Run];
    const num = (run: Run) => run as (env: Environment) => number;
    const all = (...wanted: Type["k"][]) => types.every((type) => type.k === "unknown" || wanted.includes(type.k));
    const binary = (type: Type, f: (x: number, y: number) => number): Compiled => {
      const check = checked(type);
      const [left, right] = [num(x), num(y)];
      return { type, run: (env) => check(f(left(env), right(env))) };
    };
    const unary = (type: Type, f: (x: number) => number): Compiled => {
      const check = checked(type);
      const run = num(x);
      return { type, run: (env) => check(f(run(env))) };
    };
    const unified = (): Type | undefined => types.reduce<Type | undefined>((t, u) => t && unify(t, u), a);
    const numbers = types.every(isNumber);

    switch (op) {
      case "list":
        return {
          type: { k: "list", items: types },
          run: (env) => {
            env.chargeList(8 * runs.length);
            return runs.map((run) => run(env));
          },
        };
      case "+":
      case "-": {
        const type = numbers ? unify(a, b) : undefined;
        // An integer with a dimensionless quantity is promoted.
        if (!type) return fault();
        return binary(type, op === "+" ? (p, q) => p + q : (p, q) => p - q);
      }
      case "*":
        if (!numbers) return fault();
        if (a.k === "integer" && b.k === "integer") return binary(INTEGER, (p, q) => p * q);
        return binary(known(combine(dimensionOf(a), dimensionOf(b), 1)), (p, q) => p * q);
      case "/":
        if (!numbers) return fault();
        return binary(known(combine(dimensionOf(a), dimensionOf(b), -1)), (p, q) => {
          if (q === 0) throw new EvaluationFault("divisionByZero");
          return p / q;
        });
      case "neg":
        return numbers ? unary(a, (p) => -p) : fault();
      case "<":
      case "<=":
      case ">":
      case ">=": {
        if (!numbers || !unify(a, b)) return fault();
        const test = {
          "<": (p: number, q: number) => p < q,
          "<=": (p: number, q: number) => p <= q,
          ">": (p: number, q: number) => p > q,
          ">=": (p: number, q: number) => p >= q,
        }[op];
        const [left, right] = [num(x), num(y)];
        return { type: BOOLEAN, run: (env) => test(left(env), right(env)) };
      }
      case "==":
      case "!=": {
        if (!all("integer", "quantity", "boolean", "string", "enum") || !unify(a, b)) return fault();
        const equal = op === "==";
        return { type: BOOLEAN, run: (env) => (x(env) === y(env)) === equal };
      }
      case "&&":
        return all("boolean") ? { type: BOOLEAN, run: (env) => x(env) === true && y(env) === true } : fault();
      case "||":
        return all("boolean") ? { type: BOOLEAN, run: (env) => x(env) === true || y(env) === true } : fault();
      case "!":
        return all("boolean") ? { type: BOOLEAN, run: (env) => x(env) !== true } : fault();
      case "if": {
        const type = unify(types[1]!, types[2]!);
        if (!["boolean", "unknown"].includes(a.k) || !type || types.slice(1).some((t) => t.k === "material" || t.k === "slot")) {
          return fault();
        }
        return { type, run: (env) => (x(env) === true ? y(env) : runs[2]!(env)) };
      }
      case "min":
      case "max": {
        const type = numbers ? unified() : undefined;
        if (!type) return fault();
        const pick = op === "min" ? Math.min : Math.max;
        return { type, run: (env) => pick(...runs.map((run) => num(run)(env))) + 0 };
      }
      case "abs":
        return numbers ? unary(a, Math.abs) : fault();
      case "floor":
      case "ceil":
      case "round": {
        if (!numbers) return fault();
        const type = a.k === "quantity" && sameDimension(a.dimension, {}) ? INTEGER : a;
        return unary(type, op === "floor" ? Math.floor : op === "ceil" ? Math.ceil : roundEven);
      }
      case "roundTo": {
        const type = numbers ? unify(a, b) : undefined;
        if (!type) return fault();
        const exact = type.k === "integer";
        return binary(type, (p, step) => {
          if (!(step > 0)) throw new EvaluationFault("roundToStep");
          if (!exact) return roundEven(p / step) * step;
          const k = divideEven(BigInt(Math.abs(p)), BigInt(step));
          const result = Number(k * BigInt(step));
          return p < 0 ? -result : result;
        });
      }
      case "approx": {
        const type = numbers ? unified() : undefined;
        if (!type) return fault();
        const check = checked(type);
        return {
          type: BOOLEAN,
          run: (env) => {
            const [p, q, tolerance] = runs.map((run) => num(run)(env)) as [number, number, number];
            return Math.abs(check(p - q)) <= tolerance;
          },
        };
      }
      case "sqrt": {
        const dimension = dimensionOf(a);
        if (!numbers || Object.values(dimension).some((n) => n % 2 !== 0)) return fault();
        const halved = Object.fromEntries(Object.entries(dimension).map(([base, n]) => [base, n / 2]));
        return unary(quantity(halved), (p) => {
          if (p < 0) throw new EvaluationFault("sqrtNegative");
          return Math.sqrt(p);
        });
      }
      case "pow": {
        if (!numbers) return fault();
        const n = literalOf(args[1]) as number;
        return unary(known(scaleDimension(dimensionOf(a), n)), (p) => {
          let product = 1;
          for (let i = 0; i < n; i++) product *= p;
          return product;
        });
      }
      case "div":
      case "mod": {
        if (!all("integer")) return fault();
        return binary(INTEGER, (p, q) => {
          if (q === 0) throw new EvaluationFault("divisionByZero");
          // The remainder is exact in binary64, and p - rest is a multiple of q within range.
          let rest = p % q;
          if (rest !== 0 && rest < 0 !== q < 0) rest += q;
          return op === "mod" ? rest : Number((BigInt(p) - BigInt(rest)) / BigInt(q));
        });
      }
      case "sin":
      case "cos":
      case "tan":
        if (!unify(a, ANGLE)) return fault();
        return unary(DIMENSIONLESS, math[op]);
      case "atan2":
        return numbers && unify(a, b) ? binary(ANGLE, math.atan2) : fault();
      case "concat":
        if (!all("string")) return fault();
        return { type: STRING, run: (env) => checkString(runs.map((run) => run(env) as string).join("").normalize("NFC")) };
      case "format": {
        if (!isNumber(a) || !sameDimension(dimensionOf(a), {})) return fault();
        const pattern = literalOf(args[1]) as string;
        const run = num(x);
        return { type: STRING, run: (env) => format(run(env), pattern) };
      }
    }
    return fault();
  };

  const literal = (args: Json[]): Compiled => {
    const value = args[0]!;
    let type: Type;
    let held: Value = value as Value;
    if (args.length === 2) {
      type = known(args[1] as Dimension);
      held = (value as number) + 0;
    } else if (typeof value === "number") {
      type = INTEGER;
      held = value + 0;
    } else if (typeof value === "boolean") type = BOOLEAN;
    else if (typeof value === "string") type = STRING;
    else {
      const { enum: name, member } = value as { enum: string; member: string };
      type = { k: "enum", name };
      held = member;
    }
    return { type, run: () => held };
  };

  const reference = (path: string[]): Compiled => {
    const name = path[0]!;
    const info = scope.name(name);
    // A lambda variable, a datum or a context: later releases.
    if (!info || info.kind === "datum" || info.kind === "context") return NOTHING;
    if (info.kind === "table") return fault();
    const type = info.kind === "index" ? INTEGER : info.kind === "handedness" ? STRING : info.type;
    return { type, run: (env) => env.read(name) };
  };

  const lookup = (args: Json[]): Compiled => {
    const name = simpleRef(args[0]!);
    const info = name === undefined ? undefined : scope.name(name);
    const column = literalOf(args[2]) as string;
    const mode = literalOf(args[3]) as string;
    const keys = (args[1] as unknown as { args: Json[] }).args.map(visit);
    if (name === undefined || info?.kind !== "table" || info.table.catalog) return fault();
    const { table } = info;
    const target = table.columns.get(column);
    if (target?.role !== "lookup" || !target.type) return fault();
    if (keys.length !== table.keys.length) return fault();
    const keyTypes = table.keys.map((key) => table.columns.get(key)?.type ?? UNKNOWN);
    if (keys.some((key, i) => !unify(key.type, keyTypes[i]!) || key.type.k === "material" || key.type.k === "slot")) return fault();
    if (mode !== "exact" && !(keys.length === 1 && isNumber(keyTypes[0]!))) return fault();
    const textKeys = keyTypes.map((type) => type.k === "string");
    return {
      type: target.type,
      run: (env) => {
        env.chargeList(8 * keys.length);
        const wanted = keys.map((key) => key.run(env));
        let length = 0;
        wanted.forEach((key, i) => {
          if (textKeys[i]) length += codePoints(key as string);
        });
        env.chargeLookup(env.rowCount(name) * (keys.length + length));
        const row = select(env.rows(name).keyed, wanted, mode);
        if (!row) throw new EvaluationFault("lookupMiss");
        const cell = row.cells.get(column) ?? null;
        if (cell === null) throw new EvaluationFault("unsetCell");
        return typeof cell === "string" && target.type!.k === "string" ? checkString(cell) : cell;
      },
    };
  };

  return visit(root);
}

function simpleRef(value: Json): string | undefined {
  return isObject(value) && value.op === "ref" && (value.args as Json[]).length === 1 ? ((value.args as Json[])[0] as string) : undefined;
}

function select(rows: TableRows["keyed"], wanted: readonly Value[], mode: string): TableRows["keyed"][number] | undefined {
  if (mode === "exact") return rows.find((row) => row.keys.every((key, i) => key === wanted[i]));
  const k = wanted[0] as number;
  let best: TableRows["keyed"][number] | undefined;
  let bestKey = 0;
  for (const row of rows) {
    const c = row.keys[0] as number;
    let better: boolean;
    if (mode === "range") better = c <= k && (!best || c > bestKey);
    else {
      const [distance, least] = [Math.abs(c - k), Math.abs(bestKey - k)];
      better = !best || distance < least || (distance === least && c < bestKey);
    }
    if (better) {
      best = row;
      bestKey = c;
    }
  }
  return best;
}

/** `format(x, pattern)`: the exact decimal of x times 10^F, rounded to an integer, ties to even. */
export function format(x: number, pattern: string): string {
  const point = pattern.indexOf(".");
  const whole = point < 0 ? pattern.length : point;
  const fraction = point < 0 ? 0 : pattern.length - point - 1;
  if (pattern.length > LIMIT_STRING) throw new EvaluationFault("limitString");
  const { n, d } = fromDouble(Math.abs(x));
  const scaled = divideEven(n * 10n ** BigInt(fraction), d);
  const digits = scaled.toString().padStart(whole + fraction, "0");
  const split = digits.length - fraction;
  const text = (x < 0 && scaled !== 0n ? "-" : "") + digits.slice(0, split) + (fraction > 0 ? "." + digits.slice(split) : "");
  return checkString(text);
}
