// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// A source definition to its canonical form (docs/spec-sketch.md, Lowering and Member kinds).

import { has, isObject, names, object, type Json, type JsonObject } from "./json.ts";
import { isId, step, type Report } from "./literal.ts";
import { isNode, LoadFault, lowerValue, node } from "./lower.ts";
import { Scope, type NameInfo } from "./scope.ts";
import { declaredType } from "./literal.ts";
import { readColumns } from "./table.ts";

/** The enums of a document, member objects and bare ids alike. */
export function readEnums(value: Json | undefined): Map<string, ReadonlySet<string>> {
  const made = new Map<string, ReadonlySet<string>>();
  if (!isObject(value)) return made;
  for (const name of names(value)) {
    const members = value[name];
    if (!Array.isArray(members)) continue;
    made.set(name, new Set(members.map((member) => (isObject(member) ? member.id : member)).filter(isId)));
  }
  return made;
}

/** What each name of the shared namespace stands for. */
export function readScope(doc: JsonObject, tables?: ReadonlyMap<string, NameInfo>): Scope {
  const known = new Map<string, NameInfo>();
  const part = (name: string): JsonObject => (isObject(doc[name]) ? (doc[name] as JsonObject) : object());
  for (const id of names(part("context"))) known.set(id, { kind: "context" });
  for (const id of names(part("datums"))) known.set(id, { kind: "datum" });
  for (const id of names(part("tables"))) {
    const table = part("tables")[id];
    const columns = isObject(table) ? readColumns(table.columns) : new Map();
    const keys = isObject(table) && Array.isArray(table.keys) ? (table.keys.filter((key) => typeof key === "string") as string[]) : [];
    known.set(id, tables?.get(id) ?? { kind: "table", table: { catalog: isObject(table) && has(table, "catalog"), keys, columns } });
  }
  for (const id of names(part("derived"))) {
    const derived = part("derived")[id];
    known.set(id, { kind: "derived", type: declaredType(isObject(derived) ? derived.type : undefined) });
  }
  for (const id of names(part("inputs"))) {
    const input = part("inputs")[id];
    known.set(id, { kind: "input", type: declaredType(isObject(input) ? input.type : undefined) });
  }
  return new Scope(known, readEnums(doc.enums));
}

/** The member kinds of an op: everything that is not listed is an expression. */
const STRUCTURAL = new Set([
  "id", "op", "of", "ref", "slot", "shared", "emit", "index", "keyKind", "part", "kind", "class", "style", "closed", "max",
  "label", "description", "context",
]);
const FRAME = ["origin", "axis", "refDirection"];

function normalize(value: Json): Json {
  if (typeof value === "string") return value.normalize("NFC");
  if (Array.isArray(value)) return value.map(normalize);
  if (!isObject(value)) return value;
  const made = object();
  for (const name of names(value)) made[name] = normalize(value[name]!);
  return made;
}

