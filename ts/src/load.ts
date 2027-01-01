// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// Loading a definition (docs/spec-sketch.md, Steps 2 and 3): every load rule, each error at the member
// that breaks it.

import { readFileSync } from "node:fs";
import { everyOp, exceeded, Recurrence, STATIC_CODES, type BoundNode } from "./bounds.ts";
import { checkAst, codePoints } from "./check-ast.ts";
import { CABLE_ONLY, PORT_DOMAINS, PORT_FLOWS, PORT_SYSTEMS, VOLTAGE_TYPES } from "./derived-record.ts";
import { compile, type Value } from "./expression.ts";
import { digest } from "./hash.ts";
import { byCodeUnit, canonical, has, isObject, JsonError, names, object, parseJson, textOf, type Json, type JsonObject } from "./json.ts";
import {
  ALL_KINDS, anyLiteralFault, declaredType, INPUT_UNITS, isDigest, isId, isPin, literalObject, readConstraint, readLiteral,
  SCALAR_KINDS, step, testValue, type Enums, type Report,
} from "./literal.ts";
import { lowerDocument, readScope } from "./lower-document.ts";
import { isNode } from "./lower.ts";
import type {
  Attribute, Definition, Entry, Expr, FrameExpr, Input, LoadedTable, Op, Optional, SlotType,
} from "./model.ts";
import { loadPackage, metadataFaults, packageForDefinition, readInputCells, tooLarge } from "./package.ts";
import { schemaFailures } from "./schema.ts";
import { Scope, type NameInfo } from "./scope.ts";
import { readTable } from "./table.ts";
import { isNfc } from "./text.ts";
import {
  ANGLE, BOOLEAN, DIMENSIONLESS, INTEGER, quantity, QUANTITY_TYPES, sameType, STRING, unify, type Type,
} from "./types.ts";
import { parseUnit, sameDimension } from "./units.ts";

/** The release this evaluator implements, as a minor version. */
export const RELEASE = 0;
export const LIMIT_JSON_DEPTH = 600;
export const LIMIT_NAME = 256;
export const LIMIT_AST_NODES = 100_000;
export const LIMIT_POINTS = 10_000;
export const LIMIT_REPEAT = 10_000;
const LIMIT_PATH = 4096;
const LIMIT_REPORT = 1000;

const LENGTH = quantity({ m: 1 });
const AREA = quantity({ m: 2 });
const VOLTAGE = quantity(QUANTITY_TYPES.voltage!);
const list = (...items: Type[]): Type => ({ k: "list", items });
const INTERVAL = list(LENGTH, LENGTH);
const POINT3 = list(LENGTH, LENGTH, LENGTH);
const DIRECTION = list(DIMENSIONLESS, DIMENSIONLESS, DIMENSIONLESS);

/** Whether a value of one type may stand where another is wanted: an integer is promoted. */
export function fits(actual: Type, wanted: Type): boolean {
  const joined = unify(actual, wanted);
  const same = (a: Type, b: Type): boolean =>
    a.k === "unknown" || (a.k === "list" && b.k === "list" ? a.items.length === b.items.length && a.items.every((item, i) => same(item, b.items[i]!)) : sameType(a, b));
  return joined !== undefined && same(joined, wanted);
}
const isList = (type: Type, item: Type): boolean => type.k === "unknown" || (type.k === "list" && type.items.every((t) => fits(t, item)));
const isScalar = (type: Type): boolean => ["integer", "quantity", "boolean", "string", "enum", "unknown"].includes(type.k);

export interface Diagnostic {
  kind: string;
  code: string;
  path: string;
}
export interface Fault {
  code: string;
  /** A pointer into the document, without its `#`. */
  path: string;
}

/** A definition, if it loads, and what its load found. */
export interface Loaded {
  definition: Definition | undefined;
  faults: Fault[];
  /** Constructs of a release the document declares and this evaluator does not implement. */
  unsupported: string[];
}

interface Settable {
  classes: Record<string, { schemas: string[]; type: Record<string, { ifc: string; value: string }>; occurrence: Record<string, { ifc: string; value: string }> }>;
  enumerations: Record<string, Record<string, string[]>>;
}
const SETTABLE = JSON.parse(readFileSync(new URL("../../spec/settable-attributes.json", import.meta.url), "utf8")) as Settable;

const PROFILES: Readonly<Record<string, readonly string[]>> = {
  rectangle: ["x", "y"],
  rectangleHollow: ["x", "y", "wall"],
  circle: ["radius"],
  circleHollow: ["radius", "wall"],
  polygon: ["points"],
};
/** Required members, and the optional ones beside the common members. */
const OPS: Readonly<Record<string, { required: readonly string[]; optional: readonly string[] }>> = {
  block: { required: ["x", "y", "z"], optional: ["material", "part", "clips"] },
  extrude: { required: ["depth", "profile"], optional: ["material", "part", "clips"] },
  revolve: { required: ["angle", "profile"], optional: ["material", "part", "clips"] },
  difference: { required: ["of"], optional: ["material", "part", "clips"] },
  union: { required: ["of"], optional: ["material", "part", "clips"] },
  mesh: { required: ["digest"], optional: ["material", "part"] },
  group: { required: ["ops"], optional: [] },
  switch: { required: ["cases", "on"], optional: [] },
  repeat: { required: ["body", "count", "index", "max"], optional: ["key", "keyKind"] },
  use: { required: ["id"], optional: ["ref", "slot", "values", "shared", "context"] },
};
const COMMON = ["op", "id", "when", "at", "emit", "label", "description"];
const LATER_OPS: Readonly<Record<string, number>> = {
  place: 1, mirror: 1, element: 1, line: 1, arc: 1, polyline: 1, sweep: 2, sweepLayers: 2, polyline3: 2,
};
const LATER_IDENTIFIERS: Readonly<Record<string, number>> = { FootPrint: 1, Annotation: 1, Axis: 2 };
const SOLIDS = new Set(["block", "extrude", "revolve", "difference", "union", "mesh"]);
const LATER_TYPES = new Set(["path", "layerSet", "profileSet"]);

/** The type of a member by its name, for the members every op that has them types alike. */
const MEMBER_TYPES: Readonly<Record<string, Type>> = {
  depth: LENGTH, radius: LENGTH, wall: LENGTH, origin: list(LENGTH, LENGTH), angle: ANGLE, count: INTEGER, digest: STRING,
};

const reads = (ast: Json, found = new Set<string>()): Set<string> => {
  if (!isNode(ast)) return found;
  if (ast.op === "ref") found.add((ast.args as string[])[0]!);
  else if (ast.op !== "lit") for (const arg of ast.args as Json[]) reads(arg, found);
  return found;
};

export interface LibraryOptions {
  /** Definitions, source or canonical, by `<id>@<version>`. */
  definitions?: ReadonlyMap<string, JsonObject>;
  packages?: ReadonlyMap<string, JsonObject>;
  /** The mesh digests that are provisioned. */
  meshPins?: ReadonlySet<string>;
  /** Whether a definition has the digest its pin gives. Without it every digest passes. */
  definitionDigest?: (given: string, document: JsonObject) => boolean;
}

/** Whether a document with a digest is there under another name: a digest finds it, the name must then agree. */
export const elsewhere = (documents: ReadonlyMap<string, JsonObject> | undefined, given: string): boolean =>
  [...(documents?.values() ?? [])].some((document) => digest(document) === given);

/** What a pin leads to. */
export type Resolved = { definition: Definition; faults: Fault[] } | { code: string; faults: Fault[] };

/** Resolves pins from the documents it is given and loads each definition once. */
export class Library {
  readonly options: LibraryOptions;
  private readonly loads = new Map<string, Loader>();
  /** The pins being loaded, each with whether a slot default led to it. */
  private readonly stack: { loader: Loader; throughSlot: boolean }[] = [];

