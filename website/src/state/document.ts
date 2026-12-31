/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

/** What the page reads from a canonical definition beside its inputs: its class, dictionary links, units and words. */

import { localised, record } from '../definition/definition.js';
import { fromSi, isUnit } from '../definition/quantity.js';
import type { StoredValue, Values } from '../engine/types.js';
import { UNIT_NAMES } from '../ui/format.js';

export interface Classification { system: string; code: string; uri?: string }
/** The unit a property is shown in, and the IFC property it is written as. */
export interface PropertyRule { unit?: string; ifc?: string }
export interface ProductDocument {
  id: string;
  version: string;
  ifcClass: string;
  title: string;
  description?: string;
  classification: readonly Classification[];
  properties: Readonly<Record<string, PropertyRule>>;
  materialUris: Readonly<Record<string, string>>;
}

const text = (value: unknown): string | undefined => (typeof value === 'string' ? value : undefined);
const words = (value: unknown): string | undefined => {
  const entries = Object.entries(record(value) ?? {}).filter((entry): entry is [string, string] => typeof entry[1] === 'string');
  return localised(Object.fromEntries(entries), 'en');
};

export function readDocument(canonical: string): ProductDocument {
  const document = record(JSON.parse(canonical)) ?? {};
  const classification = Array.isArray(document.classification) ? document.classification : [];
  return {
    id: text(document.id) ?? '', version: text(document.version) ?? '', ifcClass: text(document.class) ?? '',
    title: words(document.label) ?? text(document.id) ?? '', description: words(document.description),
    classification: classification.flatMap((entry: unknown) => {
      const { system, code, uri } = record(entry) ?? {};
      return typeof system === 'string' && typeof code === 'string' ? [{ system, code, uri: text(uri) }] : [];
    }),
    properties: Object.fromEntries(Object.entries(record(document.properties) ?? {}).map(([key, value]) => {
      const { displayUnit, ifcProperty } = record(value) ?? {};
      const { set, name } = record(ifcProperty) ?? {};
      return [key, { unit: text(displayUnit), ifc: typeof set === 'string' && typeof name === 'string' ? `${set}.${name}` : undefined }];
    })),
    materialUris: Object.fromEntries(Object.entries(record(document.inputs) ?? {}).flatMap(([key, value]) => {
      const uri = text(record(record(value)?.default)?.uri);
      return uri ? [[key, uri]] : [];
    })),
  };
}

/** How each property is worked out, as its author wrote it. The canonical form has the expressions parsed. */
export function readExpressions(source: string): Readonly<Record<string, string | undefined>> {
  const properties = record(record(JSON.parse(source))?.properties) ?? {};
  return Object.fromEntries(Object.entries(properties).map(([key, value]) => [key, text(record(value)?.expr)]));
}

/** At most six digits: a length has them all, and a volume from a formula stays readable. */
const short = (value: number): string => String(Number(value.toPrecision(6)));

/** A stored value as text, in `unit` when it is a number with one. */
export function valueText(value: unknown, unit?: string): string {
  if (typeof value === 'number') {
    if (!unit || !isUnit(unit)) return short(value);
    return `${short(Number(fromSi(value, unit)))} ${UNIT_NAMES[unit] ?? unit}`.trim();
  }
  if (typeof value === 'boolean') return value ? 'yes' : 'no';
  return typeof value === 'string' ? value : JSON.stringify(value);
}

/** What was set, for a file or an evaluation; `undefined` stays out. */
export const setValues = (values: Values): Record<string, StoredValue> =>
  Object.fromEntries(Object.entries(values).filter((entry): entry is [string, StoredValue] => entry[1] !== undefined));
