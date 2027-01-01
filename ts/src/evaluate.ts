// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// Evaluating an instance: step 4's charges, checks, geometry and outputs, in the canonical order
// (spec/evaluation.md).

import { codePoints } from "./check-ast.ts";
import { VOLTAGE_TYPES } from "./derived-record.ts";
import { checkString, EvaluationFault, type Environment, type TableRows, type Value } from "./expression.ts";
import { axesFault, type FrameValue, type Vec3 } from "./frames.ts";
import {
  block, Budget, extrude, GeometryFault, outline, revolve, type Interval, type Mesh, type Outline, type Point2,
} from "./geometry.ts";
import { childName, identityPath, isKey, useSite, addressName, type Step } from "./identity.ts";
import { byCodeUnit, canonical, isObject, names, object, type Json, type JsonObject } from "./json.ts";
import { INPUT_UNITS, isDigest, readLiteral, step, testValue } from "./literal.ts";
import { attributeFault, type Library } from "./load.ts";
import type { Attribute, Definition, Expr, FrameExpr, LoadedTable, Op, Optional } from "./model.ts";
import { effectiveProfile, pinId } from "./projection.ts";
import { defaultSlot, Graph, nestedSlot, type Key, type SlotInEffect, type Values } from "./slots.ts";

export interface Diagnostic {
  kind: "load" | "evaluation" | "validation";
  code?: string;
  path?: string;
  at?: string;
  check?: string;
  node?: string;
  attribute?: string;
  pointer?: string;
}

/** The instance's failure. */
export class Failure extends Error {
  readonly diagnostic: Diagnostic;
  constructor(diagnostic: Diagnostic) {
    super(`${diagnostic.code ?? "check"} ${diagnostic.path ?? diagnostic.check ?? ""}`);
    this.diagnostic = diagnostic;
  }
}

/** A per-file limit: evaluation of the file stops. */
export class FileStop extends Error {
  readonly limit: string;
  constructor(limit: string) {
    super(limit);
    this.limit = limit;
  }
}

export const FILE_LIMITS: Readonly<Record<string, number>> = {
  instances: 100_000, vertices: 50_000_000, cost: 1_000_000_000, lookup: 1_000_000_000, values: 1_677_721_600,
};

/** What all instances of one file draw from. */
export class FileMeter {
  private readonly left: Record<string, number>;
  constructor(limits: Readonly<Record<string, number>> = {}) {
    this.left = { ...FILE_LIMITS, ...limits };
  }
  charge(limit: string, amount: number): void {
    this.left[limit]! -= amount;
    if (this.left[limit]! < 0) throw new FileStop(limit);
  }
}

const LIMITS: Readonly<Record<string, number>> = {
  limitLookup: 10_000_000, limitListBytes: 16_777_216, limitRecords: 100_000, limitFrames: 250_000,
  limitRecordText: 33_554_432, limitValueBytes: 16_777_216,
};
const LIMIT_FRAMES_EACH = 64;

/** What one instance draws from; each meter stops at its limit with a fault that names no member. */
export class Meter {
  readonly file: FileMeter;
  private readonly used: Record<string, number> = {};
  /** After a failure nothing is charged to the file. */
  failed = false;
  constructor(file: FileMeter) {
    this.file = file;
  }
  charge(code: string, amount: number): void {
    const limit = LIMITS[code]!;
    const before = this.used[code] ?? 0;
    this.used[code] = before + amount;
    if (!this.failed) {
      if (code === "limitLookup") this.file.charge("lookup", amount);
      if (code === "limitValueBytes") this.file.charge("values", Math.min(amount, limit - before + 1));
    }
    if (before + amount > limit) throw new EvaluationFault(code);
  }
}
export const METERED = new Set([...Object.keys(LIMITS), "limitOutput"]);

const bytes = (text: string): number => Buffer.byteLength(text, "utf8");

/** What an op emits for the bake to mesh. */
export interface Rec {
  kind: "extrude" | "revolve" | "mesh" | "boolean";
  path: string;
  frames: readonly FrameValue[];
  material: JsonObject | undefined;
  part: string | undefined;
  /** The members of its kind. */
  members: JsonObject;
  mesh: (() => Mesh) | undefined;
  digest: string | undefined;
  operands: readonly Rec[];
}

export function recordJson(record: Rec): JsonObject {
  const made = object({ record: record.kind, path: record.path, frames: record.frames.map(frameJson), ...record.members });
  if (record.kind === "boolean") made.operands = record.operands.map(recordJson);
  if (record.material) made.material = record.material;
  if (record.part !== undefined) made.part = record.part;
  return made;
}

export function frameJson(frame: FrameValue): JsonObject {
  const made = object({ origin: plain(frame.origin) });
  if (frame.axis) made.axis = plain(frame.axis);
  if (frame.refDirection) made.refDirection = plain(frame.refDirection);
  return made;
}
const plain = (v: readonly number[]): number[] => v.map((x) => x + 0);

/** A drawn record with the baked child it joins. */
export interface Drawn {
  key: string;
  record: Rec;
}

