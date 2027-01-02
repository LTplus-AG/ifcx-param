/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// The static type of a lowered expression (spec/types-numerics.md, spec/builtins.md), and the load
// rules of `ifc` attributes that need it (spec/settable-attributes.md).
import { readFileSync } from 'node:fs';
import { jcs, own } from './canon.mjs';
import { MAX_EXPONENT, VALUE_TYPES } from './units.mjs';

// A type as the vectors write it: 'integer', 'boolean', 'string', {enum}, a dimension object
// ({} is dimensionless) or an array for a list; also 'material' and {slot} for those inputs.
// `declared` gives a declaration's type, or null for one of release 1.2, which is not typed yet.
const declared = (t) => {
  if (typeof t !== 'string') return Object.hasOwn(t, 'slot') ? { slot: true } : t;
  return t === 'material' ? t : own(VALUE_TYPES, t) ? VALUE_TYPES[t].dim ?? t : null;
};
const isDim = (t) => t !== null && typeof t === 'object' && !Array.isArray(t) && !Object.hasOwn(t, 'enum') && !Object.hasOwn(t, 'slot');
const isNumber = (t) => t === 'integer' || isDim(t);
const dimOf = (t) => (t === 'integer' ? {} : t);
const isValue = (t) => t !== 'material' && !Object.hasOwn(Object(t), 'slot');
const same = (a, b) => jcs(a) === jcs(b);
// The one type two types share, or undefined: `integer` and `{}` give `{}`, lists go by element.
function unify(a, b) {
  if (Array.isArray(a) && Array.isArray(b)) {
    const items = a.length === b.length ? a.map((x, i) => unify(x, b[i])) : [undefined];
    return items.includes(undefined) ? undefined : items;
  }
  if (same(a, b)) return a;
  return isNumber(a) && isNumber(b) && same(dimOf(a), dimOf(b)) ? {} : undefined;
}
// Whether an expression of type `t` may stand where `want` is declared.
export const fits = (t, want) => { const u = unify(t, want); return u !== undefined && same(u, want); };

