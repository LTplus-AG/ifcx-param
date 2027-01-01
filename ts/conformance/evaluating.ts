// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// spec/vectors/resolution.json, file-limits.json, records.json and meshes.json

import { FileMeter, FileStop, recordJson, valuesForm, type Body, type Diagnostic } from "../src/evaluate.ts";
import { EvaluationFault } from "../src/expression.ts";
import { compose, place, type FrameValue, type Vec3 } from "../src/frames.ts";
import { block, Budget, extrude, outline, revolve, round6, sweepSegments, type Mesh, type Point2 } from "../src/geometry.ts";
import { digest, digestText } from "../src/hash.ts";
import { evaluateInstance, type InstanceOutcome } from "../src/instance.ts";
import { byCodeUnit, canonical, isObject, names, object, parseJson, type Json, type JsonObject } from "../src/json.ts";
import { Library } from "../src/load.ts";
import * as math from "../src/math.ts";
import { expandRow, missingMaterials, resolveFlex, resolveOccurrence, resolveStored, type FileNode, type Resolution } from "../src/resolve.ts";
import { childValues } from "../src/stamp.ts";
import { suppliedMesh } from "../src/supplied.ts";
import { embeddedDocuments } from "./hashes.ts";
import { all, Collector, fail, notYet, pass, same, vectors, type Outcome } from "./suite.ts";

export const ZEROS = "sha256-" + "0".repeat(64);
const entries = (value: Json | undefined): [string, Json][] => (isObject(value) ? names(value).map((name) => [name, value[name]!]) : []);

/** `{"real": "<decimal>"}` as its double. */
function unwrap(value: Json): Json {
  if (Array.isArray(value)) return value.map(unwrap);
  if (!isObject(value)) return value;
  if (names(value).length === 1 && typeof value.real === "string") return Number(value.real);
  const made = object();
  for (const [name, item] of entries(value)) made[name] = unwrap(item);
  return made;
}

const sorted = (list: readonly Json[]): string[] => list.map(canonical).sort(byCodeUnit);
const sameSet = (a: readonly Json[], b: readonly Json[]): Outcome => same(sorted(a), sorted(b));
const json = (value: unknown): Json => value as Json;
const checksJson = (checks: ReadonlyMap<string, string>): Json => object(Object.fromEntries(checks));

export function runResolution(out: Collector): void {
  const file = vectors("resolution.json");
  const meshes = new Map<string, Mesh>();
  for (const [id, value] of entries(file.meshes)) {
    const mesh = suppliedMesh(typeof value === "string" ? value : canonical(value), id);
    if (mesh) meshes.set(id, mesh);
  }
  const library = new Library({
    definitions: new Map(entries(file.definitions) as [string, JsonObject][]),
    packages: new Map(entries(file.packages) as [string, JsonObject][]),
    meshPins: new Set(file.pins as string[]),
  });
  for (const c of file.cases) {
    out.add("cases", c.id, (): Outcome => {
      const { expect } = c;
      const loaded = (pin: string) => {
        const found = library.definition(pin, ZEROS);
        if (!("definition" in found)) throw new Error(`${pin} does not load: ${JSON.stringify(found.faults)}`);
        return found.definition;
      };
      if (c.row) {
        const written = expandRow(library, loaded(c.definition), ZEROS, c.row);
        if ("diagnostics" in written) {
          return expect.status === "notEvaluable" ? sameSet(json(written.diagnostics) as Json[], expect.diagnostics) : fail(`refused: ${JSON.stringify(written.diagnostics)}`);
        }
        if (expect.status !== "written") return fail("written");
        return all(same(written.attributes, unwrap(expect.attributes)), expect.values === undefined ? pass : same(written.values, unwrap(expect.values)));
      }
      let resolution: Resolution;
      const nodes = new Map<string, FileNode>();
      if (c.flex) resolution = resolveFlex(library, loaded(c.definition), c.flex.values);
      else {
        for (const [path, node] of entries(c.nodes)) nodes.set(path, { attributes: object(), ...(unwrap(node) as JsonObject) } as unknown as FileNode);
        resolution = resolveOccurrence(library, nodes, c.instance);
      }
      const outcome = evaluateInstance(library, resolution, { profile: ["Body"], meshes });
      return judge(outcome, expect, () => {
        if (!("instance" in resolution)) return pass;
        const body = (outcome as { evaluated: { body: Body } }).evaluated.body;
        return all(
          same(json(resolution.otherRow), expect.otherRow),
          expect.childValues || nodes.size > 0 ? sameSet(json(childValues(body, c.instance, nodes)) as Json[], expect.childValues ?? []) : pass,
          expect.missingMaterials ? sameSet(json(missingMaterials(nodes)) as Json[], expect.missingMaterials) : pass);
      });
    });
  }
}

