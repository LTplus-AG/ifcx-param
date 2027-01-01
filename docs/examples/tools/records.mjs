/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// Evaluation projections, digests, hash preimages, the baked node and the ifcx-param key table.
import { digestOf, uuidv5, ID_NS, own, definitionKey } from './canon.mjs';
import { norm, si, VALUE_TYPES } from './units.mjs';
import { everyEntry } from './booleans.mjs';
import { LANGUAGES, propExpr, isAstNode, isPlainObject } from './lower.mjs';
import { boundContext } from './evaluate.mjs';

/** Whether an export knows the release that a record or a document declares; without one there is nothing to know. */
export const knowsRelease = (language) => language === undefined || LANGUAGES.includes(language);

// The ifcx-param key table: the core keys, the value, slot and bind prefixes (each followed by
// <definition key>::<id>), and the members of ifcxparam::catalog.
export const PARAM = 'ifcxparam::';
// IFCX schema descriptors in the alpha schema language.
const S = (dataType, extra = {}) => ({ value: { dataType, ...extra } });
const obj = (values, extra = {}) => ({ dataType: 'Object', objectRestrictions: { values }, ...extra });
const str = { dataType: 'String' }; const real = { dataType: 'Real' };
const opt = (d) => ({ ...d, optional: true });
const arr = (value, extra = {}) => ({ dataType: 'Array', arrayRestrictions: { value, ...extra } });
const enumOf = (options) => ({ dataType: 'Enum', enumRestrictions: { options } });
const cutsSchema = opt(arr(obj({ child: str, void: str, digest: str, transform: arr(arr(real, { min: 4, max: 4 }), { min: 4, max: 4 }) })));
// The core schema. spec/schemas/core-1.ifcx is the published copy; spec/tools/check.mjs compares the two.
export const CORE_SCHEMAS = {
  [PARAM + 'ref']: { value: obj({ definition: str, digest: str }) },
  [PARAM + 'row']: S('String'),
  [PARAM + 'catalog']: { value: obj({
    manufacturer: str, uri: str, articleNumber: opt(str), gtin: opt(str), gln: opt(str),
    status: opt(enumOf(['active', 'discontinued'])), successor: opt(str), validFrom: opt(str), validTo: opt(str),
    text: opt({ dataType: 'Object' }), disclaimer: opt({ dataType: 'Object' }), accessories: opt({ dataType: 'Object' }),
    package: opt(str), digest: opt(str),
  }) },
  [PARAM + 'classification']: { value: arr(obj({ system: str, code: str, version: opt(str), uri: opt(str) })) },
  // Evaluated IFC attributes: `type` on a type node, `occurrence` on an occurrence. The allowlist is an ifcx-param check.
  [PARAM + 'ifc']: { value: obj({ type: opt({ dataType: 'Object' }), occurrence: opt({ dataType: 'Object' }) }) },
  // One record schema for every role; which members a role requires is an ifcx-param check.
  [PARAM + 'derived']: { value: obj({
    inputsHash: opt(str), sourceHash: str, dependencies: opt({ dataType: 'Object' }), outputDigest: { dataType: 'Object' },
    context: opt({ dataType: 'Object' }), outputs: opt({ dataType: 'Object' }), ports: opt({ dataType: 'Object' }),
    portsDigest: opt(str), bakeProfileDigest: opt(str),
    cuts: cutsSchema, baseKnown: opt({ dataType: 'Boolean' }), evaluator: str, language: opt(str),
  }) },
  [PARAM + 'baked']: { value: obj({ outputDigest: str }) },
  [PARAM + 'bakeProfile']: { value: obj({ representations: arr(str), cutHeight: opt({ dataType: 'Real', quantityKind: 'Length' }) }) },
  [PARAM + 'definition']: S('String'),
  [PARAM + 'mesh']: S('String'),
  [PARAM + 'stale']: { value: obj({ status: enumOf(['stale', 'failed']), reason: str }) },
};
export const CORE_KEYS = Object.keys(CORE_SCHEMAS);
// The generated-schema projection (spec/schemas/generated-1.json): an input's key family and
// descriptor. Enum values are member ids typed String; membership is checked against the pinned
// definition, so appending a member leaves the descriptor unchanged.
export function inputSchema(input) {
  const t = input.type;
  if (Object.hasOwn(VALUE_TYPES, t)) { const { dataType, quantityKind } = VALUE_TYPES[t]; return ['value', S(dataType, quantityKind ? { quantityKind } : {})]; }
  if (t === 'material') return ['value', { value: obj({ ref: str }) }];
  if (t?.enum !== undefined) return ['value', S('String')];
  if (t?.slot !== undefined) return ['slot', { value: obj({ definition: str, digest: str, values: opt({ dataType: 'Object' }) }) }];
  throw new Error('no encoding for ' + JSON.stringify(t));
}
const INPUT_KINDS = ['value', 'slot', 'bind'];
export const INPUT_KEY_PREFIXES = INPUT_KINDS.map((k) => `${PARAM}${k}::`);
const INPUT_KEY = new RegExp(`^${PARAM}(${INPUT_KINDS.join('|')})::(.+)::([^:]+)$`);
// An input key's kind, definition key and id; null for any other key.
export function parseInputKey(k) {
  const m = INPUT_KEY.exec(k);
  return m && { kind: m[1], key: m[2], id: m[3] };
}
// The stored materials whose `ref` names no node of `nodes`, `{attributes}` by path with all layers composed: the
// warning of ../../../spec/value-resolution.md, Material nodes, for each key on the node that holds it.
export function missingMaterials(nodes) {
  const isRef = (v) => isPlainObject(v) && Object.keys(v).length === 1 && typeof v.ref === 'string';
  const materials = (v, pointer) => (isRef(v) ? [[pointer, v.ref]]
    : Object.entries(isPlainObject(v?.values) ? v.values : {}).flatMap(([id, inner]) => materials(inner, `${pointer}/values/${id.replaceAll('~', '~0').replaceAll('/', '~1')}`)));
  return Object.entries(nodes).flatMap(([node, { attributes }]) => Object.entries(attributes ?? {}).flatMap(([attribute, v]) => {
    const found = attribute.startsWith(`${PARAM}value::`) ? (isRef(v) ? [['', v.ref]] : []) : attribute.startsWith(`${PARAM}slot::`) && !isRef(v) ? materials(v, '') : [];
    return found.filter(([, ref]) => !Object.hasOwn(nodes, ref)).map(([pointer, material]) => ({ node, attribute, ...(pointer && { pointer }), material }));
  }));
}
// Catalog column role to its field in ifcxparam::catalog.
export const ROLE_FIELD = { article: 'articleNumber', gtin: 'gtin', gln: 'gln', status: 'status', successor: 'successor', validFrom: 'validFrom', validTo: 'validTo', text: 'text' };
export const CATALOG_MEMBERS = Object.keys(CORE_SCHEMAS[PARAM + 'catalog'].value.objectRestrictions.values);