// An ill-typed expression, with its registry code.
export class IllTyped extends Error {
  constructor(message, code = 'load') { super(message); this.code = code; }
}
const wrong = (op, types) => { throw new IllTyped(`${op} does not take ${types.map(jcs).join(', ')}`); };
// The dimension of a product (`sign` 1) or quotient (-1), and one with each exponent through `f`.
export const combineDims = (a, b, sign) => {
  const r = { ...a };
  for (const [k, e] of Object.entries(b)) { r[k] = (r[k] ?? 0) + sign * e; if (!r[k]) delete r[k]; }
  return r;
};
export const scaleDim = (d, f) => Object.fromEntries(Object.entries(d).map(([k, e]) => [k, f(e)]).filter(([, e]) => e));
// The type `t`, read or computed, with every exponent of a dimension within its limit.
const within = (t) => {
  if (isDim(t) && Object.values(t).some((e) => Math.abs(e) > MAX_EXPONENT)) throw new IllTyped('a unit exponent outside 32-bit range', 'limitExponent');
  return t;
};
// The signature of each typed operator and builtin: its result type over the types `t` of its
// arguments `args`, or undefined where it does not take them. One without a signature here is pending.
const number = (f) => ([a], args) => (isNumber(a) ? f(a, args) : undefined);
const allOf = (want, to) => (t) => (t.every((x) => x === want) ? to : undefined);
const unified = (t) => (t.every(isNumber) ? t.reduce((a, b) => (a === undefined ? a : unify(a, b))) : undefined);
const unifiedTo = (to) => (t) => unified(t) && to;
const product = (sign) => (t) => {
  if (!t.every(isNumber)) return undefined;
  return sign > 0 && t.every((x) => x === 'integer') ? 'integer' : combineDims(dimOf(t[0]), dimOf(t[1]), sign);
};
const equal = ([a, b]) => (Array.isArray(a) || unify(a, b) === undefined ? undefined : 'boolean');
const rounded = number((a) => (same(dimOf(a), {}) ? 'integer' : a));
const trig = ([a]) => (same(a, { rad: 1 }) ? {} : undefined);
// limitListLength, which the `flatten` calls of one expression share at load (spec/limits.md).
const LIST_LENGTH = 10000;
let flattened = 0;
// The one type the elements of a list unify to, left to right; an empty list has none.
const element = (list) => (Array.isArray(list) && list.length ? list.reduce((a, b) => (a === undefined ? a : unify(a, b))) : undefined);
// switch(on, key, value, ..., default): each key comparable with `on` and equal to no other, the
// values unified.
const switched = ([on, ...rest], [, ...args]) => {
  const keys = []; const values = [];
  rest.forEach((t, i) => (i % 2 === 0 && i + 1 < rest.length ? keys : values).push([t, args[i].args?.[0]]));
  const given = keys.map(([, v]) => (typeof v === 'object' ? v.member : v));
  if (!keys.every(([t]) => equal([on, t])) || new Set(given).size !== given.length) return undefined;
  return element(values.map(([t]) => t));
};
const flatten = ([lists]) => {
  if (!Array.isArray(lists) || !lists.every(Array.isArray)) return undefined;
  flattened += lists.reduce((n, l) => n + l.length, 0);
  if (flattened > LIST_LENGTH) throw new IllTyped(`the flatten calls of one expression give more than ${LIST_LENGTH} elements`, 'limitListLength');
  return lists.flat();
};
const SIGNATURES = {
  neg: number((a) => a), abs: number((a) => a),
  '!': allOf('boolean', 'boolean'), '&&': allOf('boolean', 'boolean'), '||': allOf('boolean', 'boolean'),
  '+': unified, '-': unified, min: unified, max: unified, roundTo: unified, '*': product(1), '/': product(-1),
  '<': unifiedTo('boolean'), '<=': unifiedTo('boolean'), '>': unifiedTo('boolean'), '>=': unifiedTo('boolean'), approx: unifiedTo('boolean'),
  '==': equal, '!=': equal, if: ([c, a, b]) => (c === 'boolean' ? unify(a, b) : undefined),
  floor: rounded, ceil: rounded, round: rounded,
  sqrt: number((a) => (Object.values(dimOf(a)).every((e) => e % 2 === 0) ? scaleDim(dimOf(a), (e) => e / 2) : undefined)),
  pow: number((a, args) => scaleDim(dimOf(a), (e) => e * args[1].args[0])),
  div: allOf('integer', 'integer'), mod: allOf('integer', 'integer'),
  sin: trig, cos: trig, tan: trig, atan2: unifiedTo({ rad: 1 }),
  switch: switched, len: ([a]) => (Array.isArray(a) ? 'integer' : undefined), at: ([a, i]) => (i === 'integer' ? element(a) : undefined),
  sum: ([a]) => { const t = element(a); return isNumber(t) ? t : undefined; }, flatten,
  concat: allOf('string', 'string'), format: number((a) => (same(dimOf(a), {}) ? 'string' : undefined)),
};
const nameType = (doc, name) => {
  if (name === 'handedness') return 'string';
  if (doc.indices?.has(name)) return 'integer';
  const datum = own(doc.datums, name);
  if (datum) return Object.hasOwn(datum, 'frame') ? null : VALUE_TYPES.length.dim;
  const decl = own(doc.inputs, name) ?? own(doc.derived, name);
  return decl ? declared(decl.type) : null;
};
// The type of the field a path reads, or null where it reads none that is declared.
const fieldType = (doc, [name, field, ...rest]) => {
  const decl = rest.length ? undefined : own(own(doc.context, name)?.provides, field);
  return decl ? declared(decl.type) : null;
};
// Whether `n` reads something without a type yet, which leaves the whole expression untyped
// (lowering rule 10): a field path on no context, a frame datum, a lambda variable, a builtin
// without a signature, a lookup in a package, an input of a 1.2 type.
function pending(n, doc) {
  switch (n.op) {
    case 'lit': case 'isSet': case 'isBound': return false;
    case 'ref': return n.args.length > 1 ? fieldType(doc, n.args) === null : (!own(doc.tables, n.args[0]) && nameType(doc, n.args[0]) === null);
    case 'lookup': return !own(doc.tables, n.args[0].args[0])?.columns || pending(n.args[1], doc);
    case 'list': return n.args.some((x) => pending(x, doc));
    default: return !Object.hasOwn(SIGNATURES, n.op) || n.args.some((x) => pending(x, doc));
  }
}
// The type of the lowered expression `n` in document `doc`, or null where typing is pending. An
// ill-typed expression throws an IllTyped. `doc.indices`, where given, is the set of repeat indices
// in scope, each an integer.
export const typeOf = (n, doc) => { flattened = 0; return pending(n, doc) ? null : check(n, doc); };
function check(n, doc) {
  const a = n.args;
  const values = (xs) => {
    const t = xs.map((x) => check(x, doc));
    return t.every(isValue) ? t : wrong('a value', t);
  };
  const named = (map, type) => (own(map, a[0].args[0]) ? type : wrong(n.op, [a[0].args[0]]));
  switch (n.op) {
    case 'lit': {
      const [v, dim] = a;
      if (dim !== undefined) return within(dim);
      return typeof v === 'object' ? { enum: v.enum } : typeof v === 'number' ? 'integer' : typeof v;
    }
    case 'ref': if (a.length > 1) return fieldType(doc, a); return own(doc.tables, a[0]) ? wrong('a value', [`table ${a[0]}`]) : nameType(doc, a[0]);
    case 'list': return values(a);
    case 'isSet': return named(doc.inputs, 'boolean');
    case 'isBound': return named(doc.context, 'boolean');
    case 'lookup': {
      const { keys, columns } = doc.tables[a[0].args[0]]; const column = a[2].args[0];
      if (a[1].args.length !== keys.length) throw new IllTyped('lookup takes one key value per key column');
      const role = [column, ...keys].find((k) => own(columns, k)?.role !== 'lookup');
      if (role !== undefined) throw new IllTyped(`lookup reads ${role}, which is not a lookup column`);
      values(a[1].args).forEach((t, i) => { if (unify(t, declared(columns[keys[i]].type)) === undefined) wrong(`key column ${keys[i]}`, [t]); });
      return declared(columns[column].type);
    }
    default: {
      const t = values(a);
      return within(SIGNATURES[n.op](t, a) ?? wrong(n.op, t));
    }
  }
}

