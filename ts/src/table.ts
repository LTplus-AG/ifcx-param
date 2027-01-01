// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// Inline tables and the columns and rows of data packages (docs/spec-sketch.md, Tables and data
// packages).

import type { TableRows, Value } from "./expression.ts";
import { has, isObject, names, type Json, type JsonObject } from "./json.ts";
import { declaredType, readLiteral, step, type Enums, type Report } from "./literal.ts";
import type { ColumnInfo, TableInfo } from "./scope.ts";

export interface Row {
  id: string;
  cells: ReadonlyMap<string, Value | null>;
}

export interface Table extends TableRows {
  info: TableInfo;
  rows: readonly Row[];
}

export function readColumns(columns: Json | undefined): Map<string, ColumnInfo> {
  const made = new Map<string, ColumnInfo>();
  if (!isObject(columns)) return made;
  for (const id of names(columns)) {
    const column = columns[id];
    if (!isObject(column) || typeof column.role !== "string") continue;
    const typed = column.role === "lookup" || column.role === "property";
    made.set(id, { role: column.role, type: typed ? declaredType(column.type) : undefined });
  }
  return made;
}

/**
 * Reads the `lookup` and `property` cells of every row. A package does not know its enums until it
 * meets a definition: `enums` is then nothing, and an enum cell only has to be an enum literal.
 */
export function readTable(table: JsonObject, enums: Enums, report: Report): Table {
  const columns = readColumns(table.columns);
  const keys = (Array.isArray(table.keys) ? table.keys : []).filter((key): key is string => typeof key === "string");
  const rows: Row[] = [];
  const keyed: { keys: Value[]; cells: ReadonlyMap<string, Value | null> }[] = [];
  const source = isObject(table.rows) ? table.rows : ({} as JsonObject);
  const seen = new Set<string>();
  for (const id of names(source)) {
    const row = source[id];
    if (!isObject(row)) continue;
    const cells = new Map<string, Value | null>();
    for (const [name, column] of columns) {
      const cell = has(row, name) ? row[name]! : null;
      if (column.type === undefined) continue;
      if (cell === null) {
        cells.set(name, null);
        continue;
      }
      const value = readLiteral(cell, column.type, { enums }, (path, code) => report(`/rows${step(id)}${step(name)}${path}`, code));
      if (value !== undefined) cells.set(name, value);
    }
    rows.push({ id, cells });
    const tuple = keys.map((key) => cells.get(key));
    if (keys.length === 0 || tuple.some((value) => value === null || value === undefined)) continue;
    const text = JSON.stringify(tuple);
    if (seen.has(text)) report(`/rows${step(id)}`);
    seen.add(text);
    keyed.push({ keys: tuple as Value[], cells });
  }
  return { info: { catalog: false, keys, columns }, rows, keyed };
}