const stripPin = (p) => p.split('@')[0];
// Column roles that never affect evaluation.
const NON_EVALUATION_ROLES = new Set(['property', ...Object.keys(ROLE_FIELD)]);
function stripColumns(t) {
  for (const [cid, col] of Object.entries(t.columns || {})) {
    if (NON_EVALUATION_ROLES.has(col.role)) {
      delete t.columns[cid];
      for (const row of Object.values(t.rows || {})) delete row[cid];
    }
  }
  // The pin of a slot value in a cell that is left reduces to its id.
  for (const row of Object.values(t.rows || {})) for (const [id, cell] of Object.entries(row)) if (isSlotValue(cell)) row[id] = slotSource(cell);
}
// Members whose value maps ids (or property, attribute and column names) to entries. A key of such
// a map is an entry, never a member, so an entry named `label` or `description` stays (Annex C item 45).
// `rows` is keyed too, and each of its rows again by column id.
const KEYED = new Set(['inputs', 'enums', 'tables', 'context', 'derived', 'checks', 'datums', 'cases', 'values',
  'anchors', 'ports', 'envelopes', 'outputs', 'voids', 'properties', 'provides', 'columns']);
// Removes every `label` and `description` member, wherever it stands (Annex C item 45). `keys` says
// how `x` is keyed: 'members' for an object with members, 'map' for a keyed map, 'rows' for `rows`.
function dropText(x, keys = 'members') {
  if (Array.isArray(x)) { x.forEach((v) => dropText(v)); return; }
  if (!isPlainObject(x)) return;
  if (keys === 'members') { delete x.label; delete x.description; }
  for (const [k, v] of Object.entries(x)) {
    const child = keys === 'rows' ? 'map' : keys === 'map' ? 'members' : k === 'rows' ? 'rows' : KEYED.has(k) ? 'map' : 'members';
    dropText(v, child);
  }
}
// A stored slot value is the one stored value form with a `definition` member.
const isSlotValue = (v) => isPlainObject(v) && typeof v.definition === 'string';
// A slot value in sourceHash form: its pin reduced to the id, `digest` dropped, and each slot value
// in its `values`, at any depth, reduced the same way (ruled 2026-12-07, maintainer). `values` is
// kept as stored; `emptyValues` writes {} for a slot value that has none, at every depth.
export function slotSource(s, emptyValues = false) {
  const out = { definition: stripPin(s.definition) };
  const values = s.values ?? (emptyValues ? {} : undefined);
  if (values !== undefined) out.values = Object.fromEntries(Object.entries(values).map(([k, v]) => [k, isSlotValue(v) ? slotSource(v, emptyValues) : v]));
  return out;
}
// A literal of a definition in stored form (spec-sketch.md, Stored values), each member of the `values` of
// a slot value included.
export const stored = (lit) => (!isSlotValue(lit) ? si(lit)
  : { ...lit, ...(lit.values && { values: Object.fromEntries(Object.entries(lit.values).map(([k, v]) => [k, si(v)])) }) });