  constructor(options: LibraryOptions = {}) {
    this.options = options;
  }

  /** The state of a pinned definition: an outcome code, or its loader with what it knows so far. */
  find(pin: string, given: string, throughSlot = false): { code: string } | { loader: Loader; cycle: boolean } {
    const document = this.options.definitions?.get(pin);
    if (!document || (this.options.definitionDigest && !this.options.definitionDigest(given, document))) {
      return { code: elsewhere(this.options.definitions, given) ? "pinMismatch" : "unresolved" };
    }
    if (`${textOf(document.id)}@${textOf(document.version)}` !== pin) return { code: "pinMismatch" };
    const known = this.loads.get(pin);
    if (known) {
      const at = this.stack.findIndex((frame) => frame.loader === known);
      const cycle = at >= 0 && !throughSlot && this.stack.slice(at + 1).every((frame) => !frame.throughSlot);
      return { loader: known, cycle };
    }
    const loader = new Loader(document, this);
    this.loads.set(pin, loader);
    this.run(loader, throughSlot);
    return { loader, cycle: false };
  }

  run(loader: Loader, throughSlot: boolean): void {
    this.stack.push({ loader, throughSlot });
    try {
      loader.run();
    } finally {
      this.stack.pop();
    }
  }

  /** A pinned definition that loads, or the code of why it does not. */
  definition(pin: string, given: string): Resolved {
    const found = this.find(pin, given);
    if ("code" in found) return { code: found.code, faults: [] };
    const { definition, faults } = found.loader.result();
    return definition ? { definition, faults } : { code: faults[0]?.code ?? "load", faults };
  }
}

/** Loads a definition that is no member of a library's documents. */
export function loadDefinition(document: JsonObject, library: Library): Loaded {
  const loader = new Loader(document, library);
  library.run(loader, false);
  return loader.result();
}

/** What a slot value must fit: the slot inputs it reaches, whatever binding passes it on. */
export interface SlotDemand {
  type: SlotType;
  /** The nested inputs a `use` of the slot binds, each with the members of the enum it binds, if one. */
  bound: ReadonlyMap<string, ReadonlySet<string> | undefined>;
  /** Enum members a `use` of the slot can pass, for each bound enum input, one set for each binding. */
}

/** The slot types and bindings that a slot input's value meets, through `ref` uses that pass it on. */
export function slotDemands(d: Definition, slot: string, seen = new Set<string>()): { type: SlotType; bound: Map<string, ReadonlySet<string>[]>; definition: Definition }[] {
  const input = d.inputs.get(slot);
  const mark = `${d.pin} ${slot}`;
  if (!input?.slot || seen.has(mark)) return [];
  seen.add(mark);
  const bound = new Map<string, ReadonlySet<string>[]>();
  const made = [{ type: input.slot, bound, definition: d }];
  for (const use of d.uses) {
    if (use.slot === slot) {
      for (const [id, expr] of use.values) {
        const passed = bound.get(id) ?? [];
        if (expr.type.k === "enum") passed.push(d.scope.enums.get(expr.type.name) ?? new Set());
        bound.set(id, passed);
      }
    } else if (use.ref) {
      for (const [id, expr] of use.values) {
        if (expr.type.k === "slot" && expr.reads.has(slot)) made.push(...slotDemands(use.ref, id, seen));
      }
    }
  }
  return made;
}

const sameDeclared = (a: Json, b: Json | undefined): boolean => b !== undefined && canonical(a) === canonical(b);

/** The carrier check of a candidate against what a slot asks of it: one code at most. */
export function candidateFault(candidate: Definition, demand: ReturnType<typeof slotDemands>[number]): "slotClass" | "slotRequires" | undefined {
  if (candidate.doc.class !== demand.type.class) return "slotClass";
  for (const [id, type] of demand.type.inputs) {
    const input = candidate.inputs.get(id);
    if (!input || !sameDeclared(type, input.declared)) return "slotRequires";
  }
  for (const port of demand.type.ports) if (!candidate.ports.some((known) => known.id === port)) return "slotRequires";
  for (const [id, passed] of demand.bound) {
    const type = candidate.inputs.get(id)?.type;
    if (type?.k !== "enum") continue;
    const members = candidate.scope.enums.get(type.name) ?? new Set<string>();
    if (passed.some((set) => [...set].some((member) => !members.has(member)))) return "slotRequires";
  }
  return undefined;
}

export function slotTypeOf(declared: Json): SlotType | undefined {
  const slot = isObject(declared) ? declared.slot : undefined;
  if (!isObject(slot) || typeof slot.class !== "string") return undefined;
  const requires = isObject(slot.requires) ? slot.requires : object();
  const inputs = isObject(requires.inputs) ? requires.inputs : object();
  return {
    class: slot.class,
    inputs: new Map(names(inputs).map((id) => [id, inputs[id]!])),
    ports: Array.isArray(requires.ports) ? requires.ports.filter((port): port is string => typeof port === "string") : [],
  };
}

function depthOf(value: Json): number {
  let most = 0;
  const stack: [Json, number][] = [[value, 0]];
  while (stack.length > 0) {
    const [item, depth] = stack.pop()!;
    if (typeof item !== "object" || item === null) continue;
    most = Math.max(most, depth + 1);
    for (const inner of Array.isArray(item) ? item : Object.values(item)) stack.push([inner, depth + 1]);
  }
  return most;
}

/** Names past `limitName` (spec/limits.md, Names); nothing below one is read. */
function longNames(doc: JsonObject): string[] {
  const found: string[] = [];
  const long = (text: Json | undefined) => typeof text === "string" && text.length > LIMIT_NAME && codePoints(text.normalize("NFC")) > LIMIT_NAME;
  const visit = (value: Json, path: string): void => {
    if (Array.isArray(value)) return value.forEach((item, i) => visit(item, path + step(i)));
    if (!isObject(value)) return;
    for (const name of names(value)) {
      if (long(name)) found.push(path + step(name));
      else visit(value[name]!, path + step(name));
    }
  };
  visit(doc, "");
  for (const name of ["id", "version"]) if (long(doc[name])) found.push(step(name));
  const declares = (value: Json | undefined, path: string): void => {
    if (Array.isArray(value)) return value.forEach((item, i) => declares(item, path + step(i)));
    if (!isObject(value) || isNode(value)) return;
    if (typeof value.op === "string") for (const name of ["id", "part", "index"]) if (long(value[name])) found.push(path + step(name));
    if (typeof value.identifier === "string" && long(value.targetView)) found.push(path + "/targetView");
    for (const name of names(value)) if (!long(name)) declares(value[name], path + step(name));
  };
  declares(doc.representations, "/representations");
  if (isObject(doc.interface)) declares(doc.interface, "/interface");
  if (isObject(doc.enums)) {
    for (const name of names(doc.enums)) {
      const members = doc.enums[name];
      if (!Array.isArray(members)) continue;
      members.forEach((member, i) => {
        if (long(member)) found.push(`/enums${step(name)}${step(i)}`);
        else if (isObject(member) && long(member.id)) found.push(`/enums${step(name)}${step(i)}/id`);
      });
    }
  }
  return [...new Set(found)];
}

