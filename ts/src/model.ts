// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// A loaded definition: every expression typed and compiled, every name resolved.

import type { Compiled, Value } from "./expression.ts";
import type { Json, JsonObject } from "./json.ts";
import type { Constraint } from "./literal.ts";
import type { Scope } from "./scope.ts";
import type { Table } from "./table.ts";
import type { Type } from "./types.ts";

export interface Expr extends Compiled {
  /** The pointer of the member the expression stands at. */
  path: string;
  nodes: number;
  cost: number;
  /** Whether the expression is one `lit` node. */
  literal: boolean;
  /** The names of the scope it refers to. */
  reads: ReadonlySet<string>;
}

export interface SlotType {
  class: string;
  inputs: ReadonlyMap<string, Json>;
  ports: readonly string[];
}

export interface Input {
  id: string;
  /** The declared type as the document writes it. */
  declared: Json;
  type: Type;
  slot: SlotType | undefined;
  instance: boolean;
  optional: boolean;
  hasDefault: boolean;
  /** A material as `{uri}`, a slot value as the document writes it. */
  default: Value | undefined;
  constraint: Constraint;
}

export interface FrameExpr {
  path: string;
  origin: Expr | undefined;
  axis: Expr | undefined;
  refDirection: Expr | undefined;
}

export interface Op {
  kind: string;
  id: string | undefined;
  path: string;
  when: Expr | undefined;
  at: FrameExpr | undefined;
  emit: boolean;
  /** The name of the material input it refers to. */
  material: { input: string; path: string } | undefined;
  part: string | undefined;
  /** Every expression member that is no `when`, `at`, `material` or `key`, by name. */
  members: Map<string, Expr>;
  /** The ops a `group` holds or a `repeat` repeats. */
  ops: Op[];
  cases: Map<string, Op[]>;
  profile: Op | undefined;
  /** The operands a boolean names, those that resolve. */
  of: Op[];
  ofCount: number;
  /** Whether a boolean of its scope names it. */
  consumed: boolean;
  key: Expr | undefined;
  max: number;
  index: string;
  /** A `use` by `ref`: the definition, if it loads. */
  ref: Definition | undefined;
  refPin: { definition: string; digest: string } | undefined;
  slot: string | undefined;
  shared: boolean;
  values: Map<string, Expr>;
  /** `N(o)` of the static recurrence. */
  cost: number;
}

export interface Entry {
  identifier: string;
  view: string | undefined;
  /** The record-set key: entries with one identifier and view share it. */
  key: string;
  path: string;
  when: Expr | undefined;
  ops: Op[];
}

export interface Envelope {
  id: string;
  path: string;
  op: Op;
}

export interface Optional {
  path: string;
  expr: Expr;
  when: Expr | undefined;
}

export interface Port {
  id: string;
  path: string;
  when: Expr | undefined;
  frame: FrameExpr;
  /** `domain`, `flow` and `system`. */
  structural: JsonObject;
  members: Map<string, Optional>;
}

export interface Property extends Optional {
  key: string;
  /** Whether it belongs on the type node: everything it reads is type-scoped. */
  onType: boolean;
}

export interface Attribute {
  name: string;
  path: string;
  expr: Expr;
  ifc: string;
  /** The members of its enumeration in every schema that covers the class. */
  members: ReadonlySet<string> | undefined;
}

export interface LoadedTable extends Table {
  /** A data package it pins. */
  package: { definition: string; digest: string; doc: JsonObject } | undefined;
  mustMatchRow: boolean;
  /** The rows as the document writes them, and for each input column its cell in SI. */
  source: JsonObject;
  columns: JsonObject;
  /** The inputs it compares: those of `input` columns that are no material and no slot. */
  compared: readonly string[];
}

export interface Bounds {
  depth: number;
  uses: number;
  cost: number;
  booleans: number;
}

export interface Definition {
  id: string;
  version: string;
  pin: string;
  doc: JsonObject;
  /** The minor version of `language`. */
  release: number;
  scope: Scope;
  inputs: Map<string, Input>;
  derived: Map<string, Expr>;
  tables: Map<string, LoadedTable>;
  /** The name of the catalog table. */
  catalog: string | undefined;
  checks: { id: string; path: string; expr: Expr; severity: string }[];
  entries: Entry[];
  envelopes: Envelope[];
  ports: Port[];
  properties: Property[];
  ifcType: Attribute[] | undefined;
  ifcOccurrence: Attribute[] | undefined;
  /** Every `use` op of the representations, in any branch. */
  uses: Op[];
  /** Cost of what stands outside the representations. */
  outsideCost: number;
}
