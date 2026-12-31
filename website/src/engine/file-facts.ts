/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

/**
 * Pure facts extracted directly from an exported IFC4, IFC4.3 or IFCX file text.
 * Every count, digest, schema, property set, classification and port comes from the
 * bytes of the file itself, never from the export request.
 */

import type { FileFormat } from './types.js';

export interface FileClassificationFact {
  system?: string;
  code: string;
  version?: string;
  uri?: string;
}

export interface FilePortFact {
  name: string;
  domain?: string;
  flow?: string;
  system?: string;
}

export interface FileFacts {
  format: FileFormat;
  /** Exact UTF-8 byte length of `text`. */
  bytes: number;
  /** Lowercase 64-character SHA-256 hex digest of the UTF-8 bytes of `text`. */
  sha256: string;
  /** Declared schema (`IFC4`, `IFC4X3_ADD2`, `ifcx_alpha`, …) read from the file header. */
  schema?: string;
  /** Entity instance count in STEP `DATA;` or node count in IFCX `data`. */
  entities: number;
  /** Swept solid geometry entities (`IfcExtrudedAreaSolid`, `IfcRevolvedAreaSolid`, …). */
  sweptSolids: number;
  /** `IfcTriangulatedFaceSet` entities (STEP) or `usd::usdgeom::mesh` nodes (IFCX). */
  triangulatedFaceSets: number;
  /** Sorted unique property set names present in the file. */
  propertySets: string[];
  /** Classification references present in the file. */
  classifications: FileClassificationFact[];
  /** Distribution ports present in the file. */
  ports: FilePortFact[];
}

const SWEPT_SOLID_TYPES = new Set([
  'IFCEXTRUDEDAREASOLID',
  'IFCEXTRUDEDAREASOLIDTAPERED',
  'IFCREVOLVEDAREASOLID',
  'IFCREVOLVEDAREASOLIDTAPERED',
  'IFCSWEPTAREASOLID',
  'IFCSWEPTDISKSOLID',
  'IFCSWEPTDISKSOLIDPOLYGONAL',
  'IFCSURFACECURVESWEPTAREASOLID',
  'IFCFIXEDREFERENCESWEPTAREASOLID',
]);

async function sha256Hex(bytes: Uint8Array): Promise<string> {
  const copy = new Uint8Array(bytes.byteLength);
  copy.set(bytes);
  const digest = await globalThis.crypto.subtle.digest('SHA-256', copy.buffer);
  return [...new Uint8Array(digest)].map((byte) => byte.toString(16).padStart(2, '0')).join('');
}

function asRecord(value: unknown): Readonly<Record<string, unknown>> | undefined {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
    ? value as Readonly<Record<string, unknown>>
    : undefined;
}

function decodeStepString(token: string | undefined): string | undefined {
  if (!token) return undefined;
  const trimmed = token.trim();
  if (trimmed.length < 2 || !trimmed.startsWith("'") || !trimmed.endsWith("'")) return undefined;
  const inner = trimmed.slice(1, -1).replaceAll("''", "'");
  return inner.replace(/\\X2\\([0-9A-Fa-f]+)\\X0\\/g, (_, hex: string) => {
    let out = '';
    for (let i = 0; i + 4 <= hex.length; i += 4) out += String.fromCharCode(Number.parseInt(hex.slice(i, i + 4), 16));
    return out;
  });
}

function decodeStepEnum(token: string | undefined): string | undefined {
  if (!token) return undefined;
  const trimmed = token.trim();
  if (trimmed.length < 3 || !trimmed.startsWith('.') || !trimmed.endsWith('.')) return undefined;
  return trimmed.slice(1, -1);
}

/** Splits a STEP top-level argument list while respecting quoted strings and nested parentheses. */
function splitStepArgs(body: string): string[] {
  const args: string[] = [];
  let depth = 0;
  let inString = false;
  let start = 0;
  for (let i = 0; i < body.length; i += 1) {
    const ch = body[i];
    if (inString) {
      if (ch === "'") {
        if (body[i + 1] === "'") i += 1;
        else inString = false;
      }
      continue;
    }
    if (ch === "'") inString = true;
    else if (ch === '(') depth += 1;
    else if (ch === ')') depth = Math.max(0, depth - 1);
    else if (ch === ',' && depth === 0) {
      args.push(body.slice(start, i).trim());
      start = i + 1;
    }
  }
  const tail = body.slice(start).trim();
  if (tail.length > 0 || args.length > 0) args.push(tail);
  return args;
}

