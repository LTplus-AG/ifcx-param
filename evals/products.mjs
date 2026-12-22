/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// The tasks that write a whole product from its spec sheet, and their score. The sheet names no id of a
// definition, so nothing here compares one: the reply says which of its inputs or rows each choice of
// the sheet is, and the score measures what the definition then gives (README.md, Products).
import { readFileSync } from 'node:fs';
import { isDeepStrictEqual } from 'node:util';

import { quantity } from '../docs/examples/tools/units.mjs';
import { bounds as boundsOf, place } from '../npm/tools/bounds.js';
import { isObject } from '../npm/tools/document.js';

const read = (path) => readFileSync(new URL(path, import.meta.url), 'utf8');

/** The products: the IFC class of each, and the choices its prompt names. A list has the words of the
 * sheet; a size in mm that the user sets freely is `mm`. */
const PRODUCTS = [
  { name: 'wall-basin', classes: ['IfcSanitaryTerminal'], choices: { model: ['45', '55', '65', '80'], 'siphon cover': ['without', 'with'] } },
  { name: 'pipe-elbow', classes: ['IfcPipeFitting'], choices: { 'pipe d': ['18', '22', '28', '35', '54'], angle: ['90', '45', '30'] } },
  { name: 'duct-silencer', classes: ['IfcDuctSilencer'], choices: { type: ['20', '30'], B: 'mm', H: 'mm', L: ['750', '1000', '1500'] } },
];
/** The examples of the package that are one of these products or its data. */
const HELD_OUT = ['sanitary/wall-basin', 'sanitary/wall-basin-catalog', 'pipe/copper-elbow', 'pipe/copper-elbow-dims', 'hvac/splitter-silencer'].map((id) => `example.org/${id}`);

const listed = (choices) => Object.entries(choices).map(([name, of]) => (
  `- "${name}": ${of === 'mm' ? 'a size, so {"input": "<id of its input, of the type length>"}' : `one of ${of.map((o) => `"${o}"`).join(', ')}, so an object with an entry for each of them`}`)).join('\n');

const prompt = (sheet, choices) => `Write the ifcx-param definition of this product from its data sheet: one document in source form of the language ifcx-param/1.0, with an id, a version and flex cases of your own. Everything the sheet states about sizes, models and connections goes into that one document, without a data package beside it.

- The representation "Body" has the solids at the place and with the axes that the sheet gives.
- The ports are the connections of the sheet and no others.
- The article or order number of what is chosen is the value of a property, a derived value, or a cell of the table row that is chosen, in a table with input columns.
- A choice that the sheet does not offer gives an error or a failed check of severity "error", and no geometry.

${sheet}
End your reply with one fenced json block and nothing after it: {"choices": …, "doc": the complete definition}. "choices" says how to set in your definition what the sheet lets a buyer choose:

${listed(choices)}

An entry of a list is {"values": {"<input id>": <value as in a flex case>, …}} or, for a row of a table with input columns, {"row": "<row id>"}. An offered entry sets the same whatever else is chosen, and one that is the default may set nothing: {"values": {}}.`;

export const productTasks = () => PRODUCTS.map(({ name, classes, choices }) => {
  const { cases, refused } = JSON.parse(read(`hidden/${name}.json`));
  return { id: `product-${name}`, attempts: 3, heldOut: HELD_OUT, prompt: prompt(read(`sheets/${name}.md`), choices), product: { classes, choices, cases, refused } };
});

/** Sizes in mm match within this. */
const MM = 0.01;
/** Directions match within this, about 0.006 degrees. */
const TURN = 1e-4;
const near = (a, b, by) => Array.isArray(a) && a.length === b.length && a.every((v, i) => Math.abs(v - b[i]) <= by);
const sub = (a, b) => a.map((v, i) => v - b[i]);
const dot = (a, b) => a.reduce((n, v, i) => n + v * b[i], 0);

/** Takes a point to the coordinates inside `frames`: the inverse of `place`, whose axes are orthonormal. */
function into(frames) {
  const at = place(frames);
  const origin = at([0, 0, 0]);
  const axes = [[1, 0, 0], [0, 1, 0], [0, 0, 1]].map((e) => sub(at(e), origin));
  return (p) => axes.map((a) => dot(sub(p, origin), a));
}

/** Whether the profile holds the point `[u, v]` of its plane. */
function inProfile({ frame, ...p }, point) {
  const [u, v] = frame ? into([frame])([...point, 0]) : point;
  if (p.profile === 'polygon') {
    return p.points.reduce((within, [x, y], i) => {
      const [a, b] = p.points.at(i - 1);
      return (y > v) !== (b > v) && u < ((a - x) * (v - y)) / (b - y) + x ? !within : within;
    }, false);
  }
  const [x, y] = [u - p.origin[0], v - p.origin[1]];
  const wall = p.wall ?? Infinity;
  if (p.radius !== undefined) return Math.hypot(x, y) <= p.radius && Math.hypot(x, y) >= p.radius - wall;
  const depth = Math.min(x, p.x - x, y, p.y - y);
  return depth >= 0 && depth <= wall;
}

