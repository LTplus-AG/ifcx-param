/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// What an IFC export of an IFCX file must hold, worked out from the IFCX file by ../../export-ifc4.md: a map of
// GlobalId to the facts of every rooted entity. check-ifc.mjs compares a file with it and make-ids.mjs writes an IDS
// from it. It is a second reading of the mapping and takes no rule from export-ifc.mjs, only the tools below both.
// An occurrence that must not be exported as it is stored is left out with what is below it (`unsound`), and so are a mesh
// and ports that their digests do not fit, and the shape and ports of a record of a release that is not known. Any other export error is not worked out: the facts are then those of the whole file.
import { readFileSync } from 'node:fs';
import { definitionKey, digestOf, globalId, ID_NS, own, sha, uuidv5 } from './canon.mjs';
import { propExpr } from './lower.mjs';
import { recordError } from './ports.mjs';
import { bakeProfileDigest, inputsHash, knowsRelease, outputPreimage } from './records.mjs';
import { typeOf } from './types.mjs';
import { si, VALUE_TYPES } from './units.mjs';

const json = (name) => JSON.parse(readFileSync(new URL(name, import.meta.url), 'utf8'));
export const { classes: CLASSES } = json('settable-attributes.json');
const STANDARD = json('standard-sets.json'); const OLD = json('deprecated.json');
const P = 'ifcxparam::'; const NAME = 'bsi::ifc::prop::TypeName'; const MESH = 'usd::usdgeom::mesh';
const LEVELS = ['IfcProject', 'IfcSite', 'IfcBuilding', 'IfcBuildingStorey'];
const COMMON = ['Description', 'ElementType', 'ObjectType', 'Tag'];
const MEASURE = {
  length: 'LENGTH', angle: 'PLANEANGLE', area: 'AREA', volume: 'VOLUME', mass: 'MASS', power: 'POWER', temperatureDifference: 'THERMODYNAMICTEMPERATURE',
  pressure: 'PRESSURE', time: 'TIME', voltage: 'ELECTRICVOLTAGE', current: 'ELECTRICCURRENT', volumetricFlow: 'VOLUMETRICFLOWRATE',
};
const sorted = (o) => Object.keys(o ?? {}).sort().map((k) => [k, o[k]]);
const short = (s) => [...s.normalize('NFC')].length <= 255;
const tail = (key) => key.slice(key.lastIndexOf('::') + 2);
const equal = (list) => new Set(list.map(digestOf)).size <= 1;
const nfc = (s) => (typeof s === 'string' ? s.normalize('NFC') : s ?? null);

/** The names, in the order of the entity, of the attributes a class has beyond the common ones. */
export const specific = (cls, side) => Object.keys(CLASSES[cls][side]).filter((name) => !COMMON.includes(name));
/** The digest of a mesh: its points and its triangles, both counted from zero. */
export const meshDigest = (points, triangles, closed) => digestOf({ points: points.map((p) => p.map((v) => (v === 0 ? 0 : v))), triangles, closed });

