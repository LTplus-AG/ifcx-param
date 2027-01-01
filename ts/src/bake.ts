// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// Step 7 without a kernel: the meshes of an evaluated instance, counted one by one (spec/ops.md,
// Meshes and Geometry calls; spec/limits.md, Counting a mesh). A boolean that needs a kernel call
// leaves the instance without a bake, which the caller sees as `KernelNeeded`.

import { Failure, type Body, type Evaluation, type Rec } from "./evaluate.ts";
import { compose, place, type Vec3 } from "./frames.ts";
import { Pending, round6, type Mesh, type Triangle } from "./geometry.ts";
import { object, type JsonObject } from "./json.ts";

/** No kernel is built in, so a boolean of two or more operands is not baked. */
export class KernelNeeded extends Pending {}

const LIMIT_VERTICES = 1_000_000;
const LIMIT_BYTES = 67_108_864;

export interface Baked {
  /** The mesh of each stored child, by its name, with the material node it inherits. */
  children: Map<string, { points: Vec3[]; faceVertexIndices: number[]; material?: string }>;
  generated: { body: Body; baked: Baked }[];
}

const isBoolean = (record: Rec) => record.kind === "boolean";

/** The path of the first `difference` with a supplied mesh in an operand, an inner one first. */
function meshDifference(record: Rec): { path: string } | undefined {
  for (const operand of record.operands) {
    const inner = meshDifference(operand);
    if (inner) return inner;
  }
  const holds = (one: Rec): boolean => one.kind === "mesh" || one.operands.some(holds);
  return record.members.operation === "difference" && record.operands.some(holds) ? { path: record.path } : undefined;
}

export class Bake {
  private readonly run: Evaluation;
  private vertices = 0;
  private bytes = 0;
  constructor(run: Evaluation) {
    this.run = run;
  }
  /** The points of every mesh made, those of generated children included. */
  get total(): number {
    return this.vertices;
  }

  body(body: Body): Baked {
    const site = body.root.site;
    const where = (path: string) => (site === "" ? path : path.startsWith("#") ? site + path : `${site}/${path}`);
    const records = [...body.drawn.map((drawn) => drawn.record), ...body.envelopes.values()];
    for (const record of records) {
      const found = meshDifference(record);
      if (found) throw new Failure({ kind: "evaluation", code: "meshDifference", path: where(found.path) + "/of" });
    }
    const baked: Baked = { children: new Map(), generated: [] };
    const parts = new Map<string, Set<string | undefined>>();
    for (const { key, record } of body.drawn) parts.set(key, (parts.get(key) ?? new Set()).add(record.part));
    const append = (name: string, record: Rec) => {
      for (const one of this.pieces(record)) this.append(baked, name, one, where(one.path), record.material);
    };
    for (const { key, record } of body.drawn) append(parts.get(key)!.size > 1 ? `${key}.${record.part}` : key, record);
    for (const [id, record] of body.envelopes) append(`Clearance.${id}`, record);
    for (const child of body.children) baked.generated.push({ body: child, baked: this.body(child) });
    return baked;
  }

  /** The records whose meshes a record's mesh is made of, without a kernel. */
  private pieces(record: Rec): Rec[] {
    if (!isBoolean(record)) return [record];
    const supplied: Rec[] = [];
    const rest = record.members.operation === "union" ? this.solids(record, supplied) : record.operands.flatMap((operand) => this.pieces(operand));
    if (rest.length > 1) throw new KernelNeeded("a boolean needs a kernel");
    return [...rest, ...supplied];
  }

  /** The operands of a union that a kernel would get; the supplied meshes skip it at any depth. */
  private solids(union: Rec, supplied: Rec[]): Rec[] {
    return union.operands.flatMap((operand): Rec[] => {
      if (operand.kind === "mesh") {
        supplied.push(operand);
        return [];
      }
      if (operand.members.operation !== "union") return this.pieces(operand);
      const inner = this.solids(operand, supplied);
      if (inner.length > 1) throw new KernelNeeded("a boolean needs a kernel");
      return inner;
    });
  }

  private append(baked: Baked, name: string, record: Rec, path: string, material: JsonObject | undefined): void {
    const mesh: Mesh = record.mesh!();
    const count = mesh.points.length;
    this.run.meter.file.charge("vertices", count);
    this.vertices += count;
    if (this.vertices > LIMIT_VERTICES) throw new Failure({ kind: "evaluation", code: "limitOutput" });
    const points = placed(mesh.points, record, path);
    let node = baked.children.get(name);
    let more = 0;
    if (!node) {
      node = { points: [], faceVertexIndices: [] };
      if (typeof material?.ref === "string") node.material = material.ref;
      baked.children.set(name, node);
      more += 36;
    }
    const offset = node.points.length;
    if (offset > 0) more++;
    if (node.faceVertexIndices.length > 0 && mesh.triangles.length > 0) more++;
    for (const [x, y, z] of points) more += String(x).length + String(y).length + String(z).length + 4;
    more += Math.max(0, points.length - 1);
    for (const triangle of mesh.triangles) for (const i of triangle) more += String(offset + i).length + 1;
    if (mesh.triangles.length > 0) more--;
    this.bytes += more;
    if (this.bytes > LIMIT_BYTES) throw new Failure({ kind: "evaluation", code: "limitOutput" });
    for (const point of points) node.points.push(point);
    for (const triangle of mesh.triangles) for (const i of triangle) node.faceVertexIndices.push(offset + i);
  }
}

function placed(points: readonly Vec3[], record: Rec, path: string): Vec3[] {
  const frame = record.frames.length > 0 ? compose(record.frames) : undefined;
  return points.map((point) => {
    const moved = (frame ? place(frame, point) : point).map(round6);
    if (moved.some((x) => x === undefined)) throw new Failure({ kind: "evaluation", code: "nonFinite", path });
    return moved as unknown as Vec3;
  });
}

export function meshJson(mesh: { points: readonly Vec3[]; faceVertexIndices: readonly number[] }): JsonObject {
  return object({ faceVertexIndices: [...mesh.faceVertexIndices], points: mesh.points.map((point) => [...point]) });
}

export type { Triangle };