/** Whether the solid of `record` holds the point `p` in metres. */
function holds(record, p) {
  const { block, record: kind, frames = [], depth, angle, profile, operation, operands } = record;
  if (kind === 'boolean') {
    // Its operands place it (spec/hashes-records.md, H2).
    const [first, ...others] = operands.map((r) => holds(r, p));
    return operation === 'difference' ? first && !others.includes(true) : first || others.includes(true);
  }
  if (kind !== 'extrude' && kind !== 'revolve') throw new Error(`a solid of the kind ${kind} is not measured`);
  const [x, y, z] = into(frames)(p);
  if (block) return [x, y, z].every((v, i) => v >= Math.min(...block['xyz'[i]]) && v <= Math.max(...block['xyz'[i]]));
  if (kind === 'extrude') return z >= Math.min(0, depth) && z <= Math.max(0, depth) && inProfile(profile, [x, y]);
  // (u, v) goes to (u cos t, v, -u sin t) (spec/ops.md, Revolve orientation).
  const turned = (Math.atan2(-z, x) + 2 * Math.PI) % (2 * Math.PI);
  return turned <= angle && inProfile(profile, [Math.hypot(x, z), y]);
}

/** Whether a port in SI is the connection `want` of the sheet, in mm. */
function samePort(port, want) {
  const { origin, axis, refDirection = [1, 0, 0] } = port.frame;
  const unit = (v) => v.map((x) => x / Math.hypot(...v));
  if (!near(origin.map((v) => v * 1000), want.at, MM) || !near(unit(axis ?? [0, 0, 1]), want.axis, TURN)) return false;
  if (port.domain !== want.domain || port.flow !== want.flow || (want.system && !want.system.includes(port.system))) return false;
  if (!want.section) return port.height === undefined && near([port.size * 1000], [want.size], MM);
  // `size` is measured along refDirection: along x it is B, along z it is H.
  const [x, , z] = unit(refDirection).map(Math.abs);
  const [size, height] = z > x ? want.section.toReversed() : want.section;
  return Math.max(x, z) > 1 - TURN && near([port.size * 1000, (port.height ?? NaN) * 1000], [size, height], MM);
}

/** `{row?, values}` for the choices `choose` of a case, by what the reply says of each. */
function setting(product, said, choose) {
  const rows = [];
  const values = {};
  for (const [name, option] of Object.entries(choose)) {
    const of = said[name];
    if (product.choices[name] === 'mm') values[of.input] = { q: String(option), u: 'mm' };
    else {
      if (of[option].row !== undefined) rows.push(of[option].row);
      Object.assign(values, of[option].values);
    }
  }
  if (new Set(rows).size > 1) throw new Error(`the choices name the rows ${rows.join(' and ')}, and one can be chosen`);
  return { ...(rows.length && { row: rows[0] }), values };
}

/** What is wrong with the `choices` of a reply, or undefined. */
function wrongChoices(product, said) {
  if (!isObject(said)) return 'the reply holds no choices';
  for (const [name, of] of Object.entries(product.choices)) {
    if (!isObject(said[name])) return `no choice ${name}`;
    if (of === 'mm') {
      if (typeof said[name].input !== 'string') return `no input for ${name}`;
      continue;
    }
    for (const option of of) {
      const set = said[name][option];
      if (!isObject(set) || (set.row === undefined && !isObject(set.values)) || !['string', 'undefined'].includes(typeof set.row)) return `no values or row for ${name} ${option}`;
    }
  }
  return undefined;
}

/** The value of an input or a cell, a quantity in SI, and null when there is none. */
const plain = (v) => (isObject(v) && 'q' in v ? quantity(v) : v ?? null);

/**
 * What `doc` is evaluated with where `row` is named and `values` are given: `values`, those of the row
 * included, and the `cells` of the rows chosen. A row is chosen by the values in force, defaults
 * included, whether or not it is named: the one row of its table whose input cells they equal.
 */
function chosen(doc, row, values) {
  const tables = Object.values(doc.tables ?? {}).filter((t) => t.rows);
  const inputs = ({ columns }) => Object.keys(columns).filter((id) => columns[id].role === 'input');
  // A material and a slot choose no row (spec/value-resolution.md, Tables that check themselves).
  const compared = (t) => inputs(t).filter((id) => { const { type } = doc.inputs[id]; return typeof type === 'string' ? type !== 'material' : isObject(type) && 'enum' in type; });
  const named = tables.find((t) => row !== undefined && Object.hasOwn(t.rows, row));
  const given = named ? inputs(named).map((id) => [id, named.rows[row][id]]).filter(([, v]) => v != null) : [];
  const set = { ...Object.fromEntries(given), ...values };
  const inForce = (id) => set[id] ?? doc.inputs[id].default;
  const cells = tables.filter((t) => compared(t).length).flatMap((t) => {
    const fit = Object.values(t.rows).filter((r) => compared(t).every((id) => isDeepStrictEqual(plain(r[id]), plain(inForce(id)))));
    return fit.length === 1 ? Object.values(fit[0]) : [];
  });
  return { values: set, cells };
}

