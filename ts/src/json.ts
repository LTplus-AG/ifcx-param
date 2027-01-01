// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// JSON as the specification needs it: a reader that keeps duplicate member names, nesting depth and
// lone surrogates visible, and the RFC 8785 writer behind every hash (spec/hashes-records.md, Preimages).

export type Json = null | boolean | number | string | Json[] | JsonObject;
export interface JsonObject {
  [name: string]: Json;
}

/** An object without a prototype, so that `__proto__` and `constructor` are ordinary names. */
export function object(members: Record<string, Json> = {}): JsonObject {
  const made = Object.create(null) as JsonObject;
  for (const name of Object.keys(members)) made[name] = members[name]!;
  return made;
}

export function isObject(value: Json | undefined): value is JsonObject {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

/** Order by UTF-16 code units, which is how JavaScript compares strings. */
export function byCodeUnit(a: string, b: string): number {
  return a < b ? -1 : a > b ? 1 : 0;
}

/** Member names in UTF-16 code unit order. JavaScript's own order moves integer-like names to the front. */
export function names(value: object): string[] {
  return Object.keys(value).sort(byCodeUnit);
}

export function has(value: object, name: string): boolean {
  return Object.prototype.hasOwnProperty.call(value, name);
}

/** One reference token of an RFC 6901 JSON Pointer, with its `/`. */
export function token(name: string | number): string {
  return "/" + String(name).replaceAll("~", "~0").replaceAll("/", "~1");
}

export type JsonFault = "syntax" | "depth" | "surrogate";

export class JsonError extends Error {
  readonly fault: JsonFault;
  readonly at: number;
  constructor(fault: JsonFault, at: number, message: string) {
    super(`${message} at ${at}`);
    this.fault = fault;
    this.at = at;
  }
}

export interface ParseOptions {
  /** The deepest nesting of arrays and objects taken; one more is a `depth` fault. */
  maxDepth?: number;
  /** Called with the pointer of the second and each later member of one name in one object. */
  onDuplicate?: (pointer: string) => void;
}

const LONE_SURROGATE = /[\ud800-\udbff](?![\udc00-\udfff])|(?<![\ud800-\udbff])[\udc00-\udfff]/;

export function hasLoneSurrogate(text: string): boolean {
  return LONE_SURROGATE.test(text);
}

const ESCAPES: Record<string, string> = {
  '"': '"', "\\": "\\", "/": "/", b: "\b", f: "\f", n: "\n", r: "\r", t: "\t",
};
const NUMBER = /-?(?:0|[1-9][0-9]*)(?:\.[0-9]+)?(?:[eE][+-]?[0-9]+)?/y;
// eslint-disable-next-line no-control-regex
const PLAIN = /[^"\\\u0000-\u001f]*/y;

/** Parses JSON text (RFC 8259). A number past binary64 reads as an infinity, which the caller judges. */
export function parseJson(text: string, options: ParseOptions = {}): Json {
  const maxDepth = options.maxDepth ?? 5000;
  const { onDuplicate } = options;
  const path: (string | number)[] = [];
  let at = 0;

  const fail = (message: string): never => {
    throw new JsonError("syntax", at, message);
  };
  const space = () => {
    for (;;) {
      const c = text.charCodeAt(at);
      if (c !== 0x20 && c !== 0x0a && c !== 0x0d && c !== 0x09) return;
      at++;
    }
  };
  const word = <T extends Json>(name: string, value: T): T => {
    if (!text.startsWith(name, at)) fail("unexpected character");
    at += name.length;
    return value;
  };
  const string = (): string => {
    const start = at;
    at++;
    let out = "";
    for (;;) {
      PLAIN.lastIndex = at;
      const run = PLAIN.exec(text)![0];
      out += run;
      at += run.length;
      const c = text[at];
      if (c === '"') break;
      if (c !== "\\") fail("unterminated string or control character");
      const e = text[at + 1] ?? "";
      if (e === "u") {
        const hex = text.slice(at + 2, at + 6);
        if (!/^[0-9a-fA-F]{4}$/.test(hex)) fail("bad escape");
        out += String.fromCharCode(parseInt(hex, 16));
        at += 6;
      } else {
        if (!has(ESCAPES, e)) fail("bad escape");
        out += ESCAPES[e]!;
        at += 2;
      }
    }
    at++;
    if (hasLoneSurrogate(out)) throw new JsonError("surrogate", start, "lone surrogate");
    return out;
  };
  const value = (depth: number): Json => {
    space();
    const c = text[at];
    switch (c) {
      case "{": {
        if (depth >= maxDepth) throw new JsonError("depth", at, "nested too deep");
        at++;
        const made = object();
        space();
        if (text[at] === "}") {
          at++;
          return made;
        }
        for (;;) {
          space();
          if (text[at] !== '"') fail("expected a member name");
          const name = string();
          path.push(name);
          if (onDuplicate && name in made) onDuplicate(path.map(token).join(""));
          space();
          if (text[at] !== ":") fail("expected ':'");
          at++;
          made[name] = value(depth + 1);
          path.pop();
          space();
          if (text[at] === ",") {
            at++;
            continue;
          }
          if (text[at] !== "}") fail("expected ',' or '}'");
          at++;
          return made;
        }
      }
      case "[": {
        if (depth >= maxDepth) throw new JsonError("depth", at, "nested too deep");
        at++;
        const made: Json[] = [];
        space();
        if (text[at] === "]") {
          at++;
          return made;
        }
        for (;;) {
          path.push(made.length);
          made.push(value(depth + 1));
          path.pop();
          space();
          if (text[at] === ",") {
            at++;
            continue;
          }
          if (text[at] !== "]") fail("expected ',' or ']'");
          at++;
          return made;
        }
      }
      case '"':
        return string();
      case "t":
        return word("true", true);
      case "f":
        return word("false", false);
      case "n":
        return word("null", null);
      default: {
        NUMBER.lastIndex = at;
        const lexeme = NUMBER.exec(text)?.[0] ?? fail("unexpected character");
        at += lexeme.length;
        // Correctly rounded, ties to even, as ECMAScript requires of Number().
        return Number(lexeme);
      }
    }
  };

  const parsed = value(0);
  space();
  if (at !== text.length) fail("text after the value");
  return parsed;
}

/**
 * The RFC 8785 form: ECMAScript's shortest numbers, member names by UTF-16 code units, minimal
 * escapes. `JSON.stringify` of one string or finite number is exactly the RFC's rule for it.
 */
export function canonical(value: Json): string {
  const out: string[] = [];
  write(value, out);
  return out.join("");
}

function write(value: Json, out: string[]): void {
  if (value === null || typeof value === "boolean") {
    out.push(String(value));
  } else if (typeof value === "number") {
    if (!Number.isFinite(value)) throw new RangeError("a preimage holds no value that is not finite");
    out.push(String(value));
  } else if (typeof value === "string") {
    out.push(JSON.stringify(value));
  } else if (Array.isArray(value)) {
    out.push("[");
    for (let i = 0; i < value.length; i++) {
      if (i > 0) out.push(",");
      write(value[i]!, out);
    }
    out.push("]");
  } else {
    let first = true;
    out.push("{");
    for (const name of names(value)) {
      if (!first) out.push(",");
      first = false;
      out.push(JSON.stringify(name), ":");
      write(value[name]!, out);
    }
    out.push("}");
  }
}

export function equalJson(a: Json | undefined, b: Json | undefined): boolean {
  if (a === undefined || b === undefined) return a === b;
  return a === b || canonical(a) === canonical(b);
}

/** A string as it is, and anything else, where the schemas want a string, as the empty one. */
export const textOf = (value: Json | undefined): string => (typeof value === "string" ? value : "");
