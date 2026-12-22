/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// Checks an IFC file against the IFCX file it was exported from: every rooted entity with its GlobalId, attributes,
// placement, shapes, properties and relationships (export-facts.mjs), the header, the contexts, and the
// requirements E1 to E8 of ../../export-acceptance.md. An occurrence, a mesh or ports that must not be exported as they are
// stored are a problem when the file has them; of any other export error it takes the entity to be missing. Usage:
// node check-ifc.mjs <file.ifcx> <IFC4|IFC4X3_ADD2> <file.ifc> [--any-geometry]
// --any-geometry leaves out representation items and types, which an evaluating exporter may choose (export-ifc4.md,
// Evaluating exporters). Prints a line for each problem, and a note for what is none: what must not be exported, and a value
// of an attribute that no row of the mapping names. Exits 1 when there is a problem.
import { readFileSync } from 'node:fs';
import { pathToFileURL } from 'node:url';
import { CLASSES, exportFacts, meshDigest, specific } from './export-facts.mjs';
import { readStep } from './read-step.mjs';

const VIEWS = { IFC4: 'ViewDefinition [ReferenceView_V1.2]', IFC4X3_ADD2: 'ViewDefinition [ReferenceView]' };
// Whether a text is an ISO 8601 date and time that a clock can show.
const isTime = (s) => {
  const m = /^(\d{4})-(\d\d)-(\d\d)T(\d\d):(\d\d):(\d\d)(?:\.\d+)?(?:Z|[+-](\d\d):(\d\d))?$/.exec(s); if (!m) return false;
  const [year, month, day, hour, minute, second, zone = 0, part = 0] = m.slice(1).map((v) => Number(v ?? 0));
  const days = [31, year % 4 === 0 && (year % 100 !== 0 || year % 400 === 0) ? 29 : 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31][month - 1];
  return day >= 1 && day <= days && hour < 24 && minute < 60 && second < 60 && zone < 20 && part < 60;
};
const GUID = /^[0-3][0-9A-Za-z_$]{21}$/;
// Where a relationship has its relating and its related objects.
const RELATIONS = {
  IFCRELAGGREGATES: [4, 5], IFCRELNESTS: [4, 5], IFCRELDECLARES: [4, 5], IFCRELCONTAINEDINSPATIALSTRUCTURE: [5, 4], IFCRELDEFINESBYTYPE: [5, 4], IFCRELDEFINESBYPROPERTIES: [5, 4],
  IFCRELASSOCIATESMATERIAL: [5, 4], IFCRELASSOCIATESCLASSIFICATION: [5, 4], IFCRELASSOCIATESLIBRARY: [5, 4],
};
// The attributes no definition can set, after the one that comes before them in the entity.
const UNSETTABLE = { IFCREINFORCINGBARTYPE: 'BendingShapeCode', IFCREINFORCINGMESHTYPE: 'BendingShapeCode', IFCTENDON: 'CrossSectionArea' };
const SIDE = new Map(Object.entries(CLASSES).flatMap(([cls, { typeEntity }]) => [[cls.toUpperCase(), [cls, 'occurrence']], [typeEntity.toUpperCase(), [cls, 'type']]]));
// The unit a measure type needs. Ratios, counts and the types that are no measure need none.
const UNIT = {
  LENGTH: 'LENGTHUNIT', PLANEANGLE: 'PLANEANGLEUNIT', AREA: 'AREAUNIT', VOLUME: 'VOLUMEUNIT', MASS: 'MASSUNIT', POWER: 'POWERUNIT', THERMODYNAMICTEMPERATURE: 'THERMODYNAMICTEMPERATUREUNIT',
  PRESSURE: 'PRESSUREUNIT', TIME: 'TIMEUNIT', ELECTRICVOLTAGE: 'ELECTRICVOLTAGEUNIT', ELECTRICCURRENT: 'ELECTRICCURRENTUNIT', VOLUMETRICFLOWRATE: 'VOLUMETRICFLOWRATEUNIT',
};
const unitOf = (type) => UNIT[/^IFC(?:POSITIVE|NONNEGATIVE)?(\w+?)MEASURE$/.exec(type.toUpperCase())?.[1]];
const PROPERTIES = {
  IFCPROPERTYSINGLEVALUE: { values: ([, , v]) => [v], fact: ([, , v]) => ({ single: v }) },
  IFCPROPERTYLISTVALUE: { values: ([, , v]) => v ?? [], fact: ([, , v]) => ({ list: v }) },
  IFCPROPERTYENUMERATEDVALUE: { values: ([, , v]) => v ?? [], fact: ([, , v]) => ({ enumerated: v }) },
  IFCPROPERTYBOUNDEDVALUE: { values: ([, , upper, lower, , point]) => [upper, lower, point].filter((v) => v !== null), fact: ([, , upper, lower, , point]) => ({ bounded: point, ...(upper !== null && { upper }), ...(lower !== null && { lower }) }) },
  IFCPROPERTYTABLEVALUE: { values: ([, , a, b]) => [...(a ?? []), ...(b ?? [])], fact: ([, , a, b]) => ({ table: (a ?? []).map((v, i) => [v, b?.[i]]) }) },
};
// The form of each entity that the mapping writes, one word for each parameter: $ and * stand for themselves, - is an
// attribute that no row of the mapping names, so that a value is only noted, ? is compared elsewhere, #X refers to an entity X, (3) is a list of three numbers, [w] a list of w, .X. an enumeration
// value, ~w is w or $, +w is there in IFC4X3_ADD2 only, and 'Model' is that text. An occurrence and a type have more.
const RELATION = '? $ - -'; const ASSOCIATED = `${RELATION} [#]`;
const FORMS = {
  IFCPROJECT: '? $ ? - - - - [#IFCGEOMETRICREPRESENTATIONCONTEXT] #IFCUNITASSIGNMENT', IFCSITE: '? $ ? - - #IFCLOCALPLACEMENT - - .ELEMENT. - - - - -', IFCBUILDING: '? $ ? - - #IFCLOCALPLACEMENT - - .ELEMENT. - - -',
  IFCBUILDINGSTOREY: '? $ ? - - #IFCLOCALPLACEMENT - - .ELEMENT. ?', IFCDISTRIBUTIONPORT: '? $ ? - - #IFCLOCALPLACEMENT - ? ? ?',
  occurrence: '? $ ? ? ? #IFCLOCALPLACEMENT ~#IFCPRODUCTDEFINITIONSHAPE ?', type: '? $ ? ? $ ~[#IFCPROPERTYSET] ~[#IFCREPRESENTATIONMAP] ? ?',
  IFCRELAGGREGATES: `${RELATION} # [#]`, IFCRELNESTS: `${RELATION} # [#]`, IFCRELDECLARES: `${RELATION} #IFCPROJECT [#]`, IFCRELCONTAINEDINSPATIALSTRUCTURE: `${ASSOCIATED} #`, IFCRELDEFINESBYTYPE: `${ASSOCIATED} #`,
  IFCRELDEFINESBYPROPERTIES: `${ASSOCIATED} #IFCPROPERTYSET`, IFCRELASSOCIATESMATERIAL: `${ASSOCIATED} #IFCMATERIAL|IFCMATERIALCONSTITUENTSET`, IFCRELASSOCIATESCLASSIFICATION: `${ASSOCIATED} #IFCCLASSIFICATIONREFERENCE`,
  IFCRELASSOCIATESLIBRARY: `${ASSOCIATED} #IFCLIBRARYREFERENCE`, IFCPROPERTYSET: `? $ ? - [#${Object.keys(PROPERTIES).join('|')}]`,
  IFCPROPERTYSINGLEVALUE: '? - ? $', IFCPROPERTYLISTVALUE: '? - [?] $', IFCPROPERTYENUMERATEDVALUE: '? - [?] -', IFCPROPERTYBOUNDEDVALUE: '? - ? ? $ ?', IFCPROPERTYTABLEVALUE: '? - [?] [?] - $ $ -',
  IFCMATERIAL: '? - -', IFCMATERIALCONSTITUENTSET: '- - [#IFCMATERIALCONSTITUENT]', IFCMATERIALCONSTITUENT: '? - #IFCMATERIAL - -', IFCEXTERNALREFERENCERELATIONSHIP: '- - #IFCLIBRARYREFERENCE [#IFCMATERIAL]',
  IFCLIBRARYREFERENCE: '? ? ? ? - -', IFCCLASSIFICATIONREFERENCE: '? ? ? #IFCCLASSIFICATION - -', IFCCLASSIFICATION: '- ? - ? - - -',
  IFCCARTESIANPOINT: '(3)', IFCDIRECTION: '(3)', IFCAXIS2PLACEMENT3D: '#IFCCARTESIANPOINT ~#IFCDIRECTION ~#IFCDIRECTION', IFCLOCALPLACEMENT: '~#IFCLOCALPLACEMENT #IFCAXIS2PLACEMENT3D',
  IFCGEOMETRICREPRESENTATIONCONTEXT: '- ? ? ? #IFCAXIS2PLACEMENT3D -', IFCGEOMETRICREPRESENTATIONSUBCONTEXT: "? 'Model' * * * * #IFCGEOMETRICREPRESENTATIONCONTEXT - ? ?",
  IFCPRODUCTDEFINITIONSHAPE: '- - [#IFCSHAPEREPRESENTATION]', IFCREPRESENTATIONMAP: '#IFCAXIS2PLACEMENT3D #IFCSHAPEREPRESENTATION', IFCSHAPEREPRESENTATION: '#IFCGEOMETRICREPRESENTATIONSUBCONTEXT ? ? [#]',
  IFCSHAPEASPECT: '[#IFCSHAPEREPRESENTATION] ? ? ? #IFCPRODUCTDEFINITIONSHAPE|IFCREPRESENTATIONMAP', IFCMAPPEDITEM: '#IFCREPRESENTATIONMAP #IFCCARTESIANTRANSFORMATIONOPERATOR3D', IFCCARTESIANTRANSFORMATIONOPERATOR3D: '$ $ #IFCCARTESIANPOINT ? $',
  IFCTRIANGULATEDFACESET: '#IFCCARTESIANPOINTLIST3D $ ? [(3)] $', IFCCARTESIANPOINTLIST3D: '[(3)] +$',
  IFCUNITASSIGNMENT: '[#IFCSIUNIT|IFCDERIVEDUNIT]', IFCSIUNIT: '* ? ? ?', IFCDERIVEDUNIT: '[#IFCDERIVEDUNITELEMENT] ? - +$', IFCDERIVEDUNITELEMENT: '#IFCSIUNIT ?',
};
const wordsOf = (type, schema) => (FORMS[type] ?? FORMS[SIDE.get(type)?.[1]])?.split(' ').filter((w) => w[0] !== '+' || schema !== 'IFC4').map((w) => w.replace('+', ''));
const refsIn = (v) => (Array.isArray(v) ? v.flatMap(refsIn) : v?.ref !== undefined ? [v.ref] : []);
/** Takes the values of attributes that no row names out of a file, with the entities that only they refer to, and says which. */
function withoutUnnamed({ entities }, schema, notes) {
  const loose = new Set(); const told = new Map();
  for (const e of entities.values()) wordsOf(e.type, schema)?.forEach((w, i) => {
    if (w !== '-' || (e.args[i] ?? null) === null) return;
    const what = `${e.type}: attribute ${i + 1}, which no row of the mapping names, has a value`; told.set(what, (told.get(what) ?? 0) + 1);
    refsIn(e.args[i]).forEach((id) => loose.add(id)); e.args[i] = null; e.integers[i] = 0;
  });
  notes.push(...[...told].map(([what, n]) => `${what} in ${n} ${n === 1 ? 'entity' : 'entities'}`));
  while (loose.size) {
    const used = new Set([...entities.values()].flatMap((e) => refsIn(e.args))); const free = [...loose].filter((id) => !used.has(id)); loose.clear();
    for (const id of free) { refsIn(entities.get(id)?.args ?? []).forEach((next) => loose.add(next)); entities.delete(id); }
  }
}
// How many numbers of an instance are integers in IFC; every other number of it is a real.
const INTEGER = /^IFC(INTEGER|COUNTMEASURE)$/;
function integersOf({ type, args }) {
  if (type === 'IFCGEOMETRICREPRESENTATIONCONTEXT' || type === 'IFCDERIVEDUNITELEMENT') return 1;
  if (type === 'IFCTRIANGULATEDFACESET') return args[3].flat().length;
  if (PROPERTIES[type]) return args.flat().filter((v) => INTEGER.test(v?.type)).length;
  const [cls, side] = SIDE.get(type) ?? []; if (!cls) return 0;
  const first = side === 'type' ? 9 : 8; return specific(cls, side).filter((name, i) => INTEGER.test(CLASSES[cls][side][name].ifc.toUpperCase()) && typeof args[first + i] === 'number').length;
}
// The units of the mapping: the unit type to its prefix and name, or to its elements.
const UNITS = {
  LENGTHUNIT: [null, 'METRE'], PLANEANGLEUNIT: [null, 'RADIAN'], AREAUNIT: [null, 'SQUARE_METRE'], VOLUMEUNIT: [null, 'CUBIC_METRE'], MASSUNIT: ['KILO', 'GRAM'], POWERUNIT: [null, 'WATT'], THERMODYNAMICTEMPERATUREUNIT: [null, 'KELVIN'],
  PRESSUREUNIT: [null, 'PASCAL'], TIMEUNIT: [null, 'SECOND'], ELECTRICVOLTAGEUNIT: [null, 'VOLT'], ELECTRICCURRENTUNIT: [null, 'AMPERE'], VOLUMETRICFLOWRATEUNIT: [['CUBIC_METRE', 1], ['SECOND', -1]],
};
// Whether a parameter has the form of a word.
function hasForm(word, v, entities) {
  if (word === '?' || word === '-') return true;
  if (word[0] === '~') return v === null || hasForm(word.slice(1), v, entities);
  if (word === '$') return v === null;
  if (word === '*') return v?.derived === true;
  if (word === '(3)') return Array.isArray(v) && v.length === 3 && v.every((x) => typeof x === 'number');
  if (word[0] === '[') return Array.isArray(v) && v.length > 0 && v.every((x) => hasForm(word.slice(1, -1), x, entities));
  if (word[0] === '#') return v?.ref !== undefined && entities.has(v.ref) && (word === '#' || word.slice(1).split('|').includes(entities.get(v.ref).type));
  return word[0] === '.' ? v?.enum === word.slice(1, -1) : v === word.slice(1, -1);
}
/** What of the file has not the form of the mapping. With any geometry, an entity it does not name is one of a shape. */
function malformed({ entities }, schema, anyGeometry) {
  const problems = [];
  for (const { id, type, args } of entities.values()) {
    const side = SIDE.get(type)?.[1]; const words = wordsOf(type, schema);
    if (!words) { if (!anyGeometry) problems.push(`#${id} ${type}: the mapping writes no such entity`); continue; }
    if (anyGeometry && ['IFCTRIANGULATEDFACESET', 'IFCCARTESIANPOINTLIST3D', 'IFCCARTESIANPOINT', 'IFCDIRECTION'].includes(type)) continue;
    if (side ? args.length < words.length : args.length !== words.length) problems.push(`#${id} ${type}: has ${args.length} attributes, not ${words.length}`);
    else words.forEach((w, i) => { if (!hasForm(w, args[i], entities)) problems.push(`#${id} ${type}: attribute ${i + 1} is ${show(args[i])}, which is not ${w}`); });
  }
  return problems;
}
const show = (v) => { const s = JSON.stringify(v); return s === undefined ? 'nothing' : s.length > 160 ? `${s.slice(0, 160)}...` : s; };
const by = (key) => (a, b) => (String(a[key]) < String(b[key]) ? -1 : 1);

