/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// The lint of `frameConvention` (docs/spec-sketch.md, Frame convention), of voids (spec/cuts.md) and of property names
// (docs/export-ifc4.md, Values and properties).
import { bounds } from './bounds.js';
import { DIGEST, isObject, own, short, token } from './document.js';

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

/** How far a void has to reach past a face of its host, in mm, and how much of that rounding may take
 * (spec/cuts.md, Overshoot). */
const PAST = 1;
const ROUNDING = 0.002;
/** The flex cases a void is measured in, and by how much the host is changed to see what follows it, in mm. */
const MAX_CASES = 8;
const STEP = 100;
const MM = { mm: 1, cm: 10, dm: 100, m: 1000 };
const millimetres = (v) => (isObject(v) && typeof v.q === 'string' && own(MM, v.u) ? Number(v.q) * MM[v.u] : undefined);
const literal = (mm) => ({ q: String(Math.round(mm * 1e6) / 1e6), u: 'mm' });

/** What the definition takes from its host as a length: `[context, field]` of each. */
function hostLengths(doc) {
  return entries(doc, 'context').flatMap(([name, c]) => (own(c, 'from') !== 'parent' ? []
    : entries(c, 'provides').filter(([, field]) => own(field, 'type') === 'length').map(([field]) => [name, field])));
}

/** Why a void from `lo` to `hi` along an axis falls short in a host `deep` mm deep, whose faces it
 * follows, or undefined. Where the host stands along that axis is not known here, so only the depth is certain. */
function shortIn(lo, hi, deep) {
  const depth = hi - lo;
  const near = (a, b) => Math.abs(a - b) < PAST - ROUNDING;
  if (depth < deep + 2 * (PAST - ROUNDING)) return `it is ${Math.round(depth * 1000) / 1000} mm deep, and it takes ${deep + 2 * PAST} mm to be ${PAST} mm past both faces`;
  const end = [[lo, 0], [hi, deep]].find(([at, face]) => near(at, face));
  return end && `it ends at ${Math.round(end[0] * 1000) / 1000 + 0} mm, and a host with its faces at 0 mm and ${deep} mm has one there`;
}

/**
 * The warnings for what `doc`, of 1.1, takes away from its host: one for each `cutOut` of a definition
 * without a void, which cuts nothing, and one for each void that falls short of the host (spec/cuts.md,
 * Overshoot). `flex(values, context, handedness)` gives the geometry, and `mesh` the supplied mesh of a digest. A
 * void is measured in the first flex cases that give the host and then at the defaults in a host of 300 mm,
 * along each axis on which it grows with the host.
 */
export function voidWarnings(doc, flex, mesh) {
  if (own(doc, 'language') !== 'ifcx-param/1.1') return [];
  const face = own(doc, 'interface');
  const voids = entries(face, 'voids');
  if (!voids.length) {
    return entries(face, 'envelopes').filter(([, e]) => own(e, 'kind') === 'cutOut').map(([id]) => ({
      path: `#/interface/envelopes/${token(id)}`,
      message: 'a cutOut cuts nothing: no host gets a hole from it. From 1.1 a definition declares what it takes away in interface.voids, in place of the cutOut',
    }));
  }
  const lengths = hostLengths(doc);
  if (!lengths.length) return [];
  const drawn = (values, context, handedness) => {
    const result = flex(values, context, handedness);
    if (!result?.records || result.truncated) return {};
    const held = Object.entries(result.records.representations).filter(([key, r]) => key.split('.')[0] === 'Void' && r.length);
    return Object.fromEntries(held.map(([key, r]) => [key, bounds(r, [], mesh)]));
  };
  const all = own(doc, 'flex') ?? [];
  const cases = all.slice(0, MAX_CASES).map((c, i) => [`in flex case ${i}`, own(c, 'values') ?? {}, own(c, 'context') ?? {}]);
  const assumed = {};
  for (const [name, field] of lengths) (assumed[name] ??= {})[field] = literal(300);
  cases.push(['at the defaults, in a host of 300 mm,', {}, assumed]);
  const found = new Map();
  for (const [where, values, { handedness, ...context }] of cases) {
    if (found.size === voids.length) break;
    const given = lengths.map(([name, field]) => [name, field, millimetres(own(own(context, name), field))]).filter(([, , mm]) => mm > 0);
    const at = given.length ? drawn(values, context, handedness) : {};
    if (!Object.keys(at).length) continue;
    for (const [name, field, deep] of given) {
      const grown = drawn(values, { ...context, [name]: { ...context[name], [field]: literal(deep + STEP) } }, handedness);
      for (const [key, b] of Object.entries(at)) {
        const id = key === 'Void' ? voids[0][0] : key.slice('Void.'.length);
        const more = own(grown, key);
        if (!more || found.has(id)) continue;
        for (const i of [0, 1, 2]) {
          const follows = Math.abs(more.max[i] - more.min[i] - (b.max[i] - b.min[i]) - STEP) < ROUNDING;
          const why = follows && shortIn(b.min[i], b.max[i], deep);
          if (!why) continue;
          found.set(id, `${where} this void may not reach through its host along ${'xyz'[i]} (${name}.${field} is ${deep} mm): ${why}. A cut with it is refused with voidOvershoot`);
          break;
        }
      }
    }
  }
  const warnings = voids.filter(([id]) => found.has(id)).map(([id]) => ({ path: `#/interface/voids/${token(id)}`, message: found.get(id) }));
  if (all.length > MAX_CASES) warnings.push({
    path: `#/flex/${MAX_CASES}`,
    message: `The void overshoot check covers only the first ${MAX_CASES} of ${all.length} flex cases and the defaults. Move a later case into the first ${MAX_CASES} to check it.`,
  });
  return warnings;
}

