/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// Generates settable-attributes.json from the IFC4 ADD2 TC1 and IFC4.3 ADD2 EXPRESS files by the
// rules in ../settable-attributes.md. The inputs are pinned by SHA-256 and not committed
// (../settable-attributes.md#regenerating says where to fetch them). No dependencies.
// It also compares the closed sets of port `domain`, `flow` and `system` in schemas/common-1.schema.json
// with the same files (../../docs/spec-sketch.md, Ports), and exits 1 when they differ.
// Usage, from spec/: node tools/settable-attributes.mjs <IFC4 .exp> <IFC4X3_ADD2 .exp> [--check]
// Without --check it writes settable-attributes.json; with it, it exits 1 when the file differs.
import { createHash } from 'node:crypto';
import { readFileSync, writeFileSync } from 'node:fs';

const SOURCES = {
  IFC4: { label: 'IFC4 ADD2 TC1', sha256: 'a2704ba20a1b3d0b7d9b61d6fd37d0baa3b4996ba3e90d968a1d2ca2819d1046' },
  IFC4X3_ADD2: { label: 'IFC4.3 ADD2 (IFC4X3_ADD2)', sha256: 'f67c8762b13a099c28082061e6f16b9ef1284ceec34069792afc702725675860' },
};
// Attributes no definition sets, with the reason code the prose explains.
const OWNED = {
  type: { GlobalId: 'identity', OwnerHistory: 'exporter', Name: 'exporter', Tag: 'exporter', ApplicableOccurrence: 'exporter', HasPropertySets: 'relationship', RepresentationMaps: 'representation' },
  occurrence: { GlobalId: 'identity', OwnerHistory: 'exporter', Name: 'exporter', ObjectPlacement: 'placement', Representation: 'representation' },
};
const VALUE = {
  IfcLabel: 'string', IfcText: 'string', IfcIdentifier: 'string', IfcBoolean: 'boolean', IfcInteger: 'integer',
  IfcPositiveLengthMeasure: 'length', IfcLengthMeasure: 'length', IfcAreaMeasure: 'area',
  IfcNormalisedRatioMeasure: 'dimensionless', IfcPressureMeasure: 'pressure',
};

// The parts of an EXPRESS schema the rules read: enumerations, and entities with their supertype,
// abstractness, explicit attributes and DERIVE redeclarations.
function parseExpress(text) {
  const schema = /^SCHEMA (\w+);/m.exec(text)?.[1];
  const enums = {};
  for (const [, name, items] of text.matchAll(/TYPE (\w+) = ENUMERATION OF\s*\(([^)]*)\);/g)) enums[name] = items.split(',').map((s) => s.trim());
  const ents = {};
  for (const [, name, body] of text.matchAll(/ENTITY (\w+)([\s\S]*?)END_ENTITY;/g)) {
    const attrs = []; const derived = new Set(); let section = 'explicit';
    for (const line of body.split('\n').slice(1)) {
      const t = line.trim();
      if (/^(DERIVE|INVERSE|WHERE|UNIQUE)\b/.test(t)) { section = t.split(/\s/)[0]; continue; }
      if (section === 'explicit') { const a = /^(\w+)\s*:\s*(?:OPTIONAL\s+)?(.+);$/.exec(t); if (a) attrs.push([a[1], a[2].replace(/\s+/g, ' ')]); }
      if (section === 'DERIVE') { const d = /^SELF\\\w+\.(\w+)\s*:/.exec(t); if (d) derived.add(d[1]); }
    }
    ents[name] = { sup: /SUBTYPE OF \((\w+)\)/.exec(body)?.[1], abstract: /\bABSTRACT\b/.test(body.split(';')[0]), attrs, derived };
  }
  return { schema, enums, ents };
}

function generate(parsed) {
  const classes = {}; const excluded = {}; const usedEnums = new Set();
  for (const s of Object.keys(SOURCES)) {
    const { ents, enums } = parsed[s];
    const chain = (n) => { const c = []; for (let x = n; x; x = ents[x].sup) c.unshift(x); return c; };
    const explicit = (n) => { const c = chain(n); const der = new Set(c.flatMap((x) => [...ents[x].derived])); return c.flatMap((x) => ents[x].attrs).filter(([a]) => !der.has(a)); };
    for (const name of Object.keys(ents)) {
      const e = ents[name];
      if (e.abstract || !chain(name).includes('IfcElement')) continue;
      const typeEntity = name.replace('StandardCase', '') + 'Type';
      if (!ents[typeEntity] || ents[typeEntity].abstract) continue;
      const c = (classes[name] ??= { schemas: [], typeEntity, type: {}, occurrence: {} });
      c.schemas.push(s);
      for (const [kind, ent] of [['type', typeEntity], ['occurrence', name]]) {
        for (const [a, ifc] of explicit(ent)) {
          if (Object.hasOwn(OWNED[kind], a)) continue;
          const value = enums[ifc] ? 'enum' : VALUE[ifc];
          const key = `${name}.${kind}.${a}`;
          if (!value) { if (excluded[key] !== undefined && excluded[key] !== ifc) throw new Error(`${key} differs between schemas`); excluded[key] = ifc; continue; }
          const row = (c[kind][a] ??= { ifc, value });
          // Every class in both schemas has the same attributes with the same types; one string suffices.
          if (row.ifc !== ifc || row.value !== value) throw new Error(`${key} differs between schemas`);
          if (value === 'enum') usedEnums.add(ifc);
        }
      }
    }
  }
  // A class covered in both schemas must have the same settable and excluded attributes in each.
  for (const [name, c] of Object.entries(classes)) {
    if (c.schemas.length < 2) continue;
    const names = (s) => {
      const { ents } = parsed[s]; const out = [];
      for (const [kind, ent] of [['type', c.typeEntity], ['occurrence', name]]) {
        const chain = []; for (let x = ent; x; x = ents[x].sup) chain.push(x);
        const der = new Set(chain.flatMap((x) => [...ents[x].derived]));
        for (const x of chain) for (const [a] of ents[x].attrs) if (!Object.hasOwn(OWNED[kind], a) && !der.has(a)) out.push(`${kind}.${a}`);
      }
      return out.sort().join();
    };
    if (names(c.schemas[0]) !== names(c.schemas[1])) throw new Error(`${name} has different attributes in ${c.schemas.join(' and ')}`);
  }
  const sorted = (o) => Object.fromEntries(Object.keys(o).sort().map((k) => [k, o[k]]));
  return {
    description: 'Closed per-class allowlist of the IFC attributes ifc.type and ifc.occurrence may set. Normative text: settable-attributes.md.',
    schemas: Object.fromEntries(Object.entries(SOURCES).map(([k, v]) => [k, v.label])),
    owned: OWNED,
    excluded: Object.fromEntries(Object.keys(excluded).sort().map((k) => [k, { ifc: excluded[k], reason: 'no-value-type' }])),
    classes: sorted(classes),
    enumerations: Object.fromEntries([...usedEnums].sort().map((n) => [n, Object.fromEntries(Object.keys(SOURCES).filter((s) => parsed[s].enums[n]).map((s) => [s, parsed[s].enums[n]]))])),
  };
}