/** The differences between two facts as text; numbers below `placement` may differ by 1e-9. */
function differences(expected, found, at = '', near = false) {
  if (typeof expected === 'number' && typeof found === 'number') return expected === found || (near && Math.abs(expected - found) <= 1e-9) ? [] : [`${at} is ${found}, not ${expected}`];
  if (expected === null || found === null || typeof expected !== 'object' || typeof found !== 'object' || Array.isArray(expected) !== Array.isArray(found)) return Object.is(expected, found) ? [] : [`${at} is ${show(found)}, not ${show(expected)}`];
  if (Array.isArray(expected) && expected.length !== found.length) return [`${at} has ${found.length} entries, not ${expected.length}: ${show(found)}`];
  return [...new Set([...Object.keys(expected), ...Object.keys(found)])].flatMap((k) => (Object.hasOwn(expected, k) && Object.hasOwn(found, k) ? differences(expected[k], found[k], at ? `${at}.${k}` : k, near || k === 'placement')
    : [`${at ? `${at}.` : ''}${k} is ${Object.hasOwn(found, k) ? `not expected: ${show(found[k])}` : 'missing'}`]));
}

/** The facts of the rooted entities of a file in the form of export-facts.mjs, and the problems of the file by itself. */
function factsOf({ entities }, anyGeometry) {
  const facts = new Map(); const problems = []; const say = (e, text) => problems.push(`#${e.id} ${e.type}: ${text}`);
  const all = [...entities.values()]; const of = (type) => all.filter((e) => e.type === type);
  const get = (ref) => entities.get(ref.ref);
  const guid = (ref) => get(ref).args[0];
  const rooted = all.filter((e) => GUID.test(e.args[0]) && e.args.length > 3 && !/^IFC(LIBRARY|CLASSIFICATION)/.test(e.type));
  const placementOf = new Map(rooted.flatMap((e) => (/^IFC(REL|PROPERTYSET$)/.test(e.type) || SIDE.get(e.type)?.[1] === 'type' || !e.args[5]?.ref ? [] : [[e.args[5].ref, e.args[0]]])));
  const vector = (ref, fallback) => (ref === null ? fallback : get(ref).args[0]);
  const axes = (ref) => { const { args } = get(ref); return { origin: vector(args[0]), axis: vector(args[1], [0, 0, 1]), ref: vector(args[2], [1, 0, 0]) }; };
  const isIdentity = (ref) => differences({ origin: [0, 0, 0], axis: [0, 0, 1], ref: [1, 0, 0] }, axes(ref)).length === 0;
  const placement = (e) => {
    const local = get(e.args[5]); const into = local.args[0]; if (into && !placementOf.has(into.ref)) say(e, 'is placed in a placement that no entity has');
    return { in: into ? placementOf.get(into.ref) ?? 'nothing' : null, ...axes(local.args[1]) };
  };
  // Shapes: a representation with its items, and the aspects of what holds it.
  const aspectsOf = Map.groupBy(of('IFCSHAPEASPECT'), (a) => a.args[4]?.ref);
  const mesh = (ref) => {
    const e = get(ref); if (anyGeometry || e.type !== 'IFCTRIANGULATEDFACESET') return e.type;
    const [points, , closed, triangles] = e.args;
    return meshDigest(get(points).args[0], triangles.map((f) => f.map((i) => i - 1)), closed);
  };
  const mapOwner = new Map(rooted.flatMap((e) => (SIDE.get(e.type)?.[1] === 'type' ? (e.args[6] ?? []).map((m) => [m.ref, e.args[0]]) : [])));
  const representation = (ref, holder) => {
    const e = get(ref); const [context, identifier, type, items] = e.args; const sub = get(context);
    if (sub.args[0] !== identifier) say(e, 'is not in the subcontext of its identifier');
    const view = sub.args[8]?.enum === 'USERDEFINED' ? sub.args[9] : sub.args[8]?.enum;
    if (type === 'MappedRepresentation') {
      const item = get(items[0]); if (items.length !== 1 || item.type !== 'IFCMAPPEDITEM') { say(e, 'is no single mapped item'); return { identifier, view }; }
      const operator = get(item.args[1]); if (![null, 1].includes(operator.args[3]) || get(operator.args[2]).args[0].some((c) => c !== 0)) say(item, 'its map is not placed by the identity');
      const source = get(get(item.args[0]).args[1]); if (source.args[1] !== identifier) say(item, 'maps another identifier');
      return { identifier, view, of: mapOwner.get(item.args[0].ref) ?? 'nothing' };
    }
    const aspects = (aspectsOf.get(holder) ?? []).filter((a) => get(a.args[0][0]).args[1] === identifier).map((a) => {
      const shapes = a.args[0].map(get); if (shapes.length !== 1) say(a, 'has not one representation');
      if (shapes[0].args[0].ref !== context.ref || (!anyGeometry && shapes[0].args[2] !== type)) say(a, 'has another context or type than the shape');
      return { Name: a.args[1], Description: a.args[2], ProductDefinitional: a.args[3], items: shapes[0].args[3].map(mesh) };
    });
    return { identifier, view, items: items.map(mesh), aspects: aspects.sort(by('Name')), type };
  };
  const shapes = (e, side) => {
    if (side === 'type') return (e.args[6] ?? []).map((m) => { const map = get(m); if (!isIdentity(map.args[0])) say(map, 'its origin is not that of the object'); return representation(map.args[1], m.ref); });
    return e.args[6] ? get(e.args[6]).args[2].map((s) => representation(s, e.args[6].ref)) : [];
  };
  const library = (e) => ({ Location: e.args[0], Identification: e.args[1] });
  const references = new Map(); // of each material, its one reference
  for (const e of of('IFCEXTERNALREFERENCERELATIONSHIP')) for (const { ref } of e.args[3]) { if (references.has(ref)) say(e, `gives #${ref} a second reference`); references.set(ref, get(e.args[2])); }
  const material = (ref) => { const e = get(ref); if (e.type !== 'IFCMATERIAL') return e.type; const entry = references.get(ref.ref); if (entry && (entry.args[2] !== null || entry.args[3] !== null)) say(entry, 'the reference of a material has a name'); return { Name: e.args[0], library: entry ? library(entry) : null }; };
  const described = (ref) => {
    const e = get(ref);
    if (e.type === 'IFCMATERIAL') return material(ref);
    if (e.type === 'IFCMATERIALCONSTITUENTSET') return { constituents: e.args[2].map(get).map(({ args }) => ({ Name: args[0], Material: material(args[2]) })) };
    if (e.type === 'IFCLIBRARYREFERENCE') return { ...library(e), Name: e.args[2], Description: e.args[3] };
    if (e.type === 'IFCCLASSIFICATIONREFERENCE') { const system = get(e.args[3]); return { Location: e.args[0], Identification: e.args[1], Name: e.args[2], system: system && { Name: system.args[3], Edition: system.args[1] } }; }
    return e.type;
  };
  for (const e of rooted) {
    const { type, args } = e; const [id, , Name] = args; let fact = { entity: type };
    const [cls, side] = SIDE.get(type) ?? [];
    if (type === 'IFCPROJECT') fact.Name = Name;
    else if (['IFCSITE', 'IFCBUILDING', 'IFCBUILDINGSTOREY'].includes(type)) Object.assign(fact, { Name, placement: placement(e), ...(type === 'IFCBUILDINGSTOREY' && { Elevation: args[9] }) });
    else if (type === 'IFCDISTRIBUTIONPORT') Object.assign(fact, { Name, FlowDirection: args[7], PredefinedType: args[8], SystemType: args[9], placement: placement(e) });
    else if (type === 'IFCPROPERTYSET') Object.assign(fact, { Name, properties: Object.fromEntries((args[4] ?? []).map(get).map((p) => [p.args[0], PROPERTIES[p.type]?.fact(p.args) ?? p.type])) });
    else if (RELATIONS[type]) {
      const [relating, related] = RELATIONS[type].map((i) => args[i]); const list = related.map(guid);
      Object.assign(fact, { relating: /^IFCRELASSOCIATES/.test(type) ? described(relating) : guid(relating), related: type === 'IFCRELNESTS' ? list : list.sort() });
    } else if (cls) {
      const names = specific(cls, side).flatMap((name) => [name, ...(UNSETTABLE[type] === name ? ['the attribute after it'] : [])]); const first = side === 'type' ? 9 : 8;
      const attributes = Object.fromEntries(names.map((name, i) => [name, args[first + i]]));
      if (args.length !== first + names.length) say(e, `has ${args.length} attributes, not ${first + names.length}`);
      if (attributes['the attribute after it'] === null) delete attributes['the attribute after it'];
      Object.assign(fact, { Name, Description: args[3], Tag: args[7], shapes: shapes(e, side), attributes }, side === 'type' ? { ElementType: args[8], sets: (args[5] ?? []).map(guid).sort() } : { ObjectType: args[4], placement: placement(e) });
    }
    if (facts.has(id)) problems.push(`E8: the GlobalId ${id} occurs twice`);
    facts.set(id, fact);
  }

  // The file by itself: the contexts, and that everything is used.
  const contexts = of('IFCGEOMETRICREPRESENTATIONCONTEXT'); const subs = of('IFCGEOMETRICREPRESENTATIONSUBCONTEXT');
  if (contexts.length !== 1 || contexts[0].args[1] !== 'Model' || contexts[0].args[2] !== 3 || contexts[0].args[3] !== 1e-5 || !isIdentity(contexts[0].args[4])) problems.push('there is not one context Model of dimension 3, precision 1e-5 and world origin');
  if (new Set(subs.map((s) => JSON.stringify([s.args[0], s.args[8], s.args[9]]))).size !== subs.length) problems.push('two subcontexts have one identifier and view');
  for (const s of subs) if ((s.args[8]?.enum === 'USERDEFINED') !== (s.args[9] !== null)) say(s, 'has a view of its own beside a known one, or none');
  if (!subs.some((s) => s.args[0] === 'Body' && s.args[8].enum === 'MODEL_VIEW')) problems.push('there is no subcontext Body for MODEL_VIEW');
  const used = new Set(); const walk = (v) => { if (Array.isArray(v)) v.forEach(walk); else if (v?.ref !== undefined) used.add(v.ref); };
  for (const e of all) walk(e.args);
  for (const e of all) if (!used.has(e.id) && !rooted.includes(e) && !['IFCSHAPEASPECT', 'IFCEXTERNALREFERENCERELATIONSHIP'].includes(e.type) && !(subs.includes(e) && e.args[0] === 'Body')) say(e, 'nothing refers to it');

  // The EN 17549-2 subset.
  const [project] = of('IFCPROJECT'); if (of('IFCPROJECT').length !== 1 || of('IFCUNITASSIGNMENT').length !== 1) { problems.push('there is not one project with one list of units'); return { facts, problems }; }
  for (const e of all) if (!anyGeometry || (e.type !== 'IFCTRIANGULATEDFACESET' && (FORMS[e.type] || SIDE.has(e.type)))) { const n = integersOf(e); const has = e.integers.reduce((a, b) => a + b, 0); if (has !== n) say(e, `has ${has} integers, not ${n}: a real has a point`); }
  const units = get(project.args[8]).args[0].map(get);
  for (const e of all) if (/UNIT$/.test(e.type) && !['IFCSIUNIT', 'IFCDERIVEDUNIT'].includes(e.type)) say(e, 'E1: is no SI unit');
  for (const u of units) {
    const [, kind, prefix, name] = u.args; const made = u.type === 'IFCSIUNIT' ? [prefix?.enum ?? prefix, name?.enum] : u.args[0].map(get).map(({ args: [unit, exponent] }) => [get(unit).args[3]?.enum, exponent]);
    if (JSON.stringify(made) !== JSON.stringify(UNITS[kind?.enum])) say(u, `is not the unit of the mapping for ${kind?.enum}`);
  }
  const kinds = units.map((u) => u.args[1]?.enum); const properties = all.filter((e) => PROPERTIES[e.type]);
  const needed = new Set(['LENGTHUNIT', 'PLANEANGLEUNIT', 'AREAUNIT', 'VOLUMEUNIT', ...properties.flatMap((p) => PROPERTIES[p.type].values(p.args)).map((v) => v && unitOf(v.type ?? '')), ...rooted.flatMap((e) => {
    const [cls, side] = SIDE.get(e.type) ?? []; return cls ? Object.entries(facts.get(e.args[0]).attributes).flatMap(([name, v]) => (v === null || !CLASSES[cls][side][name] ? [] : [unitOf(CLASSES[cls][side][name].ifc)])) : [];
  })].filter(Boolean));
  for (const kind of needed) { const n = kinds.filter((k) => k === kind).length; if (n !== 1) problems.push(`E2: ${n} units for ${kind}`); }
  for (const kind of kinds) if (!needed.has(kind)) problems.push(`the unit for ${kind} is not one that is always written, and no value needs it`);
  for (const e of [...of('IFCLIBRARYREFERENCE'), ...of('IFCCLASSIFICATIONREFERENCE')]) if (!e.args[1]) say(e, 'E3: has no identification');
  const sets = of('IFCPROPERTYSET'); const inSet = new Set(sets.flatMap((s) => (s.args[4] ?? []).map((p) => p.ref)));
  for (const p of properties) {
    const values = PROPERTIES[p.type].values(p.args);
    if (!p.args[0] || !values.length || values.some((v) => !v?.type)) say(p, 'E4: has no name, no value or a value with no data type');
    if (!inSet.has(p.id)) say(p, 'E5: is in no property set');
  }
  const owners = Map.groupBy([...rooted.filter((e) => SIDE.get(e.type)?.[1] === 'type').flatMap((e) => (e.args[5] ?? []).map((s) => [e.args[0], s.ref])), ...of('IFCRELDEFINESBYPROPERTIES').flatMap((r) => r.args[4].map((o) => [guid(o), r.args[5].ref]))], ([owner]) => owner);
  const owned = new Set([...owners.values()].flat().map(([, s]) => s));
  for (const s of sets) {
    const names = (s.args[4] ?? []).map((p) => get(p).args[0]);
    if (new Set(names).size !== names.length) say(s, 'E5: has a property name twice');
    if (!s.args[2] || !names.length || !owned.has(s.id)) say(s, 'E6: has no name, no property or no owner');
  }
  for (const [owner, list] of owners) { const names = list.map(([, s]) => entities.get(s)?.args[2]); if (new Set(names).size !== names.length) problems.push(`E6: ${owner} has two property sets with one name`); }
  const typed = of('IFCRELDEFINESBYTYPE').flatMap((r) => r.args[4].map(guid)); const declared = new Set(of('IFCRELDECLARES').filter((r) => r.args[4].ref === project.id).flatMap((r) => r.args[5].map(guid)));
  if (new Set(typed).size !== typed.length) problems.push('E7: an object has two types');
  for (const e of rooted) if (SIDE.get(e.type)?.[1] === 'type' && !declared.has(e.args[0])) say(e, 'E7: is not declared by the project');
  return { facts, problems };
}