/** The top-level instance or a shared generated child: what has a stamp and baked nodes of its own. */
export class Body {
  readonly root: Place;
  /** From the parent body, for a generated child. */
  readonly steps: readonly Step[];
  readonly children: Body[] = [];
  /** The frames that place a generated child in its parent body, innermost first. */
  frames: readonly FrameValue[] = [];
  /** Each expanded use site that runs through non-shared uses only. */
  readonly uses = new Map<string, Definition>();
  readonly packages = new Map<string, LoadedTable>();
  readonly meshes = new Set<string>();
  readonly drawn: Drawn[] = [];
  readonly envelopes = new Map<string, Rec>();
  readonly profile: readonly string[];
  ports: JsonObject | undefined;
  readonly properties = object();
  readonly ifc: { type?: JsonObject; occurrence?: JsonObject } = {};
  constructor(root: Place, steps: readonly Step[], profile: readonly string[]) {
    this.root = root;
    this.steps = steps;
    this.profile = profile;
  }
  get name(): string {
    return childName(useSite(this.steps));
  }
  path(parent: string): string {
    return identityPath(addressName(parent, this.steps));
  }
}

/** A definition at a use site with its inputs resolved. */
export interface Place {
  definition: Definition;
  values: Values;
  slots: ReadonlyMap<string, SlotInEffect>;
  /** The use site from the top-level instance. */
  site: string;
  /** The use site below its body, empty for a body's own definition. */
  local: string;
  derived: Map<string, { value: Value } | { fault: EvaluationFault }>;
}

export function placeOf(definition: Definition, values: Values, slots: ReadonlyMap<string, SlotInEffect>, site = "", local = ""): Place {
  return { definition, values, slots, site, local, derived: new Map() };
}

/** A material as the preimages write it, by its path or URI. */
const materialText = (value: JsonObject): string => String(value.ref ?? value.uri);

/** A slot value as `sourceHash` has it: pins by id, and `values` always there. */
export function slotForm(value: JsonObject): JsonObject {
  const values = object();
  if (isObject(value.values)) {
    for (const id of names(value.values)) {
      const inner = value.values[id]!;
      values[id] = isObject(inner) && typeof inner.definition === "string" ? slotForm(inner) : inner;
    }
  }
  return object({ definition: pinId(value.definition!), values });
}

/** The `values` of a stamp: every declared input after defaults. */
export function valuesForm(place: Place): JsonObject {
  const made = object();
  for (const input of place.definition.inputs.values()) {
    if (input.slot) {
      const slot = place.slots.get(input.id);
      made[input.id] = slot ? slotForm(slot.value) : null;
      continue;
    }
    const value = place.values.get(input.id);
    made[input.id] = value === undefined ? null : input.type.k === "material" ? materialText(value as JsonObject) : ((typeof value === "number" ? value + 0 : value) as Json);
  }
  return made;
}

/** The cells of `input` columns in SI, by row, for the inputs a table compares. */
const cells = new WeakMap<LoadedTable, Map<string, Map<string, Value | undefined>>>();
export function comparedCells(table: LoadedTable, d: Definition): Map<string, Map<string, Value | undefined>> {
  let made = cells.get(table);
  if (made) return made;
  made = new Map();
  for (const row of names(table.source)) {
    const held = new Map<string, Value | undefined>();
    for (const id of table.compared) {
      const cell = (table.source[row] as JsonObject)[id] ?? null;
      const input = d.inputs.get(id)!;
      const units = typeof input.declared === "string" ? INPUT_UNITS[input.declared] : undefined;
      held.set(id, cell === null ? undefined : readLiteral(cell, input.type, { enums: d.scope.enums, units }, () => {}));
    }
    made.set(row, held);
  }
  cells.set(table, made);
  return made;
}

/** The first row, in name order, whose compared cells the values equal. */
export function matchingRow(table: LoadedTable, d: Definition, values: ReadonlyMap<string, Value>): string | undefined {
  for (const [row, held] of comparedCells(table, d)) {
    if (table.compared.every((id) => held.get(id) === values.get(id))) return row;
  }
  return undefined;
}

/** What encloses an op. */
interface Around {
  place: Place;
  body: Body;
  env: Environment;
  /** The record-set key its records join; nothing for an envelope. */
  key: string | undefined;
  frames: readonly FrameValue[];
  /** The steps of the enclosing non-shared uses below the body, and the keys of the repeats in this definition. */
  steps: readonly Step[];
  keys: readonly string[];
  hidden: boolean;
  operand: boolean;
  /** The innermost op that hides, or the `of` that takes, what stands here. */
  shelter: { code: "sharedHidden" | "sharedOperand"; path: string } | undefined;
}

/** What one op of a scope gave, filled in when the scope closes. */
interface Given {
  op: Op;
  around: Around;
  live: boolean;
  /** Records it emitted itself, or that its closed scopes and uses gave. */
  records: Rec[];
  frames: readonly FrameValue[];
  material: JsonObject | undefined;
  settled: boolean;
  /** What it stands for as an operand, once a boolean has taken it. */
  taken: Rec | undefined;
}

