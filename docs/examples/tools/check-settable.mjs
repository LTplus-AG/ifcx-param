/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// Checks every IFC attribute the examples set against the settable-attribute allowlist
// (spec/settable-attributes.md): `ifc.type` and `ifc.occurrence` of each definition, source,
// canonical or embedded in an IFCX file, each `element` op's `ifc`, and each `ifcxparam::ifc` key
// on an IFCX node. A literal or stored value must fit the attribute's value kind. Then runs fixed
// cases, each of which must pass or fail as named. Usage:
// node check-settable.mjs <settable-attributes.json> <examples dir>; exits 1 on any failure.
import { readFileSync, readdirSync } from 'node:fs';
import { join } from 'node:path';
import { isLitOf } from './lower.mjs';
import { ifcAttributes } from './types.mjs';
import { quantity, VALUE_TYPES } from './units.mjs';

const [listPath, dir] = process.argv.slice(2);
if (!listPath || !dir) { console.error('usage: node check-settable.mjs <settable-attributes.json> <examples dir>'); process.exit(2); }
const list = readFileSync(listPath, 'utf8');
const { classes, enumerations } = JSON.parse(list);
// types.mjs reads a copy beside it.
const stale = list !== readFileSync(new URL('settable-attributes.json', import.meta.url), 'utf8');
if (stale) console.log(`FAIL docs/examples/tools/settable-attributes.json differs from ${listPath}`);

// A quantity is `{value, dim}`; `dim` null marks a number stored in an IFCX file, which is SI by rule.
const sameDim = (a, b) => JSON.stringify(Object.entries(a).sort()) === JSON.stringify(Object.entries(b).sort());
const quantityOf = (dim) => (v, row) => v !== null && typeof v === 'object' && Number.isFinite(v.value)
  && (v.dim === null || sameDim(v.dim, dim)) && (!row.ifc.startsWith('IfcPositive') || v.value > 0);
// A dimensionless value: a quantity of no dimension, or a bare number, in a normalised ratio's 0..1.
const ratio = (v, row) => [v, v?.value].some(Number.isFinite) && (typeof v === 'number' || v.dim === null || sameDim(v.dim, {}))
  && (row.ifc !== 'IfcNormalisedRatioMeasure' || ((x) => x >= 0 && x <= 1)(v.value ?? v));
// `FITS[kind](value, row, schemas)`: an enumeration value must be a member in a schema that covers the class.
const FITS = {
  string: (v) => typeof v === 'string',
  enum: (v, row, schemas) => typeof v === 'string' && schemas.some((s) => enumerations[row.ifc]?.[s]?.includes(v)),
  boolean: (v) => typeof v === 'boolean',
  integer: Number.isInteger,
  length: quantityOf(VALUE_TYPES.length.dim),
  area: quantityOf(VALUE_TYPES.area.dim),
  pressure: quantityOf(VALUE_TYPES.pressure.dim),
  dimensionless: ratio,
};
const KINDS = ['type', 'occurrence'];
const MALFORMED = { value: NaN, dim: {} };
const isPlain = (x) => x !== null && typeof x === 'object' && !Array.isArray(x);

// Literals: `literalOf(v, row)` gives the value to check, or undefined for an expression.
// Canonical form: only a `lit` node is a literal, `[value, dim]` for a quantity; any other node is
// an expression, and a value that is not a node is malformed.
const canonicalLiteral = (v) => {
  if (!isPlain(v) || !('op' in v)) return MALFORMED;
  if (v.op !== 'lit' || !Array.isArray(v.args)) return undefined;
  if (v.args.length === 2) return isPlain(v.args[1]) ? { value: v.args[0], dim: v.args[1] } : MALFORMED;
  return isLitOf(v, () => true) ? v.args[0] : MALFORMED;
};
// Source form: text starting with `=` and an AST node other than `lit` are expressions; `{q, u}`
// is a quantity; any other value is the literal itself.
const sourceLiteral = (v) => {
  if (typeof v === 'string' && v.startsWith('=')) return undefined;
  if (isPlain(v) && 'op' in v) return canonicalLiteral(v);
  if (!isPlain(v) || !('q' in v)) return v;
  try { return quantity(v); } catch { return MALFORMED; }
};
// A stored IFCX number for a quantity is SI.
const storedLiteral = (v, row) => (typeof v === 'number' && VALUE_TYPES[row.value]?.dim ? { value: v, dim: null } : v);

// Returns the failures of one attribute map.
function check(where, cls, kind, attrs, literalOf) {
  const out = [];
  for (const [k, v] of ifcAttributes(attrs)) {
    if (!cls) { out.push(`${where}: no IFC class to check ${kind} attribute ${k} against`); continue; }
    const own = (Object.hasOwn(classes, cls) && classes[cls][kind]) || {};
    const row = Object.hasOwn(own, k) ? own[k] : undefined;
    if (!row) { out.push(`${where}: ${kind} attribute ${k} is not settable on ${cls}`); continue; }
    if (!Object.hasOwn(FITS, row.value)) { out.push(`${where}: ${cls} ${kind} ${k} has value kind ${row.value}, which this check does not know`); continue; }
    const lit = literalOf(v, row);
    if (lit !== undefined && !FITS[row.value](lit, row, classes[cls].schemas)) out.push(`${where}: ${cls} ${kind} ${k} ${JSON.stringify(v)} does not fit value kind ${row.value} (${row.ifc})`);
  }
  return out;
}
const count = (attrs) => ifcAttributes(attrs).length;

