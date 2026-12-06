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

const [listPath, dir] = process.argv.slice(2);
if (!listPath || !dir) { console.error('usage: node check-settable.mjs <settable-attributes.json> <examples dir>'); process.exit(2); }
const { classes } = JSON.parse(readFileSync(listPath, 'utf8'));

const ENUMERATION_NAME = /^[A-Z][A-Z0-9_]*$/;
const FITS = {
  string: (v) => typeof v === 'string',
  enum: (v) => typeof v === 'string' && ENUMERATION_NAME.test(v),
  boolean: (v) => typeof v === 'boolean',
  integer: (v) => Number.isInteger(v),
  length: (v) => typeof v === 'number',
  area: (v) => typeof v === 'number',
};
let checks = 0; let fails = 0;
// `literalOf` gives the plain value to check, or undefined for an expression.
function check(where, cls, kind, attrs, literalOf) {
  for (const [k, v] of Object.entries(attrs || {})) {
    if (k === 'label' || k === 'description') continue;
    checks++;
    const row = Object.hasOwn(classes, cls) ? classes[cls][kind][k] : undefined;
    if (!row) { fails++; console.log(`FAIL ${where}: ${kind} attribute ${k} is not settable on ${cls}`); continue; }
    const lit = literalOf(v);
    if (lit !== undefined && !FITS[row.value](lit)) { fails++; console.log(`FAIL ${where}: ${cls} ${kind} ${k} ${JSON.stringify(lit)} does not fit value kind ${row.value} (${row.ifc})`); }
  }
}
// Source form: text starting with `=` is an expression; a quantity `{q, u}` is checked as a
// number. Canonical form: only a `lit` node is a literal.
const sourceLiteral = (v) => (typeof v === 'string' && v.startsWith('=') ? undefined : (v && typeof v === 'object' && 'q' in v ? Number(v.q) : v));
const canonicalLiteral = (v) => (v && v.op === 'lit' ? (Array.isArray(v.args[0]) || typeof v.args[0] === 'object' ? undefined : v.args[0]) : undefined);
function definition(d, where) {
  const lit = d.form === 'canonical' ? canonicalLiteral : sourceLiteral;
  check(where, d.class, 'type', d.ifc?.type, lit);
  check(where, d.class, 'occurrence', d.ifc?.occurrence, lit);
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
    check(`${f} node ${n.path}`, cls, 'type', ifc.type, (v) => v);
    check(`${f} node ${n.path}`, cls, 'occurrence', ifc.occurrence, (v) => v);
  }
}
console.log(`settable attributes: ${checks} checks, ${fails} failures`);
process.exitCode = fails ? 1 : 0;
