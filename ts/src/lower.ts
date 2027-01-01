// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// Expression text and JSON values to the canonical AST (spec/grammar-and-lowering.md).
//
// The text is read by an operator-precedence parser with stacks of its own, so that nested
// parentheses, which add no node and are not limited, cannot exhaust the call stack.

import { digitCount, parseDecimal, toDouble } from "./exact.ts";
import { has, hasLoneSurrogate, isObject, object, type Json, type JsonObject } from "./json.ts";
import type { Scope } from "./scope.ts";
import { convert, isNamedUnit, LIMIT_DIGITS, parseUnit } from "./units.ts";

/** A load error of an expression, by its registry code. */
export class LoadFault extends Error {
  readonly code: string;
  constructor(code: string, message: string) {
    super(message);
    this.code = code;
  }
}

const refuse = (message: string): never => {
  throw new LoadFault("load", message);
};

export const LIMIT_AST_DEPTH = 256;
export const MAX_INTEGER = 9007199254740991;

export function node(op: string, args: Json[]): JsonObject {
  return object({ op, args });
}

export interface AstNode extends JsonObject {
  op: string;
  args: Json[];
}

/** An object with `op` and `args` is an AST node wherever it stands. */
export function isNode(value: Json | undefined): value is AstNode {
  return isObject(value) && has(value, "op") && has(value, "args");
}

interface Token {
  kind: "numeral" | "name" | "string" | "symbol" | "end";
  text: string;
  /** The decoded value of a string. */
  value?: string;
  start: number;
  end: number;
}

