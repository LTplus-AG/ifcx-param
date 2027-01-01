// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// Data packages, and what an inline table shares with one (docs/spec-sketch.md, Tables and data
// packages; spec/evaluation.md, Data packages).

import { codePoints } from "./check-ast.ts";
import { byCodeUnit, has, isObject, names, object, textOf, type Json, type JsonObject } from "./json.ts";
import { ALL_KINDS, anyLiteralFault, declaredType, INPUT_UNITS, isId, readLiteral, step, testValue, type Enums, type Report } from "./literal.ts";
import { mergeFaults, type Fault } from "./load.ts";
import type { Definition } from "./model.ts";
import { schemaFailures } from "./schema.ts";
import type { ColumnInfo } from "./scope.ts";
import { readColumns, readTable } from "./table.ts";
import { isNfc } from "./text.ts";
import { parseUnit, sameDimension } from "./units.ts";

const LIMIT_ROWS = 10_000;
const LIMIT_CELLS = 1_000_000;
const LIMIT_NAME = 256;
/** The roles of which a product, and each accessory, has one column at most. */
const SINGLE = new Set(["article", "gtin", "gln", "status", "successor", "validFrom", "validTo", "text"]);
const PROPERTY_KEY = /^(?!(?:ifcxparam|usd)::|bsi::(?!ifc::prop::[\s\S])|bsi::ifc::prop::TypeName$)(?:[^=]|$)/;
const LANGUAGE_TAG = /^[A-Za-z]{2,8}(?:-[A-Za-z0-9]{1,8})*$/;
const DOC_ID = /^[a-z0-9-]+(?:\.[a-z0-9-]+)*(?:\/[a-z0-9][a-z0-9-]*)+$/;

export function tooLarge(table: JsonObject): boolean {
  const rows = isObject(table.rows) ? Object.keys(table.rows).length : 0;
  const columns = isObject(table.columns) ? Object.keys(table.columns).length : 0;
  return rows > LIMIT_ROWS || rows * columns > LIMIT_CELLS;
}

function isDate(value: Json): boolean {
  const match = typeof value === "string" ? /^(\d{4})-(\d{2})-(\d{2})$/.exec(value) : null;
  if (!match) return false;
  const [year, month, day] = match.slice(1).map(Number) as [number, number, number];
  const leap = (year % 4 === 0 && year % 100 !== 0) || year % 400 === 0;
  const days = [31, leap ? 29 : 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31][month - 1];
  return days !== undefined && day >= 1 && day <= days;
}

function metadataCell(role: string, value: Json, rows: JsonObject): boolean {
  switch (role) {
    case "article":
    case "gtin":
    case "gln":
      return typeof value === "string";
    case "status":
      return value === "active" || value === "discontinued";
    case "validFrom":
    case "validTo":
      return isDate(value);
    case "successor": {
      if (typeof value !== "string") return false;
      const hash = value.indexOf("#");
      return hash < 0 ? has(rows, value) : DOC_ID.test(value.slice(0, hash)) && isId(value.slice(hash + 1));
    }
    default:
      return isObject(value) && names(value).length > 0 && names(value).every((tag) => LANGUAGE_TAG.test(tag) && typeof value[tag] === "string");
  }
}