export interface Instance {
  definition: Definition;
  values: Values;
  slots: Map<string, SlotInEffect>;
  /** The values that step 4 tests, by input, each with who holds it. */
  tests: Map<string, Key | undefined>;
}

export interface Evaluated {
  body: Body;
  checks: Map<string, "pass" | "fail">;
  /** Every expanded use site, in order, with what it resolved. */
  places: Place[];
}

/** Evaluates steps 4 to 6 and the outputs of one top-level instance. */
export class Evaluation {
  readonly library: Library;
  readonly meter: Meter;
  readonly budget = new Budget();
  readonly meshes: ReadonlyMap<string, Mesh>;
  readonly checks = new Map<string, "pass" | "fail">();
  readonly places: Place[] = [];
  /** The identifiers the project's bake profile lists. */
  readonly listed: readonly string[];

  constructor(library: Library, file: FileMeter, listed: readonly string[], meshes: ReadonlyMap<string, Mesh>) {
    this.library = library;
    this.meter = new Meter(file);
    this.listed = listed;
    this.meshes = meshes;
  }

  /** Step 4: the value tests, `slotCycle` and the charges of an instance whose nodes fit their limits. */
  charge(instance: Instance, graph: Graph): void {
    const { definition } = instance;
    for (const id of [...instance.tests.keys()].sort(byCodeUnit)) {
      const value = instance.values.get(id);
      const code = value === undefined ? undefined : testValue(value, definition.inputs.get(id)!.constraint);
      if (code) throw new Failure({ kind: "evaluation", code, path: `#/inputs${step(id)}`, ...instance.tests.get(id) });
    }
    const cycle = graph.cycle();
    if (cycle) throw new Failure({ kind: "evaluation", code: "slotCycle", ...cycle.key });
    const totals = graph.totals();
    const over = (code: string, passed: boolean) => {
      if (passed) throw new Failure({ kind: "evaluation", code, ...graph.blame(code) });
    };
    over("limitUseDepth", totals.depth > 8);
    over("limitUseCount", totals.uses > 4096);
    over("limitSlotBytes", totals.slotBytes > 16_777_216);
    this.meter.file.charge("cost", totals.cost);
    over("limitCost", totals.cost > 10_000_000);
    over("limitBooleanDepth", totals.booleans > 256);
  }

  run(instance: Instance): Evaluated {
    const place = placeOf(instance.definition, instance.values, instance.slots);
    const body = new Body(place, [], effectiveProfile(instance.definition.doc, this.listed));
    this.rootChecks(place, body);
    this.geometry(body, this.around(place, body, undefined), undefined);
    this.outputs(body, false);
    return { body, checks: this.checks, places: this.places };
  }

  /** Each derived value of the instance that evaluates, read or not. */
  derivedValues(instance: Instance): JsonObject {
    const place = placeOf(instance.definition, instance.values, instance.slots);
    const env = new Env(this, place, new Body(place, [], []));
    const made = object();
    for (const name of names(instance.definition.doc.derived ?? object())) {
      try {
        made[name] = env.read(name) as Json;
      } catch (error) {
        if (!(error instanceof EvaluationFault)) throw error;
      }
    }
    return made;
  }

  private around(place: Place, body: Body, key: string | undefined): Around {
    return { place, body, env: new Env(this, place, body), key, frames: [], steps: [], keys: [], hidden: false, operand: false, shelter: undefined };
  }

  // Errors

  private locate(error: unknown, path: string): never {
    if (error instanceof GeometryFault) throw new Failure({ kind: "evaluation", code: error.code, path: path + error.member });
    if (!(error instanceof EvaluationFault)) throw error;
    if (METERED.has(error.code)) throw new Failure({ kind: "evaluation", code: error.code });
    // A fault with a path arose in a derived value and takes effect here.
    throw new Failure(error.path === undefined ? { kind: "evaluation", code: error.code, path } : { kind: "evaluation", code: error.code, path: error.path, at: path });
  }

  private value(expr: Expr, env: Environment, place: Place): Value {
    try {
      return expr.run(env);
    } catch (error) {
      return this.locate(error, `${place.site}#${expr.path}`);
    }
  }

  private fail(code: string, path: string): never {
    throw new Failure({ kind: "evaluation", code, path });
  }

  private meterAt(code: string, amount: number): void {
    try {
      this.meter.charge(code, amount);
    } catch (error) {
      this.locate(error, "");
    }
  }

  // Step 5

  private check(check: Definition["checks"][number], place: Place, env: Environment): Diagnostic | undefined {
    const at = `${place.site}#${check.path}`;
    try {
      if (check.expr.run(env) === true) return undefined;
      return { kind: "evaluation", check: at };
    } catch (error) {
      if (!(error instanceof EvaluationFault)) throw error;
      if (METERED.has(error.code)) return { kind: "evaluation", code: error.code };
      const where = error.path === undefined ? { path: at } : { path: error.path, at };
      return { kind: "evaluation", check: at, code: error.code, ...where };
    }
  }

