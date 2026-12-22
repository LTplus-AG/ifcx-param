/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// Writes the IDS 1.0 file for the exports of an IFCX file: one set of specifications for IFC4 and one for IFC4X3_ADD2,
// as ../../adr/0012-ifc4-export.md lists them, from the facts of export-facts.mjs. A specification applies to the one
// entity with a GlobalId, so it fails when that entity is missing or has another class. What IDS cannot say is in
// check-ifc.mjs. Usage: node make-ids.mjs <file.ifcx> <out.ids>
import { readFileSync, writeFileSync } from 'node:fs';
import { pathToFileURL } from 'node:url';
import { CLASSES, exportFacts } from './export-facts.mjs';

const SCHEMAS = ['IFC4', 'IFC4X3_ADD2'];
const SIDE = new Map(Object.entries(CLASSES).flatMap(([cls, { typeEntity }]) => [[cls.toUpperCase(), 'occurrence'], [typeEntity.toUpperCase(), 'type']]));
// The properties an `IfcxParam_Catalog` can have; the ones a type does not have are prohibited on it.
const CATALOG = ['Manufacturer', 'DefinitionURI', 'ArticleNumber', 'GTIN', 'GLN', 'Status', 'Successor', 'ValidFrom', 'ValidTo', 'CatalogText', 'Disclaimer'];
const FORMATS = { GTIN: ['IFCIDENTIFIER', { pattern: ['[0-9]{8}|[0-9]{12,14}'] }], GLN: ['IFCIDENTIFIER', { pattern: ['[0-9]{13}'] }], Status: ['IFCLABEL', { enumeration: ['active', 'discontinued'] }] };

