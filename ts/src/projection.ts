// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// Evaluation projections and the small stamp preimages (spec/hashes-records.md).

import { digest } from "./hash.ts";
import { identityPath } from "./identity.ts";
import { byCodeUnit, has, isObject, names, object, textOf, type Json, type JsonObject } from "./json.ts";

export function without(value: JsonObject, ...dropped: string[]): JsonObject {
  const kept = object();
  for (const name of names(value)) if (!dropped.includes(name)) kept[name] = value[name]!;
  return kept;
}

function mapMembers(value: Json | undefined, project: (member: Json, name: string) => Json | undefined): JsonObject {
  const made = object();
  if (!isObject(value)) return made;
  for (const name of names(value)) {
    const projected = project(value[name]!, name);
    if (projected !== undefined) made[name] = projected;
  }
  return made;
}

/** `<id>@<version>` without its version. */
export function pinId(pin: Json): string {
  return textOf(pin).split("@", 1)[0]!;
}

/** A slot value or slot default with its pin reduced to the id, and those nested in its `values`. */
export function reduceSlot(value: JsonObject): JsonObject {
  const made = without(value, "digest");
  made.definition = pinId(value.definition!);
  if (isObject(value.values)) made.values = mapMembers(value.values, (v) => reducePins(v));
  return made;
}

export function isSlotValue(value: Json | undefined): value is JsonObject {
  return isObject(value) && typeof value.definition === "string";
}

function reducePins(value: Json): Json {
  return isSlotValue(value) ? reduceSlot(value) : value;
}

function keptColumn(column: Json | undefined): boolean {
  return isObject(column) && (column.role === "input" || column.role === "lookup");
}

function keptRows(rows: Json | undefined, columns: Json | undefined): JsonObject {
  const kept = isObject(columns) ? columns : object();
  return mapMembers(rows, (row) => mapMembers(row, (cell, name) => (keptColumn(kept[name]) ? reducePins(cell) : undefined)));
}

function keptColumns(columns: Json | undefined): JsonObject {
  return mapMembers(columns, (column) =>
    keptColumn(column) ? without(column as JsonObject, "label", "description", "displayUnit") : undefined);
}

/** A property: its bare expression, or `{expr, when}` where it has a `when`. */
function property(value: Json): Json {
  if (!isObject(value) || !has(value, "expr")) return value;
  const expr = value.expr!;
  return has(value, "when") ? object({ expr, when: value.when! }) : expr;
}

/** An op, a profile or an envelope. Its bindings are keyed by input ids, so they are taken whole. */
function op(value: Json): Json {
  if (!isObject(value)) return value;
  const made = without(value, "label", "description");
  if (has(made, "ops")) made.ops = opOrList(made.ops!);
  if (has(made, "body")) made.body = opOrList(made.body!);
  if (isObject(made.cases)) made.cases = mapMembers(made.cases, opOrList);
  if (isObject(made.profile)) made.profile = op(made.profile);
  if (isObject(made.ref)) made.ref = object({ definition: pinId(made.ref.definition!) });
  if (isObject(made.properties)) made.properties = mapMembers(made.properties, property);
  return made;
}

function opOrList(value: Json): Json {
  return Array.isArray(value) ? value.map(op) : op(value);
}

function plain(value: Json): Json {
  return isObject(value) ? without(value, "label", "description") : value;
}