  private rootChecks(place: Place, body: Body): void {
    const env = new Env(this, place, body);
    let failure: Diagnostic | undefined;
    for (const check of place.definition.checks) {
      const found = this.check(check, place, env);
      this.checks.set(check.id, found ? "fail" : "pass");
      if (failure || !found || (check.severity !== "error" && found.code === undefined)) continue;
      failure = found;
      this.meter.failed = true;
    }
    if (failure) throw new Failure(failure);
  }

  // Step 6

  private geometry(body: Body, around: Around, only: string | undefined): void {
    const { place } = around;
    const { definition } = place;
    const wanted = definition.entries.filter((entry) => (only === undefined ? body.profile.includes(entry.identifier) : entry.key === only));
    const parts = new Parts();
    const mixed = new Map<string, string>();
    wanted.forEach((entry, i) => {
      const inside: Around = { ...around, key: entry.key };
      const on = !entry.when || this.value(entry.when, around.env, place) === true;
      if (only === undefined) this.parts.set(body, parts);
      if (on) for (const record of this.scope(entry.ops, inside)) body.drawn.push({ key: entry.key, record });
      if (only !== undefined) return;
      // The records decide the mix, so a boolean that turned out empty makes none; it did join its part above.
      const records = body.drawn.filter((drawn) => drawn.key === entry.key).map((drawn) => drawn.record);
      if (!mixed.has(entry.key) && records.some((one) => one.part === undefined) && records.some((one) => one.part !== undefined)) {
        mixed.set(entry.key, `${place.site}#${entry.path}/ops`);
      }
      const at = mixed.get(entry.key);
      if (at !== undefined && !wanted.slice(i + 1).some((later) => later.key === entry.key)) this.fail("mixedPartition", at);
    });
    if (only !== undefined || !body.profile.includes("Clearance")) return;
    for (const envelope of [...definition.envelopes].sort((a, b) => byCodeUnit(a.id, b.id))) {
      const [record] = this.scope([envelope.op], around);
      if (record) body.envelopes.set(envelope.id, record);
    }
  }
  private readonly parts = new Map<Body, Parts>();

  /** Evaluates the ops of one scope, then puts its booleans together, and gives what it draws. */
  private scope(ops: readonly Op[], around: Around): Rec[] {
    const given = new Map<Op, Given>();
    const takers = new Map<Op, Op>();
    const visit = (list: readonly Op[], inside: Around): void => {
      for (const op of list) this.op(op, inside, given, takers, visit);
    };
    const collect = (list: readonly Op[]): void => {
      for (const op of list) {
        for (const operand of op.of) if (!takers.has(operand)) takers.set(operand, op);
        if (op.kind === "group") collect(op.ops);
      }
    };
    collect(ops);
    visit(ops, around);
    this.settle(ops, given);
    return this.standing(ops, given);
  }

  /** What the ops of a list draw where they stand. */
  private standing(ops: readonly Op[], given: Map<Op, Given>): Rec[] {
    return ops.flatMap((op) => (op.consumed ? [] : (given.get(op)?.records ?? [])));
  }

  private settle(ops: readonly Op[], given: Map<Op, Given>): void {
    const visit = (op: Op): void => {
      const own = given.get(op);
      if (own?.settled) return;
      if (own) own.settled = true;
      if (op.kind === "group") op.ops.forEach(visit);
      op.of.forEach(visit);
      if (!own?.live) return;
      if (op.kind === "group") own.records = this.standing(op.ops, given);
      if ((op.kind === "difference" || op.kind === "union") && !own.around.hidden) this.combine(own, given);
    };
    ops.forEach(visit);
  }

  private combine(own: Given, given: Map<Op, Given>): void {
    const { op } = own;
    const sources = op.of.map((operand) => given.get(operand));
    if (op.kind === "difference" && !sources[0]?.records.length) return;
    const operands: Rec[] = [];
    for (const source of sources) {
      if (!source || source.records.length === 0) continue;
      if (source.taken) this.copied(source.taken);
      else {
        let taken = source.records[0]!;
        if (source.records.length > 1) {
          taken = this.record(source.around, source.op, source.frames, { kind: "boolean", members: object({ operation: "union" }), operands: source.records });
          this.count(taken);
        }
        source.taken = taken;
      }
      operands.push(source.taken);
    }
    if (operands.length === 0) return;
    const made = this.record(own.around, op, own.frames, { kind: "boolean", members: object({ operation: op.kind }), operands, material: own.material, part: op.material?.input });
    this.count(made);
    own.records = [made];
  }

  private copied(record: Rec): void {
    record.operands.forEach((operand) => this.copied(operand));
    this.count(record);
  }

  private record(around: Around, op: Op, frames: readonly FrameValue[], more: Partial<Rec> & { kind: Rec["kind"]; members: JsonObject }): Rec {
    return {
      path: `${around.place.site === around.body.root.site ? "" : around.place.local}#${op.path}`,
      frames, material: undefined, part: undefined, mesh: undefined, digest: undefined, operands: [], ...more,
    };
  }