/** Lowers every expression. A position that does not lower is reported and listed in `broken`. */
export function lowerDocument(source: JsonObject, report: Report, broken: Set<string>): JsonObject {
  const doc = normalize(source) as JsonObject;
  const root = readScope(doc);
  const at = (holder: JsonObject, name: string, path: string, scope: Scope): void => {
    if (!has(holder, name)) return;
    const where = path + step(name);
    try {
      holder[name] = lowerValue(holder[name]!, scope);
    } catch (error) {
      if (!(error instanceof LoadFault)) throw error;
      report(where, error.code);
      broken.add(where);
      holder[name] = node("lit", [false]);
    }
  };
  const each = (value: Json | undefined, path: string, visit: (item: JsonObject, path: string, name: string) => void): void => {
    if (Array.isArray(value)) value.forEach((item, i) => isObject(item) && visit(item, path + step(i), String(i)));
    else if (isObject(value)) for (const name of names(value)) if (isObject(value[name])) visit(value[name] as JsonObject, path + step(name), name);
  };
  const frame = (holder: JsonObject, name: string, path: string, scope: Scope): void => {
    const value = holder[name];
    if (value === undefined) return;
    if (!isObject(value) || isNode(value)) return at(holder, name, path, scope);
    for (const member of FRAME) at(value, member, path + step(name), scope);
    const rotate = value.rotate;
    if (isObject(rotate) && !isNode(rotate)) for (const member of ["axis", "angle"]) at(rotate, member, path + step(name) + "/rotate", scope);
    else at(value, "rotate", path + step(name), scope);
  };
  const ops = (value: Json | undefined, path: string, scope: Scope): void => {
    if (Array.isArray(value)) value.forEach((item, i) => isObject(item) && op(item, path + step(i), scope));
    else if (isObject(value)) op(value, path, scope);
  };
  const expressions = (holder: Json | undefined, path: string, scope: Scope): void => {
    if (isObject(holder)) for (const name of names(holder)) at(holder, name, path, scope);
  };
  const op = (value: JsonObject, path: string, scope: Scope): void => {
    const inner = value.op === "repeat" && typeof value.index === "string" && !scope.name(value.index) ? scope.withIndex(value.index) : scope;
    for (const name of names(value)) {
      if (STRUCTURAL.has(name)) continue;
      const member = value[name];
      if (name === "at") frame(value, name, path, scope);
      else if (name === "body") ops(member, path + "/body", inner);
      else if (name === "profile") ops(member, path + "/profile", scope);
      else if (name === "ops") ops(member, path + "/ops", scope);
      else if (name === "cases") {
        if (isObject(member)) for (const key of names(member)) ops(member[key], path + "/cases" + step(key), scope);
      } else if (name === "representations") entries(member, path + "/representations", scope);
      else if (name === "values" || name === "ifc") expressions(member, path + step(name), scope);
      else if (name === "properties") properties(member, path + "/properties", scope);
      else if (name === "plane" && isObject(member) && !isNode(member)) expressions(member, path + "/plane", scope);
      else at(value, name, path, name === "key" ? inner : scope);
    }
  };
  const entries = (value: Json | undefined, path: string, scope: Scope): void =>
    each(value, path, (entry, where) => {
      at(entry, "when", where, scope);
      ops(entry.ops, where + "/ops", scope);
    });
  /** A property or an optional port member, bare or as an object with `expr`. */
  const optional = (holder: JsonObject, name: string, path: string, scope: Scope, members: readonly string[]): void => {
    const value = holder[name];
    if (isObject(value) && !isNode(value) && members.some((member) => has(value, member))) {
      at(value, "expr", path + step(name), scope);
      at(value, "when", path + step(name), scope);
    } else at(holder, name, path, scope);
  };
  const properties = (value: Json | undefined, path: string, scope: Scope): void => {
    if (isObject(value)) for (const name of names(value)) optional(value, name, path, scope, ["expr", "when", "displayUnit", "ifcProperty"]);
  };

  if (isObject(doc.enums)) {
    for (const name of names(doc.enums)) {
      const members = doc.enums[name];
      if (Array.isArray(members)) doc.enums[name] = members.map((member) => (typeof member === "string" ? object({ id: member }) : member));
    }
  }
  each(doc.inputs, "/inputs", (input, path) => {
    if (isObject(input.ui)) for (const name of ["enabled", "visible"]) at(input.ui, name, path + "/ui", root);
  });
  each(doc.derived, "/derived", (derived, path) => at(derived, "expr", path, root));
  each(doc.checks, "/checks", (check, path) => at(check, "expr", path, root));
  entries(doc.representations, "/representations", root);
  properties(doc.properties, "/properties", root);
  if (isObject(doc.ifc)) for (const name of names(doc.ifc)) expressions(doc.ifc[name], "/ifc" + step(name), root);
  if (isObject(doc.interface)) {
    const held = doc.interface;
    each(held.anchors, "/interface/anchors", (anchor, path) => at(anchor, "point", path, root));
    each(held.outputs, "/interface/outputs", (output, path) => at(output, "expr", path, root));
    each(held.envelopes, "/interface/envelopes", (envelope, path) => op(envelope, path, root));
    if (isObject(held.voids)) for (const name of names(held.voids)) ops(held.voids[name], "/interface/voids" + step(name), root);
    each(held.ports, "/interface/ports", (port, path) => {
      for (const name of names(port)) {
        if (name === "frame") frame(port, name, path, root);
        else if (name === "when") at(port, name, path, root);
        else if (!["domain", "flow", "system", "label", "description"].includes(name)) optional(port, name, path, root, ["expr", "when"]);
      }
    });
  }
  each(doc.datums, "/datums", (datum, path) => {
    at(datum, "at", path, root);
    at(datum, "by", path, root);
    frame(datum, "frame", path, root);
  });
  doc.form = "canonical";
  return doc;
}