/** Text that is not in NFC: the first in each member, or item, of a member of the document. */
function denormalized(doc: JsonObject): string[] {
  const found: string[] = [];
  const first = (value: Json, path: string): string | undefined => {
    if (typeof value === "string") return isNfc(value) ? undefined : path;
    if (Array.isArray(value)) {
      for (let i = 0; i < value.length; i++) {
        const at = first(value[i]!, path + step(i));
        if (at !== undefined) return at;
      }
    } else if (isObject(value)) {
      for (const name of names(value)) {
        const at = isNfc(name) ? first(value[name]!, path + step(name)) : path + step(name);
        if (at !== undefined) return at;
      }
    }
    return undefined;
  };
  for (const name of names(doc)) {
    const value = doc[name]!;
    if (!isNfc(name)) found.push(step(name));
    else if (typeof value === "object" && value !== null) {
      const items: [string, Json][] = Array.isArray(value) ? value.map((item, i) => [String(i), item]) : names(value).map((key) => [key, value[key]!]);
      for (const [key, item] of items) {
        const at = isNfc(key) ? first(item, step(name) + step(key)) : step(name) + step(key);
        if (at !== undefined) found.push(at);
      }
    } else if (first(value, step(name)) !== undefined) found.push(step(name));
  }
  return found;
}

/** What the rules on flex literals judge alone, since they name the member at fault and a union of schemas does not. */
const FLEX_LITERAL = /^\/flex\/\d+\/(?:values|expect\/(?:derived|properties))\/[^/]+/;

/** The faults of rules, of the schema and of NFC as one list, one mistake given once. */
export function mergeFaults(rules: Fault[], schema: readonly string[], nfc: readonly string[]): Fault[] {
  const groups = new Set<string>();
  const outer: Fault[] = [];
  for (const path of schema) {
    if (FLEX_LITERAL.test(path)) continue;
    const group = path.split("/").slice(0, 3).join("/");
    if (groups.has(group)) continue;
    groups.add(group);
    outer.push({ code: "load", path });
  }
  const text = nfc.map((path): Fault => ({ code: "notNfc", path }));
  const under = (deep: string, high: string) => deep === high || deep.startsWith(high + "/");
  const known = [...rules, ...text];
  const kept = outer.filter((fault) => !known.some((other) => under(other.path, fault.path)));
  const strict = [...kept, ...text];
  return [
    ...rules.filter((fault) => fault.code !== "load" || !strict.some((other) => other.path !== fault.path ? under(other.path, fault.path) : other.code === "notNfc")),
    ...strict,
  ];
}

/** Sorts and deduplicates faults, cuts long paths and keeps the first 1,000. */
export function report(faults: readonly Fault[]): { diagnostics: Diagnostic[]; total: number } {
  const rank = (code: string) => {
    const i = STATIC_CODES.indexOf(code);
    return i < 0 ? "1" + code : "0" + i;
  };
  const whole = new Map<string, Fault>();
  for (const fault of faults) whole.set(`${fault.path}\n${fault.code}`, fault);
  const sorted = [...whole.values()]
    .map(({ code, path }) => ({ kind: "load", code, path: cutPath("#" + path) }))
    .sort((a, b) => byCodeUnit(a.path, b.path) || byCodeUnit(rank(a.code), rank(b.code)));
  return { diagnostics: sorted.slice(0, LIMIT_REPORT), total: sorted.length };
}

export function cutPath(path: string): string {
  if (path.length <= LIMIT_PATH) return path;
  const points = [...path];
  if (points.length <= LIMIT_PATH) return path;
  const end = points[LIMIT_PATH - 1] === "~" ? LIMIT_PATH - 1 : LIMIT_PATH;
  return `${points.slice(0, end).join("")}…(${points.length})`;
}

/** What parsing a document's bytes finds before any rule: a fault that stands alone. */
export function parseDocument(text: string): JsonObject | Fault {
  let value: Json;
  try {
    value = parseJson(text, { maxDepth: LIMIT_JSON_DEPTH });
  } catch (error) {
    if (!(error instanceof JsonError)) throw error;
    return { code: error.fault === "depth" ? "limitJsonDepth" : "load", path: "" };
  }
  if (!isObject(value)) return { code: "load", path: "" };
  if (value.form !== "source" && canonical(value) !== text) return { code: "load", path: "" };
  return value;
}

export class Loader {
  private readonly source: JsonObject;
  private readonly library: Library;
  private readonly faults: Fault[] = [];
  private readonly unsupported: string[] = [];
  private readonly broken = new Set<string>();
  private done: Loaded | undefined;
  private nodes = 0;
  private opIds = new Set<string>();
  definition!: Definition;

  constructor(source: JsonObject, library: Library) {
    this.source = source;
    this.library = library;
  }

  result(): Loaded {
    if (this.done) return this.done;
    // Met again while it loads, through a slot value: what it declares is known, its faults are not.
    return { definition: this.definition, faults: [], unsupported: [] };
  }

  private readonly fault: Report = (path, code = "load") => void this.faults.push({ code, path });

  /** A construct of a later release: an error in a document of an earlier one, else not implemented. */
  private later(path: string, release: number): void {
    if (release > this.definition.release) this.fault(path);
    else this.unsupported.push(path);
  }

  run(): void {
    const stop = (faults: Fault[]) => {
      this.done = { definition: undefined, faults, unsupported: [] };
    };
    const { source } = this;
    if (depthOf(source) > LIMIT_JSON_DEPTH) return stop([{ code: "limitJsonDepth", path: "" }]);
    const long = longNames(source);
    if (long.length > 0) return stop(long.map((path) => ({ code: "limitName", path })));
    if (source.form !== "source" && source.form !== "canonical") return stop([{ code: "load", path: "/form" }]);
    if (source.kind !== "definition") return stop([{ code: "load", path: "/kind" }]);
    let doc = source;
    if (source.form === "source") {
      doc = lowerDocument(source, this.fault, this.broken);
      if (depthOf(doc) > LIMIT_JSON_DEPTH) return stop([{ code: "limitJsonDepth", path: "" }]);
    }
    const nfc = denormalized(source.form === "source" ? keysOnly(source) : doc);
    this.load(doc);
    const schema = source.form === "source" && this.faults.length > 0 ? [] : schemaFailures("document", doc);
    const faults = mergeFaults(this.faults, schema, nfc);
    this.done = { definition: faults.length > 0 ? undefined : this.definition, faults, unsupported: this.unsupported };
  }

  /** Whether only the static recurrence failed, which a document that uses this one reports itself. */
  onlyStatic(): boolean {
    return this.done !== undefined && this.done.faults.length > 0 && this.done.faults.every((fault) => STATIC_CODES.includes(fault.code));
  }