  private count(record: Rec): void {
    this.meterAt("limitRecords", 1);
    this.meterAt("limitFrames", record.frames.length);
    let text = bytes(canonical(record.path));
    if (record.material) text += bytes(canonical(record.material));
    if (record.part !== undefined) text += bytes(canonical(record.part));
    this.meterAt("limitRecordText", text);
  }

  private op(op: Op, outer: Around, given: Map<Op, Given>, takers: Map<Op, Op>, visit: (ops: readonly Op[], around: Around) => void): void {
    const { place, env } = outer;
    const site = place.site;
    const taker = op.consumed ? takers.get(op) : undefined;
    let around = outer;
    if (taker) around = { ...outer, hidden: false, operand: true, shelter: { code: "sharedOperand", path: `${site}#${taker.path}/of` } };
    else if (!op.emit) around = { ...outer, hidden: true, shelter: { code: "sharedHidden", path: `${site}#${op.path}/emit` } };
    const own: Given = { op, around, live: false, records: [], frames: outer.frames, material: undefined, settled: false, taken: undefined };
    given.set(op, own);
    if (op.when && this.value(op.when, env, place) !== true) {
      if (op.kind === "group") this.absent(op.ops, given, around);
      return;
    }
    own.live = true;
    const members = new Map<string, Value>();
    const solid: { profile?: Outline | undefined; profileJson?: JsonObject } = {};
    const order = [...op.members.keys(), ...(op.at ? ["at"] : []), ...(op.material ? ["material"] : []), ...(op.profile ? ["profile"] : [])].sort(byCodeUnit);
    const path = `${site}#${op.path}`;
    const structural = ["repeat", "switch", "use", "group"].includes(op.kind);
    if (structural && op.at) own.frames = this.framed(op, outer, env, place);
    for (const name of order) {
      if (name === "at") {
        if (!structural) own.frames = this.framed(op, outer, env, place);
      } else if (name === "material") own.material = this.material(op, env, path);
      else if (name === "profile") {
        const made = this.profile(op.profile!, outer);
        solid.profile = made?.outline;
        if (made) solid.profileJson = made.json;
      } else {
        const value = this.value(op.members.get(name)!, env, place);
        members.set(name, value);
        this.member(op, name, value, path, around);
      }
    }
    const inner: Around = { ...around, frames: own.frames };
    switch (op.kind) {
      case "group":
        visit(op.ops, inner);
        return;
      case "switch":
        own.records = this.scope(op.cases.get(members.get("on") as string) ?? [], inner);
        return;
      case "repeat":
        own.records = this.repeat(op, members.get("count") as number, inner);
        return;
      case "use":
        own.records = this.use(op, inner);
        return;
    }
    this.solid(op, own, members, solid, path, inner);
  }

  /** The ops of a group that is not evaluated keep their place in the order booleans are counted in. */
  private absent(ops: readonly Op[], given: Map<Op, Given>, around: Around): void {
    for (const op of ops) {
      given.set(op, { op, around, live: false, records: [], frames: [], material: undefined, settled: false, taken: undefined });
      if (op.kind === "group") this.absent(op.ops, given, around);
    }
  }

  /** The condition on one member, tested when it has evaluated. */
  private member(op: Op, name: string, value: Value, path: string, around: Around): void {
    if (op.kind === "block") {
      const [low, high] = value as unknown as Interval;
      if (!(low < high)) this.fail("interval", path + step(name));
    } else if (name === "depth") {
      if (!((value as number) > 0)) this.fail("nonPositiveSize", path + "/depth");
    } else if (name === "digest") {
      if (!isDigest(value as Json)) this.fail("meshDigest", path + "/digest");
      if (!this.library.options.meshPins?.has(value as string) || !this.meshes.has(value as string)) {
        throw new Failure({ kind: "load", code: "meshUnresolved", path: path + "/digest" });
      }
      around.body.meshes.add(value as string);
    }
  }

  private solid(op: Op, own: Given, members: Map<string, Value>, solid: { profile?: Outline | undefined; profileJson?: JsonObject }, path: string, around: Around): void {
    let made: (Partial<Rec> & { kind: Rec["kind"]; members: JsonObject }) | undefined;
    try {
      if (op.kind === "block") {
        const [x, y, z] = ["x", "y", "z"].map((name) => members.get(name) as unknown as Interval) as [Interval, Interval, Interval];
        made = { kind: "extrude", members: object({ block: object({ x: plain(x), y: plain(y), z: plain(z) }) }), mesh: block(x, y, z, this.budget) };
      } else if (op.kind === "extrude") {
        const depth = members.get("depth") as number;
        if (solid.profile) made = { kind: "extrude", members: object({ profile: solid.profileJson!, depth }), mesh: this.atProfile(() => extrude(solid.profile!, depth, this.budget)) };
      } else if (op.kind === "revolve") {
        const angle = members.get("angle") as number;
        const mesh = this.atProfile(() => revolve(solid.profile, angle, this.budget));
        if (mesh) made = { kind: "revolve", members: object({ profile: solid.profileJson!, angle }), mesh };
      } else if (op.kind === "mesh") {
        const digest = members.get("digest") as string;
        made = { kind: "mesh", members: object({ digest }), digest, mesh: () => this.meshes.get(digest)! };
      }
    } catch (error) {
      this.locate(error, path);
    }
    const boolean = op.kind === "difference" || op.kind === "union";
    if ((made || boolean) && !around.hidden && !around.operand && around.key !== undefined) this.join(op, own.material, around);
    if (!made || around.hidden) return;
    const record = this.record(around, op, own.frames, { ...made, material: own.material, part: op.material?.input });
    this.count(record);
    own.records = [record];
  }