interface StepEntity {
  id: string;
  type: string;
  args: string[];
}

/** Extracts `DATA;` section statements from STEP text, handling multi-line records and quoted semicolons. */
function parseStepEntities(text: string): StepEntity[] {
  const dataMatch = /\bDATA\s*;/i.exec(text);
  if (!dataMatch) return [];
  const start = dataMatch.index + dataMatch[0].length;
  const entities: StepEntity[] = [];
  let inString = false;
  let recordStart = start;

  for (let i = start; i < text.length; i += 1) {
    const ch = text[i];
    if (inString) {
      if (ch === "'") {
        if (text[i + 1] === "'") i += 1;
        else inString = false;
      }
      continue;
    }
    if (ch === "'") {
      inString = true;
      continue;
    }
    if (ch !== ';') continue;
    const stmt = text.slice(recordStart, i).trim();
    recordStart = i + 1;
    if (/^ENDSEC$/i.test(stmt)) break;
    const match = /^(#\d+)\s*=\s*([A-Z0-9_]+)\s*\(([\s\S]*)\)$/i.exec(stmt);
    if (!match) continue;
    entities.push({ id: match[1], type: match[2].toUpperCase(), args: splitStepArgs(match[3]) });
  }
  return entities;
}

function parseStepFacts(text: string): Omit<FileFacts, 'format' | 'bytes' | 'sha256'> {
  const schemaMatch = /FILE_SCHEMA\s*\(\s*\(\s*'([^']+)'/i.exec(text);
  const schema = schemaMatch?.[1];
  const entities = parseStepEntities(text);

  let sweptSolids = 0;
  let triangulatedFaceSets = 0;
  const propertySets = new Set<string>();
  const classificationSources = new Map<string, { system?: string; version?: string }>();
  const rawClassRefs: { uri?: string; code?: string; sourceRef?: string }[] = [];
  const ports: FilePortFact[] = [];

  for (const entity of entities) {
    if (SWEPT_SOLID_TYPES.has(entity.type)) sweptSolids += 1;
    else if (entity.type === 'IFCTRIANGULATEDFACESET') triangulatedFaceSets += 1;
    else if (entity.type === 'IFCPROPERTYSET') {
      const name = decodeStepString(entity.args[2]);
      if (name !== undefined) propertySets.add(name);
    } else if (entity.type === 'IFCCLASSIFICATION') {
      // IfcClassification(Source, Edition, EditionDate, Name, ...)
      const version = decodeStepString(entity.args[1]);
      const system = decodeStepString(entity.args[3]);
      classificationSources.set(entity.id, { system, version });
    } else if (entity.type === 'IFCCLASSIFICATIONREFERENCE') {
      // IfcClassificationReference(Location, Identification, Name, ReferencedSource, ...)
      const uri = decodeStepString(entity.args[0]);
      const code = decodeStepString(entity.args[1]) ?? decodeStepString(entity.args[2]);
      const sourceRef = entity.args[3]?.startsWith('#') ? entity.args[3] : undefined;
      rawClassRefs.push({ uri, code, sourceRef });
    } else if (entity.type === 'IFCDISTRIBUTIONPORT') {
      // IfcDistributionPort(GlobalId, OwnerHistory, Name, Description, ObjectType, ObjectPlacement, Representation, FlowDirection, PredefinedType, SystemType)
      const name = decodeStepString(entity.args[2]) ?? entity.id;
      const flow = decodeStepEnum(entity.args[7]);
      const domain = decodeStepEnum(entity.args[8]);
      const system = decodeStepEnum(entity.args[9]);
      ports.push({
        name,
        ...(domain ? { domain } : {}),
        ...(flow ? { flow } : {}),
        ...(system ? { system } : {}),
      });
    }
  }

  const classifications: FileClassificationFact[] = [];
  const seenClass = new Set<string>();
  for (const ref of rawClassRefs) {
    if (!ref.code) continue;
    const source = ref.sourceRef ? classificationSources.get(ref.sourceRef) : undefined;
    const fact: FileClassificationFact = {
      ...(source?.system ? { system: source.system } : {}),
      code: ref.code,
      ...(source?.version ? { version: source.version } : {}),
      ...(ref.uri ? { uri: ref.uri } : {}),
    };
    const key = `${fact.system ?? ''}|${fact.code}|${fact.uri ?? ''}`;
    if (!seenClass.has(key)) {
      seenClass.add(key);
      classifications.push(fact);
    }
  }

  return {
    ...(schema !== undefined ? { schema } : {}),
    entities: entities.length,
    sweptSolids,
    triangulatedFaceSets,
    propertySets: [...propertySets].sort(),
    classifications,
    ports,
  };
}

function parseIfcxFacts(text: string): Omit<FileFacts, 'format' | 'bytes' | 'sha256'> {
  const doc = asRecord(JSON.parse(text));
  const header = asRecord(doc?.header);
  const schema = typeof header?.ifcxVersion === 'string' ? header.ifcxVersion : undefined;
  const data = Array.isArray(doc?.data) ? doc.data : [];

  let triangulatedFaceSets = 0;
  const propertySets = new Set<string>();
  const classifications: FileClassificationFact[] = [];
  const seenClass = new Set<string>();
  const ports: FilePortFact[] = [];
  const seenPorts = new Set<string>();

  const addClassification = (item: unknown): void => {
    const entry = asRecord(item);
    if (!entry || typeof entry.code !== 'string' || !entry.code) return;
    const fact: FileClassificationFact = {
      ...(typeof entry.system === 'string' ? { system: entry.system } : {}),
      code: entry.code,
      ...(typeof entry.version === 'string' ? { version: entry.version } : {}),
      ...(typeof entry.uri === 'string' ? { uri: entry.uri } : {}),
    };
    const key = `${fact.system ?? ''}|${fact.code}|${fact.uri ?? ''}`;
    if (!seenClass.has(key)) {
      seenClass.add(key);
      classifications.push(fact);
    }
  };

  for (const rawNode of data) {
    const node = asRecord(rawNode);
    const attrs = asRecord(node?.attributes);
    if (!attrs) continue;

    if ('usd::usdgeom::mesh' in attrs) triangulatedFaceSets += 1;

    for (const key of Object.keys(attrs)) {
      if (key.startsWith('ifcxparam::value::')) propertySets.add('IfcxParam_Values');
      else if (key === 'ifcxparam::catalog') propertySets.add('IfcxParam_Catalog');
      else if (key.startsWith('bsi::ifc::pset::')) {
        const rest = key.slice('bsi::ifc::pset::'.length);
        const setName = rest.split('::')[0];
        if (setName) propertySets.add(setName);
      } else if (key.includes('::prop::') && !key.startsWith('bsi::ifc::prop::')) {
        propertySets.add(key.slice(0, key.indexOf('::prop::')));
      }
    }

    const paramClass = attrs['ifcxparam::classification'];
    if (Array.isArray(paramClass)) for (const entry of paramClass) addClassification(entry);
    const liteClass = attrs['ifclite::classifications'];
    if (Array.isArray(liteClass)) for (const entry of liteClass) addClassification(entry);

    const derived = asRecord(attrs['ifcxparam::derived']);
    const derivedPorts = asRecord(derived?.ports);
    if (derivedPorts) {
      for (const [name, rawPort] of Object.entries(derivedPorts)) {
        const port = asRecord(rawPort);
        if (!port || seenPorts.has(name)) continue;
        seenPorts.add(name);
        ports.push({
          name,
          ...(typeof port.domain === 'string' ? { domain: port.domain } : {}),
          ...(typeof port.flow === 'string' ? { flow: port.flow } : {}),
          ...(typeof port.system === 'string' ? { system: port.system } : {}),
        });
      }
    }

    const ifcClass = asRecord(attrs['bsi::ifc::class']);
    if (ifcClass?.code === 'IfcDistributionPort') {
      const name = typeof attrs['bsi::ifc::prop::Name'] === 'string'
        ? attrs['bsi::ifc::prop::Name']
        : typeof node?.path === 'string' ? node.path : 'port';
      if (!seenPorts.has(name)) {
        seenPorts.add(name);
        ports.push({ name });
      }
    }
  }

  return {
    ...(schema !== undefined ? { schema } : {}),
    entities: data.length,
    sweptSolids: 0,
    triangulatedFaceSets,
    propertySets: [...propertySets].sort(),
    classifications,
    ports,
  };
}

/** Computes pure facts from an exported IFC4, IFC4.3 or IFCX file text. */
export async function fileFacts(text: string, format: FileFormat): Promise<FileFacts> {
  const bytes = new TextEncoder().encode(text);
  const sha256 = await sha256Hex(bytes);
  const parsed = format === 'IFCX' ? parseIfcxFacts(text) : parseStepFacts(text);
  return { format, bytes: bytes.byteLength, sha256, ...parsed };
}
