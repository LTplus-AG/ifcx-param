// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// The part of JSON Schema 2020-12 the published wire schemas use (spec/wire-schemas.md). A keyword
// outside that part stops the evaluator when it loads a schema, so a later schema cannot pass
// unchecked.

import { readFileSync } from "node:fs";
import { equalJson, isObject, names, parseJson, type Json, type JsonObject } from "./json.ts";
import { codePoints } from "./check-ast.ts";
import { ALL_KINDS, anyLiteralFault, SCALAR_KINDS, step, type LiteralKind } from "./literal.ts";

const KNOWN = new Set([
  "$schema", "$id", "$defs", "$ref", "title", "description", "type", "enum", "const", "pattern", "minimum", "maximum",
  "exclusiveMinimum", "minLength", "minItems", "maxItems", "uniqueItems", "items", "prefixItems", "minProperties",
  "maxProperties", "required", "properties", "additionalProperties", "unevaluatedProperties", "propertyNames",
  "dependentRequired", "allOf", "anyOf", "oneOf", "not", "if", "then", "else",
]);
const MAPS = new Set(["properties", "$defs"]);
const LISTS = new Set(["allOf", "anyOf", "oneOf", "prefixItems"]);
const NESTED = new Set(["items", "additionalProperties", "unevaluatedProperties", "propertyNames", "not", "if", "then", "else"]);

const schemas = new Map<string, JsonObject>();
const patterns = new Map<string, RegExp>();

function check(schema: Json): void {
  if (!isObject(schema)) return;
  for (const word of names(schema)) {
    if (!KNOWN.has(word)) throw new Error(`the schema keyword ${word} is not implemented`);
    const value = schema[word]!;
    if (MAPS.has(word)) for (const name of names(value as JsonObject)) check((value as JsonObject)[name]!);
    else if (LISTS.has(word)) (value as Json[]).forEach(check);
    else if (NESTED.has(word)) check(value);
  }
}

for (const name of ["common", "document", "package", "definition-source", "definition-canonical", "record"]) {
  const schema = parseJson(readFileSync(new URL(`../../spec/schemas/${name}-1.schema.json`, import.meta.url), "utf8")) as JsonObject;
  check(schema);
  schemas.set(schema.$id as string, schema);
}

/** The unions of literals: an object that is none is read as one (spec/evaluation.md, Literals that are objects). */
const LITERALS = new Map<Json, readonly LiteralKind[]>(
  Object.entries({ scalarLiteral: SCALAR_KINDS, typedLiteral: ALL_KINDS, cell: ALL_KINDS }).map(([name, kinds]) => [
    (schemas.get("urn:ifcx-param:schema:common:1")!.$defs as JsonObject)[name]!, kinds,
  ]),
);

interface Result {
  errors: string[];
  /** The members some keyword has looked at. */
  seen: Set<string>;
}

function resolve(reference: string, root: JsonObject): [Json, JsonObject] {
  const hash = reference.indexOf("#");
  const base = hash < 0 ? reference : reference.slice(0, hash);
  const document = base === "" ? root : schemas.get(base)!;
  let found: Json = document;
  if (hash >= 0) for (const part of reference.slice(hash + 1).split("/").slice(1)) found = (found as JsonObject)[part]!;
  return [found, document];
}

function typeOf(value: Json): string {
  return value === null ? "null" : Array.isArray(value) ? "array" : typeof value;
}