/** The evaluation projection of a canonical definition. */
export function evaluationProjection(definition: JsonObject): JsonObject {
  const made = without(definition, "version", "licence", "outputGrant", "disclaimer", "migrations", "flex",
    "label", "description", "manufacturer", "uri", "classification", "frameConvention");
  if (has(made, "enums")) {
    made.enums = mapMembers(made.enums, (list) =>
      Array.isArray(list) ? list.map((m) => (isObject(m) ? without(m, "label", "description", "code") : m)) : list);
  }
  if (has(made, "inputs")) {
    made.inputs = mapMembers(made.inputs, (input) => {
      if (!isObject(input)) return input;
      const kept = without(input, "label", "description", "ui", "displayUnit", "ifcProperty");
      if (isSlotValue(kept.default)) kept.default = reduceSlot(kept.default);
      return kept;
    });
  }
  if (has(made, "derived")) made.derived = mapMembers(made.derived, plain);
  if (has(made, "checks")) {
    made.checks = mapMembers(made.checks, (c) => (isObject(c) ? without(c, "label", "description", "message") : c));
  }
  if (has(made, "tables")) {
    made.tables = mapMembers(made.tables, (table) => {
      if (!isObject(table)) return table;
      const kept = without(table, "label", "description");
      if (typeof kept.package === "string") {
        kept.package = pinId(kept.package);
        delete kept.digest;
      }
      if (has(kept, "columns")) {
        kept.rows = keptRows(kept.rows, kept.columns);
        kept.columns = keptColumns(kept.columns);
      }
      return kept;
    });
  }
  if (has(made, "properties")) made.properties = mapMembers(made.properties, property);
  if (isObject(made.ifc)) made.ifc = mapMembers(made.ifc, plain);
  if (isObject(made.interface)) {
    made.interface = mapMembers(without(made.interface, "label", "description"), (members, kind) =>
      mapMembers(members, kind === "envelopes" ? op : plain));
  }
  if (Array.isArray(made.representations)) made.representations = made.representations.map(op);
  return made;
}

/** The evaluation projection of a canonical data package. */
export function packageProjection(document: JsonObject): JsonObject {
  const made = without(document, "version", "licence", "outputGrant", "migrations", "label", "description", "accessories");
  made.rows = keptRows(document.rows, document.columns);
  made.columns = keptColumns(document.columns);
  return made;
}

/** The identifiers baked for a definition: `Body`, and each listed one it declares, sorted. */
export function effectiveProfile(definition: JsonObject, listed: readonly string[]): string[] {
  const declared = new Set(["Body"]);
  if (Array.isArray(definition.representations)) {
    for (const entry of definition.representations) if (isObject(entry)) declared.add(textOf(entry.identifier));
  }
  const envelopes = isObject(definition.interface) ? definition.interface.envelopes : undefined;
  if (isObject(envelopes) && names(envelopes).length > 0) declared.add("Clearance");
  return [...new Set(["Body", ...listed])].filter((id) => declared.has(id)).sort(byCodeUnit);
}

export function bakeProfilePreimage(profile: readonly string[]): JsonObject {
  return object({ v: "ifcx-param-profile/1", bakeProfile: object({ representations: [...profile] }) });
}

/** `org.example::test.panel` for `example.org/test/panel` (spec/value-resolution.md, definitionKey). */
export function definitionKey(id: string): string {
  const [authority, ...path] = id.split("/");
  return authority!.split(".").reverse().join(".") + "::" + path.join(".");
}

/** The attributes of the type node with the occurrence's own over them. */
export function overlay(type: JsonObject, occurrence: JsonObject): JsonObject {
  const made = object();
  for (const name of names(type)) made[name] = type[name]!;
  for (const name of names(occurrence)) made[name] = occurrence[name]!;
  return made;
}

export function inputsPreimage(definition: JsonObject, composed: JsonObject): JsonObject {
  const attributes = object();
  const take = (name: string) => {
    if (has(composed, name)) attributes[name] = composed[name]!;
  };
  take("ifcxparam::ref");
  take("ifcxparam::row");
  const key = definitionKey(textOf(definition.id));
  const inputs = isObject(definition.inputs) ? definition.inputs : object();
  for (const id of names(inputs)) {
    const input = inputs[id];
    take(`ifcxparam::${isObject(input) && isObject(input.type) && has(input.type, "slot") ? "slot" : "value"}::${key}::${id}`);
  }
  return object({ v: "ifcx-param-inputs/1", attributes });
}

/** The preimage of a baked node's digest from its layers, the topmost last. */
export function outputPreimage(layers: readonly JsonObject[], inherits: JsonObject | null): JsonObject {
  const attributes = layers.reduce((under, over) => overlay(under, over), object());
  return object({ attributes: without(attributes, "ifcxparam::baked"), inherits: inherits ?? object() });
}

export function bakedPath(outputDigest: string): string {
  return identityPath("baked/" + outputDigest);
}

export function portsPreimage(ports: Json): JsonObject {
  return object({ v: "ifcx-param-ports/1", ports });
}

export function portsDigest(ports: Json): string {
  return digest(portsPreimage(ports));
}