// A fact in the form that is compared: lists without an order sorted, geometry without its items where it is free.
function compared(fact, anyGeometry) {
  const { shapes, related, relating, ...rest } = fact; const out = { ...rest };
  if (related) out.related = fact.entity === 'IFCRELNESTS' ? related : [...related].sort();
  if (relating !== undefined) out.relating = relating?.constituents ? { constituents: [...relating.constituents].sort(by('Name')) } : relating;
  if (shapes) out.shapes = [...shapes].sort(by('identifier')).map(({ identifier, view, of, items, aspects = [], type }) => ({
    identifier, view, ...(of !== undefined ? { of } : { aspects: [...aspects].sort(by('Name')).map(({ items: part, ...a }) => (anyGeometry ? a : { ...a, items: part })), ...(anyGeometry ? {} : { items, type: type ?? 'Tessellation' }) }),
  }));
  return out;
}

/**
 * The problems of `text` as the export of the parsed IFCX `file` in one schema, one line each. `notes` gets lines on what is
 * no problem: what must not be exported, and attributes that no row names. `expected` can be given when several texts are checked.
 */
export function checkIfc(file, schema, text, { anyGeometry = false, notes = [], expected = exportFacts(file, schema, notes) } = {}) {
  let step; try { step = readStep(text); } catch (e) { return [`the file cannot be read: ${e.message}`]; }
  const { FILE_DESCRIPTION: [views, level], FILE_NAME: [name, time, authors, , , system], FILE_SCHEMA: [schemas] } = step.header; const problems = [];
  if (schemas.length !== 1 || schemas[0] !== schema) return [`header: the schema is ${show(schemas)}, not ${schema}`];
  if (views.length !== 1 || views[0] !== VIEWS[schema] || level !== '2;1') problems.push(`header: the description is ${show([views, level])}`);
  const { id, author = '', timestamp } = file.header; const due = isTime(timestamp) ? timestamp : '1970-01-01T00:00:00Z';
  if (name !== `${id || 'model'}.ifc`.normalize('NFC')) problems.push(`header: the name is ${show(name)}`);
  if (time !== due) problems.push(`header: the time stamp is ${show(time)}, not ${due}`);
  if (authors.length !== 1 || authors[0] !== author.normalize('NFC')) problems.push(`header: the author is ${show(authors)}, not ${show(author)}`);
  if (!/^[^-]+ - [^-]+ - \d+\.\d+/.test(system)) problems.push(`header: the originating system is ${show(system)}`);
  withoutUnnamed(step, schema, notes);
  const bad = malformed(step, schema, anyGeometry); if (bad.length) return [...problems, ...bad];
  const found = factsOf(step, anyGeometry); problems.push(...found.problems);
  for (const [id, fact] of expected) {
    const what = `${id} ${fact.entity}${fact.Name ? ` ${show(fact.Name)}` : ''}`;
    if (!found.facts.has(id)) problems.push(`${what}: is missing`);
    else for (const d of differences(compared(fact, anyGeometry), compared(found.facts.get(id), anyGeometry))) problems.push(`${what}: ${d}`);
  }
  for (const [id, fact] of found.facts) if (!expected.has(id)) problems.push(`${id} ${fact.entity}${fact.Name ? ` ${show(fact.Name)}` : ''}: is not expected`);
  return problems;
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) {
  const [input, schema, output, option] = process.argv.slice(2);
  if (!output || !VIEWS[schema] || (option !== undefined && option !== '--any-geometry')) { console.error('usage: node check-ifc.mjs <file.ifcx> <IFC4|IFC4X3_ADD2> <file.ifc> [--any-geometry]'); process.exit(2); }
  const notes = []; const problems = checkIfc(JSON.parse(readFileSync(input, 'utf8')), schema, readFileSync(output, 'utf8'), { anyGeometry: option !== undefined, notes });
  for (const n of notes) console.log(`note ${n}`);
  for (const p of problems) console.log(`FAIL ${p}`);
  console.log(`${output}: ${problems.length} problems`);
  process.exitCode = problems.length ? 1 : 0;
}
