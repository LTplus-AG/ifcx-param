/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// The load rules of tables and data packages that the wire schemas do not state (spec-sketch.md,
// Tables and data packages; evaluation.md, Data packages). Each function takes a document its schema
// accepts and returns its load errors as `{code, path, what}`, sorted by path: `inlineTableErrors` those of
// a definition's tables, `packageErrors` those of a package by itself, and `catalogErrors` those of a
// package that loads by itself, checked against a definition version.
import { own } from './canon.mjs';
import { displayUnitFault } from './display-unit.mjs';
import { VALUE_TYPES, quantity, si, unitOf, valueTest } from './units.mjs';

// `limitTable` (limits.md): rows, and rows times columns.
const MAX_ROWS = 10_000; const MAX_CELLS = 1_000_000;
// The roles one column of a table may have, counted over the product's columns and over those of each
// accessory on their own (Annex C item 172).
const SINGLE = ['article', 'gln', 'gtin', 'status', 'successor', 'text', 'validFrom', 'validTo'];
// The keys a `property` column may write (Annex C item 170): a copy of the pattern in the wire schemas,
// which spec/tools/check.mjs keeps equal, so that the examples run on their own.
export const PROPERTY_TARGET = '^(?!(?:ifcxparam|usd)::|bsi::(?!ifc::prop::[\\s\\S])|bsi::ifc::prop::TypeName$)(?:[^=]|$)';
const TARGET = new RegExp(PROPERTY_TARGET, 'u');
const LANGUAGE = /^[A-Za-z]{2,8}(?:-[A-Za-z0-9]{1,8})*$/;
const HTTPS = /^https:\/\/[^\s/?#@\\"<>^`{|}]+(?:[/?#][^\s\\]*)?$/i;

const ID = /^(?!(?:true|false)$)[A-Za-z][A-Za-z0-9_]*$/;

const isObject = (x) => x !== null && typeof x === 'object' && !Array.isArray(x);
const only = (x, ...members) => isObject(x) && Object.keys(x).sort().join() === members.sort().join();
const pointer = (...steps) => '#' + steps.map((s) => '/' + String(s).replace(/~/g, '~0').replace(/\//g, '~1')).join('');
const sorted = (o) => Object.keys(o ?? {}).sort();
// The member ids of each enum of `doc`, by its name: read once, not for each cell.
const enumsOf = (doc) => new Map(Object.entries(doc.enums ?? {}).map(([name, members]) => [name, new Set(Array.isArray(members) ? members.map((m) => (typeof m === 'string' ? m : m?.id)) : [])]));

// Collects errors, one per code and path.
function report() {
  const found = new Map();
  return {
    add: (path, what, code = 'load') => { if (!found.has(`${path} ${code}`)) found.set(`${path} ${code}`, { code, path, what }); },
    list: () => [...found.values()].sort((a, b) => (a.path < b.path ? -1 : a.path > b.path ? 1 : 0)),
  };
}

// Why `cell` is no literal of value type `type`, as a code, or null. `enums` is that of enumsOf, or null for a package
// by itself, whose enums are its definition's; `listed` holds a quantity to the units an input's
// literals take.
function literalFault(type, cell, enums, listed) {
  if (isObject(type)) {
    if (!only(cell, 'enum', 'member') || cell.enum !== type.enum) return 'load';
    return enums === null || enums.get(type.enum)?.has(cell.member) ? null : 'load';
  }
  if (type === 'integer') return Number.isSafeInteger(cell) ? null : 'load';
  if (type === 'boolean' || type === 'string') return typeof cell === type ? null : 'load';
  const { dim, units } = VALUE_TYPES[type];
  const unit = only(cell, 'q', 'u') && unitOf(cell.u);
  const exponents = (d) => JSON.stringify(Object.entries(d).sort());
  if (!unit || exponents(unit[2]) !== exponents(dim) || (listed && !units.includes(cell.u))) return 'load';
  try { quantity(cell); return null; } catch (e) { return e.code ?? 'load'; }
}

// A valid `YYYY-MM-DD` date: the calendar gives it back as written.
function isDate(s) {
  if (typeof s !== 'string' || !/^\d{4}-\d{2}-\d{2}$/.test(s)) return false;
  const [y, m, d] = s.split('-').map(Number);
  const leap = (y % 4 === 0 && y % 100 !== 0) || y % 400 === 0;
  return m >= 1 && m <= 12 && d >= 1 && d <= [31, leap ? 29 : 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31][m - 1];
}
const isLocalised = (c) => isObject(c) && Object.keys(c).length > 0 && !own(c, 'enum') && !own(c, 'member')
  && Object.entries(c).every(([k, v]) => LANGUAGE.test(k) && typeof v === 'string');
// A row of the same table, or `<package id>#<row id>` in another package.
function isSuccessor(c, rows) {
  if (typeof c !== 'string') return false;
  if (!c.includes('#')) return Object.hasOwn(rows, c);
  const parts = c.split('#');
  return parts.length === 2 && parts.every(Boolean);
}
// The lowering also reads documents no schema has checked: one of another shape is left to it.
const isTable = (t) => [t.columns, t.rows].every((m) => isObject(m) && Object.values(m).every(isObject));
const text = (c) => typeof c === 'string';
const METADATA = {
  article: text, gtin: text, gln: text, text: isLocalised, status: (c) => c === 'active' || c === 'discontinued',
  validFrom: isDate, validTo: isDate, successor: isSuccessor,
};

const pastLimit = (columns, rows) => {
  const height = Object.keys(rows).length;
  return height > MAX_ROWS || height * Object.keys(columns).length > MAX_CELLS;
};

// The rules of one table, at `at`, but for its `input` columns; `enums` as for literalFault.
function table({ keys, columns, rows, accessories = {} }, enums, at, errors) {
  const width = Object.keys(columns).length; const height = Object.keys(rows).length;
  if (pastLimit(columns, rows)) errors.add(pointer(...at), `${height} rows and ${height * width} cells`, 'limitTable');
  (keys ?? []).forEach((k, i) => { if (own(columns, k)?.role !== 'lookup') errors.add(pointer(...at, 'keys', i), 'a key column that is not a lookup column'); });
  const seen = new Set(); const targets = new Set(); const typed = new Set();
  for (const id of sorted(columns)) {
    const { role, type, accessory } = columns[id];
    // A role has no space.
    const field = accessory === undefined ? role : `${role} ${accessory}`;
    if (SINGLE.includes(role) && seen.has(field)) errors.add(pointer(...at, 'columns', id, 'role'), `a second ${role} column`);
    seen.add(field);
    if (accessory !== undefined && !Object.hasOwn(accessories, accessory)) errors.add(pointer(...at, 'columns', id, 'accessory'), `no accessory ${accessory}`);
    if (role === 'property') {
      const { property } = columns[id];
      if (targets.has(property)) errors.add(pointer(...at, 'columns', id, 'property'), 'a second column of one property');
      if (!TARGET.test(property)) errors.add(pointer(...at, 'columns', id, 'property'), 'a key a writer writes itself');
      targets.add(property);
    }
    if (role !== 'lookup' && role !== 'property') continue;
    if (!(isObject(type) ? enums === null || enums.has(type.enum) : Object.hasOwn(VALUE_TYPES, type))) {
      errors.add(pointer(...at, 'columns', id, 'type'), 'not a value type');
      continue;
    }
    typed.add(id);
    const { displayUnit } = columns[id];
    const fault = role === 'property' && displayUnit !== undefined ? displayUnitFault(displayUnit, type) : null;
    if (fault) errors.add(pointer(...at, 'columns', id, 'displayUnit'), fault);
  }
  for (const id of sorted(accessories)) if (!seen.has(`article ${id}`)) errors.add(pointer(...at, 'accessories', id), 'no article column names this accessory');
  for (const row of Object.keys(rows)) if (!ID.test(row)) errors.add(pointer(...at, 'rows', row), 'a row id outside the id grammar');
  for (const [row, cells] of Object.entries(rows)) for (const [id, cell] of Object.entries(cells)) {
    const column = own(columns, id); const path = pointer(...at, 'rows', row, id);
    if (!column) errors.add(path, 'a cell of no column');
    else if (cell === null || column.role === 'input') continue;
    else if (METADATA[column.role]) { if (!METADATA[column.role](cell, rows)) errors.add(path, `not a ${column.role} cell`); }
    else if (typed.has(id)) { const fault = literalFault(column.type, cell, enums, false); if (fault) errors.add(path, "not a literal of the column's type", fault); }
  }
}
// The second row, in name order, of the first key tuple two rows share, for a table without errors.
// A key named twice adds nothing to a tuple, and nothing bounds the length of `keys`. Strings compare in NFC.
function duplicateRow({ keys: named, rows }) {
  if (!Array.isArray(named)) return undefined;
  const keys = [...new Set(named)];
  const tuples = new Set();
  return Object.keys(rows).sort().find((row) => {
    const tuple = keys.map((k) => own(rows[row], k) ?? null);
    if (tuple.includes(null)) return false;
    const key = JSON.stringify(tuple.map(si).map((v) => (typeof v === 'string' ? v.normalize('NFC') : v)));
    return tuples.size === tuples.add(key).size;
  });
}
function wholeTable(t, enums, at, errors) {
  const found = report();
  table(t, enums, at, found);
  const list = found.list();
  const twice = list.length ? undefined : duplicateRow(t);
  if (twice !== undefined) list.push({ code: 'load', path: pointer(...at, 'rows', twice), what: 'a key tuple another row has' });
  for (const { code, path, what } of list) errors.add(path, what, code);
}

// A slot literal's members; the schemas check their forms.
const isSlotLiteral = (x) => isObject(x) && typeof x.definition === 'string' && typeof x.digest === 'string'
  && (x.values === undefined || isObject(x.values)) && Object.keys(x).every((k) => ['definition', 'digest', 'values'].includes(k));

// The `input` columns of a table against the inputs of `doc`: each cell is a literal of its input
// and passes the input's range, step, `allowed` or `steps`. An input with a default needs one in every
// row (Annex C item 168); the cells left out of a table past `limitTable` are not searched.
function inputColumns(doc, enums, { columns, rows }, at, errors) {
  const inputs = new Map();
  for (const [id, c] of Object.entries(columns)) {
    if (c.role !== 'input') continue;
    const input = own(doc.inputs, id);
    if (input) inputs.set(id, { type: input.type, test: valueTest(input), needed: Object.hasOwn(input, 'default') }); else errors.add(pointer(...at, 'columns', id), 'an input column that names no input');
  }
  const empty = (row, id) => errors.add(pointer(...at, 'rows', row, id), `row ${row} leaves column ${id} empty, and the input has a default: write the value`);
  const needed = pastLimit(columns, rows) ? [] : [...inputs].filter(([, i]) => i.needed).map(([id]) => id);
  for (const [row, cells] of Object.entries(rows)) for (const id of needed) if (!Object.hasOwn(cells, id)) empty(row, id);
  for (const [row, cells] of Object.entries(rows)) for (const [id, cell] of Object.entries(cells)) {
    const input = inputs.get(id);
    if (!input) continue;
    if (cell === null) { if (input.needed) empty(row, id); continue; }
    const { type, test } = input; let fault; let what = "not a literal of the input's type";
    // A material's cell holds a URI, and a slot's a slot value, whose candidate the type node's
    // carrier checks read.
    if (type === 'material') fault = only(cell, 'uri') && typeof cell.uri === 'string' && HTTPS.test(cell.uri) ? null : 'load';
    else if (isObject(type) && type.slot) fault = isSlotLiteral(cell) ? null : 'load';
    else if (!isObject(type) && !Object.hasOwn(VALUE_TYPES, type)) fault = 'load';
    else fault = literalFault(type, cell, enums, true);
    if (!fault && VALUE_TYPES[type] && (VALUE_TYPES[type].dim || type === 'integer') && test(si(cell))) { fault = 'load'; what = "a cell that fails its input's range, step or allowed list"; }
    if (fault) errors.add(pointer(...at, 'rows', row, id), what, fault);
  }
}

// The `property` columns that write a property the definition `doc` itself declares.
function declaredTargets(doc, { columns }, at, errors) {
  for (const [id, c] of Object.entries(columns)) {
    if (c.role === 'property' && Object.hasOwn(doc.properties ?? {}, c.property)) errors.add(pointer(...at, 'columns', id, 'property'), 'a property the definition itself writes');
  }
}

export function inlineTableErrors(doc) {
  const errors = report(); const enums = enumsOf(doc); let catalog = false;
  for (const name of sorted(doc.tables)) {
    const t = doc.tables[name];
    if (Object.hasOwn(t, 'catalog')) { if (catalog) errors.add(pointer('tables', name), 'a second catalog table'); catalog = true; }
    if (!isTable(t)) continue;
    wholeTable(t, enums, ['tables', name], errors);
    inputColumns(doc, enums, t, ['tables', name], errors);
    declaredTargets(doc, t, ['tables', name], errors);
  }
  return errors.list();
}

// The member of the document `path` is in, or the member or item of one.
const declarationOf = (path) => path.split('/', 3).join('/');
// The first string or member name not in NFC of each member of the document, and of each member or item of one, by that.
export function nfcErrors(doc) {
  const found = new Map();
  const wrong = (s) => typeof s === 'string' && s !== s.normalize('NFC');
  const walk = (value, steps) => {
    const list = Array.isArray(value);
    for (const k of list ? value.keys() : sorted(value)) {
      const at = [...steps, k]; const v = value[k];
      if (wrong(k) || wrong(v)) {
        const path = pointer(...at); const declaration = declarationOf(path);
        if (!found.has(declaration)) found.set(declaration, { code: 'notNfc', path, what: 'a string or member name not in NFC' });
      }
      if (v !== null && typeof v === 'object') walk(v, at);
    }
  };
  walk(doc, []);
  return found;
}

export function packageErrors(pkg) {
  const rules = report(); const errors = report(); const nfc = nfcErrors(pkg);
  if (isTable(pkg)) wholeTable(pkg, null, [], rules);
  // One mistake is one error, at the deeper path, and text not in NFC is always reported (evaluation.md, Load report).
  for (const { code, path, what } of rules.list()) {
    const other = nfc.get(declarationOf(path));
    if (code !== 'load' || !other || !`${other.path}/`.startsWith(`${path}/`)) errors.add(path, what, code);
  }
  for (const { code, path, what } of nfc.values()) errors.add(path, what, code);
  return errors.list();
}

// Whether the package id is the family's or one below it, on whole path segments.
export const inFamily = (id, family) => id === family || id.startsWith(`${family}/`);

// The minor release of a document's `language`; every release is a 1.x.
export const release = ({ language }) => Number(language.split('/1.')[1]);

export function catalogErrors(pkg, doc) {
  if (pkg.for !== doc.id) return [{ code: 'load', path: '#/for', what: `not a package for ${doc.id}` }];
  const errors = report();
  const family = Object.values(doc.tables ?? {}).find((t) => Object.hasOwn(t, 'catalog'))?.catalog;
  if (family === undefined || !inFamily(pkg.id, family)) errors.add('#/id', `not in the package family ${family}`, 'catalogFamily');
  const enums = enumsOf(doc);
  inputColumns(doc, enums, pkg, [], errors);
  declaredTargets(doc, pkg, [], errors);
  if (release(pkg) > release(doc)) errors.add('#/language', `${pkg.language} is later than the definition's language`);
  for (const [id, { type }] of Object.entries(pkg.columns)) {
    if (!isObject(type)) continue;
    if (!enums.has(type.enum)) { errors.add(pointer('columns', id, 'type'), `no enum ${type.enum}`); continue; }
    for (const [row, cells] of Object.entries(pkg.rows)) {
      const cell = own(cells, id) ?? null;
      if (cell !== null && literalFault(type, cell, enums, false)) errors.add(pointer('rows', row, id), `not a member of ${type.enum}`);
    }
  }
  // The column of each accessory's article number.
  const numbers = new Map(Object.entries(pkg.columns).filter(([, c]) => c.role === 'article' && c.accessory !== undefined).map(([id, c]) => [c.accessory, id]));
  for (const [id, { input }] of Object.entries(pkg.accessories ?? {})) {
    const named = own(doc.inputs, input);
    if (named?.type !== 'boolean' || (named.scope ?? 'type') !== 'type') { errors.add(pointer('accessories', id, 'input'), 'names no boolean, type-scoped input'); continue; }
    if (!Object.hasOwn(pkg.columns, input)) continue;
    // A row that selects the accessory itself offers it; a default can still be switched off beside the row.
    for (const [row, cells] of Object.entries(pkg.rows)) {
      if (own(cells, input) === true && (own(cells, numbers.get(id)) ?? null) === null) errors.add(pointer('rows', row, numbers.get(id)), `row ${row} sets ${input} and gives accessory ${id} no number`);
    }
  }
  return errors.list();
}

// The accessories of package `pkg` that a type node with `values`, stored values by input id, selects
// (spec-sketch.md, Accessories): `accessories`, each with its fields in the row's `cells`, and `missing`, the
// inputs that select one the row gives no article number. `field` maps a role to the member it gives.
export function selectedAccessories(doc, { accessories = {}, columns }, cells, values, field) {
  const selected = {}; const missing = [];
  for (const id of sorted(accessories)) {
    const { input } = accessories[id];
    if ((own(values, input) ?? own(doc.inputs, input)?.default) !== true) continue;
    const fields = Object.entries(columns).filter(([column, { accessory }]) => accessory === id && (own(cells, column) ?? null) !== null)
      .map(([column, { role }]) => [field[role], cells[column]]);
    if (fields.some(([name]) => name === 'articleNumber')) selected[id] = Object.fromEntries(fields); else missing.push(input);
  }
  return { accessories: selected, missing: [...new Set(missing)].sort() };
}

// The inputs a table's rows are compared by (value-resolution.md, Tables that check themselves):
// those of its `input` columns, a material's and a slot's left out.
export const comparedInputs = (doc, { columns }) => sorted(columns).filter((id) => columns[id].role === 'input'
  && own(doc.inputs, id) && doc.inputs[id].type !== 'material' && !doc.inputs[id].type.slot);
// Whether a type node with `values`, stored values by input id, leaves an instance-scoped input a table
// compares without a value: the occurrence is checked in its place.
export const leavesOpen = (doc, table, values) => comparedInputs(doc, table)
  .some((id) => doc.inputs[id].scope === 'instance' && own(values, id) === undefined);
// The inputs, in order, whose value in `values`, stored values by input id, is not the one the row `row`
// gives, when they are the values of another row, but for those the type node, whose own values are
// `onType`, leaves open: an instance-scoped input it holds no value for.
export function otherRowInputs(doc, table, row, values, onType) {
  const rows = matchingRows(doc, table, values);
  if (!rows.length || rows.includes(row)) return [];
  return comparedInputs(doc, table).filter((id) => !matchingRows(doc, { columns: { [id]: table.columns[id] }, rows: { [row]: table.rows[row] } }, values).length)
    .filter((id) => doc.inputs[id].scope !== 'instance' || own(onType, id) !== undefined);
}
// The ids, in order, of the rows of a table or package that hold `values`, stored values by input id.
// An input without a value has its default, or is unset, as a `null` cell is.
export function matchingRows(doc, table, values) {
  const stored = (v) => (v == null ? null : si(v));
  const by = comparedInputs(doc, table).map((id) => [id, own(values, id) ?? stored(doc.inputs[id].default)]);
  return sorted(table.rows).filter((row) => by.every(([id, v]) => stored(own(table.rows[row], id)) === v));
}