function judge(outcome: InstanceOutcome, expect: any, more: () => Outcome): Outcome {
  if (outcome.status === "pending") return expect.status === "current" ? notYet(outcome.reason) : fail(`pending, expected ${JSON.stringify(expect)}`);
  if (outcome.status !== expect.status) {
    const found = "diagnostic" in outcome ? outcome.diagnostic : "diagnostics" in outcome ? outcome.diagnostics : undefined;
    return fail(`${outcome.status} ${JSON.stringify(found)}, expected ${JSON.stringify(expect).slice(0, 400)}`);
  }
  if (outcome.status === "notEvaluable") return sameSet(json(outcome.diagnostics) as Json[], expect.diagnostics);
  const checks = outcome.status === "failed" ? outcome.checks : outcome.evaluated.checks;
  const asked = expect.checks === undefined ? pass : same(checksJson(checks), expect.checks);
  if (outcome.status === "failed") return all(same(json(outcome.diagnostic), expect.diagnostic), asked);
  const { body, places } = outcome.evaluated;
  const uses = object();
  for (const one of places) uses[one.site] = valuesForm(one);
  return all(same(valuesForm(body.root), unwrap(expect.values)), same(uses, unwrap(expect.uses ?? object())), asked, more());
}

export function runFileLimits(out: Collector): void {
  const file = vectors("file-limits.json");
  const library = new Library({
    definitions: new Map(entries(file.definitions) as [string, JsonObject][]),
    packages: new Map(entries(file.packages) as [string, JsonObject][]),
  });
  for (const c of file.cases) {
    out.add("cases", c.id, (): Outcome => {
      const meter = new FileMeter({ ...file.limits, ...c.limits });
      const instances = [...c.instances].sort((a, b) => byCodeUnit(a.path, b.path));
      const results: Json[] = [];
      let stopped: Json | undefined;
      for (const one of instances) {
        if (stopped) {
          results.push(object({ path: one.path, status: "pending" }));
          continue;
        }
        const found = library.definition(one.definition, ZEROS);
        if (!("definition" in found)) return fail(`${one.definition} does not load: ${JSON.stringify(found.faults)}`);
        try {
          const outcome = evaluateInstance(library, resolveStored(library, found.definition, one.values ?? object()), { profile: ["Body"], file: meter });
          if (outcome.status === "pending") return notYet(outcome.reason);
          if (outcome.status === "notEvaluable") return fail(JSON.stringify(outcome.diagnostics));
          if (outcome.status === "current") results.push(object({ path: one.path, status: "evaluated", vertices: outcome.vertices }));
          else {
            const { code, check, attribute, path } = outcome.diagnostic as Diagnostic;
            const made = object({ path: one.path, status: "failed" });
            if (code !== undefined && check === undefined) made.code = code;
            if (attribute !== undefined && path === undefined) made.slot = attribute;
            results.push(made);
          }
        } catch (error) {
          if (!(error instanceof FileStop)) throw error;
          stopped = object({ limit: error.limit, path: one.path });
          results.push(object({ path: one.path, status: "pending" }));
        }
      }
      return all(same(results, c.expect.instances), same(stopped, c.expect.stopped));
    });
  }
}

