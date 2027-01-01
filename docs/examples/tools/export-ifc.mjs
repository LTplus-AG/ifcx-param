/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// The reference exporter: writes one IFCX file as IFC4 or IFC4X3_ADD2 from its baked data alone, by the
// tables of ../../export-ifc4.md. It evaluates nothing; it reads the embedded definitions for types, defaults
// and names only. Openings (v1.1) are not in it. Usage:
// node export-ifc.mjs <file.ifcx> <IFC4|IFC4X3_ADD2> <out.ifc> [--time-stamp <ISO 8601>]
// Prints one line for each loss it reports: whatever is in the file and not in the export, by node path, except what
// the page lists under Skipped nodes. Exits 1 on an export error, after writing what it could.
import { readFileSync, writeFileSync } from 'node:fs';
import { pathToFileURL } from 'node:url';
import { definitionKey, digestOf, globalId, ID_NS, own, sha, uuidv5 } from './canon.mjs';
import { propExpr } from './lower.mjs';
import { recordError } from './ports.mjs';
import { bakeProfileDigest, inputsHash, knowsRelease, outputPreimage, PARAM, readable } from './records.mjs';
import { DERIVED, enumeration, int, StepFile, typed } from './step.mjs';
import { typeOf } from './types.mjs';
import { si, VALUE_TYPES } from './units.mjs';

const readJson = (name) => JSON.parse(readFileSync(new URL(name, import.meta.url), 'utf8'));
const { classes: CLASSES, enumerations: ENUMERATIONS } = readJson('settable-attributes.json');
const STANDARD_SETS = readJson('standard-sets.json');
// What each schema deprecates of the settable list, and what to do with it (export-ifc4.md, Deprecated constructs).
const DEPRECATED = readJson('deprecated.json');

/** What differs between the two target schemas. */
export const SCHEMAS = {
  IFC4: { view: 'ReferenceView_V1.2', uri: 'IfcLabel', elevation: true },
  IFC4X3_ADD2: { view: 'ReferenceView', uri: 'IfcURIReference', elevation: false },
};
// The attributes no definition can set, at their place in the entity: the one they follow.
const UNSETTABLE = { IfcReinforcingBarType: 'BendingShapeCode', IfcReinforcingMeshType: 'BendingShapeCode', IfcTendon: 'CrossSectionArea' };
// The port systems IFC4 lacks.
const NEW_SYSTEMS = ['CATENARY_SYSTEM', 'FIXEDTRANSMISSIONNETWORK', 'MOBILENETWORK', 'MONITORINGSYSTEM', 'OPERATIONALTELEPHONYSYSTEM', 'OVERHEAD_CONTACTLINE_SYSTEM', 'RETURN_CIRCUIT'];
const MEASURES = {
  length: 'IfcLengthMeasure', angle: 'IfcPlaneAngleMeasure', area: 'IfcAreaMeasure', volume: 'IfcVolumeMeasure', mass: 'IfcMassMeasure',
  power: 'IfcPowerMeasure', temperatureDifference: 'IfcThermodynamicTemperatureMeasure', pressure: 'IfcPressureMeasure', time: 'IfcTimeMeasure',
  voltage: 'IfcElectricVoltageMeasure', current: 'IfcElectricCurrentMeasure', volumetricFlow: 'IfcVolumetricFlowRateMeasure', dimensionless: 'IfcReal',
};
const WRITTEN_KINDS = [...Object.keys(MEASURES), 'integer', 'boolean', 'string', 'enum', 'material', 'slot'];
// The units a file has when it writes a value of the measure; the first four are always there.
const UNITS = [
  [null, 'LENGTHUNIT', null, 'METRE'], [null, 'PLANEANGLEUNIT', null, 'RADIAN'], [null, 'AREAUNIT', null, 'SQUARE_METRE'], [null, 'VOLUMEUNIT', null, 'CUBIC_METRE'],
  ['mass', 'MASSUNIT', 'KILO', 'GRAM'], ['power', 'POWERUNIT', null, 'WATT'], ['temperatureDifference', 'THERMODYNAMICTEMPERATUREUNIT', null, 'KELVIN'],
  ['pressure', 'PRESSUREUNIT', null, 'PASCAL'], ['voltage', 'ELECTRICVOLTAGEUNIT', null, 'VOLT'], ['current', 'ELECTRICCURRENTUNIT', null, 'AMPERE'],
  ['time', 'TIMEUNIT', null, 'SECOND'],
];
// The data types of a standard property that take a value type, each with the values it takes.
const ANY = () => true; const ABOVE = (v) => v > 0; const FROM = (v) => v >= 0; const SHORT = (v) => [...v].length <= 255;
const TAKES = {
  length: { IfcLengthMeasure: ANY, IfcPositiveLengthMeasure: ABOVE, IfcNonNegativeLengthMeasure: FROM },
  angle: { IfcPlaneAngleMeasure: ANY, IfcPositivePlaneAngleMeasure: ABOVE },
  ...Object.fromEntries(['area', 'volume', 'mass', 'power', 'pressure', 'time', 'voltage', 'current', 'volumetricFlow'].map((t) => [t, { [MEASURES[t]]: ANY }])),
  dimensionless: { IfcReal: ANY, IfcRatioMeasure: ANY, IfcPositiveRatioMeasure: ABOVE, IfcNormalisedRatioMeasure: (v) => v >= 0 && v <= 1 },
  integer: { IfcInteger: ANY, IfcCountMeasure: ANY }, boolean: { IfcBoolean: ANY, IfcLogical: ANY },
  string: { IfcText: ANY, IfcLabel: SHORT, IfcIdentifier: SHORT }, enum: { IfcLabel: SHORT, IfcText: ANY },
};
// What a node of each role may hold without a report: written by its row of the mapping, or a key the page lists as not exported.
const UNREPORTED = ['definition', 'mesh', 'bakeProfile', 'baked', 'derived'].map((k) => `${PARAM}${k}`).concat('usd::usdgeom::visibility');
const PLACED = ['bsi::ifc::class', 'usd::xformop']; const VALUES = [`${PARAM}value::`, `${PARAM}slot::`];
const WRITES = {
  project: ['bsi::ifc::class'], place: PLACED, passed: PLACED, document: [], material: ['bsi::ifc::material'], baked: ['usd::usdgeom::mesh'], plain: ['usd::usdgeom::mesh', 'usd::xformop'],
  type: ['bsi::ifc::class', 'bsi::ifc::prop::TypeName', ...['ref', 'row', 'catalog', 'classification', 'ifc'].map((k) => `${PARAM}${k}`)],
  occurrence: [...PLACED, 'usd::usdgeom::mesh', ...['ref', 'stale', 'ifc'].map((k) => `${PARAM}${k}`)],
};
const ISO_8601 = /^\d{4}-\d{2}-\d{2}T([01]\d|2[0-3]):[0-5]\d:[0-5]\d(\.\d+)?(Z|[+-][01]\d:[0-5]\d)?$/;
// A date and time that exists: month 13 is no date, and day 30 of February would become a day in March.
const isTime = (s) => { const day = ISO_8601.test(s) ? new Date(`${s.slice(0, 10)}T00:00:00Z`) : NaN; return !Number.isNaN(Number(day)) && day.toISOString().startsWith(s.slice(0, 10)); };
const SPATIAL = { IfcProject: [], IfcSite: ['IfcProject', 'IfcSite'], IfcBuilding: ['IfcProject', 'IfcSite', 'IfcBuilding'], IfcBuildingStorey: ['IfcProject', 'IfcSite', 'IfcBuilding', 'IfcBuildingStorey'] };
// The representations a child name can stand for. `Void` and `BodyBase` are those of hosted openings.
const UUID = /^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$/; const GLOBAL_ID = /^[0-3][0-9A-Za-z_$]{21}$/;
const CHILD = /^([^@.]+)(?:@([^.]+))?(?:\.(.+))?$/; // the identifier, view and part in the name of a child
const IDENTIFIERS = ['Body', 'Clearance', 'FootPrint', 'Annotation', 'Axis', 'Void', 'BodyBase'];
const MESH = 'usd::usdgeom::mesh'; const CLASS = 'bsi::ifc::class'; const MATERIAL = 'bsi::ifc::material'; const TYPE_NAME = 'bsi::ifc::prop::TypeName';