// Evaluation digest: metadata removed only at schema-defined locations, every `label` and
// `description` member included, and every pin reduced to its id.
export function evaluationProjection(doc) {
  const d = structuredClone(doc);
  for (const k of ['version', 'licence', 'outputGrant', 'disclaimer', 'migrations', 'flex',
    'manufacturer', 'uri', 'classification', 'frameConvention']) delete d[k];
  dropText(d);
  for (const members of Object.values(d.enums || {})) {
    for (const m of members) if (typeof m === 'object') delete m.code;
  }
  // A property's displayUnit and ifcProperty are metadata: it projects to its bare expression, and one
  // with a `when` to {expr, when}, at the top level and in an op's properties.
  const bare = (p) => (Object.hasOwn(p, 'when') ? { expr: p.expr, when: p.when } : propExpr(p));
  const bareProperties = (props) => { for (const k of Object.keys(props)) props[k] = bare(props[k]); };
  if (d.properties) bareProperties(d.properties);
  for (const inp of Object.values(d.inputs || {})) {
    delete inp.ui; delete inp.displayUnit; delete inp.ifcProperty;
    if (inp.type && typeof inp.type === 'object' && inp.type.slot && inp.default) inp.default = slotSource(inp.default);
  }
  for (const c of Object.values(d.checks || {})) delete c.message;
  for (const t of Object.values(d.tables || {})) {
    if (t.package) { t.package = stripPin(t.package); delete t.digest; }
    stripColumns(t);
  }
  const ops = (x) => {
    if (Array.isArray(x)) return x.forEach(ops);
    if (!x || typeof x !== 'object') return;
    if (x.op === 'use' && x.ref) x.ref = { definition: stripPin(x.ref.definition) };
    // Only an op has a string `op` and a `properties` member; an AST node has neither of the latter.
    if (typeof x.op === 'string' && x.properties && typeof x.properties === 'object') bareProperties(x.properties);
    Object.values(x).forEach(ops);
  };
  ops(d.representations);
  return d;
}
export const evaluationDigest = (doc) => digestOf(evaluationProjection(doc));
export function packageEvaluationProjection(pkg) {
  const d = structuredClone(pkg);
  for (const k of ['version', 'licence', 'outputGrant', 'migrations', 'label', 'description', 'accessories']) delete d[k];
  stripColumns(d);
  return d;
}

