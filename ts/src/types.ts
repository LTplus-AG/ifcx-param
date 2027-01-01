// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// Expression types (spec/types-numerics.md, Types and Promotion and unification).

import { sameDimension, type Dimension } from "./units.ts";

export type Type =
  | { k: "integer" }
  | { k: "quantity"; dimension: Dimension }
  | { k: "boolean" }
  | { k: "string" }
  | { k: "enum"; name: string }
  | { k: "list"; items: readonly Type[] }
  /** Inputs only. */
  | { k: "material" }
  | { k: "slot" }
  /** A type of a later release, and the type of an expression that already has an error. */
  | { k: "unknown" };

export const INTEGER: Type = { k: "integer" };
export const BOOLEAN: Type = { k: "boolean" };
export const STRING: Type = { k: "string" };
export const UNKNOWN: Type = { k: "unknown" };
export const quantity = (dimension: Dimension): Type => ({ k: "quantity", dimension });
export const DIMENSIONLESS = quantity({});
export const ANGLE = quantity({ rad: 1 });

/** The quantity types a document declares by name (docs/spec-sketch.md, Values, types and units). */
export const QUANTITY_TYPES: Readonly<Record<string, Dimension>> = {
  length: { m: 1 },
  angle: { rad: 1 },
  area: { m: 2 },
  volume: { m: 3 },
  mass: { kg: 1 },
  power: { kg: 1, m: 2, s: -3 },
  temperatureDifference: { K: 1 },
  pressure: { kg: 1, m: -1, s: -2 },
  time: { s: 1 },
  current: { A: 1 },
  dimensionless: {},
  volumetricFlow: { m: 3, s: -1 },
  voltage: { kg: 1, m: 2, s: -3, A: -1 },
};

export function isNumber(type: Type): boolean {
  return type.k === "integer" || type.k === "quantity" || type.k === "unknown";
}

export function dimensionOf(type: Type): Dimension {
  return type.k === "quantity" ? type.dimension : {};
}

export function sameType(a: Type, b: Type): boolean {
  if (a.k === "quantity" && b.k === "quantity") return sameDimension(a.dimension, b.dimension);
  if (a.k === "enum" && b.k === "enum") return a.name === b.name;
  if (a.k === "list" && b.k === "list") {
    return a.items.length === b.items.length && a.items.every((item, i) => sameType(item, b.items[i]!));
  }
  return a.k === b.k;
}

/** The one type two types share, or nothing. */
export function unify(a: Type, b: Type): Type | undefined {
  if (a.k === "unknown" || b.k === "unknown") return UNKNOWN;
  if (a.k === "list" && b.k === "list") {
    if (a.items.length !== b.items.length) return undefined;
    const items: Type[] = [];
    for (let i = 0; i < a.items.length; i++) {
      const item = unify(a.items[i]!, b.items[i]!);
      if (!item) return undefined;
      items.push(item);
    }
    return { k: "list", items };
  }
  if (sameType(a, b)) return a;
  const pair = [a, b];
  if (pair.some((t) => t.k === "integer") && pair.some((t) => t.k === "quantity" && sameDimension(t.dimension, {}))) {
    return DIMENSIONLESS;
  }
  return undefined;
}