// `element` ops (1.1) at any depth set their generated child's occurrence attributes.
function definition(d, where) {
  const lit = d.form === 'canonical' ? canonicalLiteral : sourceLiteral;
  const maps = KINDS.map((kind) => [where, d.class, kind, d.ifc?.[kind]]);
  const walk = (x) => {
    if (Array.isArray(x)) { x.forEach(walk); return; }
    if (!isPlain(x)) return;
    if (x.op === 'element' && x.ifc) maps.push([`${where} element ${x.id}`, x.class, 'occurrence', x.ifc]);
    Object.values(x).forEach(walk);
  };
  walk({ ...d, ifc: undefined });
  return maps.map((m) => [...m, lit]);
}
function ifcxMaps(file, f) {
  const nodes = file.data;
  const byPath = new Map(nodes.map((n) => [n.path, n]));
  const classOf = (n) => n.attributes?.['bsi::ifc::class']?.code
    ?? Object.entries(n.inherits || {}).filter(([e]) => e.endsWith('Type')).map(([, p]) => byPath.get(p)?.attributes?.['bsi::ifc::class']?.code).find(Boolean);
  const maps = [];
  for (const n of nodes) {
    const a = n.attributes || {};
    if (a['ifcxparam::definition']) { const d = JSON.parse(a['ifcxparam::definition']); maps.push(...definition(d, `${f} embedded ${d.id}`)); }
    const ifc = a['ifcxparam::ifc'];
    if (ifc) for (const kind of KINDS) maps.push([`${f} node ${n.path}`, classOf(n), kind, ifc[kind], storedLiteral]);
  }
  return maps;
}

let checks = 0; let fails = 0;
const files = readdirSync(dir).sort();
const maps = [
  ...files.filter((n) => n.endsWith('.json')).map((f) => [f, JSON.parse(readFileSync(join(dir, f), 'utf8'))])
    .filter(([, d]) => d.kind === 'definition').flatMap(([f, d]) => definition(d, f)),
  ...files.filter((n) => n.endsWith('.ifcx')).flatMap((f) => ifcxMaps(JSON.parse(readFileSync(join(dir, f), 'utf8')), f)),
];
for (const m of maps) {
  checks += count(m[3]);
  for (const msg of check(...m)) { fails++; console.log(`FAIL ${msg}`); }
}
console.log(`settable attributes: ${checks} checks, ${fails} failures`);