export function runRecords(out: Collector): void {
  const file = vectors("records.json");
  const documents = new Map<string, JsonObject>();
  for (const document of embeddedDocuments()) if (isObject(document)) documents.set(`${document.id}@${document.version}`, document);
  for (const c of file.documents) {
    const document = parseJson(c.text) as JsonObject;
    documents.set(`${document.id}@${document.version}`, document);
    out.add("documents", c.name, () => all(same(canonical(document) === c.text, c.canonical), same(digestText(c.text), c.digest)));
  }
  const meshes = new Map<string, Mesh>();
  for (const c of file.meshes) {
    out.add("meshes", c.name, () => {
      const mesh = suppliedMesh(c.bytes, c.digest);
      return mesh ? pass : fail("the mesh does not resolve");
    });
    const mesh = suppliedMesh(c.bytes, c.digest);
    if (mesh) meshes.set(c.digest, mesh);
  }
  for (const c of file.trig) {
    out.add("trig", `${c.fn} ${c.y ?? ""} ${c.x}`, () => {
      const result = c.fn === "atan2" ? math.atan2(Number(c.y), Number(c.x)) : (math as any)[c.fn](Number(c.x));
      return same(Object.is(result, -0) ? "-0" : String(result), c.result);
    });
  }
  const packages = new Map([...documents].filter(([, document]) => document.kind === "package"));
  const library = new Library({ definitions: documents, packages, meshPins: new Set(meshes.keys()), definitionDigest: (given, document) => given === ZEROS || given === digest(document) });
  for (const c of file.examples) {
    out.add("examples", c.name, () => {
      const found = library.definition(c.definition, c.digest);
      if (!("definition" in found)) return fail(JSON.stringify(found));
      const resolution = resolveStored(library, found.definition, c.values);
      const outcome = evaluateInstance(library, resolution, { profile: c.bakeProfile.representations, meshes });
      const evaluated = outcome.status === "current" || outcome.status === "pending" ? outcome.evaluated : undefined;
      if (!evaluated) return fail(JSON.stringify(outcome));
      const { records, partition } = recordSet(evaluated.body);
      return all(same(records, c.records), same(partition, c.partition));
    });
  }
}

/** The record set of a body and the children its records are stored in. */
export function recordSet(body: Body): { records: JsonObject; partition: JsonObject } {
  const representations = object();
  const partition = object();
  const keys = [...new Set(body.drawn.map((drawn) => drawn.key))];
  for (const key of keys) {
    const list = body.drawn.filter((drawn) => drawn.key === key).map((drawn) => drawn.record);
    representations[key] = list.map(recordJson);
    const parts = [...new Set(list.map((record) => record.part))];
    for (const part of parts) {
      const indexes = list.flatMap((record, i) => (record.part === part ? [i] : []));
      const inherits = object();
      const material = list[indexes[0]!]!.material;
      if (typeof material?.ref === "string") inherits.material = material.ref;
      const made = object({ representation: key, records: indexes, inherits });
      if (part !== undefined) made.part = part;
      partition[parts.length > 1 ? `${key}.${part}` : key] = made;
    }
  }
  const records = object({ representations });
  if (body.envelopes.size > 0) {
    const envelopes = object();
    for (const [id, record] of body.envelopes) {
      envelopes[id] = recordJson(record);
      partition[`Clearance.${id}`] = object({ envelope: id, inherits: object() });
    }
    records.envelopes = envelopes;
  }
  return { records, partition };
}

const number = (text: string): number => Number(text);
const numbers = (list: string[]): any => list.map(number);

/** The mesh of a case's one solid in its frames, as an evaluation makes it. */
function caseMesh(op: any, frames: FrameValue[]): Mesh {
  const budget = new Budget();
  let build: (() => Mesh) | undefined;
  if (op.op === "block") {
    const [x, y, z] = [numbers(op.x), numbers(op.y), numbers(op.z)];
    for (const [low, high] of [x, y, z]) if (!(low < high)) throw new EvaluationFault("interval");
    build = block(x, y, z, budget);
  } else if (op.op === "mesh") throw new EvaluationFault("unsupported");
  else {
    if (op.op === "extrude" && !(number(op.depth) > 0)) throw new EvaluationFault("nonPositiveSize");
    const p = op.profile;
    const frame = p.at ? frameOf(p.at) : undefined;
    if (frame) {
      if (frame.axis && (frame.axis[0] !== 0 || frame.axis[1] !== 0)) throw new EvaluationFault("profileFrame");
      if (frame.origin[2] !== 0 || (frame.refDirection && frame.refDirection[2] !== 0)) throw new EvaluationFault("profileFrame");
    }
    const given = {
      kind: p.op as string, origin: (p.origin ? numbers(p.origin) : [0, 0]) as Point2, x: number(p.x ?? "0"), y: number(p.y ?? "0"),
      wall: number(p.wall ?? "0"), radius: number(p.radius ?? "0"), points: (p.points ?? []).map(numbers) as Point2[],
    };
    for (const name of ["radius", "x", "y"]) if (p[name] !== undefined && !(number(p[name]) > 0)) throw new EvaluationFault("nonPositiveSize");
    const bound = p.op === "rectangleHollow" ? Math.min(given.x, given.y) / 2 : given.radius;
    if (p.wall !== undefined && !(given.wall > 0 && given.wall < bound)) throw new EvaluationFault("hollowWall");
    const made = outline(given, frame, budget);
    build = op.op === "extrude" ? extrude(made, number(op.depth), budget) : revolve(made, number(op.angle), budget);
  }
  const mesh = build!();
  const whole = compose(frames);
  const points = mesh.points.map((point) => (frames.length > 0 ? place(whole, point) : point).map(round6));
  if (points.some((point) => point.some((x) => x === undefined))) throw new EvaluationFault("nonFinite");
  return { points: points as unknown as Vec3[], triangles: mesh.triangles };
}