  /** The tests of a cap are at the profile of its solid. */
  private atProfile<T>(build: () => T): T {
    try {
      return build();
    } catch (error) {
      if (error instanceof GeometryFault && error.member === "") throw new GeometryFault(error.code, "/profile");
      throw error;
    }
  }

  /** A drawn solid joins the part its material names. */
  private join(op: Op, material: JsonObject | undefined, around: Around): void {
    const parts = this.parts.get(around.body)!;
    const held = parts.join(around.key!, op.material?.input, material);
    if (held !== undefined) this.fail("partMaterial", `${around.place.site}#${op.path}`);
  }

  private material(op: Op, env: Environment, path: string): JsonObject {
    try {
      return env.read(op.material!.input) as JsonObject;
    } catch (error) {
      return this.locate(error, path + "/material");
    }
  }

  private frame(frame: FrameExpr, env: Environment, place: Place, after?: (name: string, value: Vec3) => void): FrameValue {
    const made: { origin: Vec3; axis?: Vec3; refDirection?: Vec3 } = { origin: [0, 0, 0] };
    const normal = (v: Vec3) => {
      const sum = v[0] * v[0] + v[1] * v[1] + v[2] * v[2];
      return sum >= 2.2250738585072014e-308 && sum < Infinity;
    };
    for (const name of ["axis", "origin", "refDirection"] as const) {
      const expr = frame[name];
      if (!expr) continue;
      const value = this.value(expr, env, place) as unknown as Vec3;
      if (name !== "origin" && !normal(value)) this.fail("frameAxis", `${place.site}#${expr.path}`);
      made[name] = value;
      after?.(name, value);
    }
    if (made.axis && made.refDirection && axesFault(made.axis, made.refDirection)) this.fail("frameAxis", `${place.site}#${frame.path}/refDirection`);
    return made;
  }

  private framed(op: Op, outer: Around, env: Environment, place: Place): readonly FrameValue[] {
    const frame = this.frame(op.at!, env, place);
    if (outer.frames.length >= LIMIT_FRAMES_EACH) throw new Failure({ kind: "evaluation", code: "limitFrames" });
    return [frame, ...outer.frames];
  }

  private profile(op: Op, around: Around): { outline: Outline; json: JsonObject } | undefined {
    const { env, place } = around;
    const path = `${place.site}#${op.path}`;
    if (op.when && this.value(op.when, env, place) !== true) return undefined;
    let frame: FrameValue | undefined;
    if (op.at) {
      const made = this.frame(op.at, env, place);
      // It keeps the profile plane: no shift along z, an axis along it and a direction in it.
      if (made.axis && (made.axis[0] !== 0 || made.axis[1] !== 0)) this.fail("profileFrame", path + "/at/axis");
      if (made.origin[2] !== 0) this.fail("profileFrame", path + "/at/origin");
      if (made.refDirection && made.refDirection[2] !== 0) this.fail("profileFrame", path + "/at/refDirection");
      frame = made;
    }
    const json = object({ profile: op.kind });
    const values = { kind: op.kind, origin: [0, 0] as Point2, x: 0, y: 0, wall: 0, radius: 0, points: [] as readonly Point2[] };
    if (op.kind !== "polygon") json.origin = [0, 0];
    for (const name of [...op.members.keys()].sort(byCodeUnit)) {
      const value = this.value(op.members.get(name)!, env, place);
      if ((name === "x" || name === "y" || name === "radius") && !((value as number) > 0)) this.fail("nonPositiveSize", path + step(name));
      Object.assign(values, { [name]: value });
      if (name === "origin") json.origin = plain(value as unknown as Point2);
      else if (name !== "points") json[name] = value as number;
    }
    const bound = op.kind === "rectangleHollow" ? Math.min(values.x, values.y) / 2 : values.radius;
    if (op.kind.endsWith("Hollow") && !(values.wall > 0 && values.wall < bound)) this.fail("hollowWall", path + "/wall");
    try {
      const made = outline(values, frame, this.budget);
      if (op.kind === "polygon") json.points = made.given.map(plain);
      if (frame) json.frame = frameJson(frame);
      return { outline: made, json };
    } catch (error) {
      return this.locate(error, path);
    }
  }