  private load(doc: JsonObject): void {
    const d: Definition = (this.definition = {
      id: textOf(doc.id), version: textOf(doc.version), pin: `${textOf(doc.id)}@${textOf(doc.version)}`, doc,
      release: typeof doc.language === "string" ? Number(/^ifcx-param\/1\.([0-3])$/.exec(doc.language)?.[1] ?? 0) : 0,
      scope: readScope(doc), inputs: new Map(), derived: new Map(), tables: new Map(), catalog: undefined, checks: [], entries: [],
      envelopes: [], ports: [], properties: [], ifcType: undefined, ifcOccurrence: undefined, uses: [], outsideCost: 0,
    });
    const part = (holder: JsonObject, name: string): JsonObject => (isObject(holder[name]) ? (holder[name] as JsonObject) : object());
    if (has(doc, "frameConvention") && doc.frameConvention !== "etim-mc") this.fault("/frameConvention");
    if (has(doc, "context")) this.later("/context", 1);
    if (has(doc, "datums")) this.later("/datums", 1);
    this.declareNames(doc);
    this.declareEnums(part(doc, "enums"));
    for (const id of names(part(doc, "inputs"))) this.input(id, part(doc, "inputs")[id]!);
    this.tables(part(doc, "tables"));
    this.derived(part(doc, "derived"));
    for (const id of names(part(doc, "checks"))) {
      const path = "/checks" + step(id);
      const check = part(doc, "checks")[id];
      if (!isObject(check)) continue;
      const expr = this.position(check, "expr", path, BOOLEAN);
      if (expr) d.checks.push({ id, path, expr, severity: textOf(check.severity) });
    }
    for (const id of names(part(doc, "inputs"))) {
      const input = part(doc, "inputs")[id];
      const ui = isObject(input) ? input.ui : undefined;
      if (isObject(ui)) for (const name of ["enabled", "visible"]) if (has(ui, name)) this.position(ui, name, `/inputs${step(id)}/ui`, BOOLEAN);
    }
    const held = part(doc, "interface");
    if (has(held, "outputs")) this.later("/interface/outputs", 1);
    if (has(held, "voids")) this.later("/interface/voids", 1);
    for (const id of names(part(held, "anchors"))) {
      const path = "/interface/anchors" + step(id);
      if (!isId(id)) this.fault(path);
      const anchor = part(held, "anchors")[id];
      if (isObject(anchor)) this.position(anchor, "point", path, POINT3);
    }
    for (const id of names(part(held, "ports"))) this.port(id, part(held, "ports")[id]!);
    this.properties(part(doc, "properties"));
    for (const on of ["type", "occurrence"] as const) {
      if (!has(part(doc, "ifc"), on)) continue;
      const attributes = this.attributes(part(part(doc, "ifc"), on), on);
      if (on === "type") d.ifcType = attributes;
      else d.ifcOccurrence = attributes;
    }
    const outside = d.outsideCost;
    this.representations(Array.isArray(doc.representations) ? doc.representations : [], names(part(held, "envelopes")).length > 0);
    for (const id of names(part(held, "envelopes"))) this.envelope(id, part(held, "envelopes")[id]!);
    d.outsideCost = outside;
    this.flex(Array.isArray(doc.flex) ? doc.flex : []);
    for (const entry of d.entries) this.composition(entry);
    this.partition();
    if (this.nodes > LIMIT_AST_NODES) this.fault("", "limitAstNodes");
    this.slotDefaults();
    for (const code of exceeded(new Recurrence().totals(loadNode(d)))) this.fault("", code);
  }

  private declareNames(doc: JsonObject): void {
    const taken = new Set<string>(["handedness"]);
    for (const group of ["inputs", "derived", "tables", "enums", "datums", "context"]) {
      const held = doc[group];
      if (!isObject(held)) continue;
      for (const id of names(held)) {
        if (!isId(id) || taken.has(id)) this.fault(`/${group}${step(id)}`);
        taken.add(id);
      }
    }
    if (isObject(doc.checks)) for (const id of names(doc.checks)) if (!isId(id)) this.fault("/checks" + step(id));
  }

  private declareEnums(enums: JsonObject): void {
    for (const name of names(enums)) {
      const members = enums[name];
      if (!Array.isArray(members)) continue;
      const seen = new Set<string>();
      members.forEach((member, i) => {
        const id = isObject(member) ? member.id : undefined;
        if (!isId(id) || seen.has(id)) this.fault(`/enums${step(name)}/${i}/id`);
        else seen.add(id);
      });
    }
  }

  private get enums(): Enums {
    return this.definition.scope.enums;
  }

  /** A declared type: an enum it names exists, and its release is the document's. */
  private typeAt(declared: Json | undefined, path: string): Type {
    const type = declaredType(declared);
    if (typeof declared === "string" && LATER_TYPES.has(declared)) this.later(path, 2);
    if (type.k === "enum" && !this.enums.has(type.name)) {
      this.fault(path);
      return { k: "unknown" };
    }
    return type;
  }

  private input(id: string, value: Json): void {
    const path = "/inputs" + step(id);
    if (!isObject(value)) return;
    const type = this.typeAt(value.type, path + "/type");
    const units = typeof value.type === "string" ? INPUT_UNITS[value.type] : undefined;
    const options = { enums: this.enums, units };
    const at: Report = (inner, code) => this.fault(path + inner, code);
    const input: Input = {
      id, declared: value.type ?? null, type, slot: slotTypeOf(value.type ?? null), instance: value.scope === "instance",
      optional: value.optional === true, hasDefault: has(value, "default"), default: undefined, constraint: readConstraint(value, type, options, at),
    };
    if (input.slot) for (const [name, declared] of input.slot.inputs) if (typeof declared === "string" && LATER_TYPES.has(declared)) this.later(`${path}/type/slot/requires/inputs${step(name)}`, 2);
    if (input.hasDefault) {
      input.default = readLiteral(value.default, type, options, (inner, code) => at("/default" + inner, code));
      if (input.default !== undefined && testValue(input.default, input.constraint)) at("/default");
    } else if (!input.optional) at("/default");
    if (value.schedulable === true && !has(value, "uri")) at("/uri");
    if (has(value, "displayUnit")) this.displayUnit(value.displayUnit!, type, path);
    if (has(value, "ifcProperty")) this.ifcProperty(value.ifcProperty!, path + "/ifcProperty");
    this.definition.inputs.set(id, input);
  }

  private displayUnit(value: Json, type: Type, path: string): void {
    if (type.k === "unknown") return;
    const unit = typeof value === "string" ? parseUnit(value) : "load";
    if (typeof unit === "string") this.fault(path + "/displayUnit", unit);
    else if (type.k !== "quantity" || !sameDimension(unit.dimension, type.dimension)) this.fault(path + "/displayUnit");
  }

  private readonly standard = new Set<string>();
  private ifcProperty(value: Json, path: string): void {
    if (!isObject(value)) return this.fault(path);
    const good: Record<string, RegExp> = { set: /^Pset_./u, name: /^[^=]/u };
    let fine = true;
    for (const name of ["name", "set"]) {
      const text = value[name];
      if (typeof text === "string" && good[name]!.test(text)) continue;
      fine = false;
      this.fault(path + step(name));
    }
    for (const name of names(value)) {
      if (name in good) continue;
      fine = false;
      this.fault(path + step(name));
    }
    if (!fine) return;
    const key = JSON.stringify([value.set, value.name]);
    if (this.standard.has(key)) this.fault(path);
    this.standard.add(key);
  }

  private tables(tables: JsonObject): void {
    const d = this.definition;
    const known = new Map<string, NameInfo>();
    for (const id of names(tables)) {
      const path = "/tables" + step(id);
      const at: Report = (inner, code) => this.fault(path + inner, code);
      const source = tables[id];
      if (!isObject(source)) continue;
      const made: LoadedTable = {
        info: { catalog: false, keys: [], columns: new Map() }, rows: [], keyed: [], package: undefined,
        mustMatchRow: source.mustMatchRow === true, source: object(), columns: object(), compared: [],
      };
      d.tables.set(id, made);
      if (has(source, "catalog")) {
        made.info = { catalog: true, keys: [], columns: new Map() };
        if (d.catalog === undefined) d.catalog = id;
        else at("");
      } else if (has(source, "package")) {
        const pin = { definition: textOf(source.package), digest: textOf(source.digest) };
        const doc = this.library.options.packages?.get(pin.definition);
        if (!isPin(source.package)) at("/package");
        else if (!isDigest(source.digest)) at("/digest");
        else if (!doc || digest(doc) !== pin.digest) at("", elsewhere(this.library.options.packages, pin.digest) ? "pinMismatch" : "unresolved");
        else if (`${textOf(doc.id)}@${textOf(doc.version)}` !== pin.definition) at("", "pinMismatch");
        else {
          const loaded = loadPackage(doc);
          if (loaded.faults.length > 0) {
            // What keeps a package from being one is at the table; a cell keeps its place below it.
            for (const fault of loaded.faults) at(fault.path.startsWith("/rows/") && fault.code === "load" ? fault.path : "", fault.code);
          }
          const release = Number(/\.([0-3])$/.exec(textOf(doc.language))?.[1] ?? 0);
          const columns = [...loaded.columns.values()];
          if (doc.for !== d.id || release > d.release || !columns.some((column) => column.role === "lookup")) at("");
          else {
            const table = readTable(doc, this.enums, loaded.faults.length > 0 ? () => {} : at);
            this.columnEnums(doc.columns, path);
            Object.assign(made, table, { package: { ...pin, doc }, source: doc.rows, columns: doc.columns });
          }
        }
      } else if (isObject(source.columns) && isObject(source.rows)) {
        made.source = source.rows;
        made.columns = source.columns;
        if (tooLarge(source)) at("", "limitTable");
        else {
          metadataFaults(source, d.id, at);
          this.columnEnums(source.columns, path);
          for (const name of names(source.columns)) {
            const column = source.columns[name];
            if (!isObject(column)) continue;
            if (column.role === "input" && !d.inputs.has(name)) at(`/columns${step(name)}`);
            if (column.role === "property" && isObject(d.doc.properties) && has(d.doc.properties, textOf(column.property))) at(`/columns${step(name)}/property`);
          }
          Object.assign(made, readTable(source, this.enums, at));
          made.compared = readInputCells(source, d, at);
        }
      }
      known.set(id, { kind: "table", table: made.info });
    }
    if (known.size > 0) d.scope = new Scope(new Map([...d.scope.names, ...known]), d.scope.enums);
  }

