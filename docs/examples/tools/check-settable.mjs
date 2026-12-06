/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// Checks every IFC attribute the examples set against the settable-attribute allowlist
// (spec/settable-attributes.md): `ifc.type` and `ifc.occurrence` of each definition, source,
// canonical or embedded in an IFCX file, each `element` op's `ifc`, and each `ifcxparam::ifc` key
// on an IFCX node. A literal or stored value must fit the attribute's value kind. Usage:
// node check-settable.mjs <settable-attributes.json> <examples dir>; exits 1 on any failure.
import { readFileSync, readdirSync } from 'node:fs';
import { join } from 'node:path';
import { ENUMERATION_NAME, isLitOf } from './lower.mjs';
import { quantity, VALUE_TYPES } from './units.mjs';

const [listPath, dir] = process.argv.slice(2);
if (!listPath || !dir) { console.error('usage: node check-settable.mjs <settable-attributes.json> <examples dir>'); process.exit(2); }
const { classes } = JSON.parse(readFileSync(listPath, 'utf8'));

// A quantity is `{value, dim}`; `dim` null marks a number stored in an IFCX file, which is SI by rule.
const sameDim = (a, b) => JSON.stringify(Object.entries(a).sort()) === JSON.stringify(Object.entries(b).sort());
const quantityOf = (dim) => (v, ifc) => v !== null && typeof v === 'object' && Number.isFinite(v.value)
  && (v.dim === null || sameDim(v.dim, dim)) && (!ifc.startsWith('IfcPositive') || v.value > 0);
const FITS = {
  string: (v) => typeof v === 'string',
  enum: (v) => typeof v === 'string' && ENUMERATION_NAME.test(v),
  boolean: (v) => typeof v === 'boolean',
  integer: Number.isInteger,
  length: quantityOf(VALUE_TYPES.length.dim),
  area: quantityOf(VALUE_TYPES.area.dim),
};
const KINDS = ['type', 'occurrence'];
let checks = 0; let fails = 0;
const fail = (m) => { fails++; console.log(`FAIL ${m}`); };
// `literalOf` gives the value to check (a quantity as above), or undefined for an expression.
function check(where, cls, kind, attrs, literalOf) {
  for (const [k, v] of Object.entries(attrs || {})) {
    if (k === 'label' || k === 'description') continue;
    checks++;
    if (!cls) { fail(`${where}: no IFC class to check ${kind} attribute ${k} against`); continue; }
    const own = Object.hasOwn(classes, cls) ? classes[cls][kind] : {};
    const row = Object.hasOwn(own, k) ? own[k] : undefined;
    if (!row) { fail(`${where}: ${kind} attribute ${k} is not settable on ${cls}`); continue; }
    const lit = literalOf(v);
    if (lit !== undefined && !FITS[row.value](lit, row.ifc)) fail(`${where}: ${cls} ${kind} ${k} ${JSON.stringify(lit)} does not fit value kind ${row.value} (${row.ifc})`);
  }
}
// Source form: text starting with `=` is an expression; `{q, u}` is a quantity. Canonical form:
// only a `lit` node is a literal, `[value, dim]` for a quantity. A stored IFCX number is SI.
const sourceLiteral = (v) => {
  if (typeof v === 'string' && v.startsWith('=')) return undefined;
  if (v === null || typeof v !== 'object' || !('q' in v)) return v;
  try { return quantity(v); } catch { return { value: NaN, dim: {} }; }
};
const canonicalLiteral = (v) => {
  if (!v || v.op !== 'lit') return undefined;
  const [x, dim] = v.args;
  if (v.args.length === 2) return { value: x, dim };
  return isLitOf(v, (y) => y === null || typeof y !== 'object') ? x : undefined;
};
const storedLiteral = (v) => (typeof v === 'number' ? { value: v, dim: null } : v);
function definition(d, where) {
  const lit = d.form === 'canonical' ? canonicalLiteral : sourceLiteral;
  for (const kind of KINDS) check(where, d.class, kind, d.ifc?.[kind], lit);
  // `element` ops (1.1) at any depth: their `ifc` sets the generated child's occurrence attributes.
  const walk = (x) => {
    if (Array.isArray(x)) { x.forEach(walk); return; }
    if (!x || typeof x !== 'object') return;
    if (x.op === 'element' && x.ifc) check(`${where} element ${x.id}`, x.class, 'occurrence', x.ifc, lit);
    Object.values(x).forEach(walk);
  };
  walk(d.representations);
}

const files = readdirSync(dir).sort();
for (const f of files.filter((n) => n.endsWith('.json'))) {
  const d = JSON.parse(readFileSync(join(dir, f), 'utf8'));
  if (d.kind === 'definition') definition(d, f);
}
for (const f of files.filter((n) => n.endsWith('.ifcx'))) {
  const nodes = JSON.parse(readFileSync(join(dir, f), 'utf8')).data;
  const byPath = new Map(nodes.map((n) => [n.path, n]));
  const classOf = (n) => n.attributes?.['bsi::ifc::class']?.code
    ?? Object.entries(n.inherits || {}).filter(([e]) => e.endsWith('Type')).map(([, p]) => byPath.get(p)?.attributes?.['bsi::ifc::class']?.code).find(Boolean);
  for (const n of nodes) {
    const a = n.attributes || {};
    if (a['ifcxparam::definition']) { const d = JSON.parse(a['ifcxparam::definition']); definition(d, `${f} embedded ${d.id}`); }
    const ifc = a['ifcxparam::ifc'];
    if (!ifc) continue;
    const cls = classOf(n);
    for (const kind of KINDS) check(`${f} node ${n.path}`, cls, kind, ifc[kind], storedLiteral);
  }
}
console.log(`settable attributes: ${checks} checks, ${fails} failures`);
process.exitCode = fails ? 1 : 0;