// Fixed cases: [name, maps, false for valid, or a fragment a failure message must hold]. Every case
// must check at least one attribute, so a case whose maps the checker never reaches disagrees.
const src = (cls, ifc) => definition({ form: 'source', class: cls, ifc }, 'case');
const can = (cls, ifc) => definition({ form: 'canonical', class: cls, ifc }, 'case');
const elem = (cls, ifc) => definition({ form: 'source', class: 'IfcStair', representations: [{ identifier: 'Body', ops: [{ op: 'element', id: 'e', class: cls, ifc }] }] }, 'case');
const lit = (...args) => ({ op: 'lit', args });
const node = (cls, ifc) => ifcxMaps({ data: [{ path: 'p', attributes: { 'bsi::ifc::class': { code: cls }, 'ifcxparam::ifc': ifc } }] }, 'case');
const CASES = [
  ['valid source values', src('IfcDoor', { type: { PredefinedType: 'DOOR', ParameterTakesPrecedence: false, Description: 'd' }, occurrence: { OverallWidth: { q: '900', u: 'mm' }, Tag: '= tag' } }), false],
  ['valid canonical values', can('IfcWindow', { occurrence: { OverallWidth: lit(1.2, { m: 1 }), ObjectType: lit('x'), PartitioningType: lit('SINGLE_PANEL') } }), false],
  ['a source AST node other than lit is an expression', src('IfcStair', { occurrence: { Description: { op: 'ref', args: ['x'] } } }), false],
  ['valid stored values', node('IfcStairFlight', { occurrence: { NumberOfRisers: 12, RiserHeight: 0.17, PredefinedType: 'STRAIGHT' } }), false],
  ['valid element op values', elem('IfcStairFlight', { NumberOfTreads: 11, PredefinedType: 'CURVED' }), false],
  ['an enumeration member of IFC4.3 only', src('IfcDoor', { type: { OperationType: 'LIFTING_HORIZONTAL' } }), false],
  ['an owned attribute on a type', src('IfcDoor', { type: { Name: 'x' } }), 'is not settable'],
  ['a type Tag', src('IfcDoor', { type: { Tag: 'x' } }), 'is not settable'],
  ['an owned attribute on an element op', elem('IfcMember', { Name: 'x' }), 'is not settable'],
  ['an inherited Object key', src('IfcDoor', { type: { constructor: 'x' } }), 'is not settable'],
  ['an inherited Object key as class', src('__proto__', { type: { PredefinedType: 'X' } }), 'is not settable'],
  ['an owned attribute on an element in an envelope', definition({ form: 'source', class: 'IfcStair', interface: { envelopes: { e: { op: 'element', id: 'f', class: 'IfcMember', ifc: { Representation: 'x' } } } } }, 'case'), 'is not settable'],
  ['a lower-case enumeration value', src('IfcDoor', { type: { PredefinedType: 'door' } }), 'does not fit value kind'],
  ['BANANA as a door PredefinedType, source', src('IfcDoor', { type: { PredefinedType: 'BANANA' } }), 'does not fit value kind'],
  ['BANANA as a door OperationType, canonical', can('IfcDoor', { type: { OperationType: lit('BANANA') } }), 'does not fit value kind'],
  ['BANANA stored as a type PredefinedType', node('IfcPipeFitting', { type: { PredefinedType: 'BANANA' } }), 'does not fit value kind'],
  ['a member of another enumeration', src('IfcDoor', { type: { PredefinedType: 'WASHHANDBASIN' } }), 'does not fit value kind'],
  ['WIGGLY on an element op', elem('IfcStairFlight', { PredefinedType: 'WIGGLY' }), 'does not fit value kind'],
  ['a string for a boolean', src('IfcDoor', { type: { ParameterTakesPrecedence: 'no' } }), 'does not fit value kind'],
  ['an area for a length, source', src('IfcDoor', { occurrence: { OverallWidth: { q: '2', u: 'm2' } } }), 'does not fit value kind'],
  ['an area for a length, canonical', can('IfcDoor', { occurrence: { OverallWidth: lit(2, { m: 2 }) } }), 'does not fit value kind'],
  ['a null dimension, canonical', can('IfcDoor', { occurrence: { OverallWidth: lit(2, null) } }), 'does not fit value kind'],
  ['a bare value in canonical form', can('IfcDoor', { type: { PredefinedType: 'DOOR' } }), 'does not fit value kind'],
  ['zero for a positive length', src('IfcDoor', { occurrence: { OverallWidth: { q: '0', u: 'm' } } }), 'does not fit value kind'],
  ['a negative stored length', node('IfcDoor', { occurrence: { OverallWidth: -1 } }), 'does not fit value kind'],
  ['a length for a string, canonical', can('IfcDoor', { occurrence: { Description: lit(0.9, { m: 1 }) } }), 'does not fit value kind'],
  ['a document enum member for an enumeration, canonical', can('IfcDoor', { type: { OperationType: lit({ enum: 'E', member: 'm' }) } }), 'does not fit value kind'],
  ['a source lit node of the wrong kind', src('IfcDoor', { type: { ParameterTakesPrecedence: lit('X') } }), 'does not fit value kind'],
  ['a tendon ratio and prestress, source', src('IfcTendon', { occurrence: { FrictionCoefficient: { q: '0.35', u: '1' }, PreStress: { q: '1200', u: 'N/mm2' } } }), false],
  ['a tendon ratio at its bounds, canonical', [...can('IfcTendon', { occurrence: { FrictionCoefficient: lit(0) } }), ...can('IfcTendon', { occurrence: { FrictionCoefficient: lit(1, {}) } })], false],
  ['a stored tendon ratio and prestress', node('IfcTendon', { occurrence: { FrictionCoefficient: 0.2, PreStress: 1.2e9 } }), false],
  ['a ratio above 1', src('IfcTendon', { occurrence: { FrictionCoefficient: { q: '1.01', u: '1' } } }), 'does not fit value kind'],
  ['a negative stored ratio', node('IfcTendon', { occurrence: { FrictionCoefficient: -0.1 } }), 'does not fit value kind'],
  ['a pressure for a ratio', src('IfcTendon', { occurrence: { FrictionCoefficient: { q: '0.2', u: 'bar' } } }), 'does not fit value kind'],
  ['a force for a pressure', src('IfcTendon', { occurrence: { PreStress: { q: '200', u: 'kN' } } }), 'does not fit value kind'],
  ['a fraction for an integer', node('IfcStairFlight', { occurrence: { NumberOfRisers: 12.5 } }), 'does not fit value kind'],
];
let caseFails = 0;
for (const [name, cms, expect] of CASES) {
  if (!cms.some((m) => count(m[3]) > 0)) { caseFails++; console.log(`FAIL case "${name}": checks no attribute`); continue; }
  const msgs = cms.flatMap((m) => check(...m));
  const ok = expect === false ? msgs.length === 0 : msgs.some((x) => x.includes(expect));
  if (!ok) { caseFails++; console.log(`FAIL case "${name}": ${expect === false ? `rejected: ${msgs[0]}` : `no failure holding "${expect}"`}`); }
}
console.log(`settable attribute cases: ${CASES.length} cases, ${caseFails} disagreements`);
process.exitCode = stale || fails || caseFails ? 1 : 0;
