/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

/**
 * Evaluates definitions in the thread that calls it: values, checks, properties and ports with the `ifcx-param`
 * package, solids and digests with IFClite's geometry kernel. Both are the WebAssembly modules that the packages
 * ship. The caller loads them, so a test runs this code on the same modules as the page.
 */

import type { Document, Entry, FlexValue, digest as digestOf, load } from 'ifcx-param';
import type { IfcxParamFile, IfcxParamSliceResult } from '@ifc-lite/wasm/ifcx-param';
import { checkDefinition, exceedsDefinitionLimit } from '../definition/check.js';
import { assemble } from './assemble.js';
import { crease, measure, type CreasedMesh } from './mesh.js';
import { placedShape, shapeJob, type PlacedShape, type SolidRecord } from './shapes.js';
import type { BakedShape, FlexedValues, FlexResult, OpenResult, PortValue, SealResult, ShapeJob, Values } from './types.js';

export interface EvaluatorModule { load: typeof load; digest: typeof digestOf; version(): string }
export interface KernelModule { IfcxParamFile: new (documents: string[], meshes: string[]) => IfcxParamFile }
/** Evaluates shapes elsewhere: in helper workers, one job each. */
export type ShapeRunner = (jobs: readonly ShapeJob[]) => Promise<BakedShape[][]>;

const OCCURRENCE = 'occurrence';
/** Loaded definitions kept at once; each holds WebAssembly memory. */
const HELD = 6;
/** Meshes of shapes kept at once. */
const SHAPES = 600;

interface Held { document: Document; file: IfcxParamFile; pin: { definition: string; digest: string }; keys: string }

/** `example.org/sanitary/basin` is stored under `org.example::sanitary.basin`. */
export function valueKeys(id: string): string {
  const [domain, ...path] = id.split('/');
  return `ifcxparam::value::${domain.split('.').reverse().join('.')}::${path.join('.')}::`;
}

const TOO_LARGE = { severity: 'error', from: 0, to: 0, line: 1, column: 1, message: 'The definition is larger than 4 MiB, the limit of the ifcx-param tools.' } as const;

const stated = (values: Values) => Object.entries(values).filter(([, value]) => value !== undefined);
const messageOf = (entry: Entry | undefined) => entry?.message ?? 'The evaluator gave no result.';

export class ProductEngine {
  private readonly canonicals = new Map<string, string>();
  private readonly held = new Map<string, Held>();
  private readonly shapes = new Map<string, CreasedMesh>();

  constructor(
    readonly evaluator: EvaluatorModule, readonly kernel: KernelModule,
    private readonly run: ShapeRunner = async (jobs) => jobs.map((job) => this.bakeShapes(job)),
  ) {}

  open(text: string): OpenResult {
    if (exceedsDefinitionLimit(text)) return { ok: false, check: { messages: [TOO_LARGE] } };
    const loaded = this.evaluator.load(text);
    if (!loaded.ok) return { ok: false, check: checkDefinition(this.evaluator, text) };
    const { document } = loaded;
    try {
      const { canonical, form } = document;
      const hashed = this.evaluator.digest(canonical);
      if (!hashed.ok) return { ok: false, check: checkDefinition(this.evaluator, canonical) };
      this.canonicals.set(hashed.digest, canonical);
      return { ok: true, product: { digest: hashed.digest, canonical, form } };
    } finally {
      document.free();
    }
  }

  canonical(digest: string): string {
    const canonical = this.canonicals.get(digest);
    if (canonical === undefined) throw new Error(`The definition ${digest} is not open`);
    return canonical;
  }

  /** Drops a loaded definition; the next use loads it again. */
  release(digest: string): void {
    const entry = this.held.get(digest);
    this.held.delete(digest);
    entry?.document.free();
    entry?.file.free();
  }

  private hold(digest: string): Held {
    const known = this.held.get(digest);
    if (known) {
      this.held.delete(digest);
      this.held.set(digest, known);
      return known;
    }
    const canonical = this.canonical(digest);
    const loaded = this.evaluator.load(canonical);
    if (!loaded.ok) throw new Error(messageOf(loaded.diagnostics[0] ?? loaded.unsupported[0]));
    const { id = '', version = '' } = loaded.document.describe();
    const entry: Held = {
      document: loaded.document, file: new this.kernel.IfcxParamFile([canonical], []),
      pin: { definition: `${id}@${version}`, digest }, keys: valueKeys(id),
    };
    this.held.set(digest, entry);
    for (const oldest of this.held.keys()) {
      if (this.held.size <= HELD) break;
      this.release(oldest);
    }
    return entry;
  }

  /** The whole product evaluated in one go, as a writer gets it. */
  bake(digest: string, values: Values): IfcxParamSliceResult {
    const { file, pin, keys } = this.hold(digest);
    const attributes = { 'ifcxparam::ref': pin, ...Object.fromEntries(stated(values).map(([input, value]) => [keys + input, value])) };
    return file.evaluate(digest, OCCURRENCE, JSON.stringify({ [OCCURRENCE]: { attributes, inherits: {} } }), ['Body']);
  }

