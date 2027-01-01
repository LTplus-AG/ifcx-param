// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// The rules an AST node meets whatever its types are: its shape, names, literals, literal arguments
// and arity (spec/grammar-and-lowering.md, Canonical AST and lowering rules 3, 5, 7, 8 and 10).

import { isNfc } from "./text.ts";
import { has, isObject, names, type Json } from "./json.ts";
import { BUILTINS, isNode, LIMIT_AST_DEPTH } from "./lower.ts";
import type { Scope } from "./scope.ts";
import { BASE_UNITS } from "./units.ts";

export const LIMIT_POW = 16;
export const LIMIT_EXPONENT = 2147483647;

export interface AstReport {
  /** The registry codes of the faults found, each once. */
  codes: Set<string>;
  nodes: number;
  /** Nodes as Cost counts them: a string `lit` of n code points counts 1 + floor(n / 64). */
  cost: number;
  /** The latest release, as a minor version, that a construct in the expression needs. */
  release: number;
}

const SYMBOLS = new Map<string, number>([
  ["neg", 1], ["!", 1],
  ...["+", "-", "*", "/", "<", "<=", ">", ">=", "==", "!=", "&&", "||"].map((op) => [op, 2] as [string, number]),
]);
/** Least and greatest argument counts of the builtins whose signature v1.0 fixes. */
const ARITY: Record<string, [number, number]> = {
  if: [3, 3], min: [2, Infinity], max: [2, Infinity], abs: [1, 1], floor: [1, 1], ceil: [1, 1], round: [1, 1],
  roundTo: [2, 2], approx: [3, 3], sqrt: [1, 1], pow: [2, 2], div: [2, 2], mod: [2, 2], sin: [1, 1], cos: [1, 1],
  tan: [1, 1], atan2: [2, 2], isSet: [1, 1], lookup: [4, 4], concat: [2, Infinity], format: [2, 2],
};
const NAME = /^[A-Za-z_][A-Za-z0-9_]*$/;
const PATTERN = /^0+(?:\.0+)?$/;

export function isName(text: Json | undefined): text is string {
  return typeof text === "string" && NAME.test(text) && text !== "true" && text !== "false";
}

/** The single argument of a `lit` node without a dimension. */
export function literalOf(value: Json | undefined): Json | undefined {
  return isNode(value) && value.op === "lit" && Array.isArray(value.args) && value.args.length === 1 ? value.args[0] : undefined;
}

export function codePoints(text: string): number {
  let count = text.length;
  for (let i = 0; i < text.length; i++) if ((text.charCodeAt(i) & 0xfc00) === 0xdc00) count--;
  return count;
}

export function checkAst(root: Json, scope: Scope): AstReport {
  const report: AstReport = { codes: new Set(), nodes: 0, cost: 0, release: 0 };
  const bound: string[] = [];
  const fault = (code = "load") => void report.codes.add(code);

  const visit = (value: Json | undefined, depth: number, inMap: boolean): void => {
    if (depth > LIMIT_AST_DEPTH) return fault("limitAstDepth");
    if (!isNode(value) || names(value).length !== 2 || typeof value.op !== "string" || !Array.isArray(value.args)) return fault();
    const { op, args } = value;
    report.nodes++;
    report.cost++;
    switch (op) {
      case "lit":
        return literal(args);
      case "ref":
        return reference(args);
      case "list":
        for (const arg of args) visit(arg, depth + 1, false);
        return;
      case "lambda":
        report.release = Math.max(report.release, 2);
        if (!inMap || args.length !== 2 || !isName(args[0])) return fault();
        bound.push(args[0]);
        // A lambda as a lambda's body lowers; its meaning comes with the release that adds it.
        visit(args[1], depth + 1, true);
        bound.pop();
        return;
      case "get":
        report.release = Math.max(report.release, 2);
        if (args.length !== 2 || !isName(args[1])) fault();
        return visit(args[0], depth + 1, false);
    }
    const symbol = SYMBOLS.get(op);
    const release = BUILTINS.get(op);
    if (symbol === undefined && release === undefined) return fault();
    if (symbol !== undefined) {
      if (args.length !== symbol) fault();
    } else {
      report.release = Math.max(report.release, release!);
      const arity = ARITY[op];
      if (arity && (args.length < arity[0] || args.length > arity[1])) fault();
      else if (op === "pow") exponent(args[1]!);
      else if (op === "format") {
        const pattern = literalOf(args[1]);
        if (typeof pattern !== "string" || !PATTERN.test(pattern)) fault();
      } else if (op === "lookup") {
        const keys = args[1];
        if (!isNode(keys) || keys.op !== "list" || typeof literalOf(args[2]) !== "string") fault();
        const mode = literalOf(args[3]);
        if (mode !== "exact" && mode !== "nearest" && mode !== "range") fault();
      }
    }
    for (const arg of args) visit(arg, depth + 1, op === "map");
  };

  const exponent = (value: Json) => {
    const n = literalOf(value);
    if (typeof n !== "number" || !Number.isSafeInteger(n) || n < 0) fault();
    else if (n > LIMIT_POW) fault("limitPow");
  };

  const literal = (args: Json[]): void => {
    const [value, dimension] = args;
    if (args.length === 2) {
      if (typeof value !== "number" || !Number.isFinite(value) || !isObject(dimension)) return fault();
      for (const base of names(dimension)) {
        const n = dimension[base];
        if (!BASE_UNITS.includes(base) || !Number.isInteger(n) || n === 0) fault();
        else if (Math.abs(n as number) > LIMIT_EXPONENT) fault("limitExponent");
      }
      return;
    }
    if (args.length !== 1) return fault();
    if (typeof value === "string") {
      report.cost += Math.floor(codePoints(value) / 64);
      if (!isNfc(value)) fault("notNfc");
      return;
    }
    if (typeof value === "boolean" || Number.isSafeInteger(value)) return;
    if (!isObject(value) || names(value).length !== 2 || typeof value.enum !== "string" || typeof value.member !== "string") return fault();
    if (bound.includes(value.enum) || !scope.enums.get(value.enum)?.has(value.member)) fault();
  };

  const reference = (args: Json[]): void => {
    if (args.length === 0 || !args.every(isName)) return fault();
    const name = args[0] as string;
    if (bound.includes(name)) return;
    const info = scope.name(name);
    if (!info || scope.enums.has(name)) return fault();
    if (info.kind === "datum" || info.kind === "context") report.release = Math.max(report.release, 1);
    if (args.length === 1 || info.kind === "context") return;
    // A layer or profile set input takes fields from the release that adds it.
    if (info.kind === "input" && info.type.k === "unknown") return;
    fault();
  };

  visit(root, 1, false);
  return report;
}

export function member(value: Json | undefined, name: string): Json | undefined {
  return isObject(value) && has(value, name) ? value[name] : undefined;
}