  private columnEnums(columns: Json | undefined, path: string): void {
    if (!isObject(columns)) return;
    for (const name of names(columns)) {
      const column = columns[name];
      if (isObject(column) && has(column, "type")) this.typeAt(column.type, `${path}/columns${step(name)}/type`);
    }
  }

  private derived(derived: JsonObject): void {
    const d = this.definition;
    const open = new Set<string>();
    for (const id of names(derived)) {
      const value = derived[id];
      if (!isObject(value)) continue;
      const path = "/derived" + step(id);
      const type = this.typeAt(value.type, path + "/type");
      const expr = this.position(value, "expr", path, type);
      if (expr) d.derived.set(id, expr);
    }
    const closed = new Set<string>();
    const visit = (id: string): void => {
      if (closed.has(id)) return;
      open.add(id);
      for (const name of [...(d.derived.get(id)?.reads ?? [])].sort(byCodeUnit)) {
        if (!d.derived.has(name)) continue;
        if (open.has(name)) this.fault(`/derived${step(id)}/expr`);
        else visit(name);
      }
      open.delete(id);
      closed.add(id);
    };
    for (const id of d.derived.keys()) visit(id);
  }

  /** Everything an expression reads, derived values opened up. */
  private closure(expr: Expr): Set<string> {
    const found = new Set<string>();
    const visit = (from: ReadonlySet<string>): void => {
      for (const name of from) {
        if (found.has(name)) continue;
        found.add(name);
        const derived = this.definition.derived.get(name);
        if (derived) visit(derived.reads);
      }
    };
    visit(expr.reads);
    return found;
  }

  private typeScoped(expr: Expr): boolean {
    for (const name of this.closure(expr)) {
      if (name === "handedness" || this.definition.inputs.get(name)?.instance) return false;
    }
    return true;
  }

  /** Types the expression at a member. Gives nothing when it has an error, which is reported. */
  position(holder: JsonObject, name: string, path: string, wanted: Type | ((type: Type) => boolean) | undefined, scope = this.definition.scope, at = path + step(name)): Expr | undefined {
    if (!has(holder, name)) return void this.fault(path + step(name));
    if (this.broken.has(path + step(name))) return undefined;
    const ast = holder[name]!;
    if (!isNode(ast)) return void this.fault(at);
    const report = checkAst(ast, scope);
    this.nodes += report.nodes;
    this.definition.outsideCost += report.cost;
    if (report.codes.size === 0 && report.release > this.definition.release) report.codes.add("load");
    else if (report.codes.size === 0 && report.release > RELEASE) return void this.unsupported.push(at);
    if (report.codes.size > 0) {
      for (const code of report.codes) this.fault(at, code);
      return undefined;
    }
    const compiled = compile(ast, scope, report.codes);
    if (report.codes.size > 0) {
      for (const code of report.codes) this.fault(at, code);
      return undefined;
    }
    if (wanted && !(typeof wanted === "function" ? wanted(compiled.type) : fits(compiled.type, wanted))) return void this.fault(at);
    return { ...compiled, path: at, nodes: report.nodes, cost: report.cost, literal: ast.op === "lit", reads: reads(ast) };
  }

  /** The value of an expression that is one literal. */
  private literal(expr: Expr | undefined): Value | undefined {
    return expr?.literal ? expr.run(undefined as never) : undefined;
  }

  private frame(holder: JsonObject, name: string, path: string, scope = this.definition.scope): FrameExpr | undefined {
    const value = holder[name];
    const where = path + step(name);
    if (!isObject(value) || isNode(value)) return void this.later(where, 2);
    for (const member of names(value)) {
      if (member === "rotate") this.later(where + "/rotate", 3);
      else if (!["origin", "axis", "refDirection"].includes(member)) this.fault(where + step(member));
    }
    if (has(value, "axis") && !has(value, "refDirection")) this.fault(where + "/refDirection");
    if (has(value, "refDirection") && !has(value, "axis")) this.fault(where + "/axis");
    const read = (member: string, type: Type) => (has(value, member) ? this.position(value, member, where, type, scope) : undefined);
    return { path: where, axis: read("axis", DIRECTION), origin: read("origin", POINT3), refDirection: read("refDirection", DIRECTION) };
  }

  /** A property or a port member, bare or `{expr, when}`. */
  private optional(holder: JsonObject, name: string, path: string, wanted: Type | ((type: Type) => boolean), needsWhen: boolean): Optional | undefined {
    const where = path + step(name);
    const value = holder[name]!;
    if (!isObject(value) || isNode(value) || this.broken.has(where)) {
      const expr = this.position(holder, name, path, wanted);
      return expr && { path: where, expr, when: undefined };
    }
    if (!has(value, "expr") || (needsWhen && !has(value, "when"))) {
      if (needsWhen && !has(value, "expr") && !has(value, "when")) return void this.fault(where);
      return void this.fault(where + (has(value, "expr") ? "/when" : "/expr"));
    }
    const when = has(value, "when") ? this.position(value, "when", where, BOOLEAN) : undefined;
    const expr = this.position(value, "expr", where, wanted, undefined, where);
    return expr && { path: where, expr, when };
  }

  private port(id: string, value: Json): void {
    const path = "/interface/ports" + step(id);
    if (!isId(id)) this.fault(path);
    if (!isObject(value)) return;
    const cable = value.domain === "CABLE";
    const structural = object();
    for (const [name, set, required] of [["domain", PORT_DOMAINS, true], ["flow", PORT_FLOWS, true], ["system", PORT_SYSTEMS, false]] as const) {
      if (!has(value, name) ? required : !set.includes(value[name] as string)) this.fault(path + step(name));
      else if (has(value, name)) structural[name] = value[name]!;
    }
    const frame = has(value, "frame") ? this.frame(value, "frame", path) : void this.fault(path + "/frame");
    const when = has(value, "when") ? this.position(value, "when", path, BOOLEAN) : undefined;
    const needsSize = !cable || has(value, "height");
    if (needsSize && !has(value, "size")) this.fault(path + "/size");
    const members = new Map<string, Optional>();
    const types: Record<string, Type | ((type: Type) => boolean)> = {
      code: STRING, connectionTypes: (type) => isList(type, STRING), crossSection: AREA, height: LENGTH, nominalSize: STRING,
      phases: INTEGER, size: LENGTH, voltage: VOLTAGE, voltageType: STRING,
    };
    const before = this.definition.outsideCost;
    for (const name of names(types)) {
      if (!has(value, name)) continue;
      if (!cable && CABLE_ONLY.includes(name)) {
        this.fault(path + step(name));
        continue;
      }
      const member = this.optional(value, name, path, types[name]!, true);
      if (!member) continue;
      if (name === "size" && needsSize && member.when) this.fault(path + "/size");
      const literal = this.literal(member.expr);
      if ((name === "size" || name === "height") && literal !== undefined && !((literal as number) > 0)) this.fault(path + step(name), "portSize");
      if (name === "voltageType" && literal !== undefined && !VOLTAGE_TYPES.includes(literal as string)) this.fault(path + step(name));
      members.set(name, member);
    }
    const own = this.definition.outsideCost - before + (when?.cost ?? 0) + [frame?.origin, frame?.axis, frame?.refDirection].reduce((sum, expr) => sum + (expr?.cost ?? 0), 0);
    if (own === 0) this.definition.outsideCost++;
    if (frame) this.definition.ports.push({ id, path, when, frame, structural, members });
  }