  /** Every solid from nothing, in one evaluation of a freshly loaded definition: what a writer stores in a file. */
  seal(digest: string, canonical: string, values: Values): SealResult {
    this.canonicals.set(digest, canonical);
    this.release(digest);
    const started = performance.now();
    const baked = this.bake(digest, values);
    const milliseconds = performance.now() - started;
    if (baked.status !== 'ok') return { ok: false, message: baked.message };
    const parts = baked.children.filter((child) => !child.invisible).map(({ name, outputDigest, mesh }) => ({ name, outputDigest, ...measure(mesh) }));
    return { ok: true, sourceHash: baked.sourceHash, parts, milliseconds };
  }

  /** Values, checks and properties, and the geometry from the shapes it has and the ones it evaluates now. */
  async flex(digest: string, values: Values): Promise<FlexResult> {
    const started = performance.now();
    const { document } = this.hold(digest);
    const flexed = document.flex(Object.fromEntries(stated(values)) as Record<string, FlexValue>, { representations: ['Body'] });
    const shown: FlexedValues = {
      derived: flexed.derived ?? {}, checks: flexed.checks ?? {}, properties: flexed.properties ?? {},
      ports: (flexed.ports ?? {}) as Record<string, PortValue>, ui: flexed.ui ?? {},
    };
    const records = (flexed.records as { representations?: { Body?: SolidRecord[] } } | undefined)?.representations?.Body;
    if (flexed.sourceHash === undefined || !records || flexed.diagnostics.length > 0) {
      const failed = flexed.diagnostics.find((entry) => entry.diagnostic.check !== undefined);
      const failedCheck = failed?.diagnostic.check?.split('/').at(-1);
      return { ok: false, ...shown, message: messageOf(failed ?? flexed.diagnostics[0] ?? flexed.unsupported[0]), ...(failedCheck ? { failedCheck } : {}) };
    }
    const placed = records.map(placedShape);
    const evaluated = await this.evaluateShapes(placed);
    const partition = (flexed.partition ?? {}) as Record<string, { records: number[] }>;
    const { parts, bounds } = assemble(partition, placed, (key) => this.shapes.get(key));
    this.trimShapes();
    return {
      ok: true, ...shown, sourceHash: flexed.sourceHash, parts, bounds,
      solids: { total: placed.length, distinct: new Set(placed.map(({ key }) => key)).size, evaluated },
      milliseconds: performance.now() - started,
    };
  }

  /** Every boolean is a job of its own, since those take the time; all other new shapes are one job. */
  private async evaluateShapes(placed: readonly PlacedShape[]): Promise<number> {
    const missing = new Map<string, PlacedShape>();
    for (const shape of placed) {
      const known = this.shapes.get(shape.key);
      if (known) {
        // The map is in order of last use.
        this.shapes.delete(shape.key);
        this.shapes.set(shape.key, known);
      } else missing.set(shape.key, shape);
    }
    if (missing.size === 0) return 0;
    const shapes = [...missing.values()];
    const light = shapes.filter((shape) => !shape.boolean);
    const jobs = [...shapes.filter((shape) => shape.boolean).map((shape) => [shape]), ...(light.length ? [light] : [])].map(shapeJob);
    for (const result of await this.run(jobs)) for (const { key, ...mesh } of result) this.shapes.set(key, crease(mesh));
    return missing.size;
  }

  private trimShapes(): void {
    for (const oldest of this.shapes.keys()) {
      if (this.shapes.size <= SHAPES) break;
      this.shapes.delete(oldest);
    }
  }

  bakeShapes({ definition, keys }: ShapeJob): BakedShape[] {
    const opened = this.open(definition);
    if (!opened.ok) throw new Error(opened.check.messages[0]?.message ?? 'The shapes do not load');
    const { digest } = opened.product;
    const values = Object.fromEntries(keys.map((_, index) => [`m${index}`, { ref: 'material' }]));
    try {
      const baked = this.bake(digest, values);
      if (baked.status !== 'ok') throw new Error(baked.message);
      const children = new Map(baked.children.map((child) => [child.name, child.mesh]));
      return keys.map((key, index) => {
        // The kernel does not split a representation of one material: its only part is `Body`.
        const mesh = children.get(keys.length === 1 ? 'Body' : `Body.m${index}`);
        // A boolean that leaves nothing emits no solid, so every shape of a record has a mesh.
        if (!mesh) throw new Error(`The kernel gave no mesh for shape ${index} of ${keys.length}`);
        return { key, positions: mesh.positions, indices: mesh.indices };
      });
    } finally {
      this.release(digest);
      this.canonicals.delete(digest);
    }
  }
}