/** An error that drops the entity or occurrence `at`. */
class ExportError extends Error { constructor(at, message) { super(message); this.at = at; } }
const classOf = (node) => node?.attributes[CLASS]?.code;
const lastSegment = (key) => key.split('::').at(-1);
const byKey = (o) => Object.entries(o ?? {}).sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0));
const unique = (list) => [...new Set(list)];
const isProperty = (key) => key.includes('::prop::') && key !== TYPE_NAME && !key.startsWith(PARAM);
// A class that a definition can have, or that no schema lets it have (export error).
const isElement = (cls) => cls !== undefined && Boolean(CLASSES[cls] ?? DEPRECATED.classes[cls]);
const base = (cls) => cls.replace(/StandardCase$/, '');
// The class of the elements a type node is for: its own class can also be the `*Type` itself.
const TYPED = Object.fromEntries(Object.entries(CLASSES).filter(([cls]) => base(cls) === cls).map(([cls, { typeEntity }]) => [typeEntity, cls]));
const typedClass = (node) => own(TYPED, classOf(node)) ?? classOf(node);
// The edge to the type of an occurrence, named after its class: `wallType` for `IfcWall`.
const typeEdge = (cls) => `${cls.charAt(3).toLowerCase()}${cls.slice(4)}Type`;
// An element's own ops belong to its child, never to the node around it.
const elementOps = (x) => {
  if (!x || typeof x !== 'object') return [];
  return x.op === 'element' ? [x] : Object.values(x).flatMap(elementOps);
};
const triangulated = ({ points, faceVertexIndices: f } = {}) => Array.isArray(points) && Array.isArray(f) && f.length > 0 && f.length % 3 === 0
  && points.every((p) => Array.isArray(p) && p.length === 3 && p.every(Number.isFinite)) && f.every((i) => Number.isInteger(i) && i >= 0 && i < points.length);
const same = (list) => list.every((x) => digestOf(x) === digestOf(list[0]));
const sameDim = (a, b) => digestOf(a) === digestOf(b);

/** The nodes of an IFCX file by path, later layers over earlier ones, and its embedded documents by digest. */
export function readFile(file) {
  const nodes = new Map(); const documents = new Map();
  for (const { path, attributes = {}, children = {}, inherits = {} } of file.data) {
    const node = nodes.get(path) ?? { path, attributes: {}, children: {}, inherits: {} };
    Object.assign(node.attributes, attributes); Object.assign(node.children, children); Object.assign(node.inherits, inherits);
    nodes.set(path, node);
  }
  for (const { attributes } of nodes.values()) {
    const text = attributes[`${PARAM}definition`];
    if (text !== undefined) documents.set(sha(text), JSON.parse(text));
  }
  return { nodes, documents };
}

/**
 * Exports the parsed IFCX `file`: `{text, errors, losses}`, each error and loss `{at, message}`. `refused` has the errors
 * of the occurrences that an earlier run could not write, by path: what a type holds depends on those that are written.
 */