  private properties(properties: JsonObject): void {
    for (const key of names(properties)) {
      const path = "/properties" + step(key);
      if (!isPropertyKey(key)) this.fault(path);
      const member = this.optional(properties, key, "/properties", isScalar, false);
      const value = properties[key];
      if (isObject(value) && !isNode(value)) {
        for (const name of names(value)) if (!["expr", "when", "displayUnit", "ifcProperty"].includes(name)) this.fault(path + step(name));
        if (has(value, "displayUnit") && member) this.displayUnit(value.displayUnit!, member.expr.type, path);
        if (has(value, "ifcProperty")) this.ifcProperty(value.ifcProperty!, path + "/ifcProperty");
      }
      if (member) this.definition.properties.push({ ...member, key, onType: this.typeScoped(member.expr) && (!member.when || this.typeScoped(member.when)) });
    }
  }

  private attributes(attributes: JsonObject, on: "type" | "occurrence"): Attribute[] {
    const made: Attribute[] = [];
    const covered = typeof this.definition.doc.class === "string" ? SETTABLE.classes[this.definition.doc.class] : undefined;
    for (const name of names(attributes)) {
      if (name === "label" || name === "description") continue;
      const path = `/ifc/${on}${step(name)}`;
      const allowed = covered && Object.hasOwn(covered[on], name) ? covered[on][name] : undefined;
      if (!allowed) {
        this.fault(path);
        continue;
      }
      const members = allowed.value === "enum" ? new Set(covered!.schemas.flatMap((schema) => SETTABLE.enumerations[allowed.ifc]?.[schema] ?? [])) : undefined;
      const wanted = allowed.value === "enum" ? STRING : declaredType(allowed.value);
      const expr = this.position(attributes, name, `/ifc/${on}`, wanted);
      if (!expr) continue;
      const code = attributeFault(allowed.ifc, members, this.literal(expr));
      if (code) this.fault(path, code === "ifcEnumeration" ? "load" : code);
      if (on === "type" && !this.typeScoped(expr)) this.fault(path);
      made.push({ name, path, expr, ifc: allowed.ifc, members });
    }
    return made;
  }

  private representations(entries: Json[], hasEnvelopes: boolean): void {
    const d = this.definition;
    entries.forEach((value, i) => {
      const path = `/representations/${i}`;
      if (!isObject(value)) return;
      const identifier = textOf(value.identifier);
      if (identifier in LATER_IDENTIFIERS) this.later(path + "/identifier", LATER_IDENTIFIERS[identifier]!);
      if (identifier === "Clearance" && hasEnvelopes) this.fault(path + "/identifier");
      const view = typeof value.targetView === "string" ? value.targetView : undefined;
      if (view !== undefined) {
        const taken = entries.some((other) => {
          if (!isObject(other) || other.identifier !== identifier || typeof other.targetView !== "string") return false;
          return view.startsWith(other.targetView + ".") && isId(view.slice(other.targetView.length + 1));
        });
        if (view.includes("/") || taken) this.fault(path + "/targetView");
      }
      const when = has(value, "when") ? this.position(value, "when", path, BOOLEAN) : undefined;
      const ops = this.ops(value.ops, path + "/ops", d.scope, { inRepeat: false });
      d.entries.push({ identifier, view, key: view === undefined ? identifier : `${identifier}@${view}`, path, when, ops });
    });
  }

  private ops(value: Json | undefined, path: string, scope: Scope, within: { inRepeat: boolean }): Op[] {
    if (Array.isArray(value)) return value.flatMap((item, i) => (isObject(item) ? [this.op(item, path + step(i), scope, within)] : []));
    return isObject(value) ? [this.op(value, path, scope, within)] : [];
  }

  private op(value: JsonObject, path: string, scope: Scope, within: { inRepeat: boolean; profile?: boolean }): Op {
    const kind = textOf(value.op);
    const op: Op = {
      kind, id: typeof value.id === "string" ? value.id : undefined, path, when: undefined, at: undefined, emit: value.emit !== false,
      material: undefined, part: typeof value.part === "string" ? value.part : undefined, members: new Map(), ops: [], cases: new Map(),
      profile: undefined, of: [], ofCount: 0, consumed: false, key: undefined, max: 0, index: "", ref: undefined, refPin: undefined,
      slot: undefined, shared: value.shared === true, values: new Map(), cost: 0,
    };
    const before = this.definition.outsideCost;
    if (has(value, "id")) {
      if (!isId(value.id) || this.opIds.has(value.id)) this.fault(path + "/id");
      else this.opIds.add(value.id);
    }
    if (has(value, "when")) op.when = this.position(value, "when", path, BOOLEAN, scope);
    if (has(value, "at")) op.at = this.frame(value, "at", path, scope);
    if (kind in LATER_OPS) {
      this.later(path + "/op", LATER_OPS[kind]!);
      return op;
    }
    const isProfile = kind in PROFILES;
    if (isProfile !== (within.profile === true) || (!isProfile && !(kind in OPS))) {
      this.fault(path + "/op");
      return op;
    }
    const shape = isProfile ? { required: PROFILES[kind]!, optional: kind === "polygon" ? [] : ["origin"] } : OPS[kind]!;
    for (const name of shape.required) if (!has(value, name)) this.fault(path + step(name));
    for (const name of names(value)) {
      if (!shape.required.includes(name) && !shape.optional.includes(name) && !COMMON.includes(name)) this.fault(path + step(name));
    }
    if (isProfile && has(value, "emit")) this.fault(path + "/emit");
    if (has(value, "clips") && SOLIDS.has(kind)) this.later(path + "/clips", 2);
    if (SOLIDS.has(kind)) this.material(op, value, scope);
    for (const name of names(value)) {
      const type = kind === "block" ? (["x", "y", "z"].includes(name) ? INTERVAL : undefined) : isProfile && (name === "x" || name === "y") ? LENGTH : MEMBER_TYPES[name];
      if (!type || !(shape.required.includes(name) || shape.optional.includes(name))) continue;
      const expr = this.position(value, name, path, type, scope);
      if (expr) op.members.set(name, expr);
    }
    if (kind === "polygon" && has(value, "points")) {
      const expr = this.position(value, "points", path, (type) => isList(type, list(LENGTH, LENGTH)), scope);
      if (expr?.type.k === "list" && expr.type.items.length > LIMIT_POINTS) this.fault(path + "/points", "limitPoints");
      if (expr) op.members.set("points", expr);
    }
    if (kind === "mesh") {
      const literal = this.literal(op.members.get("digest"));
      if (isDigest(literal as Json) && !this.library.options.meshPins?.has(literal as string)) this.fault(path + "/digest", "notPinned");
    }
    if (kind === "difference" || kind === "union") op.ofCount = Array.isArray(value.of) ? value.of.length : 0;
    op.cost = this.definition.outsideCost - before + op.ofCount;
    if (kind === "extrude" || kind === "revolve") {
      if (isObject(value.profile)) op.profile = this.op(value.profile, path + "/profile", scope, { ...within, profile: true });
    } else if (kind === "group") op.ops = this.ops(value.ops, path + "/ops", scope, within);
    else if (kind === "switch") this.switch(op, value, scope, within);
    else if (kind === "repeat") this.repeat(op, value, scope);
    else if (kind === "use") this.use(op, value, scope, within);
    return op;
  }