/**
 * The score of `reply`, `{choices, doc}`, as `score` gives it. The rules, of which `check` and `choices`
 * must hold before anything is measured:
 *
 * - `check`: `param_check` is clean, and the document is in source form.
 * - `choices`: the reply says how to set each choice that the prompt names.
 * - `class`: the IFC class is one of `product.classes`.
 * - `own`: the document has at least two flex cases that differ, and all of its cases pass.
 * - `bounds`: at each hidden case, the bounds of the Body are those of the sheet.
 * - `points`: the solids of the Body hold the points `inside` and none of the points `outside`.
 * - `ports`: the ports are the connections of the sheet, in any order and under any id.
 * - `articles`: a property, a derived value or a cell of the row that the values choose is the number.
 * - `refused`: each choice that the sheet does not offer gives no geometry.
 */
export function scoreProduct({ tools, records }, { product }, reply) {
  const parts = Object.fromEntries(['check', 'choices', 'class', 'own', 'bounds', 'points', 'ports', 'articles', 'refused'].map((k) => [k, false]));
  const notes = [];
  const end = (own) => ({ pass: Object.values(parts).every(Boolean), parts, notes, ...(own && { own }) });
  const doc = typeof reply?.doc === 'string' ? parsed(reply.doc) : reply?.doc;
  if (!isObject(doc)) {
    notes.push('the reply holds no document');
    return end();
  }
  try {
    const checked = tools.param_check({ doc });
    parts.check = checked.ok && doc.form === 'source';
    const wrong = wrongChoices(product, reply.choices);
    parts.choices = !wrong;
    if (wrong) notes.push(wrong);
    if (!checked.ok) notes.push(`param_check: ${[...new Set((checked.diagnostics ?? []).map((d) => d.diagnostic.code))].join(', ') || 'refused'}`);
    if (wrong || !checked.ok) return end();

    parts.class = product.classes.includes(doc.class);
    const mine = tools.param_cases({ doc });
    const distinct = (doc.flex ?? []).filter((c, i, all) => all.findIndex((d) => isDeepStrictEqual(c, d)) === i).length;
    parts.own = mine.ok && distinct >= 2;

    // Each rule holds until a case breaks it.
    for (const rule of ['bounds', 'points', 'ports', 'articles', 'refused']) parts[rule] = true;
    const broken = (rule, choose, note) => {
      parts[rule] = false;
      notes.push(`${rule} at ${JSON.stringify(choose)}: ${note}`.slice(0, 600));
    };
    for (const want of product.cases) {
      const at = setting(product, reply.choices, want.choose);
      const flexed = tools.param_flex({ doc, ...at });
      if (!flexed.ok) {
        const why = (flexed.diagnostics ?? []).map((d) => d.diagnostic.code ?? d.diagnostic.check).join(', ') || 'refused';
        for (const rule of ['bounds', 'points', 'ports', 'articles']) broken(rule, want.choose, why);
        continue;
      }
      const { values, cells } = chosen(doc, at.row, at.values);
      const body = records(doc, values);
      const { min, max } = body.length ? boundsOf(body, [], () => ({ points: [] })) : {};
      if (!min || !near(min, want.bounds[0], MM) || !near(max, want.bounds[1], MM)) broken('bounds', want.choose, `expected ${JSON.stringify(want.bounds)}, got ${JSON.stringify([min, max])}`);
      for (const [key, inside] of [['inside', true], ['outside', false]]) {
        const other = want[key].filter((p) => body.some((r) => holds(r, p.map((v) => v / 1000))) !== inside);
        if (other.length) broken('points', want.choose, `not ${key}: ${JSON.stringify(other)}`);
      }
      const ports = Object.values(flexed.ports ?? {});
      const missing = want.ports.filter((p) => ports.filter((q) => samePort(q, p)).length !== 1);
      if (missing.length || ports.length !== want.ports.length) broken('ports', want.choose, `${ports.length} ports, not among them ${JSON.stringify(missing)}`);
      const texts = [...Object.values(flexed.properties ?? {}), ...Object.values(flexed.derived ?? {}), ...cells];
      if (!texts.some((v) => String(v) === want.article)) broken('articles', want.choose, `no value is ${want.article}`);
    }
    for (const choose of product.refused) {
      if (tools.param_preview({ doc, ...setting(product, reply.choices, choose) }).ok) broken('refused', choose, 'it gives geometry');
    }
    return end(mine.summary);
  } catch (e) {
    notes.push(`the measuring stopped: ${e.message}`);
    // A rule that was not measured to its end does not hold.
    for (const rule of ['bounds', 'points', 'ports', 'articles', 'refused']) parts[rule] = false;
    return end();
  }
}

function parsed(text) {
  try {
    return JSON.parse(text);
  } catch {
    return undefined;
  }
}