// inputsHash's A (spec/hashes-records.md): from the composed node, ref, row, and the keys of the
// pinned definition that name a declared input (a slot key a slot input, a value key any other).
// No context of 1.1 is bound by a `bind` key (spec/context.md, Later releases).
export function inputsAttributes(attrs, doc) {
  const key = definitionKey(doc.id); const inputs = doc.inputs || {}; const A = {};
  const names = (kind, id) => (kind !== 'bind'
    && Object.hasOwn(inputs, id) && (kind === 'slot') === !!inputs[id].type?.slot);
  for (const [k, v] of Object.entries(attrs)) {
    const p = parseInputKey(k);
    const declared = p && p.key === key && names(p.kind, p.id);
    if (k === PARAM + 'ref' || k === PARAM + 'row' || declared) A[k] = v;
  }
  return A;
}
export const inputsHash = (attrs, doc) => digestOf({ v: 'ifcx-param-inputs/1', attributes: inputsAttributes(attrs, doc) });
// outputDigest: the node's own attributes (layer-composed, nothing inherited) without the
// marker, plus its own inherits map, {} when absent.
export const outputPreimage = (ownAttributes, inherits) => ({ attributes: ownAttributes, inherits: inherits || {} });
export function bakedNode(attributes, inherits) {
  const outputDigest = digestOf(outputPreimage(attributes, inherits));
  const path = uuidv5(ID_NS, 'baked/' + outputDigest);
  const node = { path, attributes: { ...attributes, 'ifcxparam::baked': { outputDigest } } };
  if (inherits && Object.keys(inherits).length) node.inherits = inherits;
  return { node, outputDigest, path };
}
// Normalised input values for sourceHash: every declared input after defaults, a material as its
// node path, a slot as its unpinned definition and values with every nested pin reduced, an unset
// optional of any type as null. A default is in its stored form, the values of a slot default included.
// A material that a use site or a flex case leaves unset, or gets as `{uri}`, is its URI (V5).
export function normValues(doc, given) {
  const out = {};
  for (const [id, inp] of Object.entries(doc.inputs)) {
    const v = own(given, id);
    if (inp.type === 'material') out[id] = v?.ref ?? v?.uri ?? inp.default?.uri ?? null;
    else if (inp.type.slot) { const slot = v ?? (inp.default && stored(inp.default)); out[id] = slot ? slotSource(slot, true) : null; }
    else out[id] = v !== undefined && v !== null ? v : (inp.default !== undefined ? stored(inp.default) : null);
  }
  return out;
}
// The `base` of a cut host from its record: each BodyBase child to its digest, none while `baseKnown` is false.
export const baseOf = ({ baseKnown, outputDigest = {} }) => (baseKnown ? Object.fromEntries(Object.entries(outputDigest).filter(([name]) => /^BodyBase(?:[.@]|$)/.test(name))) : undefined);
// sourceHash preimage; values are the given input values before normalisation.
// A cut host adds `base`, the digests of its BodyBase children (spec/cuts.md, The stamp).
export const sourcePreimage = (doc, { values, context = {}, uses = {}, packages = {}, profile, cuts = [], base }) => ({
  v: 'ifcx-param-source/1', language: doc.language, definition: evaluationDigest(doc), uses, packages,
  bakeProfile: effectiveProfile(doc, profile), values: normValues(doc, values), context, cuts,
  ...(base !== undefined && { base }),
});
// The `context` of that preimage and of the record, from what the contexts of `doc` are `bound` to
// (spec/context.md, Hashes and records): each one that an expression or a `use` names and that is bound, with the
// fields named that its binding has. A `use` that passes one on names all its fields. `handedness` stands
// as it is given.
export function readContext(doc, bound = {}) {
  const named = {}; const passed = new Set();
  const name = (n, fields) => { if (own(doc.context, n)) fields.forEach((f) => (named[n] ??= new Set()).add(f)); };
  const visit = (x) => {
    if (x === null || typeof x !== 'object') return;
    if (isAstNode(x) && x.op === 'ref') { if (own(doc.context, x.args[0])) { named[x.args[0]] ??= new Set(); name(x.args[0], x.args.slice(1, 2)); } return; }
    if (x.op === 'use' && Array.isArray(x.context)) for (const n of x.context) { if (own(doc.context, n)) { named[n] ??= new Set(); passed.add(n); } }
    Object.values(x).forEach(visit);
  };
  visit(doc);
  for (const n of passed) name(n, Object.keys(doc.context[n].provides ?? {}));
  const held = boundContext(doc, bound);
  const out = Object.hasOwn(bound, 'handedness') ? { handedness: bound.handedness } : {};
  if (bound.$mirrorX === true) out.$mirrorX = true;
  for (const [n, fields] of Object.entries(named)) {
    if (own(held, n) == null) continue;
    out[n] = Object.fromEntries(Object.entries(held[n]).filter(([f]) => fields.has(f)).map(([f, v]) => [f, norm(v)]));
  }
  return out;
}
// Effective bake profile: Body plus each listed identifier the definition declares, sorted.
// The entries of an `element` declare as its own do, and envelopes declare Clearance. A definition may have no `representations`; a profile without a list of them asks for none.
export function effectiveProfile(doc, profile) {
  const declared = new Set(everyEntry(doc).map(({ entry }) => entry.identifier));
  if (Object.keys(doc.interface?.envelopes || {}).length) declared.add('Clearance');
  const { representations, cutHeight } = readable(profile) ? profile : { representations: [] };
  const out = { representations: [...new Set(['Body', ...representations.filter((r) => declared.has(r))])].sort() };
  const readsCut = Object.values(doc.context || {}).some((x) => x.kind === 'viewCut');
  if (readsCut && cutHeight !== undefined) out.cutHeight = cutHeight;
  return out;
}
/** Whether a project's bake profile has the list that it needs. */
export const readable = (profile) => Array.isArray(profile?.representations);
// bakeProfileDigest of the record of an instance of `doc` in a file whose project node has `profile`, or none
// (hashes-records.md, Bake profile digest). It needs no evaluator.
export const bakeProfilePreimage = (doc, profile = { representations: ['Body'] }) => ({ v: 'ifcx-param-profile/1', bakeProfile: effectiveProfile(doc, profile) });
export const bakeProfileDigest = (doc, profile) => digestOf(bakeProfilePreimage(doc, profile));
// Lookup tables a definition pins as data packages: table name to {package, digest}.
export const lookupPins = (doc) => Object.fromEntries(Object.entries(doc.tables || {}).filter(([, t]) => t.package));