function validate(schema: Json, root: JsonObject, value: Json, path: string): Result {
  const result: Result = { errors: [], seen: new Set() };
  if (schema === true) return result;
  if (schema === false) return { errors: [path], seen: result.seen };
  const s = schema as JsonObject;
  const fail = (at = path) => void result.errors.push(at);
  const apply = (part: Json, at: JsonObject = root) => {
    const inner = validate(part, at, value, path);
    result.errors.push(...inner.errors);
    for (const name of inner.seen) result.seen.add(name);
  };
  const passes = (part: Json): boolean => {
    const inner = validate(part, root, value, path);
    if (inner.errors.length > 0) return false;
    for (const name of inner.seen) result.seen.add(name);
    return true;
  };
  if (s.$ref !== undefined) {
    const [part, document] = resolve(s.$ref as string, root);
    apply(part, document);
  }
  if (s.type !== undefined) {
    const is = typeOf(value);
    if (s.type === "integer" ? !(is === "number" && Number.isInteger(value)) : s.type !== is) {
      fail();
      return result;
    }
  }
  if (s.enum !== undefined && !(s.enum as Json[]).some((item) => equalJson(item, value))) fail();
  if (s.const !== undefined && !equalJson(s.const, value)) fail();
  if (typeof value === "string") {
    if (s.pattern !== undefined) {
      const text = s.pattern as string;
      if (!patterns.has(text)) patterns.set(text, new RegExp(text, "u"));
      if (!patterns.get(text)!.test(value)) fail();
    }
    if (s.minLength !== undefined && codePoints(value) < (s.minLength as number)) fail();
  }
  if (typeof value === "number") {
    if (s.minimum !== undefined && value < (s.minimum as number)) fail();
    if (s.maximum !== undefined && value > (s.maximum as number)) fail();
    if (s.exclusiveMinimum !== undefined && value <= (s.exclusiveMinimum as number)) fail();
  }
  if (Array.isArray(value)) {
    if (s.minItems !== undefined && value.length < (s.minItems as number)) fail();
    if (s.maxItems !== undefined && value.length > (s.maxItems as number)) fail();
    if (s.uniqueItems === true && value.some((item, i) => value.slice(0, i).some((other) => equalJson(item, other)))) fail();
    const prefix = (s.prefixItems as Json[] | undefined) ?? [];
    value.forEach((item, i) => {
      const part = i < prefix.length ? prefix[i] : s.items;
      if (part !== undefined) result.errors.push(...validate(part, root, item, path + step(i)).errors);
    });
  }
  if (isObject(value)) {
    const own = names(value);
    if (s.minProperties !== undefined && own.length < (s.minProperties as number)) fail();
    if (s.maxProperties !== undefined && own.length > (s.maxProperties as number)) fail();
    for (const name of (s.required as string[] | undefined) ?? []) if (!Object.hasOwn(value, name)) fail(path + step(name));
    if (s.dependentRequired !== undefined) {
      const dependent = s.dependentRequired as JsonObject;
      for (const name of names(dependent)) {
        if (Object.hasOwn(value, name)) for (const other of dependent[name] as string[]) if (!Object.hasOwn(value, other)) fail(path + step(other));
      }
    }
    const properties = s.properties as JsonObject | undefined;
    for (const name of own) {
      if (s.propertyNames !== undefined && validate(s.propertyNames, root, name, "").errors.length > 0) fail(path + step(name));
      const listed = properties !== undefined && Object.hasOwn(properties, name);
      const part = listed ? properties[name] : s.additionalProperties;
      if (part === undefined) continue;
      result.seen.add(name);
      result.errors.push(...validate(part, root, value[name]!, path + step(name)).errors);
    }
  }
  for (const part of (s.allOf as Json[] | undefined) ?? []) apply(part);
  for (const word of ["anyOf", "oneOf"]) {
    const parts = s[word] as Json[] | undefined;
    if (!parts) continue;
    const held = parts.filter(passes);
    if (held.length === 0 && isObject(value) && LITERALS.has(s)) fail(path + (anyLiteralFault(value, LITERALS.get(s)!) ?? ""));
    else if (held.length === 0) {
      // The branch that gets furthest into the value says best what is wrong.
      const tried = parts.map((part) => validate(part, root, value, path).errors[0]!);
      fail(tried.reduce((best, at) => (at.length > best.length ? at : best), path));
    } else if (word === "oneOf" && held.length > 1) fail();
  }
  if (s.not !== undefined && validate(s.not, root, value, path).errors.length === 0) fail();
  if (s.if !== undefined) {
    const part = passes(s.if) ? s.then : s.else;
    if (part !== undefined) apply(part);
  }
  if (s.unevaluatedProperties !== undefined && isObject(value)) {
    for (const name of names(value)) {
      if (result.seen.has(name)) continue;
      result.seen.add(name);
      result.errors.push(...validate(s.unevaluatedProperties, root, value[name]!, path + step(name)).errors);
    }
  }
  return result;
}

/** The pointers at which a value fails a published schema. */
export function schemaFailures(name: "document" | "record", value: Json): string[] {
  const root = schemas.get(`urn:ifcx-param:schema:${name}:1`)!;
  return validate(root, root, value, "").errors;
}
