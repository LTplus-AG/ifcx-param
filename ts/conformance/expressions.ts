// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// The cases that evaluate one expression in a scope (spec/types-numerics.md, Vectors), which
// numerics.json, builtins.json and a part of limits.json hold.

import { checkAst } from "../src/check-ast.ts";
import { parseDecimal, toDouble } from "../src/exact.ts";
import { checkString, compile, EvaluationFault, type Environment, type Value } from "../src/expression.ts";
import { has, isObject, names, type Json, type JsonObject } from "../src/json.ts";
import { declaredType, INPUT_UNITS, readConstraint, readLiteral } from "../src/literal.ts";
import { LoadFault, lowerValue } from "../src/lower.ts";
import { Scope, type NameInfo } from "../src/scope.ts";
import { readTable, type Table } from "../src/table.ts";
import type { Type } from "../src/types.ts";
import { Collector, fail, pass, vectors, type Outcome } from "./suite.ts";

const LIMIT_LOOKUP = 10_000_000;
const LIMIT_LIST_BYTES = 16_777_216;

function normalize(value: Json): Json {
  if (typeof value === "string") return value.normalize("NFC");
  if (Array.isArray(value)) return value.map(normalize);
  if (!isObject(value)) return value;
  const made: JsonObject = Object.create(null);
  for (const name of names(value)) made[name] = normalize(value[name]!);
  return made;
}

/** Evaluates a case's expression. Throws `LoadFault` or `EvaluationFault`. */
export function evaluateCase(source: Json, declared: JsonObject): { type: Type; value: Value } {
  const scope = normalize(declared) as JsonObject;
  const refuse = (path: string, code = "load"): never => {
    throw new LoadFault(code, path);
  };
  const part = (name: string): JsonObject => (scope[name] as JsonObject | undefined) ?? Object.create(null);
  const enums = new Map(names(part("enums")).map((id) => [
    id,
    new Set((part("enums")[id] as Json[]).map((member) => (isObject(member) ? (member.id as string) : (member as string)))),
  ]));
  const known = new Map<string, NameInfo>();
  const inputs = new Map<string, Value>();
  const stored = part("values");
  for (const id of names(part("inputs"))) {
    const input = part("inputs")[id] as JsonObject;
    const type = declaredType(input.type);
    const options = { enums, units: typeof input.type === "string" ? INPUT_UNITS[input.type] : undefined };
    known.set(id, { kind: "input", type });
    readConstraint(input, type, options, refuse);
    if (has(input, "default")) inputs.set(id, readLiteral(input.default, type, options, refuse)!);
    if (has(stored, id)) inputs.set(id, typeof stored[id] === "number" ? stored[id] + 0 : (stored[id] as Value));
  }
  const tables = new Map<string, Table>();
  for (const id of names(part("tables"))) {
    const table = readTable(part("tables")[id] as JsonObject, enums, refuse);
    tables.set(id, table);
    known.set(id, { kind: "table", table: table.info });
  }
  const names_ = new Scope(known, enums);
  const ast = lowerValue(source, names_);
  const codes = checkAst(ast, names_).codes;
  const compiled = codes.size === 0 ? compile(ast, names_, codes) : undefined;
  if (!compiled || codes.size > 0) throw new LoadFault([...codes].join(), "refused");
  let lookups = 0;
  let bytes = 0;
  const env: Environment = {
    read(name) {
      const value = name === "handedness" ? "normal" : inputs.get(name);
      if (value === undefined) throw new EvaluationFault("unsetInput");
      return typeof value === "string" ? checkString(value) : value;
    },
    isSet: (name) => inputs.has(name),
    rowCount: (table) => tables.get(table)!.rows.length,
    rows: (table) => tables.get(table)!,
    chargeLookup(units) {
      lookups += units;
      if (lookups > LIMIT_LOOKUP) throw new EvaluationFault("limitLookup");
    },
    chargeList(more) {
      bytes += more;
      if (bytes > LIMIT_LIST_BYTES) throw new EvaluationFault("limitListBytes");
    },
  };
  return { type: compiled.type, value: compiled.run(env) };
}

function describe(type: Type): Json {
  if (type.k === "quantity") return Object.fromEntries(Object.entries(type.dimension)) as JsonObject;
  if (type.k === "enum") return { enum: type.name } as JsonObject;
  if (type.k === "list") return type.items.map(describe);
  return type.k;
}

/** Bit for bit; `+0` and `-0` differ. */
function matches(value: Value, expected: Json, type: Type): boolean {
  if (type.k === "list") return Array.isArray(expected) && (value as Value[]).length === expected.length && type.items.every((t, i) => matches((value as Value[])[i]!, expected[i]!, t));
  if (typeof value !== "number") return value === expected;
  const text = expected as string;
  const exponent = /^(.*)[eE]([+-]?\d+)$/.exec(text);
  if (type.k === "integer") return Object.is(value, Number(text));
  let want = exponent ? undefined : toDouble(parseDecimal(text)!);
  if (exponent) {
    const exact = parseDecimal(exponent[1]!)!;
    const e = BigInt(exponent[2]!);
    want = toDouble(e < 0n ? { n: exact.n, d: exact.d * 10n ** -e } : { n: exact.n * 10n ** e, d: exact.d });
  }
  return Object.is(value, want);
}

const key = (type: Json) => (isObject(type) ? names(type).map((name) => `${name}:${type[name]}`).join() + "{}" : JSON.stringify(type));

export function outcomeOf(run: () => void): string {
  try {
    run();
    return "ok";
  } catch (error) {
    if (error instanceof LoadFault) return `load ${error.code}`;
    if (error instanceof EvaluationFault) return `evaluation ${error.code}`;
    throw error;
  }
}

export function runExpressions(name: string): (out: Collector) => void {
  return (out) => {
    const file = vectors(name);
    for (const c of file.cases) {
      out.add("cases", c.id, (): Outcome => {
        const scope = { ...file.scope, ...c.scope } as JsonObject;
        let got: { type: Type; value: Value } | undefined;
        const outcome = outcomeOf(() => void (got = evaluateCase(c.text ?? c.value, scope)));
        if (c.error) return outcome.startsWith(c.error + " ") ? pass : fail(`${outcome}, expected ${c.error}: ${c.why}`);
        if (!got) return fail(`${outcome}, expected ${JSON.stringify(c.result)}`);
        const type = describe(got.type);
        const wanted = c.result.type;
        const sameType = Array.isArray(wanted) ? JSON.stringify((type as Json[]).map(key)) === JSON.stringify(wanted.map(key)) : key(type) === key(wanted);
        return sameType && matches(got.value, c.result.value, got.type)
          ? pass
          : fail(`got ${JSON.stringify({ type, value: got.value })}, expected ${JSON.stringify(c.result)}`);
      });
    }
  };
}