// Characters that XML 1.0 cannot hold; a value with one is only required to be there.
const NOT_XML = /[\x00-\x08\x0b\x0c\x0e-\x1f\ufffe\uffff]/;
const escape = (s) => String(s).replace(/[&<>"\r\n\t]/g, (c) => `&#${c.charCodeAt(0)};`);
const text = (s) => `<simpleValue>${escape(s)}</simpleValue>`;
const restriction = ({ base = 'string', ...facets }) => `<xs:restriction base="xs:${base}">${Object.entries(facets).flatMap(([name, values]) => values.map((v) => `<xs:${name} value="${escape(v)}"/>`)).join('')}</xs:restriction>`;
const holds = (name, v) => (v === undefined ? '' : `<${name}>${typeof v === 'object' ? restriction(v) : text(v)}</${name}>`);
const entity = (name, predefined) => `<entity>${holds('name', name)}${holds('predefinedType', predefined)}</entity>`;
const attribute = (name, value) => `<attribute>${holds('name', name)}${holds('value', value)}</attribute>`;
const partOf = (relation, whole) => `<partOf relation="${relation}">${entity(whole)}</partOf>`;
const property = (set, name, { dataType, value, cardinality } = {}) => `<property${dataType ? ` dataType="${dataType}"` : ''}${cardinality ? ` cardinality="${cardinality}"` : ''}>${holds('propertySet', set)}${holds('baseName', name)}${holds('value', value)}</property>`;

/** The IDS file as text for a parsed IFCX file that exports without an export error. `notes` gets a line for each type of an occurrence that the IDS cannot require. */
export function makeIds(file, notes = []) {
  const specifications = SCHEMAS.flatMap((schema) => {
    const facts = exportFacts(file, schema); const all = [...facts]; const out = [];
    const specify = (name, applies, requires, required = true) => out.push([
      `<specification name="${escape(`${schema}: ${name}`)}" ifcVersion="${schema}">`, `  <applicability minOccurs="${required ? 1 : 0}" maxOccurs="unbounded">`, ...applies.map((a) => `    ${a}`), '  </applicability>',
      '  <requirements>', ...requires.map((r) => `    ${r}`), '  </requirements>', '</specification>']);
    const relations = (type) => all.map(([, f]) => f).filter((f) => f.entity === type);
    // From an entity to what a relationship ties it to.
    const wholes = (type) => new Map(relations(type).flatMap((r) => r.related.map((id) => [id, facts.get(r.relating)])));
    const [containers, aggregates, nests, types] = ['IFCRELCONTAINEDINSPATIALSTRUCTURE', 'IFCRELAGGREGATES', 'IFCRELNESTS', 'IFCRELDEFINESBYTYPE'].map(wholes);
    const tied = (type, id) => relations(type).filter((r) => r.related.includes(id)).map((r) => r.relating);
    const setsOf = (id, fact) => [...(fact.sets ?? []), ...relations('IFCRELDEFINESBYPROPERTIES').filter((r) => r.related.includes(id)).map((r) => r.relating)].map((s) => facts.get(s));
    // Each value of a property is one requirement: a checker takes a list or a table to have a value when one member is it.
    const required = (set) => Object.entries(set.properties).flatMap(([name, p]) => ('bounded' in p ? [] : [...new Set((p.single ? [p.single] : p.enumerated ?? p.list ?? p.table.flat()).map((v) => property(set.Name, name, { dataType: v.type, value: NOT_XML.test(v.value) ? undefined : v.value })))]));
    const names = (sets) => sets.flatMap((s) => Object.keys(s.properties).map((name) => `${s.Name}/${name}`));
    const single = (id, fact) => setsOf(id, fact).flatMap((s) => Object.entries(s.properties).flatMap(([name, p]) => (p.single && !NOT_XML.test(p.single.value) ? [{ set: s.Name, name, ...p.single }] : [])));
    const isSame = (a) => (b) => ['set', 'name', 'type', 'value'].every((k) => a[k] === b[k]);
    // What tells an occurrence of a type from one of any other type: an occurrence has the properties of its type.
    // One value that no other type has, or else all values, but none of a set that the occurrence has itself. When another
    // type has them all, the IDS cannot say which of them it is.
    const typedBy = (id, fact, type, held) => {
      const [typeId] = all.find(([, f]) => f === type); const others = all.filter(([, f]) => SIDE.get(f.entity) === 'type' && f !== type).map(([other, f]) => [other, f, single(other, f)]);
      const values = single(typeId, type).filter(({ set }) => !held.includes(set)); const telling = values.find((v) => !others.some(([, , list]) => list.some(isSame(v))));
      const alike = others.filter(([, , list]) => values.every((v) => list.some(isSame(v)))).map(([other, f]) => `${f.Name}, ${other}`);
      if (alike.length) notes.push(`${schema}: that occurrence ${fact.Name}, ${id}, is of type ${type.Name}, ${typeId}, and not of ${alike.join(' or ')}`);
      return (telling ? [telling] : values).map(({ set, name, type: dataType, value }) => property(set, name, { dataType, value }));
    };
    const kindOf = (fact) => {
      const own = fact.attributes?.PredefinedType?.enum ?? fact.PredefinedType?.enum;
      return own === 'USERDEFINED' ? fact.ElementType ?? fact.ObjectType ?? own : own;
    };
    const named = ({ Name, Tag }) => Object.entries({ Name, Tag }).flatMap(([name, v]) => ((v ?? null) === null || NOT_XML.test(v) ? [] : [attribute(name, v)]));
    for (const [id, fact] of all) {
      const side = fact.entity === 'IFCDISTRIBUTIONPORT' ? 'port' : /^IFC(SITE|BUILDING|BUILDINGSTOREY)$/.test(fact.entity) ? 'place' : SIDE.get(fact.entity); if (!side) continue;
      if (side === 'place') { specify(`${fact.entity.slice(3).toLowerCase()} ${fact.Name ?? ''}, ${id}`, [entity(fact.entity), attribute('GlobalId', id)], [partOf('IFCRELAGGREGATES', aggregates.get(id).entity), ...named(fact)]); continue; }
      const type = types.get(id); let kind = kindOf(fact); if (type && (kind === undefined || kind === 'NOTDEFINED')) kind = kindOf(type) ?? kind;
      const sets = setsOf(id, fact); const requires = [entity(fact.entity, side !== 'type' && kind === 'NOTDEFINED' ? undefined : kind)];
      for (const [relation, map] of [['IFCRELCONTAINEDINSPATIALSTRUCTURE', containers], ['IFCRELAGGREGATES', aggregates], ['IFCRELNESTS', nests]]) if (map.has(id)) requires.push(partOf(relation, map.get(id).entity));
      const codes = tied('IFCRELASSOCIATESCLASSIFICATION', id);
      requires.push(...codes.map((c) => `<classification${c.Location ? ` uri="${escape(c.Location)}"` : ''}>${holds('value', c.Identification)}${holds('system', c.system.Name)}</classification>`));
      if (side === 'port') requires.push(attribute('FlowDirection', fact.FlowDirection.enum));
      requires.push(...named(fact), ...sets.flatMap(required));
      if (type) requires.push(...typedBy(id, fact, type, sets.map((s) => s.Name)));
      if (side === 'type') {
        const has = new Set(names(sets)); const others = all.filter(([, f]) => f.entity === fact.entity).flatMap(([other, f]) => names(setsOf(other, f)));
        for (const key of new Set([...others, ...CATALOG.map((name) => `IfcxParam_Catalog/${name}`)])) if (!has.has(key)) { const cut = key.indexOf('/'); requires.push(property(key.slice(0, cut), key.slice(cut + 1), { cardinality: 'prohibited' })); }
      }
      requires.push(...tied('IFCRELASSOCIATESMATERIAL', id).flatMap((m) => [...new Set((m.constituents ?? [{ Material: m }]).map((c) => c.Material.Name))]).map((name) => `<material>${holds('value', name)}</material>`));
      specify(`${side} ${fact.Name}, ${id}`, [entity(fact.entity), attribute('GlobalId', id)], requires);
    }
    // The location of a classification reference is no part of the classification facet: a checker does not compare its `uri`.
    // Of the references with one code, each can have any of the locations, and nothing is asked when one of them has none.
    for (const [code, list] of Map.groupBy(relations('IFCRELASSOCIATESCLASSIFICATION').map((r) => r.relating), (c) => c.Identification)) {
      const locations = [...new Set(list.map((c) => c.Location))]; if (locations.includes(null)) continue;
      specify(`classification ${code}`, [entity('IFCCLASSIFICATIONREFERENCE'), attribute('Identification', code)], [attribute('Location', locations.length > 1 ? { base: 'anyURI', enumeration: locations } : locations[0])]);
    }
    const typeEntities = [...new Set(all.map(([, f]) => f.entity).filter((e) => SIDE.get(e) === 'type'))];
    if (typeEntities.length) for (const [name, [dataType, format]] of Object.entries(FORMATS)) specify(`format of ${name}`, [entity(typeEntities.length > 1 ? { enumeration: typeEntities } : typeEntities[0]), property('IfcxParam_Catalog', name)], [property('IfcxParam_Catalog', name, { dataType, value: format })], false);
    return out.flat();
  });
  return ['<?xml version="1.0" encoding="UTF-8"?>',
    '<ids xmlns="http://standards.buildingsmart.org/IDS" xmlns:xs="http://www.w3.org/2001/XMLSchema" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xsi:schemaLocation="http://standards.buildingsmart.org/IDS http://standards.buildingsmart.org/IDS/1.0/ids.xsd">',
    `  <info><title>${escape(`IFC exports of ${file.header.id || 'model'}`)}</title><description>Written by make-ids.mjs of the ifcx param examples. Each specification names the IFC version it is for; a checker skips the others.</description></info>`,
    '  <specifications>', ...specifications.map((line) => `    ${line}`), '  </specifications>', '</ids>', ''].join('\n');
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) {
  const [input, output] = process.argv.slice(2);
  if (!output) { console.error('usage: node make-ids.mjs <file.ifcx> <out.ids>'); process.exit(2); }
  const notes = []; writeFileSync(output, makeIds(JSON.parse(readFileSync(input, 'utf8')), notes));
  for (const n of notes) console.log(`the IDS does not require ${n}`);
}
