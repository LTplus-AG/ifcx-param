/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// The lint of `frameConvention` (docs/spec-sketch.md, Frame convention) and of property names
// (docs/export-ifc4.md, Values and properties).
import { bounds } from './bounds.js';
import { isObject, own, short, token } from './document.js';

/** Metres. Catalogues give lengths in whole millimetres, so an offset of up to half of one is
 * rounding in the data and not another origin. */
const NEAR = 5e-4;
/** The sine of 0.1 deg, below which two directions are parallel: where such lines cross says
 * nothing. Catalogue angles are given in steps of 0.5 deg or more. */
const PARALLEL = 1.75e-3;

const sub = (a, b) => a.map((v, i) => v - b[i]);
const dot = (a, b) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
const cross = (a, b) => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
const along = ({ point, direction }, t) => point.map((v, i) => v + t * direction[i]);
const distance = (p, line) => Math.hypot(...cross(sub(p, line.point), line.direction));

/** The centreline of a port: the line through its frame's origin along its axis. */
function centreline({ frame }) {
  const axis = frame.axis ?? [0, 0, 1];
  const length = Math.hypot(...axis);
  return { point: frame.origin, direction: axis.map((v) => v / length) };
}

/** The point where all of `lines`, two or more, meet. Undefined when they do not, or are one line. */
function meeting(lines) {
  const [first, ...rest] = lines;
  const sine = (line) => Math.hypot(...cross(first.direction, line.direction));
  const other = rest.reduce((a, b) => (sine(b) > sine(a) ? b : a));
  if (sine(other) < PARALLEL) return undefined;
  // Halfway between the points of the two lines that lie nearest to each other.
  const between = sub(other.point, first.point);
  const n = cross(first.direction, other.direction);
  const [s, t] = [other, first].map((l) => dot(cross(between, l.direction), n) / dot(n, n));
  const [p, q] = [along(first, s), along(other, t)];
  const middle = p.map((v, i) => (v + q[i]) / 2);
  return lines.every((l) => distance(middle, l) <= NEAR) ? middle : undefined;
}

/** The bounds in mm of what `instance` and its shared children draw as `Body`, one for each that
 * draws any. `outer` holds the frames around the instance. */
function bodies(instance, outer, mesh) {
  const records = Object.entries(instance.records.representations).flatMap(([key, r]) => (key.split('@')[0] === 'Body' ? r : []));
  return [
    ...(records.length ? [bounds(records, outer, mesh)] : []),
    ...Object.values(instance.sharedChildren ?? {}).flatMap((c) => bodies(c, [...c.frames, ...outer], mesh)),
  ];
}

const point = (mm) => `[${mm.map((v) => Math.round(v * 1000) / 1000 + 0).join(', ')}]`;

/**
 * The warnings, at most one, for an origin that does not fit the `frameConvention` of `doc`.
 * `flex(part)` gives that part of the evaluation at the defaults, and `mesh` the supplied mesh of
 * a digest. Defaults that do not evaluate give none, nor does a result the evaluator cut.
 */
export function frameWarnings(doc, flex, mesh) {
  if (own(doc, 'frameConvention') !== 'etim-mc') return [];
  const warn = (message) => [{ path: '#/frameConvention', message }];
  const values = flex('values');
  if (values.sourceHash === undefined || own(values.truncated, '/ports') !== undefined) return [];
  const lines = Object.values(values.ports ?? {}).map(centreline);
  if (lines.length > 1) {
    // Tested on the lines and not on the point: at a shallow angle a small offset of one line moves
    // the point far along the other. Ports that share one centreline pass here too.
    if (lines.every((l) => distance([0, 0, 0], l) <= NEAR)) return [];
    const met = meeting(lines);
    if (met && Math.hypot(...met) <= NEAR) return [];
    if (met) return warn(`at the defaults the centrelines of the ${lines.length} ports meet at ${point(met.map((v) => v * 1000))} mm: etim-mc has the origin at that point`);
  }

  const geometry = flex('geometry');
  if (!geometry.records || geometry.truncated) return [];
  const parts = bodies(geometry, [], mesh);
  if (!parts.length) return [];
  const min = [0, 1, 2].map((i) => Math.min(...parts.map((p) => p.min[i])));
  const max = [0, 1, 2].map((i) => Math.max(...parts.map((p) => p.max[i])));
  const near = NEAR * 1000;
  // Within bounds that may be larger than the solid any plane may be its boundary, so only an
  // origin outside them on every axis is on none.
  const upper = parts.some((p) => p.upperBound);
  const touches = (lo, hi) => (upper ? lo <= near && hi >= -near : Math.min(Math.abs(lo), Math.abs(hi)) <= near);
  if (min.some((lo, i) => touches(lo, max[i]))) return [];
  return warn(`at the defaults the origin is on no boundary plane of the Body, whose bounds are ${point(min)} to ${point(max)} mm: etim-mc has the origin of a surface-mounted object at the mounting surface, and that of an object with several connectors where their centrelines meet`);
}