  private repeat(op: Op, count: number, around: Around): Rec[] {
    const { place } = around;
    const path = `${place.site}#${op.path}`;
    if (!(count >= 0 && count <= op.max)) this.fail("repeatCount", path + "/count");
    const seen = new Set<string>();
    const records: Rec[] = [];
    for (let i = 0; i < count; i++) {
      const env = new Env(this, place, around.body, around.env as Env, op.index, i);
      let keys = around.keys;
      if (op.key) {
        const key = this.value(op.key, env, place) as string;
        if (!isKey(key)) this.fail("malformedKey", path + "/key");
        if (seen.has(key)) this.fail("duplicateKey", path + "/key");
        seen.add(key);
        keys = [...keys, key];
      }
      for (const record of this.scope(op.ops, { ...around, env, keys })) records.push(record);
    }
    return records;
  }

  private use(op: Op, around: Around): Rec[] {
    const { place, env, body } = around;
    const path = `${place.site}#${op.path}`;
    if (op.shared && around.shelter) this.fail(around.shelter.code, around.shelter.path);
    let definition = op.ref;
    let slot: SlotInEffect | undefined;
    if (op.slot !== undefined) {
      slot = place.slots.get(op.slot);
      if (!slot) this.fail("unsetInput", path + "/slot");
      definition = slot!.candidate;
    }
    const d = definition!;
    const here: Step = { op: op.id!, keys: [...around.keys] };
    const steps = [...around.steps, here];
    const local = useSite(steps);
    const site = place.site === "" ? useSite([here]) : `${place.site}/${useSite([here])}`;
    const values: Values = new Map();
    const slots = new Map<string, SlotInEffect>();
    const tests = new Map<string, Omit<Diagnostic, "kind">>();
    for (const id of [...op.values.keys()].sort(byCodeUnit)) {
      const expr = op.values.get(id)!;
      if (expr.type.k === "slot") {
        const passed = place.slots.get([...expr.reads][0]!);
        if (!passed) this.fail("unsetInput", `${place.site}#${expr.path}`);
        slots.set(id, passed!);
        continue;
      }
      values.set(id, this.value(expr, env, place));
      tests.set(id, { at: `${place.site}#${expr.path}` });
    }
    const stored = slot && isObject(slot.value.values) ? slot.value.values : object();
    for (const input of d.inputs.values()) {
      const { id } = input;
      if (values.has(id) || slots.has(id)) continue;
      if (input.slot) {
        const held = (slot && nestedSlot(this.library, slot, id)) ?? defaultSlot(this.library, input, site, false);
        if (held) slots.set(id, held);
      } else if (stored[id] !== undefined) {
        values.set(id, stored[id] as Value);
        const pointer = `${slot!.pointer}/values${step(id)}`;
        tests.set(id, slot!.key ? { ...slot!.key, pointer } : { at: slot!.at + pointer });
      } else if (input.default !== undefined) values.set(id, input.default);
    }
    for (const id of [...tests.keys()].sort(byCodeUnit)) {
      const code = testValue(values.get(id)!, d.inputs.get(id)!.constraint);
      if (code) throw new Failure({ kind: "evaluation", code, path: `${site}#/inputs${step(id)}`, ...tests.get(id) });
    }
    for (const [name, table] of d.tables) {
      if (table.package || table.info.catalog || table.compared.length === 0) continue;
      if (matchingRow(table, d, values) === undefined) this.fail("rowNoMatch", `${site}#/tables${step(name)}`);
    }
    body.uses.set(local, d);
    this.meterAt("limitValueBytes", bytes(canonical(local)));
    const nested = placeOf(d, values, slots, site, op.shared ? "" : local);
    this.places.push(nested);
    if (!op.shared) {
      this.nestedChecks(nested, body);
      const inside: Around = { ...around, place: nested, env: new Env(this, nested, body), steps, keys: [] };
      return this.merged(inside);
    }
    this.meterAt("limitValueBytes", bytes(canonical(valuesForm(nested))));
    this.meterAt("limitFrames", around.frames.length);
    this.meter.file.charge("instances", 1);
    const child = new Body(nested, steps, effectiveProfile(d.doc, this.listed));
    child.frames = around.frames;
    body.children.push(child);
    this.nestedChecks(nested, child);
    this.geometry(child, this.around(nested, child, undefined), undefined);
    this.outputs(child, true);
    return [];
  }

  private nestedChecks(place: Place, body: Body): void {
    const env = new Env(this, place, body);
    for (const check of place.definition.checks) {
      const found = this.check(check, place, env);
      if (found && (check.severity === "error" || found.code !== undefined)) throw new Failure(found);
    }
  }

  /** The records of the nested entries with the key of the entry that holds the use. */
  private merged(around: Around): Rec[] {
    const records: Rec[] = [];
    for (const entry of around.place.definition.entries) {
      if (entry.key !== around.key) continue;
      if (entry.when && this.value(entry.when, around.env, around.place) !== true) continue;
      for (const record of this.scope(entry.ops, around)) records.push(record);
    }
    return records;
  }

  // Outputs

  private optional(member: Optional, env: Environment, place: Place): Value | undefined {
    if (member.when && this.value(member.when, env, place) !== true) return undefined;
    return this.value(member.expr, env, place);
  }