// A copy of spec/settable-attributes.json, so a copy of the examples folder runs on its own;
// check-settable.mjs checks that the two are equal.
const { classes, enumerations } = JSON.parse(readFileSync(new URL('settable-attributes.json', import.meta.url), 'utf8'));
// The bound an IFC type puts on a value (decisions 3 and 4).
const BOUNDS = { IfcPositiveLengthMeasure: (v) => v > 0, IfcNormalisedRatioMeasure: (v) => v >= 0 && v <= 1 };
const row = (cls, node, name) => own(own(own(classes, cls), node), name);
// The evaluation error of `ifc.<node>.<name>` on class `cls` at the SI value `v`: `ifcEnumeration`
// for a string that is no member of its enumeration in a schema covering the class (decision 7),
// `ifcBound` for a value outside its IFC bound, otherwise undefined.
export function ifcValueError(cls, node, name, v) {
  const r = row(cls, node, name);
  if (r?.value === 'enum') return classes[cls].schemas.some((s) => own(enumerations[r.ifc], s)?.includes(v)) ? undefined : 'ifcEnumeration';
  return own(BOUNDS, r?.ifc)?.(v) ?? true ? undefined : 'ifcBound';
}
// The load error of attribute `name` of `node` (`type` or `occurrence`) on class `cls`, whose
// lowered expression in `doc` is `n`: {code, message}, or null. The checks run in the crate's order.
// A pending type is no error here.
export function ifcError(cls, node, name, n, doc) {
  const r = row(cls, node, name);
  const error = (message, code = 'load') => ({ code, message });
  if (!r) return error(`is not settable on ${cls}`);
  const literal = n.op === 'lit' ? n.args[0] : undefined;
  let t;
  try { t = typeOf(n, doc); } catch (e) {
    if (!(e instanceof IllTyped)) throw e;
    return error(`is ill-typed: ${e.message}`, e.code);
  }
  // A value kind is the declared type of its name (rule 6); an enumeration value is a string.
  if (t !== null && !fits(t, r.value === 'enum' ? 'string' : declared(r.value))) return error(`is of type ${jcs(t)}, not of value kind ${r.value}`);
  if (literal === undefined || !ifcValueError(cls, node, name, literal)) return null;
  return r.value === 'enum' ? error(`is not an enumeration value of ${r.ifc}: ${literal}`) : error(`is outside the bound of ${r.ifc}`, 'ifcBound');
}
// The attributes of an `ifc.type` or `ifc.occurrence` map: every member but its `label` and
// `description` metadata.
export const ifcAttributes = (map) => Object.entries(map ?? {}).filter(([k]) => k !== 'label' && k !== 'description');
// The load errors of a lowered definition's `ifc`, each {code, path, message}, `path` a JSON Pointer.
// An attribute whose path `malformed` holds for is not read: its expression is no valid node.
export const ifcErrors = (doc, malformed = () => false) => ['occurrence', 'type'].flatMap((node) => ifcAttributes(doc?.ifc?.[node]).flatMap(([name, n]) => {
  const path = `/ifc/${node}/${name.replace(/~/g, '~0').replace(/\//g, '~1')}`;
  const e = malformed(path) ? null : ifcError(doc.class, node, name, n, doc);
  return e ? [{ ...e, path }] : [];
}));