/** The rules on columns, keys, row ids and metadata cells. Typed cells are `readTable`'s. */
export function metadataFaults(table: JsonObject, _for: string, report: Report, accessories?: JsonObject): void {
  const columns = isObject(table.columns) ? table.columns : object();
  const rows = isObject(table.rows) ? table.rows : object();
  const taken = new Set<string>();
  const targets = new Set<string>();
  const articles = new Set<string>();
  for (const name of names(columns)) {
    const column = columns[name];
    if (!isObject(column)) continue;
    const path = "/columns" + step(name);
    const role = textOf(column.role);
    const accessory = typeof column.accessory === "string" ? column.accessory : undefined;
    if (accessory !== undefined && !(accessories && has(accessories, accessory))) report(path + "/accessory");
    else if (SINGLE.has(role)) {
      const key = `${accessory ?? ""} ${role}`;
      if (taken.has(key)) report(path + "/role");
      taken.add(key);
      if (accessory !== undefined && role === "article") articles.add(accessory);
    }
    if (role === "property" && typeof column.property === "string") {
      if (!PROPERTY_KEY.test(column.property) || targets.has(column.property)) report(path + "/property");
      targets.add(column.property);
    }
    if (has(column, "displayUnit")) {
      const type = declaredType(column.type);
      const unit = typeof column.displayUnit === "string" ? parseUnit(column.displayUnit) : "load";
      if (typeof unit === "string") report(path + "/displayUnit", unit);
      else if (type.k !== "unknown" && (type.k !== "quantity" || !sameDimension(unit.dimension, type.dimension))) report(path + "/displayUnit");
    }
  }
  if (accessories) for (const id of names(accessories)) if (!articles.has(id)) report("/accessories" + step(id));
  if (Array.isArray(table.keys)) {
    table.keys.forEach((key, i) => {
      const column = typeof key === "string" && has(columns, key) ? columns[key] : undefined;
      if (!isObject(column) || column.role !== "lookup") report(`/keys/${i}`);
    });
  }
  for (const id of names(rows)) {
    const path = "/rows" + step(id);
    if (!isId(id)) report(path);
    const row = rows[id];
    if (!isObject(row)) continue;
    for (const name of names(row)) {
      const column = has(columns, name) ? columns[name] : undefined;
      if (!isObject(column)) report(path + step(name));
      else if (SINGLE.has(textOf(column.role)) && row[name] !== null && !metadataCell(textOf(column.role), row[name]!, rows)) report(path + step(name));
    }
  }
}

/** Checks the cells of `input` columns and gives the inputs the table compares. */
export function readInputCells(table: JsonObject, d: Definition, report: Report): string[] {
  const columns = isObject(table.columns) ? table.columns : object();
  const rows = isObject(table.rows) ? table.rows : object();
  const compared: string[] = [];
  for (const name of names(columns)) {
    const column = columns[name];
    const input = d.inputs.get(name);
    if (!isObject(column) || column.role !== "input" || !input) continue;
    if (input.type.k !== "material" && input.type.k !== "slot") compared.push(name);
    const units = typeof input.declared === "string" ? INPUT_UNITS[input.declared] : undefined;
    for (const id of names(rows)) {
      const row = rows[id];
      if (!isObject(row)) continue;
      const path = `/rows${step(id)}${step(name)}`;
      const cell = has(row, name) ? row[name]! : null;
      if (cell === null) {
        if (input.hasDefault) report(path);
        continue;
      }
      let code: string | undefined;
      const value = readLiteral(cell, input.type, { enums: d.scope.enums, units }, (_, found) => void (code = found ?? "load"));
      // An object that is no literal is at fault at its member, a literal that the input refuses at the cell.
      if (code !== undefined) report(path + ((isObject(cell) && anyLiteralFault(cell, ALL_KINDS)) || ""), code);
      else if (value !== undefined && testValue(value, input.constraint)) report(path);
    }
  }
  return compared;
}

export interface LoadedPackage {
  doc: JsonObject;
  columns: Map<string, ColumnInfo>;
  faults: Fault[];
}

/** A package's enum cells before its definition is known: any member of any enum. */
const ANY_ENUM: Enums = {
  get: () => ({ has: () => true }) as unknown as ReadonlySet<string>,
  has: () => true,
} as unknown as Enums;

/** Loads a package by itself. */
export function loadPackage(doc: JsonObject): LoadedPackage {
  const columns = readColumns(doc.columns);
  const faults: Fault[] = [];
  const report: Report = (path, code = "load") => void faults.push({ path, code });
  if (doc.kind !== "package") return { doc, columns, faults: [{ path: "/kind", code: "load" }] };
  const long = longPackageNames(doc);
  if (long.length > 0) return { doc, columns, faults: long };
  if (tooLarge(doc)) return { doc, columns, faults: [{ path: "", code: "limitTable" }] };
  metadataFaults(doc, textOf(doc.for), report, isObject(doc.accessories) ? doc.accessories : object());
  // Keys compare as `==` does, in NFC, whatever else is wrong with their text.
  readTable(inNfc(doc) as JsonObject, ANY_ENUM, (path, code) => report(atCell(path), code));
  return { doc, columns, faults: mergeFaults(faults, schemaFailures("document", doc), packageText(doc)) };
}

/** A cell that is no literal of its column's type is at fault itself. */
const atCell = (path: string): string => path.split("/").slice(0, 4).join("/");

function inNfc(value: Json): Json {
  if (typeof value === "string") return value.normalize("NFC");
  if (Array.isArray(value)) return value.map(inNfc);
  if (!isObject(value)) return value;
  const made = object();
  for (const name of names(value)) made[name] = inNfc(value[name]!);
  return made;
}