  private outputs(body: Body, generated: boolean): void {
    const place = body.root;
    const { definition, site } = place;
    const env = new Env(this, place, body);
    const held = isObject(definition.doc.interface) ? definition.doc.interface.ports : undefined;
    if (isObject(held)) body.ports = object();
    for (const port of [...definition.ports].sort((a, b) => byCodeUnit(a.id, b.id))) {
      if (port.when && this.value(port.when, env, place) !== true) continue;
      const made = object({ ...port.structural });
      for (const name of ["frame", ...port.members.keys()].sort(byCodeUnit)) {
        if (name === "frame") {
          const frame = this.frame(port.frame, env, place);
          made.frame = object({ origin: plain(frame.origin), axis: plain(frame.axis ?? [0, 0, 1]), refDirection: plain(frame.refDirection ?? [1, 0, 0]) });
          continue;
        }
        const member = port.members.get(name)!;
        const value = this.optional(member, env, place);
        if (value === undefined) continue;
        const at = `${site}#${member.path}`;
        if ((name === "size" || name === "height") && !((value as number) > 0)) this.fail("portSize", at);
        if (name === "phases" && !((value as number) >= 1 && (value as number) <= 3)) this.fail("portPhases", at);
        if (name === "voltageType" && !VOLTAGE_TYPES.includes(value as string)) this.fail("portVoltageType", at);
        made[name] = value as Json;
      }
      body.ports![port.id] = made;
    }
    for (const property of [...definition.properties].sort((a, b) => byCodeUnit(a.key, b.key))) {
      const value = this.optional(property, env, place);
      if (value !== undefined) body.properties[property.key] = value as Json;
    }
    if (definition.ifcOccurrence) body.ifc.occurrence = this.attributes(definition.ifcOccurrence, env, place);
    if (generated && definition.ifcType) body.ifc.type = this.attributes(definition.ifcType, env, place);
  }

  private attributes(attributes: readonly Attribute[], env: Environment, place: Place): JsonObject {
    const made = object();
    for (const attribute of [...attributes].sort((a, b) => byCodeUnit(a.name, b.name))) {
      const value = this.value(attribute.expr, env, place);
      const code = attributeFault(attribute.ifc, attribute.members, value);
      if (code) this.fail(code, `${place.site}#${attribute.path}`);
      made[attribute.name] = value as Json;
    }
    return made;
  }
}

/** The parts of a body's representations, by key. */
class Parts {
  private readonly materials = new Map<string, Map<string, string>>();
  /** Gives the part when it already holds another material. */
  join(key: string, part: string | undefined, material: JsonObject | undefined): string | undefined {
    let held = this.materials.get(key);
    if (!held) this.materials.set(key, (held = new Map()));
    const name = part === undefined ? "" : part;
    const text = material ? canonical(material) : "";
    const known = held.get(name);
    if (known !== undefined && known !== text) return name;
    held.set(name, text);
    return undefined;
  }
}

/** What an expression reads at a place, with the indexes of the repeats around it. */
class Env implements Environment {
  private readonly run: Evaluation;
  private readonly place: Place;
  private readonly body: Body;
  private readonly outer: Env | undefined;
  private readonly index: string | undefined;
  private readonly at: number;

  constructor(run: Evaluation, place: Place, body: Body, outer?: Env, index?: string, at = 0) {
    this.run = run;
    this.place = place;
    this.body = body;
    this.outer = outer;
    this.index = index;
    this.at = at;
  }

  read(name: string): Value {
    for (let env: Env | undefined = this; env; env = env.outer) if (env.index === name) return env.at;
    const { definition, values, derived } = this.place;
    if (name === "handedness") return "normal";
    const expr = definition.derived.get(name);
    if (!expr) {
      const value = values.get(name);
      if (value === undefined) throw new EvaluationFault("unsetInput");
      if (typeof value === "string" && definition.inputs.get(name)!.type.k === "string") checkString(value);
      if (isObject(value as Json) && codePoints(materialText(value as JsonObject)) > 4096) throw new EvaluationFault("limitString");
      return value;
    }
    let known = derived.get(name);
    if (!known) {
      try {
        known = { value: expr.run(new Env(this.run, this.place, this.body)) };
      } catch (error) {
        if (!(error instanceof EvaluationFault)) throw error;
        if (error.path === undefined && !METERED.has(error.code)) error.path = `${this.place.site}#${expr.path}`;
        known = { fault: error };
      }
      derived.set(name, known);
    }
    if ("fault" in known) throw known.fault;
    return known.value;
  }

  isSet(name: string): boolean {
    return this.place.values.has(name) || this.place.slots.has(name);
  }

  rowCount(table: string): number {
    return this.place.definition.tables.get(table)!.rows.length;
  }

  rows(name: string): TableRows {
    const table = this.place.definition.tables.get(name)!;
    if (table.package) {
      const key = this.place.local === "" ? name : `${this.place.local}/${name}`;
      if (!this.body.packages.has(key)) {
        this.body.packages.set(key, table);
        this.run.meter.charge("limitValueBytes", bytes(canonical(key)));
      }
    }
    return table;
  }

  chargeLookup(units: number): void {
    this.run.meter.charge("limitLookup", units);
  }

  chargeList(amount: number): void {
    this.run.meter.charge("limitListBytes", amount);
  }
}
