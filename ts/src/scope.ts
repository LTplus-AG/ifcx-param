// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// What a name in an expression can stand for (spec/grammar-and-lowering.md, lowering rule 5).

import type { Type } from "./types.ts";

export interface ColumnInfo {
  role: string;
  /** The declared type of a `lookup` or `property` column. */
  type: Type | undefined;
}

export interface TableInfo {
  /** A catalog table is read by writers only, never by `lookup`. */
  catalog: boolean;
  keys: readonly string[];
  columns: ReadonlyMap<string, ColumnInfo>;
}

export type NameInfo =
  | { kind: "input"; type: Type }
  | { kind: "derived"; type: Type }
  | { kind: "table"; table: TableInfo }
  | { kind: "index" }
  | { kind: "handedness" }
  /** Names of later releases, of which only the kind is known. */
  | { kind: "datum" }
  | { kind: "context" };

export const HANDEDNESS: NameInfo = { kind: "handedness" };
const INDEX: NameInfo = { kind: "index" };

export class Scope {
  readonly names: ReadonlyMap<string, NameInfo>;
  readonly enums: ReadonlyMap<string, ReadonlySet<string>>;
  readonly indices: readonly string[];

  constructor(names: ReadonlyMap<string, NameInfo>, enums: ReadonlyMap<string, ReadonlySet<string>>, indices: readonly string[] = []) {
    this.names = names;
    this.enums = enums;
    this.indices = indices;
  }

  name(name: string): NameInfo | undefined {
    if (name === "handedness") return HANDEDNESS;
    if (this.indices.includes(name)) return INDEX;
    return this.names.get(name);
  }

  withIndex(index: string): Scope {
    return new Scope(this.names, this.enums, [...this.indices, index]);
  }
}
