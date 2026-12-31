/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

/** What crosses between the page and the engine's workers. Lengths are metres, unless a name says otherwise. */

import type { DefinitionCheck } from '../definition/check.js';
import type { StoredValue, Values } from '../definition/definition.js';
import type { FileFacts } from './file-facts.js';

export type { StoredValue, Values };
export type Vec3 = readonly [number, number, number];

/** Cubic metres and square metres, summed over the triangles. */
export interface Measures { triangles: number; volume: number; area: number }

/** One baked part, ready for the renderer: Y up, its own three corners for each triangle. */
export interface PartMesh extends Measures {
  /** `Body.<material input>`, as the kernel names it. */
  name: string;
  positions: Float32Array;
  normals: Float32Array;
}

export interface Bounds { min: Vec3; max: Vec3 }

export interface PortValue {
  domain?: string; flow?: string; system?: string; code?: string; nominalSize?: string; size?: unknown;
  frame?: { origin: Vec3; axis?: Vec3 };
}

export interface FlexedValues {
  derived: Readonly<Record<string, unknown>>;
  checks: Readonly<Record<string, 'pass' | 'fail'>>;
  properties: Readonly<Record<string, unknown>>;
  ports: Readonly<Record<string, PortValue>>;
  ui: Readonly<Record<string, { enabled?: boolean; visible?: boolean }>>;
}

/** The instance did not evaluate. `failedCheck` is the rule that refused it, when it was one. */
export interface Refused extends FlexedValues { ok: false; message: string; failedCheck?: string }

/** What a drag shows: every value, and the geometry with only its changed solids evaluated again. */
export interface Flexed extends FlexedValues {
  ok: true;
  sourceHash: string;
  parts: PartMesh[];
  /** Z up, as the file stores it. */
  bounds: Bounds;
  /** Solids of the product, how many of them differ in shape, and how many shapes were evaluated for this answer. */
  solids: { total: number; distinct: number; evaluated: number };
  milliseconds: number;
}
export type FlexResult = Flexed | Refused;

export interface SealedPart extends Measures { name: string; outputDigest: string }
/** The whole product evaluated from nothing, with the digest of each part. */
export type SealResult = { ok: true; sourceHash: string; parts: SealedPart[]; milliseconds: number } | { ok: false; message: string };

export interface Opened { digest: string; canonical: string; form: 'source' | 'canonical' }
export type OpenResult = { ok: true; product: Opened } | { ok: false; check: DefinitionCheck };

export type StepKind = 'solid' | 'cut' | 'join';
export interface ConstructionStep {
  id: string;
  /** The op catalogue name: `extrude`, `revolve`, `difference`, … */
  op: string;
  kind: StepKind;
  /** The parts after this step. */
  parts: PartMesh[];
  /** What the step takes away, drawn as a ghost. */
  tool?: PartMesh[];
}

export type FileFormat = 'IFCX' | 'IFC4' | 'IFC4X3';
/** `path` is the node of the material in the file, which the input refers to. Not every material has a class, so `uri` can be missing. */
export interface MaterialChoice { input: string; path: string; code: string; uri?: string; color: Vec3; opacity: number }
export interface FileRequest {
  digest: string;
  values: Values;
  name: string;
  materials: readonly MaterialChoice[];
  format: FileFormat;
  /** ISO 8601, for the header. The same request gives the same bytes. */
  timestamp: string;
}
/** `facts` is read back from `text`. */
export interface FileResult { text: string; facts: FileFacts; issues: { message: string }[]; milliseconds: number }

/** Shapes to evaluate, each a definition of literal ops whose parts are named after their key. */
export interface ShapeJob { definition: string; keys: readonly string[] }
export interface BakedShape { key: string; positions: Float64Array; indices: Uint32Array }

/** The engine's operations: what each takes and gives. */
export interface EngineCalls {
  open(text: string): Promise<OpenResult>;
  flex(digest: string, values: Values): Promise<FlexResult>;
  /** `canonical` lets a second worker evaluate what it has not opened. */
  seal(digest: string, canonical: string, values: Values): Promise<SealResult>;
  steps(digest: string, canonical: string, values: Values): Promise<ConstructionStep[]>;
  file(request: FileRequest, canonical: string): Promise<FileResult>;
  shapes(job: ShapeJob): Promise<BakedShape[]>;
}
export type EngineCall = keyof EngineCalls;
export type EngineReply<K extends EngineCall> = Awaited<ReturnType<EngineCalls[K]>>;