/** How many of the warnings on names are given. */
const MAX_NAMES = 16;
const last = (key) => key.split('::').at(-1);
const entries = (doc, member) => Object.entries(own(doc, member) ?? {});

/** The names that the expressions in `value`, a part of a canonical document, read. */
function reads(value) {
  const names = new Set();
  const left = [value];
  while (left.length) {
    const v = left.pop();
    if (Array.isArray(v)) for (const item of v) left.push(item);
    else if (isObject(v) && own(v, 'op') === 'ref') names.add(v.args[0]);
    else if (isObject(v)) for (const item of Object.values(v)) left.push(item);
  }
  return names;
}

/** Whether a property of `doc` goes on each instance and not on its type node: it reads an
 * instance-scoped input or the handedness, itself or through derived values. */
function perInstance(doc) {
  const readers = new Map();
  for (const [id, { expr }] of entries(doc, 'derived')) {
    for (const name of reads(expr)) {
      if (!readers.has(name)) readers.set(name, []);
      readers.get(name).push(id);
    }
  }
  const found = new Set(['handedness', ...entries(doc, 'inputs').filter(([, input]) => own(input, 'scope') === 'instance').map(([id]) => id)]);
  // A set also visits what is added on the way.
  for (const name of found) for (const id of readers.get(name) ?? []) found.add(id);
  return (property) => [...reads(property)].some((name) => found.has(name));
}

/** The input that `value`, a property, only repeats: a bare reference to one of `inputs`. */
function repeats(value, inputs) {
  const expr = own(value, 'expr') ?? value;
  return own(expr, 'op') === 'ref' && own(inputs, expr.args[0]) !== undefined ? expr.args[0] : undefined;
}

/** Whether a property that repeats the input `id` is there whenever the input has a value. */
function always(value, id) {
  const when = own(value, 'when');
  return when === undefined || (own(when, 'op') === 'isSet' && own(when.args[0], 'op') === 'ref' && when.args[0].args[0] === id);
}

/**
 * The warnings for properties that an export gives the name of another property or of an input: it takes the
 * last segment of a key, and a clash in one property set is an error there. A property that only repeats an
 * input, `= width`, is a second name for it: it does not clash with that input, and where it has another name
 * the input is not written under its id, which is then free. They are those of the `properties` of `doc`, a
 * definition in canonical form, unless `columnsOnly`, and those of the `property` columns of `tables`, each
 * `[path, columns]`, whose rows give its type nodes. `warnings` holds the first, and `total` counts all.
 */
export function nameWarnings(doc, tables, columnsOnly = false) {
  const warnings = [];
  let total = 0;
  const add = (held, key, path, value) => {
    const name = last(key);
    const other = held.get(name);
    const input = repeats(value, declared);
    if (other === undefined || (input !== undefined && other.input === input)) {
      held.set(name, { input, what: `the property ${short(key)}` });
      return;
    }
    total += 1;
    if (warnings.length === MAX_NAMES) return;
    warnings.push({ path, message: `an IFC export gives this property the name ${short(name)}, as it does ${other.what}; two of one name in one property set are an export error, so use another last segment` });
  };
  const declared = own(doc, 'inputs') ?? {};
  const inputs = entries(doc, 'inputs');
  const properties = entries(doc, 'properties');
  // The `TypeName` is written as the name of the type, so it is no other name of an input.
  const renamed = new Set(properties.flatMap(([key, value]) => {
    const id = repeats(value, declared);
    return id !== undefined && key !== 'bsi::ifc::prop::TypeName' && always(value, id) ? [id] : [];
  }));
  const named = (list) => new Map(list.filter(([id]) => !renamed.has(id)).map(([id]) => [id, { input: id, what: `the input ${id}` }]));
  if (!columnsOnly) {
    // A generated child, which has no type node, holds all of them.
    const all = named(inputs);
    for (const [key, value] of properties) add(all, key, `#/properties/${token(key)}`, value);
  }
  const onInstance = perInstance(doc);
  const onType = properties.filter(([, value]) => !onInstance(value));
  for (const [path, columns] of tables) {
    // A cell is on the type node, which holds nothing of an instance-scoped input.
    const held = named(inputs.filter(([, input]) => own(input, 'scope') !== 'instance'));
    for (const [key] of onType) held.set(last(key), { what: `the property ${short(key)}` });
    for (const [id, column] of Object.entries(columns)) {
      if (own(column, 'role') === 'property') add(held, column.property, `${path}/columns/${token(id)}/property`);
    }
  }
  return { warnings, total };
}