/** How many of the warnings on names are given, and of those on meshes. */
const MAX_NAMES = 16;
const last = (key) => key.split('::').at(-1);
const entries = (doc, member) => Object.entries(own(doc, member) ?? {});

/** The number of edges of a supplied mesh that do not lie between two triangles which face the same way:
 * 0 for a closed one. Points at one place count as one, since a mesh may repeat a corner in each triangle.
 * Counted once for each mesh of a bundle. 0 too for one of another shape, which the evaluator refuses. */
const openEdges = (() => {
  const known = new WeakMap();
  return (mesh) => {
    if (known.has(mesh)) return known.get(mesh);
    const { points, faceVertexIndices: at } = mesh;
    if (at.length % 3 || !points.every(Array.isArray) || !at.every((i) => points[i] !== undefined)) return 0;
    const places = new Map();
    const place = points.map((p) => {
      const key = p.join();
      if (!places.has(key)) places.set(key, places.size);
      return places.get(key);
    });
    // Each edge from its lower to its higher point: how often it runs that way less how often back.
    const runs = new Map();
    for (let i = 0; i < at.length; i += 3) {
      for (const [from, to] of [[at[i], at[i + 1]], [at[i + 1], at[i + 2]], [at[i + 2], at[i]]]) {
        const [a, b] = [place[from], place[to]];
        const key = Math.min(a, b) * places.size + Math.max(a, b);
        if (a !== b) runs.set(key, (runs.get(key) ?? 0) + (a < b ? 1 : -1));
      }
    }
    const open = [...runs.values()].filter((n) => n !== 0).length;
    known.set(mesh, open);
    return open;
  };
})();

/** The warnings for the supplied meshes that are not closed, which is allowed (Annex C item 51). `found`
 * holds the place and the digest of each, of which the first of a digest counts, and `mesh` gives the
 * mesh of a digest or undefined. `warnings` holds the first, and `total` counts all. */
export function meshWarnings(found, mesh) {
  const first = new Map();
  for (const [path, digest] of found) if (!first.has(digest)) first.set(digest, path);
  const warnings = [];
  let total = 0;
  for (const [digest, path] of first) {
    const held = mesh(digest);
    const open = held ? openEdges(held) : 0;
    if (!open) continue;
    total += 1;
    if (total <= MAX_NAMES) warnings.push({ path, message: `the supplied mesh ${digest} is not closed: ${open} of its edges ${open === 1 ? 'does' : 'do'} not lie between two triangles that face the same way. It is placed as it is, but a volume or a section taken from it may be wrong` });
  }
  return { warnings, total };
}

/** The place and the text of each digest that a string of `doc` holds. */
export function digestsIn(doc) {
  const found = [];
  const left = [['#', doc]];
  while (left.length) {
    const [path, v] = left.pop();
    if (typeof v === 'string') for (const [digest] of v.matchAll(DIGEST)) found.push([path, digest]);
    // Last first, so that the places come in the order of the document.
    if (Array.isArray(v)) for (let i = v.length - 1; i >= 0; i--) left.push([`${path}/${i}`, v[i]]);
    else if (isObject(v)) for (const [key, held] of Object.entries(v).reverse()) left.push([`${path}/${token(key)}`, held]);
  }
  return found;
}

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

/** The warnings for the keys of `repeat`s in `doc`, a definition in canonical form, that are built from the index alone and not
 * marked `ordinal`: such a key names a place in the count, so a part keeps the identity of the one that stood there before
 * (docs/spec-sketch.md, `repeat`; Annex C item 26). `warnings` holds the first, and `total` counts all. */
export function keyWarnings(doc) {
  const derived = own(doc, 'derived') ?? {};
  const closed = (expr) => {
    const names = reads(expr);
    // A set also visits what is added on the way.
    for (const name of names) for (const read of reads(own(own(derived, name), 'expr'))) names.add(read);
    return [...names].filter((name) => own(derived, name) === undefined);
  };
  const warnings = [];
  let total = 0;
  const left = [['#/representations', own(doc, 'representations')]];
  while (left.length) {
    const [path, v] = left.pop();
    if (Array.isArray(v)) for (let i = v.length - 1; i >= 0; i--) left.push([`${path}/${i}`, v[i]]);
    else if (isObject(v)) {
      if (own(v, 'op') === 'repeat' && own(v, 'key') !== undefined && own(v, 'keyKind') !== 'ordinal') {
        const names = closed(v.key);
        if (names.every((name) => name === v.index)) {
          total += 1;
          if (total <= MAX_NAMES) warnings.push({ path: `${path}/key`, message: `this key is built from the index ${v.index} alone, so a part keeps its identity by its place in the count, and not by what it is. Build the key from what tells the parts apart, or say "keyKind": "ordinal" where the place is what counts, as for the steps of a stair` });
        }
      }
      for (const member of ['ops', 'body', 'cases'].reverse()) if (own(v, member) !== undefined) left.push([`${path}/${member}`, v[member]]);
      if (own(v, 'op') === undefined) for (const [key, held] of Object.entries(v).reverse()) if (!['ops', 'body', 'cases'].includes(key)) left.push([`${path}/${token(key)}`, held]);
    }
  }
  return { warnings, total };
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