export function exportIfc(file, schema, { timeStamp = file.header.timestamp } = {}, refused = new Map()) {
  const target = SCHEMAS[schema];
  const { nodes, documents: embedded } = readFile(file);
  // A document of a release that this exporter does not know does not load.
  const documents = new Map([...embedded].filter(([, doc]) => knowsRelease(doc.language)));
  const step = new StepFile(); const errors = []; const losses = [];
  const told = new Set();
  const lose = (at, message) => { const line = `${at} ${message}`; if (!told.has(line)) { told.add(line); losses.push({ at, message }); } };
  const shared = new Map(); const measures = new Set(); const seen = new Set();
  // A resource written once for each key.
  const once = (key, write) => { if (!shared.has(key)) shared.set(key, write()); return shared.get(key); };

  // Identity: a node's own path, or an anchor and a role. A path that is neither a lower-case UUID nor a GlobalId is hashed.
  const claim = (id) => { if (seen.has(id)) throw new Error(`two entities have the GlobalId ${id}`); seen.add(id); return id; };
  const role = (anchor, name) => claim(globalId(uuidv5(ID_NS, `${anchor}/${name}`)));
  const guid = (path) => (UUID.test(path) ? claim(globalId(path)) : GLOBAL_ID.test(path) ? claim(path) : role(path, '#node'));
  const label = (at, s) => { if (s !== undefined && s !== null && !SHORT(s.normalize('NFC'))) throw new ExportError(at, 'an attribute string is over 255 code points'); return s; };

  // Values. `type` is a value type, `enum`, `material` or `slot`.
  const kindOf = (type) => (typeof type === 'string' ? type : own(type, 'enum') !== undefined ? 'enum' : 'slot');
  const kindOfExpression = (expr, doc, at) => {
    const t = typeOf(expr, doc);
    if (typeof t === 'string') return t;
    if (own(t, 'enum') !== undefined) return 'enum';
    const found = Object.keys(MEASURES).find((k) => sameDim(VALUE_TYPES[k].dim, t));
    if (!found) throw new ExportError(at, `no IFC measure for the dimension ${JSON.stringify(t)}`);
    return found;
  };
  const measured = (kind, type, v) => { if (MEASURES[kind]) measures.add(kind); return typed(type, kind === 'integer' ? int(v) : v); };
  const text = (type, s) => typed(SHORT(s.normalize('NFC')) ? type : 'IfcText', s);
  const valued = new Set(); // the material nodes that a value names by their code
  const valueOf = ({ kind, value }) => {
    if (kind === 'integer') return typed('IfcInteger', int(value));
    if (kind === 'boolean') return typed('IfcBoolean', value);
    if (kind === 'string' || kind === 'enum') return text('IfcLabel', value);
    if (kind === 'slot') return text('IfcLabel', value.definition);
    if (kind === 'material') { valued.add(value.ref); return text('IfcLabel', nodes.get(value.ref).attributes[MATERIAL].code); }
    return measured(kind, MEASURES[kind], value);
  };
  const single = (name, value) => step.add('IfcPropertySingleValue', label(undefined, name), null, value, null);
  const listOf = (name, type, strings) => step.add('IfcPropertyListValue', name, null, strings.map((s) => typed(strings.every((x) => SHORT(x.normalize('NFC'))) ? type : 'IfcText', s)), null);
  const localised = (name, texts) => {
    const entries = byKey(texts);
    return step.add('IfcPropertyTableValue', name, null, entries.map(([tag]) => typed('IfcLabel', tag)), entries.map(([, s]) => typed('IfcText', s)), null, null, null, null);
  };
  const propertySet = (anchor, name, properties, prefix = '') => (properties.length ? [step.add('IfcPropertySet', role(anchor, `${prefix}#pset/${name}`.replace(/\/#pset/, '/pset')), null, name, null, properties)] : []);

  // The keys that value resolution reads (../../../spec/value-resolution.md): the pin, the row, the catalog entry, values,
  // slots and bindings. `composed` gives those of a node, its own over what its edges supply; a key that two edges supply
  // is a conflict, and `inConflict` is one such key of the node or of a node that it inherits from.
  const isResolved = (key) => [`${PARAM}ref`, `${PARAM}row`, `${PARAM}catalog`].includes(key) || [...VALUES, `${PARAM}bind::`].some((v) => key.startsWith(v));
  const composition = new Map();
  const compose = (node) => {
    if (!composition.has(node)) {
      composition.set(node, { keys: {} }); // a node that inherits from itself
      const supplied = Object.values(node.inherits).map((path) => nodes.get(path)).filter(Boolean).map(compose);
      const twice = unique(supplied.flatMap(({ keys }) => Object.keys(keys))).filter((key) => supplied.filter(({ keys }) => own(keys, key) !== undefined).length > 1);
      const keys = Object.fromEntries(supplied.flatMap(({ keys: k }) => Object.entries(k)).filter(([key]) => !twice.includes(key)));
      composition.set(node, { keys: { ...keys, ...Object.fromEntries(Object.entries(node.attributes).filter(([key]) => isResolved(key))) }, inConflict: twice[0] ?? supplied.find((s) => s.inConflict)?.inConflict });
    }
    return composition.get(node);
  };
  const composed = (node) => compose(node).keys; const inConflict = (node) => compose(node).inConflict;
  const pinOf = (node) => composed(node)[`${PARAM}ref`];
  // What an occurrence reads: its own keys over those of its type node, and its pin, which comes through any edge.
  const readBy = (node) => ({ ...(typeNodeOf(node) && composed(typeNodeOf(node))), ...Object.fromEntries(Object.entries(composed(node)).filter(([key]) => key === `${PARAM}ref` || own(node.attributes, key) !== undefined)) });
  // The definition a node pins, or undefined when the file does not hold it.
  const madeFrom = (node) => {
    const pin = pinOf(node); const doc = documents.get(pin?.digest);
    return doc && `${doc.id}@${doc.version}` === pin.definition ? doc : undefined;
  };
  const isInstance = (node) => node.attributes[`${PARAM}derived`] !== undefined || pinOf(node) !== undefined;
  const typeNodeOf = (node) => { const t = classOf(node) && nodes.get(own(node.inherits, typeEdge(classOf(node)))); return t && isElement(typedClass(t)) ? t : undefined; };

  // The first unmet condition of "Fits" for a value and the standard property it names, or the property to write.
  const standard = (cls, onType, predefined, { kind, value, part }, { set, name }, taken) => {
    const sets = STANDARD_SETS[schema]; 
    if (!Object.values(STANDARD_SETS).some((s) => own(s, set))) return { reason: 'standard-sets.json does not hold the set' };
    const rule = own(own(sets, set)?.properties, name);
    if (!rule) return { reason: 'the target schema lacks it' };
    const { template, classes, applicable } = sets[set];
    if (!classes.includes(cls) && !applicable.includes(`${cls}/${predefined}`)) return { reason: 'the set does not apply to the class' };
    if (template.startsWith(onType ? 'PSET_OCCURRENCEDRIVEN' : 'PSET_TYPEDRIVENONLY')) return { reason: 'the set is not for this side of the type' };
    if (taken.has(`${set}/${name}`)) return { reason: 'another value has it' };
    if (rule.kind === 'IfcPropertyEnumeratedValue') {
      return ['enum', 'string'].includes(kind) && rule.values.includes(value) ? { property: () => step.add('IfcPropertyEnumeratedValue', name, null, [typed('IfcLabel', value)], null) } : { reason: 'the value is not in its enumeration' };
    }
    if (!TAKES[kind]?.[rule.type]?.(value)) return { reason: 'its data type does not take the value' };
    if (rule.kind === 'IfcPropertySingleValue') return { property: () => single(name, measured(kind, rule.type, value)) };
    if (rule.kind !== 'IfcPropertyBoundedValue') return { reason: 'it is not a single, bounded or enumerated value' };
    return part !== undefined ? { reason: 'an input with a part is a bound' } : { property: () => step.add('IfcPropertyBoundedValue', name, null, null, null, null, measured(kind, rule.type, value)) };
  };

  // The input of a definition that a key names.
  const inputOf = (doc, key) => Object.entries(doc?.inputs ?? {}).find(([id, { type }]) => key === `${PARAM}${kindOf(type) === 'slot' ? 'slot' : 'value'}::${definitionKey(doc.id)}::${id}`)?.[1];
  // The property sets of a type node or an instance: `IfcxParam_Values` and the standard sets, as [name, properties].
  // `given` has the keys that its inputs are read from.
  const valueSets = (node, { cls, predefined, scopes, onType, taken, given, usedBy }) => {
    const { path } = node; const attributes = { ...given, ...node.attributes }; const doc = madeFrom(node);
    const writes = []; const stored = Object.keys(onType ? attributes : node.attributes).filter((k) => VALUES.some((v) => k.startsWith(v))); const standards = new Map();
    const send = (what, value, property) => {
      if (!property) return false;
      const { property: write, reason } = standard(cls, onType, predefined, value, property, taken);
      if (reason) { lose(path, `${what}: ${property.set}.${property.name} not written: ${reason}`); return false; }
      taken.add(`${property.set}/${property.name}`);
      if (!standards.has(property.set)) standards.set(property.set, []);
      standards.get(property.set).push(write);
      return true;
    };
    const held = Object.keys(attributes).filter(isProperty).sort();
    const untyped = (key, v) => {
      const kind = { number: 'dimensionless', boolean: 'boolean', string: 'string' }[typeof v];
      if (kind) writes.push([lastSegment(key), { kind, value: v }]); else lose(path, `${key}: its value has no IFC type`);
    };
    if (!doc) {
      const release = embedded.get(pinOf(node)?.digest)?.language;
      if (pinOf(node)) lose(path, `the definition is ${knowsRelease(release) ? 'not in the file' : `of ${release}, which this exporter does not know`}: stored values only, typed from JSON`);
      for (const key of stored.sort()) untyped(key, attributes[key]);
      for (const key of held) untyped(key, attributes[key]);
    } else {
      const bare = new Map();
      for (const key of held) {
        const expr = own(doc.properties, key) === undefined ? undefined : propExpr(doc.properties[key]);
        const input = expr?.op === 'ref' && expr.args.length === 1 ? expr.args[0] : undefined;
        if (input !== undefined && own(doc.inputs, input) && scopes.includes(doc.inputs[input].scope ?? 'type')) bare.set(key, input);
      }
      for (const [id, input] of byKey(doc.inputs)) {
        if (!scopes.includes(input.scope ?? 'type')) continue;
        const kind = kindOf(input.type); const key = `${PARAM}${kind === 'slot' ? 'slot' : 'value'}::${definitionKey(doc.id)}::${id}`;
        if (stored.includes(key)) stored.splice(stored.indexOf(key), 1);
        const value = own(attributes, key) === undefined ? si(input.default) : attributes[key];
        if (value === null || value === undefined) continue;
        if (!WRITTEN_KINDS.includes(kind)) { lose(path, `${id}: a ${kind} has no IFC type`); continue; }
        if (kind === 'material' && !nodes.get(value.ref)?.attributes[MATERIAL]) { lose(path, `${id}: a material with no node in the file`); continue; }
        const item = { kind, value, part: input.part }; const names = [...bare].filter(([, i]) => i === id).map(([key]) => key);
        const sent = [[id, input], ...names.map((key) => [key, doc.properties[key]])].map(([what, { ifcProperty }]) => send(what, item, ifcProperty));
        if (!sent.includes(true)) for (const name of names.length ? unique(names.map(lastSegment)) : [id]) writes.push([name, item]);
      }
      for (const key of stored) if (!usedBy?.(key)) lose(path, `${key} is no input of the definition on this side of the type`);
      const columns = Object.values(doc.tables ?? {}).flatMap((t) => Object.values(t.columns ?? documents.get(composed(typeNodeOf(node) ?? node)[`${PARAM}catalog`]?.digest)?.columns ?? {}));
      for (const key of held) {
        if (bare.has(key)) continue;
        const property = own(doc.properties, key); const column = columns.find((c) => c.role === 'property' && c.property === key);
        if (property === undefined && !column) { untyped(key, attributes[key]); continue; }
        const item = { kind: property === undefined ? kindOf(column.type) : kindOfExpression(propExpr(property), doc, path), value: attributes[key] };
        if (!send(key, item, property?.ifcProperty)) writes.push([lastSegment(key), item]);
      }
    }
    writes.sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0));
    const clash = writes.find(([name], i) => i && writes[i - 1][0] === name);
    if (clash) throw new ExportError(path, `two values are named ${clash[0]}`);
    return [['IfcxParam_Values', writes.map(([name, item]) => () => single(name, valueOf(item)))], ...[...standards].sort(([a], [b]) => (a < b ? -1 : 1))];
  };
  const writeSets = (anchor, sets) => sets.flatMap(([name, properties]) => propertySet(anchor, name, properties.map((write) => write())).map((ref) => [name, ref]));

  // Catalog fields: the two sets of a type node or of one of its accessories.
  const catalogSets = (fields, row) => {
    const id = (name, v) => (v === undefined ? [] : [[name, () => single(name, text('IfcIdentifier', v))]]); const lab = (name, v, type = 'IfcLabel') => (v === undefined ? [] : [[name, () => single(name, text(type, v))]]);
    const table = (name, v) => (v === undefined || !Object.keys(v).length ? [] : [[name, () => localised(name, v)]]);
    const f = fields;
    return [
      ['IfcxParam_Catalog', [...lab('Manufacturer', f.manufacturer), ...lab('DefinitionURI', f.uri, target.uri), ...id('ArticleNumber', f.articleNumber), ...id('GTIN', f.gtin), ...id('GLN', f.gln),
        ...lab('Status', f.status), ...lab('Successor', f.successor), ...lab('ValidFrom', f.validFrom, 'IfcDate'), ...lab('ValidTo', f.validTo, 'IfcDate'), ...table('CatalogText', f.text), ...table('Disclaimer', f.disclaimer)]],
      ['Pset_ManufacturerTypeInformation', [...lab('Manufacturer', f.manufacturer), ...id('ArticleNumber', f.articleNumber), ...id('GlobalTradeItemNumber', f.gtin), ...lab('ModelLabel', row)]],
    ].map(([name, properties]) => [name, properties.map(([, write]) => write), properties.map(([p]) => p)]);
  };

  // Entity attributes.
  // `given` in the result is what the key holds once replacements are made.
  const attributesOf = (at, entity, cls, side, stated, typedBy) => {
    const rows = CLASSES[cls][side]; const given = { ...stated };
    const values = {};
    for (let [name, v] of Object.entries(given)) {
      const row = own(rows, name);
      if (!row) { lose(at, `${entity} has no attribute ${name}`); continue; }
      if (own(own(DEPRECATED.attributes, entity), name)?.includes(schema)) { lose(at, `${entity}.${name} is deprecated and not written`); continue; }
      if (row.value === 'enum') {
        if (!ENUMERATIONS[row.ifc][schema]?.includes(v)) throw new ExportError(at, `${name} ${v} is not in ${schema}`);
        const old = own(own(DEPRECATED.values, row.ifc), v)?.[schema];
        if (old === 'error') throw new ExportError(at, `${name} ${v} is deprecated in ${schema}`);
        if (old) lose(at, `${name} ${v} is deprecated${old === 'written' ? '' : ` and written as ${old}`}`);
        if (old && old !== 'written') v = old;
      }
      given[name] = v;
      values[name] = row.value === 'enum' ? enumeration(v) : row.value === 'integer' ? int(v) : row.ifc === 'IfcText' ? v : typeof v === 'string' ? label(at, v) : v;
      if (['area', 'pressure'].includes(row.value)) measures.add(row.value);
    }
    // The type decides these; an occurrence leaves them empty (rules OJT001, BLT001, BLT002).
    if (typedBy) for (const name of ['PredefinedType', 'OperationType', 'UserDefinedOperationType', 'PartitioningType', 'UserDefinedPartitioningType']) {
      if (values[name] === undefined || (name === 'PredefinedType' && (typedBy.PredefinedType ?? 'NOTDEFINED') === 'NOTDEFINED')) continue;
      if (given[name] !== typedBy[name]) lose(at, `${name} ${given[name]} not written: the type has ${typedBy[name] ?? 'none'}`);
      delete values[name];
    }
    for (const kind of ['OperationType', 'PartitioningType']) if (values[`UserDefined${kind}`] !== undefined && given[kind] !== 'USERDEFINED') { lose(at, `UserDefined${kind} without ${kind} USERDEFINED`); delete values[`UserDefined${kind}`]; }
    const free = side === 'type' ? 'ElementType' : 'ObjectType';
    if (given.PredefinedType === 'USERDEFINED' && values.PredefinedType && values[free] === undefined) throw new ExportError(at, `PredefinedType USERDEFINED without ${free}`);
    if (side === 'type') {
      for (const [name, { value }] of Object.entries(rows)) if (value === 'enum' && values[name] === undefined && !['AssemblyPlace', 'BarSurface'].includes(name)) values[name] = enumeration('NOTDEFINED');
      if (rows.AssemblyPlace && values.AssemblyPlace === undefined) values.AssemblyPlace = enumeration('NOTDEFINED');
      if (['IfcWindowType', 'IfcDoorType'].includes(entity)) values.ParameterTakesPrecedence ??= false;
    }
    const specific = Object.keys(rows).filter((name) => !['Description', 'ElementType', 'ObjectType', 'Tag'].includes(name)).flatMap((name) => [values[name], ...(UNSETTABLE[entity] === name ? [null] : [])]);
    return { ...values, given, specific };
  };

  // Placement and geometry. `flip` is true below a parent that is mirrored after its own negation.
  const zero = (v) => (v === 0 ? 0 : v);
  const cross = (a, b) => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
  const dot = (a, b) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
  const point = (p) => step.add('IfcCartesianPoint', p.map(zero)); const direction = (d) => step.add('IfcDirection', d.map(zero));
  const axes = (origin, axis, ref) => step.add('IfcAxis2Placement3D', point(origin), axis ? direction(axis) : null, ref ? direction(ref) : null);
  const origin = () => once('origin', () => axes([0, 0, 0]));
  // The transform of a node below skipped nodes whose own is `above`, or undefined when none has one: row vectors, child × above.
  const transformOf = (node, above) => {
    const m = node.attributes['usd::xformop']?.transform;
    if (!m || !above) return m ?? above;
    return m.map((row, i) => [0, 1, 2, 3].map((j) => (j === 3 ? row[3] : row[0] * above[0][j] + row[1] * above[1][j] + row[2] * above[2][j] + (i === 3 ? above[3][j] : 0))));
  };
  const frameOf = (node, flip, above) => {
    const m = transformOf(node, above) ?? [[1, 0, 0, 0], [0, 1, 0, 0], [0, 0, 1, 0], [0, 0, 0, 1]];
    const rows = m.map((r) => [r[0], r[1], flip ? -r[2] : r[2]]);
    for (let i = 0; i < 3; i++) for (let j = i; j < 3; j++) if (Math.abs(dot(rows[i], rows[j]) - (i === j ? 1 : 0)) > 1e-9) throw new ExportError(node.path, 'the placement is not rigid');
    return { location: rows[3], ref: rows[0], axis: cross(rows[0], rows[1]), mirrored: dot(cross(rows[0], rows[1]), rows[2]) < 0 };
  };
  const placement = (relativeTo, { location, axis, ref }) => step.add('IfcLocalPlacement', relativeTo, axes(location, axis, ref));
  const context = step.add('IfcGeometricRepresentationContext', null, 'Model', int(3), 1e-5, origin(), null);
  const subcontext = (identifier, view) => once(`context ${identifier} ${view}`, () => {
    const known = ['GRAPH_VIEW', 'SKETCH_VIEW', 'MODEL_VIEW', 'PLAN_VIEW', 'REFLECTED_PLAN_VIEW', 'SECTION_VIEW', 'ELEVATION_VIEW'].includes(view);
    return step.add('IfcGeometricRepresentationSubContext', identifier, 'Model', DERIVED, DERIVED, DERIVED, DERIVED, context, null, enumeration(known ? view : 'USERDEFINED'), known ? null : view);
  });
  subcontext('Body', 'MODEL_VIEW');
  // `own` is the transform of a plain mesh in its element; it is applied to the points.
  const determinant = ([a, b, c]) => dot(cross(a, b), c);
  const faceSet = (path, closed, mirrored, own) => once(`mesh ${path} ${mirrored}`, () => {
    const { points, faceVertexIndices: f } = nodes.get(path).attributes[MESH];
    const placed = own ? points.map(([x, y, z]) => [0, 1, 2].map((j) => x * own[0][j] + y * own[1][j] + z * own[2][j] + own[3][j])) : points; const turned = mirrored !== (own !== undefined && determinant(own) < 0);
    const triangles = Array.from({ length: f.length / 3 }, (_, i) => f.slice(3 * i, 3 * i + 3)).map(([a, b, c]) => (turned ? [a, c, b] : [a, b, c]).map((k) => int(k + 1)));
    const list = step.add('IfcCartesianPointList3D', placed.map(([x, y, z]) => [x, y, mirrored ? -z : z].map(zero)), ...(schema === 'IFC4' ? [] : [null]));
    return step.add('IfcTriangulatedFaceSet', list, null, closed ? true : null, triangles, null);
  });
  // The shapes of an element: [{identifier, view, part, path, own}], its baked children by name, or the meshes of a plain element.
  const bakedOf = ({ node, stamp: record, prefix, owned }) => { const digests = record?.outputDigest ?? {}; const withheld = (at, message) => errors.push({ at, message });
    const plain = []; const found = [];
    // Adds the mesh of a child whose name stands for a representation.
    const add = (name, path, own) => {
      const [, identifier, view = 'MODEL_VIEW', part] = CHILD.exec(name) ?? [];
      if (!identifier) lose(path, `${name} is not written: it is not the name of a representation`);
      else if (['Void', 'BodyBase'].includes(identifier)) lose(path, `${name} is not written: openings are v1.1, and Body is already cut`);
      else found.push({ name, identifier, view, part: part === undefined ? undefined : label(path, part), path, own });
    };
    const addPlain = (name, at, what, own) => {
      if (record) lose(at, `${what} is not written: the derived record does not list it`);
      else if (!triangulated(nodes.get(at).attributes[MESH])) lose(at, `${what} is not written: its indices are not triangles of its points`);
      else if (own && !determinant(own)) lose(at, `${what} is not written: its transform makes it flat`);
      else if (IDENTIFIERS.includes(CHILD.exec(name ?? '')?.[1])) add(name, at, own);
      else plain.push({ part: name, path: at, own });
    };
    if (node.attributes[MESH]) addPlain(undefined, node.path, 'the mesh of the element itself');
    for (const [name, path] of byKey(node.children)) {
      const child = nodes.get(path); if (!child?.attributes[MESH] || classOf(child)) continue;
      const { [`${PARAM}baked`]: marker, ...rest } = child.attributes;
      if (!marker && !Object.hasOwn(digests, prefix + name)) {
        addPlain(name, path, `the mesh ${name}`, child.attributes['usd::xformop']?.transform);
        continue;
      }
      const digest = digestOf(outputPreimage(rest, child.inherits));
      if (marker?.outputDigest !== digest || (record && digests[prefix + name] !== digest)) { withheld(path, `${name} fails its digest and is withheld`); continue; }
      if (!triangulated(child.attributes[MESH])) { withheld(path, `the indices of ${name} are not triangles of its points, and it is withheld`); continue; }
      add(name, path);
    }
    if (!prefix) for (const name of Object.keys(digests).sort()) {
      const split = name.lastIndexOf('/') + 1;
      const parent = owned.get(name.slice(0, split));
      if (!nodes.get(parent?.children[name.slice(split)])?.attributes[MESH]) withheld(node.path, `${name} is in the derived record and its mesh is not in the file`);
    }
    const several = plain.length + found.filter((b) => b.identifier === 'Body').length > 1;
    found.push(...plain.map(({ part, path, own }) => ({ name: part ?? 'Body', identifier: 'Body', view: 'MODEL_VIEW', part: several && part !== undefined ? label(path, part) : undefined, path, own })));
    // One view for each identifier.
    const chosen = Object.fromEntries([...Map.groupBy(found, (b) => b.identifier)].map(([identifier, list]) => [identifier, (list.find((b) => b.view === 'MODEL_VIEW') ?? list[0]).view]));
    return found.filter(({ name, identifier, view, path }) => {
      if (view !== chosen[identifier]) lose(path, `${name} is not written: ${identifier} is written for ${chosen[identifier]}`);
      return view === chosen[identifier];
    });
  };
  const representations = (baked, doc, mirrored, holder) => {
    const groups = Map.groupBy(baked, ({ identifier, view }) => `${identifier}@${view}`);
    const aspects = [];
    const written = [...groups.values()].map((children) => {
      const [{ identifier, view }] = children; const at = subcontext(identifier, view);
      const items = children.map((c) => ({ ...c, item: faceSet(c.path, identifier === 'Clearance', mirrored, c.own) }));
      const shape = step.add('IfcShapeRepresentation', at, identifier, 'Tessellation', items.map(({ item }) => item));
      for (const { part, item } of items) if (part !== undefined) aspects.push([identifier, part, () => step.add('IfcShapeRepresentation', at, identifier, 'Tessellation', [item])]);
      return { identifier, at, shape, aspects: aspects.splice(0) };
    });
    const aspect = (of) => ([identifier, part, shape]) => step.add('IfcShapeAspect', [shape()], part, identifier === 'Clearance' ? own(doc?.interface?.envelopes, part)?.kind ?? null : null, identifier !== 'Clearance', of);
    if (holder === 'map') return written.map((r) => { const map = step.add('IfcRepresentationMap', origin(), r.shape); r.aspects.forEach(aspect(map)); return { ...r, map }; });
    if (!written.length) return null;
    const shape = step.add('IfcProductDefinitionShape', null, null, written.map((r) => r.shape));
    written.forEach((r) => r.aspects.forEach(aspect(shape)));
    return shape;
  };
  const mapped = (maps) => (maps.length ? step.add('IfcProductDefinitionShape', null, null, maps.map(({ identifier, at, map }) => step.add('IfcShapeRepresentation', at, identifier, 'MappedRepresentation',
    [step.add('IfcMappedItem', map, once('identity', () => step.add('IfcCartesianTransformationOperator3D', null, null, point([0, 0, 0]), null, null)))]))) : null);

  // Materials.
  const materialOf = (path) => once(`material ${path}`, () => {
    const { code, uri } = nodes.get(path).attributes[MATERIAL]; const ref = step.add('IfcMaterial', label(path, code), null, null);
    if (uri) step.add('IfcExternalReferenceRelationship', null, null, step.add('IfcLibraryReference', uri, code, null, null, null, null), [ref]);
    return ref;
  });
  // The material a node inherits, or undefined.
  const materialEdge = (node) => {
    const path = node?.inherits.material;
    if (path === undefined || nodes.get(path)?.attributes[MATERIAL]) return path;
    lose(node.path, 'its material edge leads to no material');
    return undefined;
  };
  // The material inputs that the drawn solids of these ops name, with null for a `use` that can bring in materials of its child.
  // An op that an `of` names is not drawn where it stands, and one with `emit: false` neither; a `place` or `mirror` draws what it names.
  const materialInputs = (ops) => {
    const byId = new Map(); const named = new Set(); const drawnBefore = new Set();
    const note = (x) => {
      if (x === null || typeof x !== 'object' || x.op === 'element') return;
      if (x.id !== undefined) byId.set(x.id, x);
      if (Array.isArray(x.of)) for (const id of x.of) named.add(id);
      Object.values(x).forEach(note);
    };
    const inputs = (x) => {
      if (x === null || typeof x !== 'object' || x.op === 'element') return [];
      if (x.op === 'use') return x.shared === true ? [] : [null];
      if (x.op === 'place' || x.op === 'mirror') return x.of.filter((id) => byId.has(id) && !drawnBefore.has(id)).flatMap((id) => { drawnBefore.add(id); return inputs(byId.get(id)); });
      return x.material ? x.material.args : Object.values(x).filter((y) => y?.emit !== false && !named.has(y?.id)).flatMap(inputs);
    };
    note(ops);
    return unique(inputs(ops));
  };
  const inputsOf = (node, { identifier, view }) => (madeFrom(node)?.representations ?? []).filter((r) => r.identifier === identifier && (r.targetView ?? 'MODEL_VIEW') === view).flatMap(({ ops }) => materialInputs(ops));
  // The material node of a baked part with no `material` edge, whose material is then the URI of the default: the node that
  // the value of that input names, when it has the same URI. The part is named after its input; a `Body` in one piece has
  // one input, that of its solids.
  const defaultMaterial = (node, { identifier, view, part, path }) => {
    const doc = madeFrom(node); if (!doc || nodes.get(path).inherits.material !== undefined || !nodes.get(path).attributes[`${PARAM}baked`]) return undefined;
    const named = unique(inputsOf(node, { identifier, view })); const input = part ?? named[0]; if (named.includes(null) || !named.includes(input) || (part === undefined && named.length > 1)) return undefined;
    const target = readBy(node)[`${PARAM}value::${definitionKey(doc.id)}::${input}`]?.ref; const uri = nodes.get(target)?.attributes[MATERIAL]?.uri;
    return uri !== undefined && uri === doc.inputs[input].default?.uri ? target : undefined;
  };
  // Why a baked part that has a material of its own gets none.
  const noMaterial = (node, b) => {
    const named = inputsOf(node, b);
    if (named.includes(null)) return 'it can be that of a child, which the file does not name';
    if (b.part === undefined ? named.length === 1 : named.includes(b.part)) return 'the file has no node for the one its definition gives it';
    return b.part === undefined ? 'its solids name several materials, and the file does not say which' : 'the file does not say which it has';
  };
  // The materials of an element: [[part, path]] of each child of `Body`, `path` undefined for one without, or its own or its type's edge.
  const read = new Set(); // the meshes whose material edge is read
  const materialsOf = (node, baked) => {
    const parts = baked.filter((b) => b.identifier === 'Body').map((b) => { read.add(b.path); return [b.part, materialEdge(nodes.get(b.path)) ?? defaultMaterial(node, b)]; });
    const its = materialEdge(node); const isBaked = (b) => b.identifier === 'Body' && nodes.get(b.path).attributes[`${PARAM}baked`] !== undefined;
    if (its && parts.some(([, m]) => m) && !parts.every(([, m]) => m === its)) lose(node.path, 'its material edge is not written: its parts have materials of their own');
    if (parts.some(([, m]) => m)) {
      baked.filter((b) => b.identifier === 'Body').forEach((b, i) => { if (!parts[i][1]) lose(b.path, isBaked(b) && b.part !== undefined ? `${b.name} gets no material: ${noMaterial(node, b)}` : `${b.name} names no material, so it gets none beside the other parts`); });
      return parts;
    }
    let ownMaterial = false; // whether a part has a material that the file does not name, which is then not that of the element
    for (const b of baked.filter(isBaked)) {
      // Only a solid with a material makes a part with a name, so that part has one also where its definition is not known.
      const named = inputsOf(node, b); if (b.part === undefined && !named.length) continue;
      if (b.part === undefined && named.includes(null)) { lose(b.path, `${b.name} may have the material of a child, which the file does not name`); continue; }
      ownMaterial = true; lose(b.path, `${b.name} gets no material: ${noMaterial(node, b)}`);
    }
    if (ownMaterial && its) lose(node.path, 'its material edge is not written: its parts have materials of their own');
    if (ownMaterial) return [];
    const edge = its ?? materialEdge(typeNodeOf(node));
    return edge ? [[undefined, edge]] : [];
  };
  const associateMaterial = (anchor, ref, parts, cls) => {
    if (!parts.length) return;
    const one = new Set(parts.map(([, m]) => m)).size === 1; const having = parts.filter(([, m]) => m);
    if (!one && /^Ifc(Window|Door)/.test(cls)) for (const [part] of having) if (!['Lining', 'Framing', 'Glazing'].includes(part)) lose(anchor, `IFC names no window or door constituent ${part}`);
    const material = one ? materialOf(parts[0][1]) : step.add('IfcMaterialConstituentSet', null, null, having.map(([part, m]) => step.add('IfcMaterialConstituent', part, null, materialOf(m), null, null)));
    step.add('IfcRelAssociatesMaterial', role(anchor, '#material'), null, null, null, [ref], material);
  };

  // Whether a port or an accessory can have a GlobalId of its own: `/` divides the roles.
  const hasRole = (path, what, id) => { if (id.includes('/')) lose(path, `the ${what} ${id} is not written: its id has a /`); return !id.includes('/'); };

  // Ports.
  const writePorts = (anchor, object, ports, relativeTo, mirrored) => {
    const written = byKey(ports).flatMap(([id, p]) => {
      if (!hasRole(anchor, 'port', id)) return [];
      if (schema === 'IFC4' && NEW_SYSTEMS.includes(p.system)) { errors.push({ at: anchor, message: `port ${id}: ${p.system} is not in ${schema}` }); return []; }
      const z = ([x, y, w]) => [x, y, mirrored ? -w : w]; const { frame } = p;
      // IFC points the axis of an inlet into the product; turning refDirection with it keeps the local Y.
      const [axis, ref] = [frame.axis, frame.refDirection].map((v) => z(v).map((c) => (p.flow === 'SINK' ? -c : c)));
      const port = step.add('IfcDistributionPort', role(anchor, `#port/${id}`), null, label(anchor, id), null, null,
        placement(relativeTo, { location: z(frame.origin), axis, ref }), null, enumeration(p.flow), enumeration(p.domain), p.system ? enumeration(p.system) : null);
      const property = (name, v, write) => (v === undefined ? [] : [single(name, write(v))]);
      const positive = (v) => typed('IfcPositiveLengthMeasure', v);
      const properties = [
        ...property('Code', p.code, (v) => text('IfcIdentifier', v)), ...(p.connectionTypes?.length ? [listOf('ConnectionTypes', target.uri, p.connectionTypes)] : []),
        ...property('NominalSize', p.nominalSize, (v) => text('IfcLabel', v)), ...property('Size', p.size, positive), ...property('Height', p.height, positive),
        ...property('Voltage', p.voltage, (v) => measured('voltage', MEASURES.voltage, v)), ...property('VoltageType', p.voltageType, (v) => text('IfcLabel', v)),
        ...property('Phases', p.phases, (v) => typed('IfcInteger', int(v))), ...property('CrossSection', p.crossSection, (v) => measured('area', MEASURES.area, v))];
      if (properties.length) step.add('IfcRelDefinesByProperties', role(anchor, `#port/${id}/definesByProperties`), null, null, null, [port], step.add('IfcPropertySet', role(anchor, `#port/${id}/pset`), null, 'IfcxParam_Port', null, properties));
      return [port];
    });
    if (written.length) step.add('IfcRelNests', role(anchor, '#nestsPorts'), null, null, null, object, written);
  };
  const library = (anchor, ref, { definition, digest }, uri) => step.add('IfcRelAssociatesLibrary', role(anchor, '#library'), null, null, null, [ref],
    once(`library ${digest} ${uri}`, () => step.add('IfcLibraryReference', uri ?? null, label(anchor, definition), null, digest, null, null)));

  // The occurrences to write, by reading the tree from the project.
  const projects = [...nodes.values()].filter((n) => classOf(n) === 'IfcProject');
  if (projects.length !== 1) throw new Error(`the file has ${projects.length} projects`);
  const occurrences = []; const project = { node: projects[0], cls: 'IfcProject', anchor: projects[0].path, spatial: [], elements: [] };
  // The stamp owns outputs through elements, up to the next shared use. Output names
  // keep each edge as written, while use sites expand the steps of a merged use.
  const assignOwner = (o) => {
    const { parent, name, node } = o;
    if (parent) {
      const uses = parent.stamp?.dependencies?.uses ?? {};
      const site = (parent.prefix + name).replaceAll('~', '/');
      const before = site.slice(0, site.lastIndexOf('/'));
      const holder = name.includes('~') ? documents.get(own(uses, before)) : parent.holder;
      const id = name.split('~').at(-1).split(':')[0];
      const element = elementOps(holder?.representations).find((op) => op.id === id);
      o.generated = Boolean(element) || Object.hasOwn(uses, site);
      if (element) {
        o.holder = element; o.stamp = parent.stamp; o.prefix = parent.prefix + name + '/';
        o.owned = parent.owned; o.owned.set(o.prefix, node);
        return;
      }
    }
    o.holder = madeFrom(node); o.stamp = node.attributes[`${PARAM}derived`]; o.prefix = '';
    o.owned = new Map([['', node]]);
  };
  // What became of each node: a key of WRITES, `document`, or `named` when the report names the node itself.
  const roles = new Map([[project.anchor, 'project']]);
  // The project holds the documents and the materials; below another node one says something that IFC has no place for.
  const held = (node, name, path) => { if (node !== project.node) lose(node.path, `its child ${name}, ${path}, is not written: it is a document or a material`); };
  // By name, so that the first place of a node and the first storey do not depend on the order in the file. UTF-8 is in code point order.
  const byName = ([a], [b]) => Buffer.compare(Buffer.from(a), Buffer.from(b));
  const walk = (node, spatial, parent, above) => {
    for (const [name, path] of Object.entries(node.children).sort(byName)) {
      const child = nodes.get(path); const cls = classOf(child); const a = child?.attributes; const onElement = parent?.node === node;
      if (!child) { if (!onElement || !Object.hasOwn(node.attributes[`${PARAM}derived`]?.outputDigest ?? {}, name)) lose(node.path, `the file does not hold its child ${name}, ${path}`); continue; }
      if (cls === undefined && (a[`${PARAM}definition`] ?? a[`${PARAM}mesh`]) !== undefined) { roles.set(path, 'document'); held(node, name, path); continue; }
      if (cls === undefined && a[MATERIAL]) { held(node, name, path); continue; }
      if (cls === undefined && a[MESH]) { if (onElement) roles.set(path, a[`${PARAM}baked`] ? 'baked' : 'plain'); else { lose(node.path, `its child ${name}, ${path}, is a mesh and is not written: only an element has a shape`); if (!roles.has(path)) roles.set(path, 'named'); } continue; }
      if (roles.has(path)) { lose(node.path, `its child ${name}, ${path}, is written once, at its first place`); continue; }
      if (SPATIAL[cls]) {
        if (parent || !SPATIAL[cls].includes(spatial.cls)) throw new Error(`${name}: ${cls} below ${parent ? 'an element' : spatial.cls}`);
        const place = { node: child, name, cls, anchor: path, above, spatial: [], elements: [] }; roles.set(path, 'place'); spatial.spatial.push(place); walk(child, place);
      } else if (isElement(cls)) {
        const o = { node: child, name, cls, parent, spatial, above, children: [] }; assignOwner(o);
        roles.set(path, 'occurrence'); occurrences.push(o); parent?.children.push(o); walk(child, spatial, o);
      } else {
        lose(path, `${cls ?? 'a node with no class'} is not written, only what is below it`); roles.set(path, 'passed');
        walk(child, spatial, parent, transformOf(child, above));
      }
    }
  };
  walk(project.node, project);

  // The levels that are missing.
  const NEXT = { IfcProject: ['#site', 'IfcSite'], IfcSite: ['#building', 'IfcBuilding'], IfcBuilding: ['#storey', 'IfcBuildingStorey'] };
  // One level below `place`, made at most once and anchored on the place's own path of roles.
  const made = (place) => {
    const [prefix, cls] = NEXT[place.cls]; const anchor = place.prefix ? `${place.anchor}/${place.prefix}` : place.anchor;
    if (!place.made) { place.made = { cls, anchor, prefix, spatial: [], elements: [] }; place.spatial.push(place.made); }
    return place.made;
  };
  const levels = ['IfcProject', 'IfcSite', 'IfcBuilding', 'IfcBuildingStorey'];
  const complete = (place) => {
    for (const child of [...place.spatial]) {
      if (levels.indexOf(child.cls) > levels.indexOf(place.cls) + 1) { place.spatial.splice(place.spatial.indexOf(child), 1); made(place).spatial.push(child); }
    }
    place.spatial.forEach(complete);
  };
  complete(project);
  const all = (place, cls) => [...(place.cls === cls ? [place] : []), ...place.spatial.flatMap((p) => all(p, cls))];
  const storeyOf = (place) => {
    if (place.cls === 'IfcBuildingStorey') return place;
    const buildings = place.cls === 'IfcBuilding' ? [place] : all(project, 'IfcBuilding');
    const building = buildings[0] ?? made(all(project, 'IfcSite')[0] ?? made(project));
    return building.spatial.find((p) => p.cls === 'IfcBuildingStorey') ?? made(building);
  };
  for (const o of occurrences) o.storey = o.generated ? undefined : storeyOf(o.spatial);
  for (const b of all(project, 'IfcBuilding')) if (!b.spatial.some((p) => p.cls === 'IfcBuildingStorey')) made(b);

  // Types with the occurrences that use them, each checked before anything of it is written.
  // Runs `fn`; an export error takes back everything it wrote.
  const attempt = (at, fn) => {
    const { size } = step; const sizes = [shared, seen, measures, valued].map((c) => [c, c.size]); const count = declared.length;
    try { return fn(); } catch (e) {
      if (!(e instanceof ExportError)) throw e;
      step.cut(size); declared.length = count; for (const [c, n] of sizes) for (const key of [...c.keys()].slice(n)) c.delete(key);
      errors.push({ at: e.at ?? at, message: e.message }); if (e.at !== undefined && e.at !== at) errors.push({ at, message: `it is not written, because of the error at ${e.at}` });
      return undefined;
    }
  };
  // The class a schema has for a class: without `StandardCase`, and the replacement of a deprecated one.
  const current = (stated) => { const cls = base(stated); const old = own(DEPRECATED.classes, cls)?.[schema]; return ['error', 'written', undefined].includes(old) ? cls : old; };
  // The class to write for the class of a node.
  const classFor = (at, stated) => {
    const cls = base(stated); const old = own(DEPRECATED.classes, cls)?.[schema];
    if (old === 'error') throw new ExportError(at, `${cls} is deprecated in ${schema}`);
    if (!CLASSES[cls].schemas.includes(schema)) throw new ExportError(at, `${cls} is not in ${schema}`);
    if (old) lose(at, `${cls} is deprecated${old === 'written' ? '' : ` and written as ${old}`}`);
    return current(cls);
  };
  const declared = []; const types = new Map();
  // A type node is one that an occurrence inherits, or one with no `*Type` edge that has a `*Type` class, a row or catalog
  // fields; one with a derived record is an occurrence.
  const typeEdges = (n) => Object.entries(n.inherits).filter(([edge]) => edge.endsWith('Type'));
  const inherited = new Set([...nodes.values()].flatMap((n) => typeEdges(n).map(([, path]) => path)));
  for (const n of nodes.values()) {
    const a = n.attributes;
    const holds = own(TYPED, classOf(n)) !== undefined || composed(n)[`${PARAM}row`] !== undefined || composed(n)[`${PARAM}catalog`];
    if (roles.has(n.path) || a[`${PARAM}derived`] || !(inherited.has(n.path) || (holds && !typeEdges(n).length))) continue;
    if (isElement(typedClass(n)) && pinOf(n)) { roles.set(n.path, 'type'); types.set(n.path, { node: n, cls: typedClass(n), occurrences: [] }); }
    else { roles.set(n.path, 'named'); lose(n.path, 'the type is not written: it pins no definition or has no class of an element'); }
  }
  const profile = project.node.attributes[`${PARAM}bakeProfile`];
  if (profile !== undefined && !readable(profile)) lose(project.node.path, 'its bake profile has no list of representations and is read as Body alone');
  const live = occurrences.filter((o) => (refused.has(o.node.path) ? void errors.push(...refused.get(o.node.path)) : attempt(o.node.path, () => {
    const { node } = o; const record = node.attributes[`${PARAM}derived`]; const stated = o.cls; o.cls = classFor(node.path, stated);
    o.type = types.get(typeNodeOf(node)?.path); o.doc = madeFrom(node);
    // An edge that is not named after the class leads to no type of this occurrence, and to one of another class by a mistake.
    const other = o.type ?? typeEdges(node).map(([, path]) => types.get(path)).find((type) => type && current(type.cls) !== o.cls);
    if (other && o.cls !== current(other.cls)) throw new ExportError(node.path, `its class ${stated} is not the class ${other.cls} of its type`);
    for (const [edge, path] of Object.entries(node.inherits)) if (edge !== 'material' && path !== o.type?.node.path) lose(node.path, `its edge ${edge} to ${path} leads to no type that is written`);
    if (o.parent?.dropped) throw new ExportError(node.path, 'its parent is not written');
    if (inConflict(node)) throw new ExportError(node.path, `two edges supply ${inConflict(node)}, of the occurrence or of a node it inherits from (inheritsConflict)`);
    if (isInstance(node)) {
      if (!record) throw new ExportError(node.path, 'the instance has no derived record');
      if (['stale', 'failed'].includes(node.attributes[`${PARAM}stale`]?.status ?? node.attributes[`${PARAM}stale`])) throw new ExportError(node.path, 'the instance is stale');
      if (!knowsRelease(record.language)) {
        lose(node.path, `its shape and its ports are not written: its derived record is of ${record.language}, which this exporter does not know`);
        o.unknown = true;
      } else if (o.doc && inputsHash(readBy(node), o.doc) !== record.inputsHash) throw new ExportError(node.path, 'the values do not match the derived record');
      else if (pinOf(node) && record.bakeProfileDigest === undefined) throw new ExportError(node.path, 'its derived record has no bakeProfileDigest (recordShape), so nothing says under which bake profile it was baked');
      else if (o.doc && bakeProfileDigest(o.doc, profile) !== record.bakeProfileDigest) throw new ExportError(node.path, 'the instance was baked under another bake profile');
      const override = o.type && Object.keys(node.attributes).find((key) => inputOf(o.doc, key) && inputOf(o.doc, key).scope !== 'instance');
      if (override) throw new ExportError(node.path, `${override} is a value of the type and stands on the occurrence (typeOverride)`);
      if (o.type && !same([pinOf(node), pinOf(o.type.node)])) throw new ExportError(node.path, 'its ifcxparam::ref is not that of its type (typeOverride)');
      const fault = !o.unknown && recordError(record);
      if (fault) errors.push({ at: node.path, message: `the ports are withheld: ${fault.code}` });
      o.ports = fault || o.unknown ? {} : record.ports ?? {};
    } else o.ports = {};
    o.frame = frameOf(node, Boolean(o.parent?.frame.mirrored), o.above); o.baked = o.unknown ? [] : bakedOf(o); o.materials = materialsOf(node, o.baked);
    return true;
  })) ?? ((o.dropped = true), false));
  for (const o of live) o.type?.occurrences.push(o);

  // Writing: units and project first, then places, types, occurrences and relationships.
  const accessoryIds = (type) => byKey(composed(type.node)[`${PARAM}catalog`]?.accessories).map(([id]) => id).filter((id) => hasRole(type.node.path, 'accessory', id));
  const writeType = (type) => {
    const { node } = type; const { path } = node; const a = { ...node.attributes, ...composed(node) }; const doc = madeFrom(node); const cls = classFor(path, type.cls);
    if (inConflict(node)) throw new ExportError(path, `two edges supply ${inConflict(node)}, of the type or of a node it inherits from (inheritsConflict)`);
    const entity = CLASSES[cls].typeEntity; const attrs = attributesOf(path, entity, cls, 'type', a[`${PARAM}ifc`]?.type); type.given = attrs.given;
    const catalog = a[`${PARAM}catalog`] ?? {}; const pin = a[`${PARAM}ref`];
    const name = label(path, a[TYPE_NAME] ?? a[`${PARAM}row`] ?? pin.definition.split('@')[0]); const tag = label(path, catalog.articleNumber);
    const manufacturer = catalogSets(catalog, a[`${PARAM}row`]); const taken = new Set(manufacturer[1][2].map((p) => `Pset_ManufacturerTypeInformation/${p}`));
    const sets = valueSets(node, { cls, predefined: type.given.PredefinedType, scopes: ['type'], onType: true, taken, given: a, usedBy: (key) => inputOf(doc, key)?.scope === 'instance' && type.occurrences.some((o) => own(o.node.attributes, key) === undefined) });
    for (const [set, properties] of manufacturer) { const found = sets.find(([s]) => s === set); if (found) found[1].unshift(...properties); else sets.push([set, properties]); }
    const used = type.occurrences;
    type.maps = used.length && used.every((o) => !o.frame.mirrored) && same(used.map((o) => o.baked)) ? representations(used[0].baked, doc, false, 'map') : undefined;
    const refs = writeSets(path, sets).map(([, ref]) => ref);
    const typeRef = step.add(entity, guid(path), null, name, attrs.Description, null, refs.length ? refs : null, type.maps?.length ? type.maps.map(({ map }) => map) : null, tag, attrs.ElementType, ...attrs.specific);
    declared.push(typeRef);
    if (used.length && used.every((o) => !o.frame.mirrored) && same(used.map((o) => o.ports))) writePorts(path, typeRef, used[0].ports, null, false);
    type.material = used.length > 0 && same(used.map((o) => o.materials)) && used[0].materials.length > 0;
    const edge = materialEdge(node);
    if (type.material) associateMaterial(path, typeRef, used[0].materials, cls); else if (edge && !used.length) associateMaterial(path, typeRef, [[undefined, edge]], cls);
    if (edge && used.length && !used.every((o) => o.materials.length && o.materials.every(([, m]) => m === edge))) lose(path, 'its material edge is not written: its occurrences have other materials');
    (a[`${PARAM}classification`] ?? []).forEach((c, n) => {
      const system = once(`system ${JSON.stringify([c.system, c.version])}`, () => step.add('IfcClassification', null, label(path, c.version), null, label(path, c.system), null, null, null));
      step.add('IfcRelAssociatesClassification', role(path, `#classification/${n}`), null, null, null, [typeRef],
        once(`code ${JSON.stringify([c.system, c.version, c.code, c.uri])}`, () => step.add('IfcClassificationReference', c.uri, label(path, c.code), null, system, null, null)));
    });
    library(path, typeRef, pin, catalog.uri);
    type.accessories = accessoryIds(type).map((id) => {
      const { articleNumber, gtin, text: texts } = catalog.accessories[id];
      const own = catalogSets({ manufacturer: catalog.manufacturer, articleNumber, gtin, text: texts }).flatMap(([set, properties]) => (properties.length ? [step.add('IfcPropertySet', role(path, `#accessory/${id}/pset/${set}`), null, set, null, properties.map((write) => write()))] : []));
      const ref = step.add('IfcDiscreteAccessoryType', role(path, `#accessory/${id}`), null, label(path, id), null, null, own, null, label(path, articleNumber), null, enumeration('NOTDEFINED'));
      declared.push(ref);
      return { id, ref, occurrences: [] };
    });
    type.ref = typeRef; // last: what has it is written
  };
  const places = [];
  const writePlace = (place, relativeTo) => {
    const { cls, node, name, prefix, anchor } = place; const matrix = node && transformOf(node, place.above); const frame = node && frameOf(node, false, place.above);
    if (frame?.mirrored) throw new Error(`${name} is mirrored`);
    place.placement = step.add('IfcLocalPlacement', relativeTo, matrix ? axes(frame.location, frame.axis, frame.ref) : origin());
    const elevation = matrix && target.elevation ? zero(frame.location[2]) : null;
    const rest = { IfcSite: [null, null, null, null, null], IfcBuilding: [null, null, null], IfcBuildingStorey: [elevation] }[cls];
    place.ref = step.add(cls, node ? guid(anchor) : role(anchor, prefix), null, node ? label(anchor, name) : null, null, null, place.placement, null, null, enumeration('ELEMENT'), ...rest);
    places.push(place); place.spatial.forEach((p) => writePlace(p, place.placement));
  };
  const relRole = (place, name) => (place.prefix ? role(place.anchor, `${place.prefix}/${name.slice(1)}`) : role(place.anchor, name));
  project.spatial.forEach((p) => writePlace(p, null));
  for (const type of types.values()) if (attempt(type.node.path, () => { writeType(type); return true; }) === undefined) {
    for (const o of type.occurrences) { o.dropped = true; errors.push({ at: o.node.path, message: 'its type is not written' }); }
  }
  const writeOccurrence = (o) => {
    const { node, cls, type, doc, frame } = o; const { path, attributes: a } = node;
    if (o.parent?.dropped) throw new ExportError(path, 'its parent is not written');
    const attrs = attributesOf(path, cls, cls, 'occurrence', a[`${PARAM}ifc`]?.occurrence, type?.given);
    const sets = valueSets(node, { cls, predefined: attrs.given.PredefinedType ?? type?.given.PredefinedType, scopes: type ? ['instance'] : ['instance', 'type'], onType: false, taken: new Set(), given: readBy(node) });
    o.placement = placement(o.parent ? o.parent.placement : o.spatial.placement ?? null, frame);
    const shape = type?.maps ? mapped(type.maps) : representations(o.baked, doc, frame.mirrored);
    const ref = step.add(cls, guid(path), null, label(path, o.name), attrs.Description, attrs.ObjectType, o.placement, shape, attrs.Tag, ...attrs.specific);
    for (const [name, set] of writeSets(path, sets)) step.add('IfcRelDefinesByProperties', role(path, name === 'IfcxParam_Values' ? '#definesByProperties' : `#pset/${name}/definesByProperties`), null, null, null, [ref], set);
    writePorts(path, ref, o.ports, o.placement, frame.mirrored);
    if (!type?.material) associateMaterial(path, ref, o.materials, cls);
    if (!type && a[`${PARAM}ref`]) library(path, ref, a[`${PARAM}ref`], doc?.uri);
    o.accessories = (type?.accessories ?? []).map((accessory) => {
      const piece = step.add('IfcDiscreteAccessory', role(path, `#accessory/${accessory.id}`), null, accessory.id, null, null, step.add('IfcLocalPlacement', o.placement, origin()), null, null, null);
      accessory.occurrences.push(piece);
      return piece;
    });
    o.ref = ref; // last: what has it is written
  };
  const late = new Map();
  for (const o of live) {
    const before = errors.length; if (o.dropped || attempt(o.node.path, () => { writeOccurrence(o); return true; })) continue;
    o.dropped = true; late.set(o.node.path, errors.slice(before));
  }
  // The types have counted an occurrence that is not written after all: once more without it.
  if (late.size) return exportIfc(file, schema, { timeStamp }, new Map([...refused, ...late]));
  const written = live.filter((o) => o.ref);
  for (const o of written) {
    const parts = [...o.children.filter((c) => c.generated && c.ref).map((c) => c.ref), ...o.accessories];
    if (parts.length) step.add('IfcRelAggregates', role(o.node.path, '#aggregates'), null, null, null, o.ref, parts);
    if (!o.generated) o.storey.elements.push(o.ref);
    if (!o.parent && o.storey !== o.spatial) lose(o.node.path, `is in no storey of the file: it is written in ${o.storey.node ? `the storey ${o.storey.name}, ${o.storey.node.path}` : 'a storey that the export makes'}`);
  }
  for (const type of types.values()) {
    const refs = type.occurrences.filter((o) => o.ref).map((o) => o.ref);
    if (refs.length) step.add('IfcRelDefinesByType', role(type.node.path, '#definesByType'), null, null, null, refs, type.ref);
    for (const { id, ref, occurrences: list } of type.accessories ?? []) if (list.length) step.add('IfcRelDefinesByType', role(type.node.path, `#accessory/${id}/definesByType`), null, null, null, list, ref);
  }
  // What is left: materials, nodes, attributes and edges that nothing above wrote or named.
  const materials = [...nodes.values()].filter((n) => n.attributes[MATERIAL] && !roles.has(n.path));
  for (const { path, attributes: { [MATERIAL]: { code, uri } } } of materials) {
    roles.set(path, 'material');
    if (!shared.has(`material ${path}`)) lose(path, `the material ${code} is not written: nothing is associated with it`);
    const others = valued.has(path) ? materials.filter((m) => m.attributes[MATERIAL].code === code && m.attributes[MATERIAL].uri !== uri) : [];
    if (others.length) lose(path, `a value that names it by its code ${code} can also mean ${others.map((m) => m.path).join(', ')}`);
  }
  const done = new Set(written.map((o) => o.node.path));
  for (const { path, attributes, inherits, children } of nodes.values()) {
    const kind = roles.get(path);
    if (kind === undefined) { lose(path, 'the node is not written: it is not in the tree of the project'); continue; }
    if (kind === 'named' || (kind === 'occurrence' && !done.has(path)) || (kind === 'type' && !types.get(path).ref)) continue;
    if (['baked', 'plain'].includes(kind) && !shared.has(`mesh ${path} true`) && !shared.has(`mesh ${path} false`)) continue;
    // The edges that the rows of an element, a type and a mesh have read; the children of a node in the tree are all read.
    const isRead = (edge) => kind === 'occurrence' || (edge === 'material' && (kind === 'type' || read.has(path)));
    for (const [edge, target] of byKey(inherits)) if (!isRead(edge)) lose(path, `its edge ${edge} to ${target} is not written`);
    if (!['project', 'place', 'passed', 'occurrence'].includes(kind)) for (const [name, target] of byKey(children)) lose(path, `its child ${name}, ${target}, is not written`);
    for (const key of Object.keys(attributes).sort()) {
      if (WRITES[kind].includes(key) || UNREPORTED.includes(key) || key.startsWith(`${PARAM}bind::`)) continue;
      if (['type', 'occurrence'].includes(kind) && (isProperty(key) || VALUES.some((v) => key.startsWith(v)))) continue;
      lose(path, `${key} is not written`);
    }
    if (['type', 'occurrence'].includes(kind) && own(attributes[`${PARAM}ifc`], kind === 'type' ? 'occurrence' : 'type')) lose(path, `the attributes in ${PARAM}ifc for the other side of the type are not written`);
  }
  const units = UNITS.filter(([kind]) => kind === null || measures.has(kind)).map(([, type, prefix, name]) => step.add('IfcSIUnit', DERIVED, enumeration(type), prefix && enumeration(prefix), enumeration(name)));
  if (measures.has('volumetricFlow')) {
    const second = step.add('IfcSIUnit', DERIVED, enumeration('TIMEUNIT'), null, enumeration('SECOND'));
    units.push(step.add('IfcDerivedUnit', [step.add('IfcDerivedUnitElement', units[3], int(1)), step.add('IfcDerivedUnitElement', second, int(-1))], enumeration('VOLUMETRICFLOWRATEUNIT'), null, ...(schema === 'IFC4' ? [] : [null])));
  }
  const { author } = file.header; const title = file.header.id || 'model'; if (!file.header.id) lose(project.anchor, 'the header has no id: the project is named model and the file model.ifc');
  project.ref = step.add('IfcProject', guid(project.anchor), null, label(project.anchor, title), null, null, null, null, [context], step.add('IfcUnitAssignment', units));
  if (project.spatial.length) step.add('IfcRelAggregates', role(project.anchor, '#aggregates'), null, null, null, project.ref, project.spatial.map((p) => p.ref));
  for (const place of places) {
    if (place.spatial.length) step.add('IfcRelAggregates', relRole(place, '#aggregates'), null, null, null, place.ref, place.spatial.map((p) => p.ref));
    if (place.elements.length) step.add('IfcRelContainedInSpatialStructure', relRole(place, '#contains'), null, null, null, place.elements, place.ref);
  }
  if (declared.length) step.add('IfcRelDeclares', role(project.anchor, '#declares'), null, null, null, project.ref, declared);
  if (!isTime(timeStamp)) { lose(project.anchor, `the time stamp ${timeStamp} is not an ISO 8601 date and time`); timeStamp = '1970-01-01T00:00:00Z'; }
  return {
    text: step.text({ description: `ViewDefinition [${target.view}]`, name: `${title}.ifc`, author, timeStamp, preprocessor: 'ifcx param example exporter 1.0.0', system: 'ifcx param - example exporter - 1.0.0', schema }),
    errors, losses,
  };
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) {
  const [input, schema, output, option, timeStamp] = process.argv.slice(2);
  if (!output || !SCHEMAS[schema] || (option !== undefined && (option !== '--time-stamp' || !timeStamp))) { console.error('usage: node export-ifc.mjs <file.ifcx> <IFC4|IFC4X3_ADD2> <out.ifc> [--time-stamp <ISO 8601>]'); process.exit(2); }
  const { text, errors, losses } = exportIfc(JSON.parse(readFileSync(input, 'utf8')), schema, { timeStamp });
  writeFileSync(output, text);
  for (const { at, message } of losses) console.log(`loss  ${at}: ${message}`);
  for (const { at, message } of errors) console.log(`ERROR ${at}: ${message}`);
  process.exitCode = errors.length ? 1 : 0;
}