  private material(op: Op, value: JsonObject, scope: Scope): void {
    if (!has(value, "material")) {
      if (has(value, "part")) this.fault(op.path + "/material");
      return;
    }
    const expr = this.position(value, "material", op.path, (type) => type.k === "material", scope);
    const ast = value.material;
    if (!expr) return;
    if (!isNode(ast) || ast.op !== "ref") return this.fault(op.path + "/material");
    op.material = { input: (ast.args as string[])[0]!, path: op.path + "/material" };
  }

  private switch(op: Op, value: JsonObject, scope: Scope, within: { inRepeat: boolean }): void {
    const before = this.definition.outsideCost;
    const on = has(value, "on") ? this.position(value, "on", op.path, (type) => type.k === "enum" || type.k === "unknown", scope) : undefined;
    if (on) op.members.set("on", on);
    op.cost += this.definition.outsideCost - before;
    const members = on?.type.k === "enum" ? this.enums.get(on.type.name) : undefined;
    if (!isObject(value.cases)) return;
    for (const key of names(value.cases)) {
      const path = `${op.path}/cases${step(key)}`;
      if (members ? !members.has(key) : !isId(key)) this.fault(path);
      op.cases.set(key, this.ops(value.cases[key], path, scope, within));
    }
  }

  private repeat(op: Op, value: JsonObject, scope: Scope): void {
    const { path } = op;
    const max = value.max;
    if (has(value, "max")) {
      if (!Number.isSafeInteger(max) || (max as number) < 0) this.fault(path + "/max");
      else if ((max as number) > LIMIT_REPEAT) this.fault(path + "/max", "limitRepeat");
      else op.max = max as number;
    }
    if (has(value, "keyKind") && value.keyKind !== "ordinal") this.fault(path + "/keyKind");
    let inner = scope;
    if (typeof value.index === "string") {
      op.index = value.index;
      if (!/^(?!(?:true|false)$)[A-Za-z_][A-Za-z0-9_]*$/.test(value.index) || scope.name(value.index) || scope.enums.has(value.index)) this.fault(path + "/index");
      else inner = scope.withIndex(value.index);
    }
    const before = this.definition.outsideCost;
    if (has(value, "key")) op.key = this.position(value, "key", path, STRING, inner);
    this.definition.outsideCost = before;
    op.ops = this.ops(value.body, path + "/body", inner, { inRepeat: true });
    if (!has(value, "key") && [...everyOp(op.ops)].some((held) => held.kind === "use")) this.fault(path + "/key");
  }

  private use(op: Op, value: JsonObject, scope: Scope, within: { inRepeat: boolean }): void {
    const d = this.definition;
    const { path } = op;
    d.uses.push(op);
    if (has(value, "context")) this.later(path + "/context", 1);
    if (op.shared && within.inRepeat) this.later(path + "/shared", 1);
    if (has(value, "ref") === has(value, "slot")) this.fault(path + (has(value, "ref") ? "/slot" : "/ref"));
    /** The type each nested input wants, if the definition is known. */
    let nested: ((id: string) => { type: Type; members: ReadonlySet<string> | undefined } | undefined) | undefined;
    if (isObject(value.ref)) {
      const pin = { definition: textOf(value.ref.definition), digest: textOf(value.ref.digest) };
      op.refPin = pin;
      const found = isPin(pin.definition) && isDigest(pin.digest) ? this.library.find(pin.definition, pin.digest) : undefined;
      if (!found) this.fault(path + (isPin(pin.definition) ? "/ref/digest" : "/ref/definition"));
      else if ("code" in found) this.fault(path + "/ref", found.code);
      else if (found.cycle) this.fault(path + "/ref");
      else {
        const loaded = found.loader.result();
        if (!loaded.definition && !found.loader.onlyStatic()) this.fault(path + "/ref");
        else {
          const inner = (op.ref = found.loader.definition);
          nested = (id) => {
            const input = inner.inputs.get(id);
            return input && { type: input.type, members: input.type.k === "enum" ? inner.scope.enums.get(input.type.name) : undefined };
          };
        }
      }
    } else if (has(value, "slot")) {
      const slot = typeof value.slot === "string" ? d.inputs.get(value.slot)?.slot : undefined;
      if (!slot) this.fault(path + "/slot");
      else {
        op.slot = value.slot as string;
        nested = (id) => (slot.inputs.has(id) ? { type: declaredType(slot.inputs.get(id)), members: undefined } : undefined);
      }
    }
    if (!isObject(value.values)) return;
    const before = d.outsideCost;
    for (const id of names(value.values)) {
      const where = path + "/values";
      const wanted = nested?.(id);
      if (nested && !wanted) this.fault(where + step(id));
      const accepts = (type: Type): boolean => {
        if (!wanted || wanted.type.k === "unknown" || type.k === "unknown") return true;
        if (wanted.type.k === "enum") {
          if (type.k !== "enum") return false;
          return !wanted.members || [...(this.enums.get(type.name) ?? [])].every((member) => wanted.members!.has(member));
        }
        return fits(type, wanted.type);
      };
      const expr = this.position(value.values, id, where, accepts, scope);
      if (expr) op.values.set(id, expr);
    }
    op.cost += d.outsideCost - before;
  }

  private envelope(id: string, value: Json): void {
    const path = "/interface/envelopes" + step(id);
    if (!isId(id)) this.fault(path);
    if (!isObject(value)) return;
    const cutOut = value.kind === "cutOut";
    if (value.op !== (cutOut ? "extrude" : "block")) return this.fault(path + "/op");
    const copy = object();
    for (const name of names(value)) if (name !== "kind") copy[name] = value[name]!;
    for (const name of ["emit", "material", "part", "clips"]) {
      if (!has(value, name)) continue;
      this.fault(path + step(name));
      delete copy[name];
    }
    const op = this.op(copy, path, this.definition.scope, { inRepeat: false });
    if (cutOut && op.profile && op.profile.kind !== "circle") this.fault(path + "/profile/op");
    this.definition.envelopes.push({ id, path, op });
  }

  private flex(cases: Json[]): void {
    const contexts = isObject(this.definition.doc.context) ? this.definition.doc.context : object();
    cases.forEach((value, i) => {
      if (!isObject(value)) return;
      const path = `/flex/${i}`;
      const literals = (held: Json | undefined, where: string, kinds: typeof ALL_KINDS) => {
        if (!isObject(held)) return;
        for (const id of names(held)) {
          const fault = anyLiteralFault(held[id]!, kinds);
          if (fault !== undefined) this.fault(where + step(id) + fault);
        }
      };
      literals(value.values, path + "/values", ALL_KINDS);
      if (isObject(value.expect)) for (const name of ["derived", "properties"]) literals(value.expect[name], `${path}/expect/${name}`, SCALAR_KINDS);
      if (isObject(value.context)) {
        for (const name of names(value.context)) {
          if (name === "handedness") continue;
          if (has(contexts, name)) this.later(`${path}/context${step(name)}`, 1);
          else this.fault(`${path}/context${step(name)}`);
        }
      }
    });
  }