// JSON on one line with a space after each comma and colon.
const inline = (v) => (Array.isArray(v) ? `[${v.map(inline).join(', ')}]`
  : v !== null && typeof v === 'object' ? `{${Object.entries(v).map(([k, x]) => `${JSON.stringify(k)}: ${inline(x)}`).join(', ')}}`
  : JSON.stringify(v));
const entry = (k, v) => `${JSON.stringify(k)}: ${inline(v)}`;
const block = (o, render, indent = '    ') => Object.entries(o).map(([k, v]) => indent + render(k, v)).join(',\n');
// One line per class member and per enumeration keeps the file reviewable.
function format(out) {
  const cls = (k, c) => [
    `${JSON.stringify(k)}: {`,
    `      "schemas": ${inline(c.schemas)}, "typeEntity": ${JSON.stringify(c.typeEntity)},`,
    ['type', 'occurrence'].map((kind) => `      ${JSON.stringify(kind)}: {\n${block(c[kind], entry, '        ')}\n      }`).join(',\n'),
    '    }',
  ].join('\n');
  return [
    '{',
    `  "description": ${JSON.stringify(out.description)},`,
    `  "schemas": ${inline(out.schemas)},`,
    `  "owned": ${inline(out.owned)},`,
    `  "excluded": {\n${block(out.excluded, entry)}\n  },`,
    `  "classes": {\n${block(out.classes, cls)}\n  },`,
    `  "enumerations": {\n${block(out.enumerations, entry)}\n  }`,
    '}',
  ].join('\n') + '\n';
}

const [ifc4, ifc4x3, flag, ...rest] = process.argv.slice(2);
if (!ifc4 || !ifc4x3 || ifc4.startsWith('-') || ifc4x3.startsWith('-') || (flag !== undefined && flag !== '--check') || rest.length) { console.error('usage: node tools/settable-attributes.mjs <IFC4 .exp> <IFC4X3_ADD2 .exp> [--check]'); process.exit(2); }
const parsed = {};
for (const [s, path] of [['IFC4', ifc4], ['IFC4X3_ADD2', ifc4x3]]) {
  const bytes = readFileSync(path);
  const sha = createHash('sha256').update(bytes).digest('hex');
  if (sha !== SOURCES[s].sha256) { console.error(`${path}: SHA-256 ${sha}, expected ${SOURCES[s].sha256}`); process.exit(1); }
  parsed[s] = parseExpress(bytes.toString('utf8'));
  if (parsed[s].schema !== s) { console.error(`${path} declares SCHEMA ${parsed[s].schema}, expected ${s}`); process.exit(1); }
}
// The closed port sets: each enumeration's members in either schema, but those left out.
const PORTS = {
  portDomain: ['IfcDistributionPortTypeEnum', ['WIRELESS', 'USERDEFINED', 'NOTDEFINED']],
  portFlow: ['IfcFlowDirectionEnum', ['NOTDEFINED']],
  portSystem: ['IfcDistributionSystemEnum', ['USERDEFINED', 'NOTDEFINED']],
};
const { $defs } = JSON.parse(readFileSync(new URL('../schemas/common-1.schema.json', import.meta.url), 'utf8'));
const members = (s, name) => parsed[s].enums[name];
for (const [set, [name, out]] of Object.entries(PORTS)) {
  const both = [...new Set(Object.keys(SOURCES).flatMap((s) => members(s, name)))];
  if (!out.every((m) => both.includes(m))) { console.error(`${name} has not all of ${out.join(', ')}`); process.exit(1); }
  const same = both.filter((m) => !out.includes(m)).sort().join() === [...$defs[set].enum].sort().join();
  console.log(`${set} ${same ? 'agrees with' : 'differs from'} ${name}; IFC4.3 only: ${$defs[set].enum.filter((m) => !members('IFC4', name).includes(m)).join(', ') || 'none'}`);
  if (!same) process.exit(1);
}
const text = format(generate(parsed));
const target = new URL('../settable-attributes.json', import.meta.url);
if (flag === '--check') {
  const same = readFileSync(target, 'utf8') === text;
  console.log(same ? 'settable-attributes.json is current' : 'settable-attributes.json differs from the generated list');
  process.exitCode = same ? 0 : 1;
} else writeFileSync(target, text);
