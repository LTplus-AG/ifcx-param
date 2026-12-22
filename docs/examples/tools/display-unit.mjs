/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// The load rule of `displayUnit` (spec/types-numerics.md, The unit a value is shown in; Annex C item 198):
// it stands on a quantity and has its dimension. packages.mjs applies it to the columns of a table.
import { own } from './canon.mjs';
import { VALUE_TYPES, sameDim, unitOf } from './units.mjs';
import { typeOf } from './types.mjs';

const isMap = (v) => v !== null && typeof v === 'object' && !Array.isArray(v);
// The dimension of a value type, declared or as `typeOf` gives it, or null for a type that is no quantity.
const dimOf = (type) => (typeof type === 'string' ? own(VALUE_TYPES, type)?.dim ?? null
  : isMap(type) && Object.values(type).every((e) => typeof e === 'number') ? type : null);

// Why a value of `type` cannot have the `displayUnit` `u`, or null. The schemas refuse a `u` that is no unit.
export function displayUnitFault(u, type) {
  let unit;
  try { unit = unitOf(u); } catch { return null; }
  if (!unit) return null;
  const dim = dimOf(type);
  if (dim === null) return type === 'integer' ? 'is on an integer, which is a count and has no unit' : 'is on a value that is no quantity';
  return sameDim(unit[2], dim) ? null : `is ${u}, a unit of another dimension than the value`;
}

const token = (s) => s.replaceAll('~', '~0').replaceAll('/', '~1');
const errorsIn = (at, map, typed) => Object.keys(map ?? {}).sort().flatMap((key) => {
  const v = map[key];
  if (!isMap(v) || !Object.hasOwn(v, 'displayUnit')) return [];
  // A value whose type is unknown or wrong has an error of its own.
  let type;
  try { type = typed(v); } catch { return []; }
  const message = type === null || type === undefined ? null : displayUnitFault(v.displayUnit, type);
  return message ? [{ code: 'load', path: `${at}/${token(key)}/displayUnit`, message }] : [];
});

// Those of the inputs and properties of a definition, each {code, path, message}, `path` a JSON Pointer.
export const displayUnitErrors = (doc) => [
  ...errorsIn('/inputs', doc?.inputs, ({ type }) => (typeof type === 'string' && type !== 'material' && !own(VALUE_TYPES, type) ? null
    : isMap(type) && 'enum' in type && !own(doc.enums, type.enum) ? null : type)),
  ...errorsIn('/properties', doc?.properties, ({ expr }) => (expr === undefined ? null : typeOf(expr, doc))),
];