  /** What `of` names, and what stands in an operand or under an `emit: false`. */
  private composition(entry: Entry): void {
    const scope = (ops: readonly Op[], path: (op: Op) => JsonObject): void => {
      const named = new Map<string, Op>();
      const booleans: Op[] = [];
      const collect = (list: readonly Op[]): void => {
        for (const op of list) {
          if (op.id !== undefined) named.set(op.id, op);
          if (op.kind === "group") collect(op.ops);
          else if (op.kind === "difference" || op.kind === "union") booleans.push(op);
          else if (op.kind === "repeat") scope(op.ops, path);
          else if (op.kind === "switch") for (const held of op.cases.values()) scope(held, path);
        }
      };
      collect(ops);
      for (const op of booleans) {
        const of = at(this.definition.doc, op.path).of;
        if (!Array.isArray(of)) continue;
        const seen = new Set<Json>();
        let good = of.length > 0;
        for (const id of of) {
          const operand = typeof id === "string" ? named.get(id) : undefined;
          if (!operand || seen.has(id)) good = false;
          else {
            op.of.push(operand);
            operand.consumed = true;
          }
          seen.add(id);
        }
        if (!good) this.fault(op.path + "/of");
      }
    };
    scope(entry.ops, () => object());
    this.cycles(entry.ops);
    const holds = (start: readonly Op[], wanted: (op: Op) => boolean, through: "held" | "named", key: string): boolean => {
      const seen = new Set<Op>();
      const search = (ops: readonly Op[]): boolean => ops.some((op) => {
        if (seen.has(op)) return false;
        seen.add(op);
        if (wanted(op)) return true;
        if (op.kind === "use") {
          if (op.shared || !op.ref) return false;
          return op.ref.entries.some((nested) => nested.key === key && search(nested.ops));
        }
        return search(op.ops) || [...op.cases.values()].some(search) || (through === "named" && search(op.of));
      });
      return search(start);
    };
    const shared = (op: Op) => op.kind === "use" && op.shared;
    for (const op of everyOp(entry.ops)) {
      if (op.of.length > 0) {
        if (op.of.some((operand) => holds([operand], shared, "named", entry.key))) this.fault(op.path + "/of");
        else if (op.kind === "difference" && op.of.some((operand) => holds([operand], (held) => held.kind === "mesh", "named", entry.key))) this.fault(op.path + "/of");
      }
      if (!op.emit && !op.consumed && holds([op], shared, "held", entry.key)) this.later(op.path + "/emit", 1);
    }
  }

  /** One error for each cycle of op references, at the last `of` of the way that closes it. */
  private cycles(ops: readonly Op[]): void {
    const open = new Set<Op>();
    const closed = new Set<Op>();
    const visit = (op: Op, last: Op | undefined): void => {
      if (open.has(op)) {
        if (last) this.fault(last.path + "/of");
        return;
      }
      if (closed.has(op)) return;
      open.add(op);
      for (const held of [...op.ops, ...[...op.cases.values()].flat()]) visit(held, last);
      for (const operand of op.of) visit(operand, op);
      open.delete(op);
      closed.add(op);
    };
    for (const op of ops) visit(op, undefined);
  }

  /** A representation's own drawn solids are all split by material or none is. */
  private partition(): void {
    const split = new Map<string, boolean | "mixed">();
    for (const entry of this.definition.entries) {
      const visit = (ops: readonly Op[]): void => {
        for (const op of ops) {
          if (op.consumed || !op.emit) continue;
          if (SOLIDS.has(op.kind)) {
            const raw = at(this.definition.doc, op.path);
            if (has(raw, "part") && !has(raw, "material")) continue;
            const own = has(raw, "material");
            const before = split.get(entry.key);
            if (before === undefined) split.set(entry.key, own);
            else if (before !== "mixed" && before !== own) {
              this.fault(op.path);
              split.set(entry.key, "mixed");
            }
          }
          visit(op.ops);
          for (const held of op.cases.values()) visit(held);
        }
      };
      visit(entry.ops);
    }
  }

  /** The load checks of each slot `default` (spec/value-resolution.md, Slots and nested values). */
  private slotDefaults(): void {
    for (const input of this.definition.inputs.values()) {
      if (!input.slot || !isObject(input.default as Json)) continue;
      const value = input.default as JsonObject;
      const path = `/inputs${step(input.id)}/default`;
      const found = this.library.find(textOf(value.definition), textOf(value.digest), true);
      if ("code" in found) {
        this.fault(path, found.code);
        continue;
      }
      const loaded = found.loader.result();
      if (!loaded.definition) {
        this.fault(path, loaded.faults[0]?.code);
        continue;
      }
      const candidate = loaded.definition;
      const demands = slotDemands(this.definition, input.id);
      const code = demands.map((demand) => candidateFault(candidate, demand)).find((one) => one !== undefined);
      if (code) this.fault(path, code);
      if (isObject(value.values)) this.slotValues(value.values, candidate, demands, path + "/values");
    }
  }

  private slotValues(values: JsonObject, candidate: Definition, demands: ReturnType<typeof slotDemands>, path: string): void {
    for (const id of names(values)) {
      const input = candidate.inputs.get(id);
      if (demands.some((demand) => demand.bound.has(id))) this.fault(path + step(id), "slotBound");
      else if (!input) this.fault(path + step(id), "undeclaredKey");
      else {
        const units = typeof input.declared === "string" ? INPUT_UNITS[input.declared] : undefined;
        let wrong: string | undefined;
        readLiteral(values[id], input.type, { enums: candidate.scope.enums, units }, () => void (wrong = "valueType"));
        const literal = isObject(values[id]) ? literalObject(values[id], ALL_KINDS) : undefined;
        if (wrong && input.type.k === "enum" && literal?.kind === "enum" && !literal.fault) wrong = "enumMember";
        if (wrong) this.fault(path + step(id), wrong);
      }
    }
  }
}

/** The document with every string value blanked, so that only its member names are read. */
function keysOnly(value: JsonObject): JsonObject {
  const strip = (item: Json): Json => {
    if (Array.isArray(item)) return item.map(strip);
    if (!isObject(item)) return typeof item === "string" ? "" : item;
    const made = object();
    for (const name of names(item)) made[name] = strip(item[name]!);
    return made;
  };
  return strip(value) as JsonObject;
}

/** The object at a pointer that the loader itself has built. */
function at(doc: JsonObject, path: string): JsonObject {
  let value: Json = doc;
  for (const part of path.split("/").slice(1)) value = (value as JsonObject)[part.replaceAll("~1", "/").replaceAll("~0", "~")]!;
  return value as JsonObject;
}

const PROPERTY_KEY = /^(?!(?:ifcxparam|usd)::|bsi::(?!ifc::prop::[\s\S])|bsi::ifc::prop::TypeName$)(?:[^=]|$)/;
export const isPropertyKey = (key: string): boolean => PROPERTY_KEY.test(key);

/** What an `ifc` value breaks: its enumeration or its bound. */
export function attributeFault(ifc: string, members: ReadonlySet<string> | undefined, value: Value | undefined): "ifcEnumeration" | "ifcBound" | undefined {
  if (value === undefined) return undefined;
  if (members) return members.has(value as string) ? undefined : "ifcEnumeration";
  if (ifc === "IfcPositiveLengthMeasure" && !((value as number) > 0)) return "ifcBound";
  if (ifc === "IfcNormalisedRatioMeasure" && !((value as number) >= 0 && (value as number) <= 1)) return "ifcBound";
  return undefined;
}

/** The node of a definition at load: a slot reaches nothing. */
const loadNodes = new WeakMap<Definition, BoundNode>();
function loadNode(definition: Definition): BoundNode {
  let node = loadNodes.get(definition);
  if (!node) {
    node = { definition, reach: (op) => (op.ref ? loadNode(op.ref) : undefined), slotValue: () => undefined };
    loadNodes.set(definition, node);
  }
  return node;
}

export { packageForDefinition };
