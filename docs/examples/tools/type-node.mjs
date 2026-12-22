/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// A row of a table as a type node (spec-sketch.md, Expanding a type node, steps 1 to 5).
import { definitionKey, own } from './canon.mjs';
import { slotValueErrors } from './evaluate.mjs';
import { comparedInputs, leavesOpen, matchingRows, otherRowInputs, selectedAccessories } from './packages.mjs';
import { PARAM, ROLE_FIELD, stored } from './records.mjs';
import { si, valueTest } from './units.mjs';

const isSlot = (input) => input.type?.slot !== undefined;
const only = (o, keep) => Object.fromEntries(Object.entries(o).filter(([k, v]) => keep(k, v)));
const pointer = (name) => `#/tables/${name}`;

/**
 * The type node a writer writes from the row `id`: `{attributes, values}`, or `{diagnostics}`.
 * `given` holds stored values by input id: one of a type-scoped input goes over the row's cell, one of an
 * instance-scoped input is an occurrence's and in `values` only. `catalog` is the package pinned, which its
 * caller has checked: rows come from it, or without one from the inline tables. `candidate` gives the
 * definition of a pin, which the `values` of a slot cell are literals for. The writer adds the class,
 * the evaluated properties, `ifc.type`, the key of every material input not given as the `{ref}` of its
 * node, and the key of each slot input it resolves itself.
 */
export function expandRow({ doc, digest }, id, given = {}, catalog, candidate = () => undefined) {
  const errors = (...list) => ({ diagnostics: list.map(([code, attribute, more]) => ({ kind: 'validation', code, attribute, ...more })) });
  const tables = Object.keys(doc.tables ?? {}).sort().map((name) => ({ name, ...doc.tables[name] }));
  const products = tables.find((t) => t.catalog);
  if (products && !catalog) return errors(['catalogMissing', `${PARAM}catalog`]);
  const inline = tables.filter((t) => t.rows);
  if (products) Object.assign(products, { columns: catalog.doc.columns, rows: catalog.doc.rows });
  const holders = (products ? [products] : inline).filter((t) => Object.hasOwn(t.rows, id));
  if (holders.length !== 1) return errors([holders.length ? 'rowAmbiguous' : 'rowUnknown', `${PARAM}row`]);

  const [table] = holders;
  const cells = Object.entries(table.columns).map(([column, spec]) => [column, spec, own(table.rows[id], column) ?? null]).filter(([, , cell]) => cell !== null);
  const isType = (k) => (doc.inputs[k].scope ?? 'type') === 'type';
  const lacking = ['manufacturer', 'uri'].filter((m) => doc[m] === undefined);
  if (lacking.length) return errors(...lacking.map((m) => ['catalogField', `${PARAM}catalog`, { pointer: `/${m}` }]));
  const [set, occurrence] = [only(given, isType), only(given, (k) => !isType(k))];
  // Held to the inputs of the candidate before a unit or the name of an enum is lost.
  const slots = cells.filter(([column, { role }, cell]) => role === 'input' && isSlot(doc.inputs[column]) && !Object.hasOwn(set, column) && Object.keys(cell.values ?? {}).length);
  const wrong = slots.flatMap(([column, , cell]) => {
    const definition = candidate(cell.definition);
    if (!definition) return [['unresolved', column, { kind: 'load' }]];
    return slotValueErrors(definition, cell.values).map(({ code, pointer: at }) => [code, column, { pointer: at }]);
  });
  if (wrong.length) return errors(...wrong);
  const values = { ...Object.fromEntries(cells.filter(([, { role }]) => role === 'input').map(([column, , cell]) => [column, stored(cell)])), ...set };
  if (table.mustMatchRow) {
    const differ = comparedInputs(doc, table).filter((k) => (own(values, k) ?? null) !== si(own(table.rows[id], k)));
    if (differ.length) return errors(...differ.map((k) => ['rowMismatch', k]));
  }
  // Each table checks the values of the type node, or those of an occurrence when `held` is its own.
  const checked = (all, held, onType) => [...inline, ...(products ? [products] : [])].flatMap((t) => {
    const compared = comparedInputs(doc, t); const first = compared.find((k) => Object.hasOwn(held, k));
    const open = leavesOpen(doc, t, all);
    if (!compared.length || (onType ? open : !open && first === undefined)) return [];
    if (compared.some((k) => typeof own(all, k) === 'number' && valueTest(doc.inputs[k])(all[k]))) return [];
    return matchingRows(doc, t, all).length ? [] : [['rowNoMatch', first ?? `${PARAM}ref`, { path: pointer(t.name) }]];
  });
  const all = { ...values, ...occurrence };
  // The values are not those of another row, but for an input the row leaves open.
  const ofRow = (held) => otherRowInputs(doc, table, id, held, values).map((k) => ['rowMismatch', k]);
  const missed = leavesOpen(doc, table, values) ? [] : ofRow(values);
  if (!missed.length) missed.push(...checked(values, set, true));
  const { accessories, missing } = selectedAccessories(doc, catalog?.doc ?? { columns: {} }, table.rows[id], values, ROLE_FIELD);
  if (!missed.length) missed.push(...missing.map((k) => ['accessoryNotOffered', k]));
  if (!missed.length && Object.keys(occurrence).length) missed.push(...ofRow(all));
  if (!missed.length && Object.keys(occurrence).length) missed.push(...checked(all, occurrence, false));
  if (missed.length) return errors(...missed);

  const written = only({ manufacturer: doc.manufacturer, uri: doc.uri, disclaimer: doc.disclaimer }, (_, v) => v !== undefined);
  for (const [, { role, accessory }, cell] of cells) if (ROLE_FIELD[role] && accessory === undefined) written[ROLE_FIELD[role]] = cell;
  if (Object.keys(accessories).length) written.accessories = accessories;
  if (catalog) Object.assign(written, { package: `${catalog.doc.id}@${catalog.doc.version}`, digest: catalog.digest });
  const key = definitionKey(doc.id);
  // A type node names a material's node, which the writer has, not its URI.
  const keyed = Object.entries(values).filter(([k, v]) => doc.inputs[k].type !== 'material' || own(v, 'uri') === undefined);
  return {
    attributes: {
      'bsi::ifc::prop::TypeName': id,
      [`${PARAM}ref`]: { definition: `${doc.id}@${doc.version}`, digest },
      [`${PARAM}row`]: id,
      [`${PARAM}catalog`]: written,
      ...(doc.classification && { [`${PARAM}classification`]: doc.classification }),
      ...Object.fromEntries(keyed.map(([k, v]) => [`${PARAM}${isSlot(doc.inputs[k]) ? 'slot' : 'value'}::${key}::${k}`, v])),
      ...Object.fromEntries(cells.filter(([, { role }]) => role === 'property').map(([, { property }, cell]) => [property, si(cell)])),
    },
    values: all,
  };
}