function longPackageNames(doc: JsonObject): Fault[] {
  const found: Fault[] = [];
  const long = (text: Json | undefined) => typeof text === "string" && codePoints(text.normalize("NFC")) > LIMIT_NAME;
  const visit = (value: Json, path: string): void => {
    if (Array.isArray(value)) return value.forEach((item, i) => visit(item, path + step(i)));
    if (!isObject(value)) return;
    for (const name of names(value)) {
      if (long(name)) found.push({ path: path + step(name), code: "limitName" });
      else visit(value[name]!, path + step(name));
    }
  };
  visit(doc, "");
  for (const name of ["id", "version"]) if (long(doc[name])) found.push({ path: step(name), code: "limitName" });
  return found;
}

function packageText(doc: JsonObject): string[] {
  const found: string[] = [];
  const first = (value: Json, path: string): string | undefined => {
    if (typeof value === "string") return isNfc(value) ? undefined : path;
    if (typeof value !== "object" || value === null) return undefined;
    for (const name of Array.isArray(value) ? value.keys() : names(value)) {
      const at = path + step(name);
      const inner = typeof name === "string" && !isNfc(name) ? at : first((value as JsonObject)[name]!, at);
      if (inner !== undefined) return inner;
    }
    return undefined;
  };
  for (const name of names(doc)) {
    const value = doc[name]!;
    if (!isNfc(name)) found.push(step(name));
    else if (typeof value !== "object" || value === null) {
      if (first(value, "") !== undefined) found.push(step(name));
    } else {
      for (const key of Array.isArray(value) ? value.keys() : names(value)) {
        const at = step(name) + step(key);
        const inner = typeof key === "string" && !isNfc(key) ? at : first((value as JsonObject)[key]!, at);
        if (inner !== undefined) found.push(inner);
      }
    }
  }
  return found;
}

/** The second step of a package's load: against the definition version that reads it. */
export function packageForDefinition(loaded: LoadedPackage, d: Definition): Fault[] {
  const { doc, columns } = loaded;
  const faults: Fault[] = [];
  const report: Report = (path, code = "load") => void faults.push({ path, code });
  if (doc.for !== d.id) return [{ path: "/for", code: "load" }];
  const declared = d.catalog === undefined ? undefined : (d.doc.tables as JsonObject)[d.catalog];
  const family = isObject(declared) ? textOf(declared.catalog) : undefined;
  const id = textOf(doc.id);
  if (family === undefined || !(id === family || id.startsWith(family + "/"))) report("/id", "catalogFamily");
  if (byCodeUnit(textOf(doc.language), textOf(d.doc.language)) > 0) report("/language");
  const raw = doc.columns as JsonObject;
  for (const [name, column] of columns) {
    const path = "/columns" + step(name);
    if (column.role === "input" && !d.inputs.has(name)) report(path);
    if (column.type?.k === "enum" && !d.scope.enums.has(column.type.name)) {
      report(path + "/type");
      columns.set(name, { role: column.role, type: { k: "unknown" } });
    }
    const target = (raw[name] as JsonObject).property;
    if (column.role === "property" && isObject(d.doc.properties) && has(d.doc.properties, textOf(target))) report(path + "/property");
  }
  const rows = doc.rows as JsonObject;
  for (const [name, column] of columns) {
    if (column.type?.k !== "enum") continue;
    for (const row of names(rows)) {
      const cell = (rows[row] as JsonObject)[name];
      if (cell !== undefined && cell !== null) readLiteral(cell, column.type, { enums: d.scope.enums }, () => report(`/rows${step(row)}${step(name)}`));
    }
  }
  const accessories = isObject(doc.accessories) ? doc.accessories : object();
  for (const accessory of names(accessories)) {
    const input = textOf((accessories[accessory] as JsonObject).input);
    const known = d.inputs.get(input);
    if (known?.type.k !== "boolean" || known.instance) {
      report(`/accessories${step(accessory)}/input`);
      continue;
    }
    const article = names(raw).find((name) => (raw[name] as JsonObject).role === "article" && (raw[name] as JsonObject).accessory === accessory);
    if (article === undefined || columns.get(input)?.role !== "input") continue;
    for (const row of names(rows)) {
      const cells = rows[row] as JsonObject;
      if (cells[input] === true && (cells[article] ?? null) === null) report(`/rows${step(row)}${step(article)}`);
    }
  }
  readInputCells(doc, d, report);
  return faults;
}