const TOKEN =
  /(?<space>[ \t\n\r]+)|(?<numeral>[0-9]+(?:\.[0-9]+)?)|(?<name>[A-Za-z_][A-Za-z0-9_]*)|(?<string>"(?:[^"\\\u0000-\u001f]|\\(?:["\\/bfnrt]|u[0-9A-Fa-f]{4}))*")|(?<symbol>=>|\|\||&&|==|!=|<=|>=|[<>+\-*/!()[\],.])/y;

function tokenize(text: string): Token[] {
  if (hasLoneSurrogate(text)) refuse("lone surrogate");
  const tokens: Token[] = [];
  let at = 0;
  while (at < text.length) {
    TOKEN.lastIndex = at;
    const match = TOKEN.exec(text) ?? refuse(`no token at ${at}`);
    const end = at + match[0].length;
    const groups = match.groups!;
    if (groups.space === undefined) {
      const kind = groups.numeral !== undefined ? "numeral" : groups.name !== undefined ? "name" : groups.string !== undefined ? "string" : "symbol";
      const token: Token = { kind, text: match[0], start: at, end };
      if (kind === "string") {
        const value = JSON.parse(match[0]) as string;
        if (hasLoneSurrogate(value)) refuse("lone surrogate");
        token.value = value.normalize("NFC");
      }
      tokens.push(token);
    }
    at = end;
  }
  tokens.push({ kind: "end", text: "", start: at, end: at });
  return tokens;
}

const BINARY: Record<string, number> = {
  "||": 2, "&&": 3, "==": 4, "!=": 4, "<": 5, ">": 5, "<=": 5, ">=": 5, "+": 6, "-": 6, "*": 7, "/": 7,
};
const PREFIX = 8;
const LAMBDA = 1;

type Pending = { op: string; precedence: number; variable?: string };
interface Frame {
  close: ")" | "]" | "end";
  /** The call's name, `list`, or nothing for a grouping parenthesis and the whole text. */
  make: string | undefined;
  args: Json[];
  operators: Pending[];
  operands: Json[];
}

/** Lowers the text after the `=`. The caller checks the node against its scope. */
export function parseExpression(text: string, scope: Scope): JsonObject {
  const tokens = tokenize(text);
  const depths = new WeakMap<object, number>();
  const bound: string[] = [];
  const frames: Frame[] = [];
  const open = (close: Frame["close"], make?: string) => frames.push({ close, make, args: [], operators: [], operands: [] });
  const made = (op: string, args: Json[]): JsonObject => {
    let depth = 0;
    for (const arg of args) if (typeof arg === "object" && arg !== null) depth = Math.max(depth, depths.get(arg) ?? 0);
    if (depth + 1 > LIMIT_AST_DEPTH) throw new LoadFault("limitAstDepth", "expression nested too deep");
    const value = node(op, args);
    depths.set(value, depth + 1);
    return value;
  };
  const literal = (...args: Json[]) => made("lit", args);

  let at = 0;
  const next = (ahead = 0): Token => tokens[Math.min(at + ahead, tokens.length - 1)]!;
  const isSymbol = (token: Token, text: string) => token.kind === "symbol" && token.text === text;
  const glued = (i: number) => tokens[i - 1]!.end === tokens[i]!.start;

  /** The token index after a unit name at `i`, or nothing. A name before `(` is a call. */
  const unitName = (i: number): boolean => {
    const token = tokens[i];
    return token !== undefined && token.kind === "name" && isNamedUnit(token.text) && !isSymbol(tokens[i + 1]!, "(");
  };
  const unitPart = (i: number): number | undefined => {
    const first = tokens[i]!;
    if (!(isSymbol(first, ".") || isSymbol(first, "/")) || !glued(i) || !glued(i + 1)) return undefined;
    if (unitName(i + 1)) return i + 2;
    if (!isSymbol(first, "/") || !isSymbol(tokens[i + 1]!, "(")) return undefined;
    for (let j = i + 2; ; j += 2) {
      if (!glued(j) || !unitName(j) || !glued(j + 1)) return undefined;
      if (isSymbol(tokens[j + 1]!, ")")) return j + 2;
      if (!isSymbol(tokens[j + 1]!, ".")) return undefined;
    }
  };
  const number = (negative: boolean): JsonObject => {
    const numeral = next().text;
    at++;
    if (/^0[0-9]/.test(numeral)) refuse("leading zero");
    if (digitCount(numeral) > LIMIT_DIGITS) throw new LoadFault("limitDigits", "too many digits");
    const signed = (negative ? "-" : "") + numeral;
    if (unitName(at)) {
      const from = next().start;
      let end = at + 1;
      for (let part = unitPart(end); part !== undefined; part = unitPart(end)) end = part;
      const unit = parseUnit(text.slice(from, tokens[end - 1]!.end));
      at = end;
      if (typeof unit === "string") throw new LoadFault(unit, "not a unit");
      const si = convert(signed, unit);
      if (typeof si === "string") throw new LoadFault(si, "the literal has no finite value");
      return literal(si, object(unit.dimension));
    }
    if (!numeral.includes(".")) {
      const value = BigInt(signed);
      if (value > BigInt(MAX_INTEGER) || value < -BigInt(MAX_INTEGER)) refuse("integer out of range");
      return literal(Number(value));
    }
    const value = toDouble(parseDecimal(signed)!);
    if (!Number.isFinite(value)) refuse("past the largest binary64");
    return literal(value, object());
  };

  const field = (): string => {
    at++;
    const token = next();
    if (token.kind !== "name" || token.text === "true" || token.text === "false") refuse("expected a field name");
    at++;
    return token.text;
  };
  /** A name that is no call: a lambda variable, an enum member or a path. */
  const named = (): JsonObject => {
    const name = next().text;
    at++;
    if (!bound.includes(name)) {
      const members = scope.enums.get(name);
      if (members) {
        if (!isSymbol(next(), ".")) refuse(`${name} is an enum`);
        const member = field();
        if (!members.has(member)) refuse(`${member} is no member of ${name}`);
        return literal(object({ enum: name, member }));
      }
      if (!scope.name(name)) refuse(`${name} is not declared`);
    }
    const path = [name];
    while (isSymbol(next(), ".")) path.push(field());
    return made("ref", path);
  };

  const reduce = (frame: Frame, precedence: number) => {
    while (frame.operators.length > 0 && frame.operators[frame.operators.length - 1]!.precedence >= precedence) {
      const { op, variable } = frame.operators.pop()!;
      const right = frame.operands.pop()!;
      if (variable !== undefined) {
        bound.pop();
        frame.operands.push(made("lambda", [variable, right]));
      } else if (op === "neg" || op === "!") frame.operands.push(made(op, [right]));
      else frame.operands.push(made(op, [frame.operands.pop()!, right]));
    }
  };
  const finish = (frame: Frame): Json => {
    reduce(frame, 0);
    return frame.operands.pop()!;
  };

  open("end");
  let wantOperand = true;
  /** Whether a whole `Expr` may start here, which a lambda needs. */
  let atStart = true;
  for (;;) {
    const frame = frames[frames.length - 1]!;
    const token = next();
    if (wantOperand) {
      const started = atStart;
      atStart = false;
      let operand: JsonObject;
      if (token.kind === "numeral") operand = number(false);
      else if (isSymbol(token, "-") || isSymbol(token, "!")) {
        at++;
        if (token.text === "-" && next().kind === "numeral") operand = number(true);
        else {
          frame.operators.push({ op: token.text === "-" ? "neg" : "!", precedence: PREFIX });
          if (frame.operators.length > LIMIT_AST_DEPTH * 2) throw new LoadFault("limitAstDepth", "expression nested too deep");
          continue;
        }
      } else if (token.kind === "string") {
        at++;
        operand = literal(token.value!);
      } else if (token.kind === "name") {
        if (isSymbol(next(1), "=>")) {
          if (!started || token.text === "true" || token.text === "false") refuse("no lambda here");
          at += 2;
          bound.push(token.text);
          frame.operators.push({ op: "lambda", precedence: LAMBDA, variable: token.text });
          if (bound.length > LIMIT_AST_DEPTH) throw new LoadFault("limitAstDepth", "expression nested too deep");
          atStart = true;
          continue;
        }
        if (token.text === "true" || token.text === "false") {
          at++;
          operand = literal(token.text === "true");
        } else if (isSymbol(next(1), "(")) {
          at += 2;
          if (!CALLABLE.has(token.text)) refuse(`${token.text} is no builtin`);
          open(")", token.text);
          if (isSymbol(next(), ")")) {
            at++;
            frames.pop();
            operand = made(token.text, []);
          } else {
            atStart = true;
            continue;
          }
        } else operand = named();
      } else if (isSymbol(token, "(")) {
        at++;
        open(")");
        atStart = true;
        continue;
      } else if (isSymbol(token, "[")) {
        at++;
        open("]", "list");
        if (isSymbol(next(), "]")) {
          at++;
          frames.pop();
          operand = made("list", []);
        } else {
          atStart = true;
          continue;
        }
      } else operand = refuse("expected an operand");
      while (isSymbol(next(), ".")) operand = made("get", [operand, field()]);
      frame.operands.push(operand);
      wantOperand = false;
      continue;
    }
    if (token.kind === "symbol" && token.text in BINARY) {
      at++;
      const precedence = BINARY[token.text]!;
      reduce(frame, precedence);
      frame.operators.push({ op: token.text, precedence });
      wantOperand = true;
      continue;
    }
    if (isSymbol(token, ",") && frame.make !== undefined) {
      at++;
      frame.args.push(finish(frame));
      wantOperand = true;
      atStart = true;
      continue;
    }
    if (frame.close === "end") {
      if (token.kind !== "end") refuse(`tokens left over at ${token.start}`);
      return finish(frame) as JsonObject;
    }
    if (!isSymbol(token, frame.close)) refuse("unbalanced bracket");
    at++;
    frames.pop();
    let value = finish(frame);
    if (frame.make !== undefined) value = made(frame.make, [...frame.args, value]);
    while (isSymbol(next(), ".")) value = made("get", [value, field()]);
    frames[frames.length - 1]!.operands.push(value);
  }
}

/** The names a call may have, each with its release as a minor version. */
export const BUILTINS: ReadonlyMap<string, number> = new Map([
  ...["if", "min", "max", "abs", "floor", "ceil", "round", "roundTo", "approx", "sqrt", "pow", "div", "mod", "sin", "cos",
    "tan", "atan2", "isSet", "lookup", "concat", "format"].map((name) => [name, 0] as const),
  ...["isBound", "switch", "len", "at", "sum", "flatten"].map((name) => [name, 1] as const),
  ...["range", "map", "length", "pointAt", "tangentAt", "frameAt", "offsetPath"].map((name) => [name, 2] as const),
]);
const CALLABLE: ReadonlySet<string> = new Set(BUILTINS.keys());

export function isQuantityLiteral(value: Json | undefined): value is JsonObject {
  return isObject(value) && has(value, "q") && has(value, "u") && Object.keys(value).length === 2;
}

/** The SI double and dimension of `{q, u}`, or the code of its load error. */
export function readQuantity(value: JsonObject): { si: number; dimension: Readonly<Record<string, number>>; unit: string } | string {
  if (typeof value.q !== "string" || typeof value.u !== "string") return "load";
  const unit = parseUnit(value.u);
  if (typeof unit === "string") return unit;
  const si = convert(value.q, unit);
  return typeof si === "string" ? si : { si, dimension: unit.dimension, unit: value.u };
}

/** An expression value of a source document to its AST node, not yet checked against the scope. */
export function lowerValue(value: Json, scope: Scope, depth = 1): JsonObject {
  if (depth > LIMIT_AST_DEPTH) throw new LoadFault("limitAstDepth", "lists nest too deep");
  if (value === null) return refuse("null is no expression");
  if (typeof value === "boolean") return node("lit", [value]);
  if (typeof value === "number") {
    if (!Number.isFinite(value)) refuse("a number past binary64");
    return Number.isSafeInteger(value) ? node("lit", [value + 0]) : node("lit", [value, object()]);
  }
  if (typeof value === "string") {
    if (value.startsWith("=")) return parseExpression(value.slice(1), scope);
    return node("lit", [value.normalize("NFC")]);
  }
  if (Array.isArray(value)) return node("list", value.map((item) => lowerValue(item, scope, depth + 1)));
  if (isNode(value)) return normalizeNode(value) as JsonObject;
  if (isQuantityLiteral(value)) {
    const read = readQuantity(value);
    if (typeof read === "string") throw new LoadFault(read, "not a quantity literal");
    return node("lit", [read.si, object(read.dimension)]);
  }
  if (has(value, "enum") && has(value, "member") && Object.keys(value).length === 2) return node("lit", [value]);
  return refuse("an object that is no expression");
}

/** Lowering writes every string in NFC, those of an AST node in a source document included. */
function normalizeNode(value: Json): Json {
  if (typeof value === "string") return value.normalize("NFC");
  if (Array.isArray(value)) return value.map(normalizeNode);
  if (!isObject(value)) return value;
  const made = object();
  for (const name of Object.keys(value)) made[name] = normalizeNode(value[name]!);
  return made;
}