/** The facts by GlobalId. `left` gets a line for each occurrence, mesh and list of ports that is left out. */
export function exportFacts(file, schema, left = []) {
  const four = schema === 'IFC4'; const facts = new Map();
  const nodes = new Map();
  for (const d of file.data) {
    const n = nodes.get(d.path) ?? { path: d.path, attributes: {}, children: {}, inherits: {} }; nodes.set(d.path, n);
    for (const part of ['attributes', 'children', 'inherits']) Object.assign(n[part], d[part]);
  }
  const documents = new Map([...nodes.values()].flatMap(({ attributes: { [`${P}definition`]: text } }) => (text === undefined ? [] : [[sha(text), JSON.parse(text)]])).filter(([, doc]) => knowsRelease(doc.language)));
  const code = (n) => n?.attributes['bsi::ifc::class']?.code;
  // What is written for a class or a value: itself or the replacement of a deprecated one.
  const instead = (rule, x) => (['error', 'written', undefined].includes(rule?.[schema]) ? x : rule[schema]);
  const plain = (cls) => { const c = cls.replace(/StandardCase$/, ''); return instead(OLD.classes[c], c); };
  // The attributes of a side from its `ifcxparam::ifc`: deprecated ones left out, deprecated values replaced.
  const stated = (cls, side, given = {}) => {
    const entity = side === 'type' ? CLASSES[cls].typeEntity : cls; const rows = CLASSES[cls][side];
    return Object.fromEntries(Object.entries(given).filter(([name]) => Object.hasOwn(rows, name) && !OLD.attributes[entity]?.[name]?.includes(schema))
      .map(([name, v]) => [name, rows[name].value === 'enum' ? instead(OLD.values[rows[name].ifc]?.[v], v) : v]));
  };
  const id = (anchor, role) => {
    if (role !== undefined) return globalId(uuidv5(ID_NS, `${anchor}/${role}`));
    const isUuid = anchor.length === 36 && anchor.split('-').map((p) => p.length).join() === '8,4,4,4,12' && /^[0-9a-f-]+$/.test(anchor);
    return isUuid ? globalId(anchor) : /^[0-3][\w$]{21}$/.test(anchor) ? anchor : id(anchor, '#node');
  };
  const put = (guid, fact) => { if (facts.has(guid)) throw new Error(`two entities have the GlobalId ${guid}`); facts.set(guid, fact); return guid; };
  const relate = (guid, entity, relating, related) => related.length && put(guid, { entity, relating, related });

  // Typed values.
  const typed = (type, value) => ({ type, value: nfc(value) });
  const label = (s, type = 'IFCLABEL') => typed(short(s) ? type : 'IFCTEXT', s);
  const single = (value) => ({ single: value });
  const kindOf = (t) => (typeof t === 'string' ? t : Object.hasOwn(t, 'enum') ? 'enum' : 'slot');
  const value = (kind, v) => {
    if (MEASURE[kind]) return typed(`IFC${MEASURE[kind]}MEASURE`, v);
    if (kind === 'dimensionless') return typed('IFCREAL', v);
    if (kind === 'integer' || kind === 'boolean') return typed(`IFC${kind.toUpperCase()}`, v);
    return label(kind === 'material' ? nodes.get(v.ref).attributes['bsi::ifc::material'].code : kind === 'slot' ? v.definition : v);
  };
  const properties = (guid, name, list) => (Object.keys(list).length ? [put(guid, { entity: 'IFCPROPERTYSET', Name: name, properties: list })] : []);

  // The tree: spatial places and occurrences in the order of the tree.
  const project = [...nodes.values()].find((n) => code(n) === 'IfcProject');
  const root = { cls: 'IfcProject', anchor: project.path, guid: id(project.path), node: project, places: [], elements: [] };
  const occurrences = [];
  // The keys that say which product a node is, the table of ../../../spec/value-resolution.md. `all` of a node are its own
  // attributes and those of these keys that one of its edges supplies; one that two supply is not there, and is `twice`.
  const resolution = (n, seen = []) => {
    if (n.all || seen.includes(n)) return n; const from = Object.values(n.inherits).flatMap((p) => (nodes.has(p) ? [resolution(nodes.get(p), [...seen, n])] : []));
    const all = {}; let twice = from.some((m) => m.twice);
    for (const m of from) for (const key of Object.keys(m.all ?? m.attributes)) if (/^ifcxparam::(ref$|row$|catalog$|value::|slot::|bind::)/.test(key)) { if (key in all) { twice = true; all[key] = undefined; } else all[key] = (m.all ?? m.attributes)[key]; }
    for (const key in all) if (all[key] === undefined) delete all[key];
    return Object.assign(n, { all: { ...all, ...n.attributes }, twice });
  };
  nodes.forEach((n) => resolution(n));
  const source = (n) => { const pin = n.all[`${P}ref`]; const doc = documents.get(pin?.digest); return doc && `${doc.id}@${doc.version}` === pin.definition ? doc : undefined; };
  // The class of the elements a node is a type of, whose own class can be the `*Type` itself.
  const forClass = (n) => Object.keys(CLASSES).find((c) => !c.endsWith('StandardCase') && CLASSES[c].typeEntity === code(n)) ?? code(n);
  const typeNodeOf = (n) => {
    const edge = Object.keys(n.inherits).find((k) => k.endsWith('Type') && `Ifc${k[0].toUpperCase()}${k.slice(1, -4)}` === code(n)); const t = nodes.get(n.inherits[edge]);
    return t && CLASSES[forClass(t)] ? t : undefined;
  };
  // Where the input of a key comes from: an occurrence with a type has only its instance inputs itself.
  const scopeOf = (doc, key) => {
    const kind = key.startsWith(`${P}slot::`) ? 'slot' : 'value'; const prefix = `${P}${kind}::${definitionKey(doc.id)}::`;
    const input = key.startsWith(prefix) ? own(doc.inputs, key.slice(prefix.length)) : undefined;
    return input && (kindOf(input.type) === 'slot') === (kind === 'slot') ? input.scope ?? 'type' : undefined;
  };
  // The keys of an occurrence: its own, its pin, and what its type node says.
  const keysOf = (n) => ({ ...typeNodeOf(n)?.all, ...n.attributes, [`${P}ref`]: n.all[`${P}ref`] });
  // Walk back through unpinned elements to the instance that owns their stamp.
  const owner = (o) => {
    const steps = [];
    while (o.element) { steps.unshift(o.name); o = o.parent; }
    return { record: o.node.attributes[`${P}derived`], prefix: steps.length ? steps.join('/') + '/' : '' };
  };
  const elementIn = (x, id) => {
    if (!x || typeof x !== 'object') return undefined;
    if (x.op === 'element') return x.id === id ? x : undefined;
    for (const v of Object.values(x)) { const found = elementIn(v, id); if (found) return found; }
    return undefined;
  };
  const generated = (parent, name) => {
    if (!parent) return { made: false };
    const { record, prefix } = owner(parent); const uses = record?.dependencies?.uses ?? {};
    const steps = (prefix + name).replaceAll('~', '/').split('/');
    if (Object.hasOwn(uses, steps.join('/'))) return { made: true };
    const id = steps.pop().split(':')[0];
    const doc = name.includes('~') ? documents.get(uses[steps.join('/')]) : parent.element ?? source(parent.node);
    const element = elementIn(doc?.representations, id);
    return { made: Boolean(element), element };
  };
  // A row-vector transform below another one; either can be missing.
  const below = (m, n) => (m && n ? m.map(([x, y, z], i) => [0, 1, 2].map((k) => x * n[0][k] + y * n[1][k] + z * n[2][k] + (i === 3 ? n[3][k] : 0))) : m ?? n);
  const reached = new Set([project.path]);
  // The children of a node by the code points of their names.
  const points = (s) => Array.from(s, (c) => c.codePointAt(0));
  const before = (a, b) => { const i = a.findIndex((x, k) => x !== b[k]); return i < 0 ? a.length - b.length : i < b.length ? a[i] - b[i] : 1; };
  const walk = (node, place, parent, outer) => {
    for (const [name, path] of Object.entries(node.children).sort(([a], [b]) => before(points(a), points(b)))) {
      const child = nodes.get(path); const cls = code(child); if (!child || reached.has(path)) continue;
      const { [`${P}definition`]: a, [`${P}mesh`]: b, 'bsi::ifc::material': c, [MESH]: d } = child.attributes; if (cls === undefined && [a, b, c, d].some((v) => v !== undefined)) continue;
      reached.add(path); const matrix = below(child.attributes['usd::xformop']?.transform, outer);
      if (LEVELS.includes(cls)) {
        const next = { cls, anchor: path, guid: id(path), name, node: child, matrix, places: [], elements: [] };
        place.places.push(next); walk(child, next);
      } else if (CLASSES[cls]) {
        const typeNode = typeNodeOf(child);
        const o = { node: child, matrix, name, cls: plain(cls), guid: id(path), place, parent, ...generated(parent, name), typeNode, type: typeNode?.all[`${P}ref`] && typeNode, children: [] };
        occurrences.push(o); parent?.children.push(o); walk(child, place, o);
      } else walk(child, place, parent, matrix);
    }
  };
  walk(project, root);
  // Why an occurrence is not written, from its status and its placement.
  const unsound = (o) => {
    const { attributes: a } = o.node; const record = a[`${P}derived`]; const doc = source(o.node);
    if (o.parent?.out) return 'what it is a part of is not written';
    if (o.node.twice) return 'two edges supply one key of it or of a node it inherits from';
    if (record || o.node.all[`${P}ref`]) {
      if (!record) return 'it has no derived record';
      if (/^(stale|failed)$/.test(a[`${P}stale`]?.status ?? a[`${P}stale`])) return 'it is marked as stale';
      if (doc && knowsRelease(record.language) && record.inputsHash !== inputsHash(keysOf(o.node), doc)) return 'its values are not those of its derived record';
      if (o.node.all[`${P}ref`] && knowsRelease(record.language) && record.bakeProfileDigest === undefined) return 'its derived record names no bake profile';
      if (doc && knowsRelease(record.language) && record.bakeProfileDigest !== bakeProfileDigest(doc, project.attributes[`${P}bakeProfile`])) return 'the bake profile is not that of its derived record';
      if (doc && o.type && Object.keys(a).some((key) => key.startsWith(P) && scopeOf(doc, key) === 'type')) return 'it has a value of its type';
      if (o.type && !equal([o.node.all[`${P}ref`], o.type.all[`${P}ref`]])) return 'it pins another definition than its type';
    }
    const m = o.matrix; const product = (i, j) => m[i][0] * m[j][0] + m[i][1] * m[j][1] + m[i][2] * m[j][2];
    return m && [[0, 0], [0, 1], [0, 2], [1, 1], [1, 2], [2, 2]].some(([i, j]) => Math.abs(product(i, j) - (i === j ? 1 : 0)) > 1e-9) ? 'its placement is not rigid' : undefined;
  };
  for (const o of occurrences) { o.out = unsound(o); if (o.out) left.push(`${o.node.path} is not written: ${o.out}`); }
  // A missing level below a place: `anchor` is the path its role is added to.
  const missing = (place) => (place.missing ??= (() => {
    const cls = LEVELS[LEVELS.indexOf(place.cls) + 1]; const role = { IfcSite: '#site', IfcBuilding: '#building', IfcBuildingStorey: '#storey' }[cls];
    const below = { cls, anchor: `${place.anchor}/${role}`, guid: id(place.anchor, role), places: [], elements: [], synthesized: true };
    place.places.push(below); return below;
  })());
  const fill = (place) => {
    const level = LEVELS.indexOf(place.cls);
    const deep = place.places.filter((p) => LEVELS.indexOf(p.cls) > level + 1);
    if (deep.length) { place.places = place.places.filter((p) => !deep.includes(p)); missing(place).places.push(...deep); }
    place.places.forEach(fill);
  };
  fill(root);
  const every = (cls, place = root) => [...(place.cls === cls ? [place] : []), ...place.places.flatMap((p) => every(cls, p))];
  const storeyOf = (place) => {
    if (place.cls === 'IfcBuildingStorey') return place;
    const building = place.cls === 'IfcBuilding' ? place : every('IfcBuilding')[0] ?? missing(every('IfcSite')[0] ?? missing(root));
    return building.places.find((p) => p.cls === 'IfcBuildingStorey') ?? missing(building);
  };
  for (const o of occurrences) { const storey = o.made || storeyOf(o.place); if (!o.made && !o.out) storey.elements.push(o.guid); }
  for (const b of every('IfcBuilding')) if (!b.places.some((p) => p.cls === 'IfcBuildingStorey')) missing(b);

  // Placements.
  const cross = ([a, b, c], [d, e, f]) => [b * f - c * e, c * d - a * f, a * e - b * d];
  const placed = (matrix, into, flip) => {
    const m = (matrix ?? [[1, 0, 0], [0, 1, 0], [0, 0, 1], [0, 0, 0]]).map(([x, y, z]) => [x, y, flip ? -z : z]);
    const axis = cross(m[0], m[1]);
    return { in: into, origin: m[3], axis, ref: m[0], mirrored: axis[0] * m[2][0] + axis[1] * m[2][1] + axis[2] * m[2][2] < 0 };
  };
  const placement = ({ mirrored, ...rest }) => rest;
  const putPlace = (place, into) => {
    put(place.guid, {
      entity: place.cls.toUpperCase(), Name: nfc(place.name), placement: placement(placed(place.matrix, into)),
      ...(place.cls === 'IfcBuildingStorey' && { Elevation: four && place.matrix ? place.matrix[3][2] : null }),
    });
    const role = place.synthesized ? '' : '#';
    relate(id(place.anchor, `${role}aggregates`), 'IFCRELAGGREGATES', place.guid, place.places.map((p) => p.guid));
    relate(id(place.anchor, `${role}contains`), 'IFCRELCONTAINEDINSPATIALSTRUCTURE', place.guid, place.elements);
    place.places.forEach((p) => putPlace(p, place.guid));
  };
  put(root.guid, { entity: 'IFCPROJECT', Name: nfc(file.header.id || 'model') });
  relate(id(root.anchor, '#aggregates'), 'IFCRELAGGREGATES', root.guid, root.places.map((p) => p.guid));
  root.places.forEach((p) => putPlace(p, null));

  // Whether a standard property takes a value (Standard properties, Fits); if so, the property.
  const fits = (set, name, { kind, v, part }, cls, predefined, onType) => {
    const rule = own(STANDARD[schema], set); const p = own(rule?.properties, name);
    if (!p || !(rule.classes.includes(cls) || rule.applicable.includes(`${cls}/${predefined}`))) return undefined;
    if (rule.template === (onType ? 'PSET_OCCURRENCEDRIVEN' : 'PSET_TYPEDRIVENONLY')) return undefined;
    if (p.kind === 'IfcPropertyEnumeratedValue') return ['string', 'enum'].includes(kind) && p.values.includes(v) ? { enumerated: [typed('IFCLABEL', v)] } : undefined;
    const above = { IfcPositiveLengthMeasure: 'length', IfcPositivePlaneAngleMeasure: 'angle', IfcPositiveRatioMeasure: 'dimensionless' };
    const exact = MEASURE[kind] && kind !== 'temperatureDifference' && p.type?.toUpperCase() === `IFC${MEASURE[kind]}MEASURE`;
    const takes = exact || (above[p.type] === kind && v > 0) || (p.type === 'IfcNonNegativeLengthMeasure' && kind === 'length' && v >= 0)
      || (kind === 'dimensionless' && (['IfcReal', 'IfcRatioMeasure'].includes(p.type) || (p.type === 'IfcNormalisedRatioMeasure' && v >= 0 && v <= 1)))
      || (kind === 'integer' && ['IfcInteger', 'IfcCountMeasure'].includes(p.type)) || (kind === 'boolean' && ['IfcBoolean', 'IfcLogical'].includes(p.type))
      || (['string', 'enum'].includes(kind) && (p.type === 'IfcText' || (short(v) && (p.type === 'IfcLabel' || (kind === 'string' && p.type === 'IfcIdentifier')))));
    if (!takes) return undefined;
    if (p.kind === 'IfcPropertySingleValue') return single(typed(p.type.toUpperCase(), v));
    return p.kind === 'IfcPropertyBoundedValue' && part === undefined ? { bounded: typed(p.type.toUpperCase(), v) } : undefined;
  };
  // The sets of the values that a node holds: name to {property: value}. `held` has the names already in a set.
  const valueSets = (node, type, cls, predefined, sets) => {
    const onType = !type && !node.attributes[`${P}derived`]; const a = onType ? node.all : { ...node.attributes }; const given = onType ? a : keysOf(node); const doc = source(node); const scopes = onType ? ['type'] : type ? ['instance'] : ['type', 'instance'];
    const add = (set, name, v) => { sets[set] ??= {}; if (Object.hasOwn(sets[set], name)) throw new Error(`two values are named ${set}.${name}`); sets[set][name] = v; };
    const outputs = Object.keys(a).filter((k) => /::prop::[^:]+$/.test(k) && k !== NAME);
    const bySort = (key, v) => { const kind = { number: 'dimensionless', string: 'string', boolean: 'boolean' }[typeof v]; if (kind) add('IfcxParam_Values', tail(key), single(value(kind, v))); };
    if (!doc) { for (const key of [...Object.keys(a).filter((k) => k.startsWith(`${P}value::`)), ...outputs]) bySort(key, a[key]); return sets; }
    // Writes a value under each standard property that takes it, and says whether there was one.
    const standard = (item, named) => named.filter(({ ifcProperty: p }) => {
      const found = p && !Object.hasOwn(sets[p.set] ?? {}, p.name) && fits(p.set, p.name, item, cls, predefined, onType);
      if (found) add(p.set, p.name, found);
      return found;
    }).length > 0;
    const repeats = new Map();
    for (const key of outputs) { const e = own(doc.properties, key) && propExpr(doc.properties[key]); if (e?.op === 'ref' && scopes.includes(own(doc.inputs, e.args[0])?.scope ?? 'type') && own(doc.inputs, e.args[0])) repeats.set(key, e.args[0]); }
    for (const [name, input] of sorted(doc.inputs)) {
      if (!scopes.includes(input.scope ?? 'type')) continue;
      const kind = kindOf(input.type); const key = `${P}${kind === 'slot' ? 'slot' : 'value'}::${definitionKey(doc.id)}::${name}`; const v = (key in given ? given[key] : si(input.default)) ?? null;
      if (v === null || ['path', 'layerSet', 'profileSet'].includes(kind) || (kind === 'material' && !nodes.get(v.ref)?.attributes['bsi::ifc::material'])) continue;
      const keys = [...repeats].filter(([, i]) => i === name).map(([key]) => key).sort();
      if (standard({ kind, v, part: input.part }, [input, ...keys.map((k) => doc.properties[k])])) continue;
      for (const n of keys.length ? new Set(keys.map(tail)) : [name]) add('IfcxParam_Values', n, single(value(kind, v)));
    }
    const columns = (t) => t.columns ?? documents.get((type ?? node).all[`${P}catalog`]?.digest)?.columns ?? {};
    for (const key of outputs.sort()) {
      if (repeats.has(key)) continue;
      const property = own(doc.properties, key); const cell = Object.values(doc.tables ?? {}).flatMap((t) => Object.values(columns(t))).find((c) => c.property === key);
      if (!property && !cell) { bySort(key, a[key]); continue; }
      const t = property ? typeOf(propExpr(property), doc) : cell.type;
      const kind = typeof t === 'string' || Object.hasOwn(t, 'enum') ? kindOf(t) : Object.keys(VALUE_TYPES).find((k) => VALUE_TYPES[k].dim && digestOf(VALUE_TYPES[k].dim) === digestOf(t));
      if (!standard({ kind, v: a[key] }, property ? [property] : [])) add('IfcxParam_Values', tail(key), single(value(kind, a[key])));
    }
    return sets;
  };
  // The two sets of catalog fields, for a type or an accessory.
  const catalogSets = (c, row) => {
    const some = (list) => Object.fromEntries(list.flatMap(([name, type, v]) => (v === undefined ? [] : [[name, single(label(v, type))]])));
    const text = (name, texts) => (Object.keys(texts ?? {}).length ? { [name]: { table: sorted(texts).map(([tag, s]) => [typed('IFCLABEL', tag), typed('IFCTEXT', s)]) } } : {});
    const out = {
      IfcxParam_Catalog: { ...some([['Manufacturer', 'IFCLABEL', c.manufacturer], ['DefinitionURI', four ? 'IFCLABEL' : 'IFCURIREFERENCE', c.uri], ['ArticleNumber', 'IFCIDENTIFIER', c.articleNumber], ['GTIN', 'IFCIDENTIFIER', c.gtin],
        ['GLN', 'IFCIDENTIFIER', c.gln], ['Status', 'IFCLABEL', c.status], ['Successor', 'IFCLABEL', c.successor], ['ValidFrom', 'IFCDATE', c.validFrom], ['ValidTo', 'IFCDATE', c.validTo]]), ...text('CatalogText', c.text), ...text('Disclaimer', c.disclaimer) },
      Pset_ManufacturerTypeInformation: some([['Manufacturer', 'IFCLABEL', c.manufacturer], ['ArticleNumber', 'IFCIDENTIFIER', c.articleNumber], ['GlobalTradeItemNumber', 'IFCIDENTIFIER', c.gtin], ['ModelLabel', 'IFCLABEL', row]]),
    };
    return out;
  };
  // The attributes of a type or an occurrence from its `ifcxparam::ifc`, by name, null where not set.
  const attributes = (cls, side, given = {}, type) => Object.fromEntries(specific(cls, side).map((name) => {
    const { value: kind } = CLASSES[cls][side][name]; let v = own(given, name) ?? null;
    const decided = /^(UserDefined)?(OperationType|PartitioningType)$/.test(name) || (name === 'PredefinedType' && (type?.PredefinedType ?? 'NOTDEFINED') !== 'NOTDEFINED');
    if (type && decided) v = null;
    if (/^UserDefined/.test(name) && given[name.slice(11)] !== 'USERDEFINED') v = null;
    if (side === 'type' && v === null && kind === 'enum' && name !== 'BarSurface') v = 'NOTDEFINED';
    if (side === 'type' && v === null && name === 'ParameterTakesPrecedence') v = false;
    return [name, kind === 'enum' && v !== null ? { enum: v } : nfc(v)];
  }));

  // Shapes, ports, materials and references.
  // The signed volume a transform gives the unit cube.
  const volume = (m) => (m ? m[0].slice(0, 3).reduce((sum, c, i) => sum + c * cross(m[1], m[2])[i], 0) : 1);
  const baked = (o) => {
    const found = []; const loose = []; const { record, prefix } = owner(o); const digests = record?.outputDigest;
    const usable = ({ points, faceVertexIndices: f }) => f.length > 0 && f.length % 3 === 0 && f.every((k) => k in points);
    if (o.node.attributes[MESH] && !digests && usable(o.node.attributes[MESH])) loose.push([null, o.node]);
    for (const [name, path] of sorted(o.node.children)) {
      const node = nodes.get(path); if (!node?.attributes[MESH] || code(node)) continue;
      const { [`${P}baked`]: marker, ...rest } = node.attributes;
      if (marker || digests?.[prefix + name] !== undefined) {
        const digest = digestOf(outputPreimage(rest, node.inherits));
        if (marker?.outputDigest !== digest || (digests && digests[prefix + name] !== digest)) { left.push(`${path}, ${name}, is not written: its digest is that of another mesh`); continue; }
        if (!usable(node.attributes[MESH])) { left.push(`${path}, ${name}, is not written: its indices are not triangles of its points`); continue; }
      }
      // A plain mesh is taken by its name when that stands for a representation, and as a part of the body when not.
      const own = node.attributes[`${P}baked`] ? undefined : node.attributes['usd::xformop']?.transform; const named = /^[^@.]+(@[^.]+)?(\..+)?$/.test(name); const standsFor = named && /^(Body|Clearance|FootPrint|Annotation|Axis|Void|BodyBase)([@.]|$)/.test(name);
      if (node.attributes[`${P}baked`] && !named) continue;
      if (!node.attributes[`${P}baked`] && (digests || !usable(node.attributes[MESH]) || volume(own) === 0)) continue;
      if (!node.attributes[`${P}baked`] && !standsFor) { if (!digests && usable(node.attributes[MESH]) && volume(node.attributes['usd::xformop']?.transform) !== 0) loose.push([name, node]); continue; }
      const [identifier, ...part] = name.split('.'); const [plainName, view = 'MODEL_VIEW'] = identifier.split('@');
      if (!['Void', 'BodyBase'].includes(plainName)) found.push({ identifier: plainName, view, part: part.length ? part.join('.') : null, node, own });
    }
    const several = loose.length + found.filter((f) => f.identifier === 'Body').length > 1;
    for (const [name, node] of loose) found.push({ identifier: 'Body', view: 'MODEL_VIEW', part: several ? name : null, node, own: node === o.node ? undefined : node.attributes['usd::xformop']?.transform });
    // One view of each identifier.
    const views = {}; for (const { identifier, view } of found) if (!views[identifier] || view === 'MODEL_VIEW') views[identifier] = view;
    return found.filter(({ identifier, view }) => views[identifier] === view);
  };
  const shapes = (o) => {
    const envelopes = source(o.node)?.interface?.envelopes; const { mirrored } = o.frame; const out = [];
    for (const { identifier, view, part, node, own: turn } of o.baked) {
      const { points: given, faceVertexIndices: f } = node.attributes[MESH]; const triangles = []; const points = turn ? given.map((p) => below([p, p, p, p], turn)[3]) : given; const reversed = volume(turn) < 0 ? !mirrored : mirrored;
      for (let i = 0; i < f.length; i += 3) triangles.push(reversed ? [f[i], f[i + 2], f[i + 1]] : [f[i], f[i + 1], f[i + 2]]);
      const envelope = identifier === 'Clearance'; const mesh = meshDigest(points.map(([x, y, z]) => [x, y, mirrored ? -z : z]), triangles, envelope || null);
      let shape = out.find((s) => s.identifier === identifier); if (!shape) out.push(shape = { identifier, view, items: [], aspects: [] });
      shape.items.push(mesh);
      if (part !== null) shape.aspects.push({ Name: part, Description: envelope ? own(envelopes, part)?.kind ?? null : null, ProductDefinitional: !envelope, items: [mesh] });
    }
    return out;
  };
  // `/` divides the roles of GlobalIds, so what has one in its id has no GlobalId of its own.
  const hasRole = (name) => !name.includes('/');
  const putPorts = (anchor, object, into, ports, mirrored) => {
    for (const name of Object.keys(ports)) if (!hasRole(name)) left.push(`the port ${name} of ${anchor} is not written: its id has a /`);
    const written = sorted(ports).filter(([name]) => hasRole(name)).map(([name, p]) => {
      const turn = ([x, y, z]) => [x, y, mirrored ? -z : z]; const inward = (v) => turn(v).map((c) => (p.flow === 'SINK' ? 0 - c : c)); const role = `#port/${name}`;
      const port = put(id(anchor, role), {
        entity: 'IFCDISTRIBUTIONPORT', Name: name, FlowDirection: { enum: p.flow }, PredefinedType: { enum: p.domain }, SystemType: p.system ? { enum: p.system } : null,
        placement: { in: into, origin: turn(p.frame.origin), axis: inward(p.frame.axis), ref: inward(p.frame.refDirection) },
      });
      const list = {}; const add = (key, v) => { if (v !== undefined) list[key] = single(v); }; const has = (v, fn) => (v === undefined ? undefined : fn(v));
      add('Code', has(p.code, (v) => label(v, 'IFCIDENTIFIER')));
      if (p.connectionTypes?.length) list.ConnectionTypes = { list: p.connectionTypes.map((v) => typed(!p.connectionTypes.every(short) ? 'IFCTEXT' : four ? 'IFCLABEL' : 'IFCURIREFERENCE', v)) };
      add('NominalSize', has(p.nominalSize, (v) => label(v)));
      for (const [key, v] of [['Size', p.size], ['Height', p.height]]) add(key, has(v, () => typed('IFCPOSITIVELENGTHMEASURE', v)));
      add('Voltage', has(p.voltage, (v) => value('voltage', v))); add('VoltageType', has(p.voltageType, (v) => label(v)));
      add('Phases', has(p.phases, (v) => value('integer', v))); add('CrossSection', has(p.crossSection, (v) => value('area', v)));
      const [set] = properties(id(anchor, `${role}/pset`), 'IfcxParam_Port', list);
      if (set) relate(id(anchor, `${role}/definesByProperties`), 'IFCRELDEFINESBYPROPERTIES', set, [port]);
      return port;
    });
    relate(id(anchor, '#nestsPorts'), 'IFCRELNESTS', object, written);
  };
  const material = (path) => { const { code: name, uri } = nodes.get(path).attributes['bsi::ifc::material']; return { Name: nfc(name), library: uri ? { Location: uri, Identification: nfc(name) } : null }; };
  const edge = (n) => { const path = n?.inherits.material; return nodes.get(path)?.attributes['bsi::ifc::material'] ? path : undefined; };
  // The ops below a value, each with whether it and all around it are drawn where they stand. Those of an element are its own.
  const opsBelow = (x, shown = true) => {
    if (!x || typeof x !== 'object') return []; const here = shown && x.emit !== false;
    return [...(typeof x.op === 'string' ? [{ op: x, shown: here }] : []), ...(x.op === 'element' ? [] : Object.values(x).flatMap((y) => opsBelow(y, here)))];
  };
  // The ids of the material inputs that the drawn solids of a body name, or null where a use can bring in others. What an
  // `of` names is drawn by a place or a mirror only, and then with all that it holds.
  const solids = (doc, view) => {
    const ids = new Set();
    for (const { ops } of (doc?.representations ?? []).filter((r) => r.identifier === 'Body' && (r.targetView ?? 'MODEL_VIEW') === view)) {
      const all = opsBelow(ops); const taken = new Set(all.flatMap(({ op }) => op.of ?? [])); const inTaken = new Set(all.filter(({ op }) => taken.has(op.id)).flatMap(({ op }) => opsBelow(op).map((y) => y.op)));
      const todo = all.filter(({ op, shown }) => shown && !inTaken.has(op)).map(({ op }) => op); const done = new Set();
      while (todo.length) {
        const op = todo.pop(); if (done.has(op)) continue; done.add(op);
        if (op.op === 'use' && op.shared !== true) return null;
        if (op.material) ids.add(op.material.args[0]);
        if (['place', 'mirror'].includes(op.op)) for (const { op: named } of all.filter((y) => op.of.includes(y.op.id))) todo.push(named, ...opsBelow({ ...named, emit: true }).slice(1).filter((y) => y.shown && !taken.has(y.op.id)).map((y) => y.op));
      }
    }
    return ids;
  };
  // A baked part with no edge has the material of the default: the node that the value names, if it has the URI of the default.
  const byDefault = (o, { node, part, view }) => {
    const doc = source(o.node); const ids = solids(doc, view); if (!ids || !node.attributes[`${P}baked`] || 'material' in node.inherits) return null;
    const name = part ?? (ids.size === 1 ? [...ids][0] : null); if (!ids.has(name)) return null;
    const { ref } = keysOf(o.node)[`${P}value::${definitionKey(doc.id)}::${name}`] ?? {}; const { uri } = doc.inputs[name].default ?? {};
    return uri && nodes.get(ref)?.attributes['bsi::ifc::material']?.uri === uri ? ref : null;
  };
  // The parts of a body with their materials, null for a part that has none; or the one material of the element.
  const materials = (o) => {
    const parts = o.baked.filter((b) => b.identifier === 'Body').map((b) => [b.part, edge(b.node) ?? byDefault(o, b)]);
    const own_ = edge(o.node) ?? edge(o.typeNode);
    // A part with a name, or whose solids name a material, has one of its own and does not take that of the element.
    if (!parts.some(([, m]) => m) && o.baked.some((b) => b.identifier === 'Body' && b.node.attributes[`${P}baked`] && (b.part !== null || solids(source(o.node), b.view)?.size))) return [];
    return parts.some(([, m]) => m) ? parts : own_ ? [[null, own_]] : [];
  };
  const putMaterial = (anchor, object, parts) => parts.length && put(id(anchor, '#material'), {
    entity: 'IFCRELASSOCIATESMATERIAL', related: [object], relating: equal(parts.map(([, m]) => m)) ? material(parts[0][1]) : { constituents: parts.filter(([, m]) => m).map(([name, m]) => ({ Name: name, Material: material(m) })) } });
  const putLibrary = (anchor, object, pin, uri) => put(id(anchor, '#library'), {
    entity: 'IFCRELASSOCIATESLIBRARY', related: [object], relating: { Location: uri ?? null, Identification: pin.definition, Name: null, Description: pin.digest } });

  const stored = occurrences.filter((o) => !o.out);
  for (const o of stored) {
    o.frame = placed(o.matrix, o.parent?.guid ?? (o.place === root ? null : o.place.guid), Boolean(o.parent?.frame.mirrored));
    const record = o.node.attributes[`${P}derived`]; const known = knowsRelease(record?.language); if (!known) left.push(`the shape and the ports of ${o.node.path} are not written: its record is of ${record.language}`);
    o.baked = known ? baked(o) : []; o.materials = materials(o); const fault = known && record && recordError(record); if (fault) left.push(`the ports of ${o.node.path} are not written: ${fault.code}`);
    o.ports = fault || !known ? {} : record?.ports ?? {};
  }
  const declared = [];
  const inherited = new Set([...nodes.values()].flatMap((n) => Object.keys(n.inherits).filter((k) => /Type$/.test(k)).map((k) => n.inherits[k])));
  const types = [...nodes.values()].filter((n) => {
    const { path, all: a, inherits } = n; if (!CLASSES[forClass(n)] || !a[`${P}ref`] || reached.has(path) || a[`${P}derived`]) return false;
    return inherited.has(path) || (!Object.keys(inherits).some((k) => /Type$/.test(k)) && (forClass(n) !== code(n) || a[`${P}row`] !== undefined || a[`${P}catalog`]));
  });
  for (const node of types) {
    const { path, all: a } = node; const cls = plain(forClass(node)); const guid = id(path); const given = node.stated = stated(cls, 'type', a[`${P}ifc`]?.type); const catalog = a[`${P}catalog`] ?? {};
    const used = stored.filter((o) => o.type === node); const straight = used.length > 0 && used.every((o) => !o.frame.mirrored); const row = a[`${P}row`];
    const sets = valueSets(node, undefined, cls, given.PredefinedType, catalogSets(catalog, row));
    node.maps = straight && equal(used.map((o) => o.baked.map((b) => [b.identifier, b.view, b.part, b.node.path]))) ? shapes(used[0]) : null;
    node.sharedMaterial = used.length > 0 && equal(used.map((o) => o.materials)) && used[0].materials.length > 0;
    put(guid, {
      entity: CLASSES[cls].typeEntity.toUpperCase(), Name: nfc(a[NAME] ?? row ?? a[`${P}ref`].definition.split('@')[0]), Description: nfc(given.Description), Tag: nfc(catalog.articleNumber), ElementType: nfc(given.ElementType),
      sets: sorted(sets).flatMap(([name, list]) => properties(id(path, `#pset/${name}`), name, list)).sort(), shapes: node.maps ?? [], attributes: attributes(cls, 'type', given) });
    declared.push(guid);
    if (straight && equal(used.map((o) => o.ports))) putPorts(path, guid, null, used[0].ports, false);
    putMaterial(path, guid, node.sharedMaterial ? used[0].materials : !used.length && edge(node) ? [[null, edge(node)]] : []);
    (a[`${P}classification`] ?? []).forEach((c, n) => put(id(path, `#classification/${n}`), {
      entity: 'IFCRELASSOCIATESCLASSIFICATION', related: [guid], relating: { Location: c.uri ?? null, Identification: nfc(c.code), Name: null, system: { Name: nfc(c.system), Edition: nfc(c.version) } } }));
    putLibrary(path, guid, a[`${P}ref`], catalog.uri);
    relate(id(path, '#definesByType'), 'IFCRELDEFINESBYTYPE', guid, used.map((o) => o.guid));
    for (const [name, x] of sorted(catalog.accessories)) {
      if (!hasRole(name)) { left.push(`the accessory ${name} of ${path} is not written: its id has a /`); continue; }
      const role = `#accessory/${name}`; const own_ = id(path, role);
      const list = sorted(catalogSets({ manufacturer: catalog.manufacturer, articleNumber: x.articleNumber, gtin: x.gtin, text: x.text })).flatMap(([set, l]) => properties(id(path, `${role}/pset/${set}`), set, l));
      put(own_, { entity: 'IFCDISCRETEACCESSORYTYPE', Name: name, Description: null, Tag: nfc(x.articleNumber), ElementType: null, sets: list.sort(), shapes: [], attributes: { PredefinedType: { enum: 'NOTDEFINED' } } });
      declared.push(own_);
      relate(id(path, `${role}/definesByType`), 'IFCRELDEFINESBYTYPE', own_, used.map((o) => id(o.node.path, role)));
    }
  }
  relate(id(root.anchor, '#declares'), 'IFCRELDECLARES', root.guid, declared);
  for (const o of stored) {
    const { node, cls, type, guid } = o; const { path, attributes: a } = node; const given = stated(cls, 'occurrence', a[`${P}ifc`]?.occurrence); const byType = type?.stated ?? {};
    put(guid, {
      entity: cls.toUpperCase(), Name: nfc(o.name), Description: nfc(given.Description), ObjectType: nfc(given.ObjectType), Tag: nfc(given.Tag), placement: placement(o.frame),
      shapes: type?.maps ? type.maps.map(({ identifier, view }) => ({ identifier, view, of: id(type.path) })) : shapes(o), attributes: attributes(cls, 'occurrence', given, type && byType) });
    for (const [name, list] of sorted(valueSets(node, type, cls, given.PredefinedType ?? byType.PredefinedType, {}))) {
      const [set] = properties(id(path, `#pset/${name}`), name, list);
      relate(id(path, name === 'IfcxParam_Values' ? '#definesByProperties' : `#pset/${name}/definesByProperties`), 'IFCRELDEFINESBYPROPERTIES', set, [guid]);
    }
    putPorts(path, guid, guid, o.ports, o.frame.mirrored);
    if (!type?.sharedMaterial) putMaterial(path, guid, o.materials);
    if (!type && a[`${P}ref`]) putLibrary(path, guid, a[`${P}ref`], source(node)?.uri);
    const parts = Object.keys(type?.all[`${P}catalog`]?.accessories ?? {}).filter(hasRole).sort().map((name) => put(id(path, `#accessory/${name}`), {
      entity: 'IFCDISCRETEACCESSORY', Name: name, Description: null, ObjectType: null, Tag: null, placement: { in: guid, origin: [0, 0, 0], axis: [0, 0, 1], ref: [1, 0, 0] }, shapes: [], attributes: { PredefinedType: null } }));
    relate(id(path, '#aggregates'), 'IFCRELAGGREGATES', guid, [...o.children.filter((c) => c.made && !c.out).map((c) => c.guid), ...parts]);
  }
  return facts;
}