const vec = (v: string[]): Vec3 => numbers(v) as Vec3;
const frameOf = (f: any): FrameValue => ({
  origin: f.origin ? vec(f.origin) : [0, 0, 0],
  ...(f.axis ? { axis: vec(f.axis) } : {}),
  ...(f.refDirection ? { refDirection: vec(f.refDirection) } : {}),
});

/** The registry code of each reason the file gives in words; the file maps none (see FINDINGS.md). */
const REASONS: Readonly<Record<string, string>> = {
  "cap extent not finite": "nonFinite",
  "depth not positive": "nonPositiveSize",
  "fewer than 3 points": "polygon",
  "interval bounds not increasing": "interval",
  "mesh point not finite": "nonFinite",
  "no ear": "polygon",
  "outline extent overflows": "nonFinite",
  "outline intersects itself": "polygon",
  "placed cap extent overflows": "nonFinite",
  "placed cap has no ear": "capTriangulation",
  "placed point not finite": "nonFinite",
  "point not finite": "nonFinite",
  "profile axis out of the plane": "profileFrame",
  "profile origin out of the plane": "profileFrame",
  "profile refDirection out of the plane": "profileFrame",
  "profile on the axis": "revolveProfile",
  "profile reaches x < 0": "revolveProfile",
  "signed area not finite": "nonFinite",
  "two points equal": "polygon",
  "wall not below half the smaller side": "hollowWall",
  "wall not positive": "hollowWall",
  "x not positive": "nonPositiveSize",
  "zero area": "polygon",
};

export function runMeshes(out: Collector): void {
  const file = vectors("meshes.json");
  for (const c of file.round6) out.add("round6", c.v, () => same(String(round6(number(c.v))), c.rounded));
  for (const c of file.segments) out.add("segments", c.angle, () => same(sweepSegments(number(c.angle)), c.segments));
  for (const c of file.segmentErrors) {
    out.add("segmentErrors", c.angle, () => {
      const code = codeOf(() => void caseMesh({ op: "revolve", angle: c.angle, profile: { op: "rectangle", x: "1", y: "1" } }, []));
      return code === "revolveAngle" ? pass : fail(`${code}, expected revolveAngle (${c.error})`);
    });
  }
  for (const c of file.cases) {
    out.add("cases", c.name, () => {
      const mesh = caseMesh(c.op, c.frames.map(frameOf));
      return all(same(mesh.triangles.flat(), c.faceVertexIndices), same(mesh.points.map((point) => point.map(String)), c.points));
    });
  }
  for (const c of file.errors) {
    out.add("errors", c.name, () => {
      const wanted = REASONS[c.error];
      if (wanted === undefined) return fail(`no code for ${c.error}`);
      const code = codeOf(() => void caseMesh(c.op, (c.frames ?? []).map(frameOf)));
      return code === wanted ? pass : fail(`${code}, expected ${wanted} (${c.error})`);
    });
  }
}

function codeOf(run: () => void): string {
  try {
    run();
    return "no error";
  } catch (error) {
    if (error instanceof EvaluationFault) return error.code;
    throw error;
  }
}
