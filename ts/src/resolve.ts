// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// Value resolution (spec/value-resolution.md): where each input value of an instance comes from, and
// every validation error that keeps the instance from being evaluated.

import { isSlotLiteral } from "./bounds.ts";
import { comparedCells, matchingRow, type Diagnostic, type Instance } from "./evaluate.ts";
import type { Value } from "./expression.ts";
import { byCodeUnit, canonical, equalJson, has, isObject, names, object, type Json, type JsonObject } from "./json.ts";
import { ALL_KINDS, INPUT_UNITS, isDigest, isId, isPin, literalObject, readLiteral, step, testValue } from "./literal.ts";
import { elsewhere, candidateFault, packageForDefinition, slotDemands, type Library } from "./load.ts";
import type { Definition, Input, LoadedTable } from "./model.ts";
import { loadPackage } from "./package.ts";
import { definitionKey } from "./projection.ts";
import { candidateOf, defaultSlot, Graph, type Key, type SlotInEffect, type Values } from "./slots.ts";
import { readTable } from "./table.ts";
import { digest } from "./hash.ts";
import { isNfc } from "./text.ts";
import type { Type } from "./types.ts";

export interface FileNode {
  attributes: JsonObject;
  inherits?: Readonly<Record<string, string>>;
}

/** What resolution gives: an instance with its nodes, or every error. */
export type Resolution =
  | { instance: Instance; graph: Graph; otherRow?: { path: string; row: string }; occurrence?: Occurrence }
  | { diagnostics: Diagnostic[] }
  /** The object is no instance: no node of its composition holds a pin. */
  | { outside: true };

export const REF = "ifcxparam::ref";
export const ROW = "ifcxparam::row";
export const CATALOG = "ifcxparam::catalog";
export const TYPE_NAME = "bsi::ifc::prop::TypeName";
const LIMIT_INHERITS = 8;

export const isPinObject = (value: Json | undefined): value is JsonObject =>
  isObject(value) && names(value).length === 2 && isPin(value.definition) && isDigest(value.digest);

const isCatalog = (value: Json): value is JsonObject =>
  isObject(value) && ((!has(value, "package") && !has(value, "digest")) || (isPin(value.package) && isDigest(value.digest)));

type Fault = (pointer: string, code: string, kind?: Diagnostic["kind"]) => void;

/** The code of a value that is not its input's stored form. */
export function storedFault(value: Json, input: Input, d: Definition): string | undefined {
  if (value === null) return "nullValue";
  const { type } = input;
  switch (type.k) {
    case "integer":
      return Number.isSafeInteger(value) ? undefined : "valueType";
    case "quantity":
      return typeof value === "number" && Number.isFinite(value) ? undefined : "valueType";
    case "boolean":
      return typeof value === "boolean" ? undefined : "valueType";
    case "string":
      return typeof value !== "string" ? "valueType" : isNfc(value) ? undefined : "notNfc";
    case "enum":
      return typeof value !== "string" ? "valueType" : d.scope.enums.get(type.name)?.has(value) ? undefined : "enumMember";
    case "material":
      return isObject(value) && names(value).length === 1 && typeof value.ref === "string" ? undefined : "valueType";
    case "slot":
      return isObject(value) && isPin(value.definition) && isDigest(value.digest) &&
        names(value).every((name) => ["definition", "digest", "values"].includes(name)) &&
        (!has(value, "values") || isObject(value.values)) ? undefined : "valueType";
    default:
      return "valueType";
  }
}

/** The carrier checks of a slot value in stored form, and of those nested in it. */
function carrier(library: Library, value: JsonObject, demands: ReturnType<typeof slotDemands>, fault: Fault, pointer = ""): void {
  const found = library.definition(String(value.definition), String(value.digest));
  if ("code" in found) return fault(pointer, found.code, "load");
  const candidate = found.definition;
  const code = demands.map((demand) => candidateFault(candidate, demand)).sort((a, b) => rank(a) - rank(b))[0];
  if (code) fault(pointer, code);
  if (!isObject(value.values)) return;
  for (const id of names(value.values)) {
    const at = `${pointer}/values${step(id)}`;
    const input = candidate.inputs.get(id);
    if (demands.some((demand) => demand.bound.has(id))) fault(at, "slotBound");
    else if (!input) fault(at, "undeclaredKey");
    else {
      const wrong = storedFault(value.values[id]!, input, candidate);
      if (wrong) fault(at, wrong === "nullValue" ? "valueType" : wrong);
      else if (input.slot) carrier(library, value.values[id] as JsonObject, slotDemands(candidate, id), fault, at);
    }
  }
}
const rank = (code: string | undefined): number => (code === "slotClass" ? 0 : code === "slotRequires" ? 1 : 2);

/** The values and slots an instance starts from, its defaults included. */
function settled(library: Library, d: Definition, given: ReadonlyMap<string, { value: Json; key: Key }>, tested: Iterable<string>): Instance {
  const values: Values = new Map();
  const slots = new Map<string, SlotInEffect>();
  const tests = new Map<string, Key | undefined>();
  for (const input of d.inputs.values()) {
    const held = given.get(input.id);
    if (input.slot) {
      const value = held?.value as JsonObject | undefined;
      const candidate = value && candidateOf(library, value);
      const slot = candidate ? { value: value!, candidate, top: input.id, key: held!.key, at: "", pointer: "" } : defaultSlot(library, input, "", true);
      if (slot) slots.set(input.id, slot);
    } else {
      const value = held ? (held.value as Value) : input.default;
      if (value !== undefined) values.set(input.id, typeof value === "number" ? value + 0 : value);
    }
  }
  for (const id of tested) if (values.has(id)) tests.set(id, given.get(id)?.key);
  return { definition: d, values, slots, tests };
}

/** The nodes of step 4, which can stop the instance ahead of the errors of its slot values. */
function graphOf(library: Library, instance: Instance): Graph {
  return new Graph(library, instance.definition, instance.slots);
}

// Cases without nodes

/** A typed literal to its stored form, with the code of what is wrong with it. */
function typed(library: Library, value: Json, type: Type, input: Input, d: Definition, fault: Fault, pointer = ""): Json | undefined {
  const units = typeof input.declared === "string" ? INPUT_UNITS[input.declared] : undefined;
  let failed = false;
  // A flex case may write a material as its bare URI.
  const literal = type.k === "material" && typeof value === "string" ? object({ uri: value }) : value;
  const read = readLiteral(literal, type, { enums: d.scope.enums, units }, () => void (failed = true));
  if (type.k === "enum" && failed) {
    const literal = isObject(value) ? literalObject(value, ALL_KINDS) : undefined;
    const known = literal?.kind === "enum" && !literal.fault && (value as JsonObject).enum === type.name;
    return void fault(pointer, known ? "enumMember" : "valueType");
  }
  if (failed || read === undefined) return void fault(pointer, "valueType");
  if (type.k === "string" && !isNfc(read as string)) return void fault(pointer, "notNfc");
  if (type.k !== "slot") return read as Json;
  const slot = read as JsonObject;
  const made = object({ definition: slot.definition!, digest: slot.digest! });
  if (!isObject(slot.values)) return made;
  const found = library.definition(String(slot.definition), String(slot.digest));
  if ("code" in found) return slot;
  const values = object();
  for (const id of names(slot.values)) {
    const inner = found.definition.inputs.get(id);
    const at = `${pointer}/values${step(id)}`;
    const stored = inner ? typed(library, slot.values[id]!, inner.type, inner, found.definition, fault, at) : slot.values[id]!;
    if (stored !== undefined) values[id] = stored;
  }
  made.values = values;
  return made;
}

/** Typed values given by input id, as a flex case or beside a row gives them, in stored form. */
function typedValues(library: Library, d: Definition, given: JsonObject, report: (diagnostic: Diagnostic) => void): Map<string, { value: Json; key: Key }> {
  const made = new Map<string, { value: Json; key: Key }>();
  for (const id of names(given)) {
    const input = d.inputs.get(id);
    const key = { attribute: id };
    const fault: Fault = (pointer, code, kind = "validation") => report({ kind, code, ...key, ...(pointer ? { pointer } : {}) });
    if (!input) {
      fault("", "undeclaredKey");
      continue;
    }
    const value = typed(library, given[id]!, input.type, input, d, fault);
    if (value === undefined) continue;
    made.set(id, { value, key });
    if (input.slot) carrier(library, value as JsonObject, slotDemands(d, id), fault);
  }
  return made;
}

function finish(library: Library, d: Definition, given: ReadonlyMap<string, { value: Json; key: Key }>, tested: Iterable<string>, diagnostics: Diagnostic[]): Resolution {
  const instance = settled(library, d, given, tested);
  const graph = graphOf(library, instance);
  if (graph.over || diagnostics.length === 0) return { instance, graph };
  return { diagnostics };
}

/** A flex case: every value as an occurrence's own, whatever its scope. */
export function resolveFlex(library: Library, d: Definition, values: JsonObject): Resolution {
  const diagnostics: Diagnostic[] = [];
  const given = typedValues(library, d, values, (one) => diagnostics.push(one));
  const resolution = finish(library, d, given, given.keys(), diagnostics);
  // No node holds a value here, so a value test names none.
  if ("instance" in resolution) for (const id of given.keys()) if (resolution.instance.tests.has(id)) resolution.instance.tests.set(id, undefined);
  return resolution;
}

/** Values already resolved and in stored form, as file vectors and hash vectors give them. */
export function resolveStored(library: Library, d: Definition, values: JsonObject): Resolution {
  const given = new Map<string, { value: Json; key: Key }>();
  const diagnostics: Diagnostic[] = [];
  for (const id of names(values)) {
    const input = d.inputs.get(id);
    const key = { attribute: id };
    const value = values[id]!;
    if (value === null) continue;
    const uri = input?.type.k === "material" && isObject(value) && typeof value.uri === "string";
    const code = input ? (uri ? undefined : storedFault(value, input, d)) : "undeclaredKey";
    if (code) {
      diagnostics.push({ kind: "validation", code, ...key });
      continue;
    }
    given.set(id, { value, key });
    if (input!.slot) carrier(library, value as JsonObject, slotDemands(d, id), (pointer, found, kind = "validation") => diagnostics.push({ kind, code: found, ...key, ...(pointer ? { pointer } : {}) }));
  }
  return finish(library, d, given, given.keys(), diagnostics);
}

// Nodes

interface Composed {
  /** Each attribute with the node that holds it as its own. */
  held: Map<string, { value: Json; node: string }>;
  /** The keys two edges supply. */
  conflicts: Set<string>;
  /** What edges supply, also where the node has its own. */
  inherited: Map<string, { value: Json; node: string }>;
}

/** The composition of an occurrence over its `inherits` edges. */
export class Composition {
  private readonly nodes: ReadonlyMap<string, FileNode>;
  private readonly made = new Map<string, Composed>();
  constructor(nodes: ReadonlyMap<string, FileNode>) {
    this.nodes = nodes;
  }

  edges(path: string): [string, string][] {
    const inherits = this.nodes.get(path)?.inherits ?? {};
    return names(inherits).map((name) => [name, inherits[name]!]);
  }

  /** The nodes reached within the limit, and whether an edge goes past it. */
  reach(path: string): { nodes: Set<string>; missing: Set<string>; tooDeep: boolean } {
    const nodes = new Set([path]);
    const missing = new Set<string>();
    let level = new Set([path]);
    for (let depth = 0; level.size > 0; depth++) {
      const next = new Set<string>();
      for (const node of level) {
        for (const [, target] of this.edges(node)) {
          if (depth === LIMIT_INHERITS) return { nodes, missing, tooDeep: true };
          if (this.nodes.has(target)) {
            next.add(target);
            nodes.add(target);
          } else missing.add(node);
        }
      }
      level = next;
    }
    return { nodes, missing, tooDeep: false };
  }

  node(path: string): Composed {
    const known = this.made.get(path);
    if (known) return known;
    const inherited = new Map<string, { value: Json; node: string }>();
    const conflicts = new Set<string>();
    for (const [, target] of this.edges(path)) {
      for (const [key, held] of this.node(target).held) {
        if (inherited.has(key)) conflicts.add(key);
        else inherited.set(key, held);
      }
    }
    for (const key of conflicts) inherited.delete(key);
    const held = new Map(inherited);
    const own = this.nodes.get(path)!.attributes;
    for (const key of names(own)) held.set(key, { value: own[key]!, node: path });
    const made = { held, conflicts, inherited };
    this.made.set(path, made);
    return made;
  }
}

/** What later checks of an occurrence read: its definition's keys and its composition. */
export interface Occurrence {
  path: string;
  type: string | undefined;
  composition: Composition;
}

/** Resolves an occurrence among the nodes of a file. */
export function resolveOccurrence(library: Library, nodes: ReadonlyMap<string, FileNode>, path: string): Resolution {
  const composition = new Composition(nodes);
  const own = nodes.get(path)!.attributes;
  const reach = composition.reach(path);
  const holds = (test: (key: string) => boolean) => [...reach.nodes].some((node) => names(nodes.get(node)!.attributes).some(test));
  if (reach.tooDeep || reach.missing.size > 0) {
    if (!holds((key) => key.startsWith("ifcxparam::"))) return { outside: true };
  } else if (!holds((key) => key === REF)) return { outside: true };
  if (reach.tooDeep) return { diagnostics: [{ kind: "validation", code: "limitInherits", node: path }] };
  const stops: Diagnostic[] = [...reach.missing].map((node) => ({ kind: "validation", code: "inheritsMissing", node }));
  const typeEdges = composition.edges(path).filter(([name]) => name.endsWith("Type"));
  if (typeEdges.length > 1) stops.push({ kind: "validation", code: "typeAmbiguous", node: path });
  if (stops.length > 0) return { diagnostics: stops };

  const diagnostics: Diagnostic[] = [];
  const marked = new Map<string, Diagnostic>();
  const mark = (node: string, attribute: string, code: string, more: Partial<Diagnostic> = {}): void => {
    const id = JSON.stringify([node, attribute]);
    if (!more.path && !more.pointer) {
      if (marked.has(id)) return;
    }
    const made: Diagnostic = { kind: "validation", code, node, attribute, ...more };
    if (!marked.has(id)) marked.set(id, made);
    diagnostics.push(made);
  };
  const isMarked = (node: string | undefined, attribute: string) => node !== undefined && marked.has(JSON.stringify([node, attribute]));

  const whole = composition.node(path);
  for (const node of reach.nodes) if (composition.node(node).conflicts.has(REF)) mark(node, REF, "inheritsConflict");
  const pinned = whole.held.get(REF);
  if (!pinned || !isPinObject(pinned.value)) {
    if (pinned) mark(pinned.node, REF, "valueType");
    return { diagnostics };
  }
  const found = library.definition(String(pinned.value.definition), String(pinned.value.digest));
  if ("code" in found) return { diagnostics: [{ kind: "load", code: found.code, node: pinned.node, attribute: REF }] };
  const d = found.definition;
  const prefix = definitionKey(d.id);
  const valueKey = (input: Input) => `ifcxparam::${input.slot ? "slot" : "value"}::${prefix}::${input.id}`;
  const parse = (key: string): { family: string; id: string } | undefined => {
    for (const family of ["value", "slot"]) {
      const start = `ifcxparam::${family}::${prefix}::`;
      if (key.startsWith(start)) return { family, id: key.slice(start.length) };
    }
    return undefined;
  };
  const resolved = (key: string) => key === ROW || key === CATALOG || parse(key) !== undefined;
  for (const node of reach.nodes) for (const key of composition.node(node).conflicts) if (resolved(key)) mark(node, key, "inheritsConflict");

  const type = typeEdges[0]?.[1];
  const typed = type === undefined ? undefined : composition.node(type);
  const removed = (input: Input) =>
    (whole.conflicts.has(valueKey(input)) && (!typed || typed.held.has(valueKey(input)))) || (type !== undefined && [...composition.reach(type).nodes].some((node) => composition.node(node).conflicts.has(valueKey(input))));

  // Stored values
  const check = (key: string, value: Json, node: string): void => {
    if (key === ROW && typeof value !== "string") mark(node, key, "valueType");
    else if (key === CATALOG && !isCatalog(value)) mark(node, key, "valueType");
    else if (key === REF && !isPinObject(value)) mark(node, key, "valueType");
    const named = parse(key);
    if (!named) return;
    const input = d.inputs.get(named.id);
    if (!input || (input.slot !== undefined) !== (named.family === "slot")) return mark(node, key, "undeclaredKey");
    const code = storedFault(value, input, d);
    if (code) mark(node, key, code);
  };
  if (typed) for (const [key, held] of typed.held) check(key, held.value, held.node);
  for (const key of names(own)) {
    check(key, own[key]!, path);
    if (!typed || isMarked(path, key)) continue;
    const input = d.inputs.get(parse(key)?.id ?? "");
    const typeRef = typed.held.get(REF);
    if ((input && !input.instance) || key === ROW || key === CATALOG) mark(path, key, "typeOverride");
    else if (key === REF && typeRef && isPinObject(typeRef.value) && !equalJson(typeRef.value, own[key])) mark(path, key, "typeOverride");
  }
  const typeName = typed?.held.get(TYPE_NAME);

  // The package a type node pins is loaded before anything that reads it.
  const catalog = typed?.held.get(CATALOG);
  let pack: LoadedTable | undefined;
  const pin = catalog && !isMarked(catalog.node, CATALOG) && !whole.conflicts.has(CATALOG) && has(catalog.value as JsonObject, "package") ? (catalog.value as JsonObject) : undefined;
  if (pin) {
    const read = catalogPackage(library, d, pin);
    if ("faults" in read) return { diagnostics: read.faults.map((fault) => ({ ...fault, node: catalog!.node, attribute: CATALOG })) };
    pack = read.table;
  }

  // Which key each input reads.
  const given = new Map<string, { value: Json; key: Key }>();
  const ownIds: string[] = [];
  for (const input of d.inputs.values()) {
    const key = valueKey(input);
    const mine = has(own, key) ? { value: own[key]!, node: path } : undefined;
    const source = typed ? (input.instance && mine ? mine : whole.conflicts.has(key) ? undefined : typed.held.get(key)) : mine;
    if (source && !isMarked(source.node, key)) given.set(input.id, { value: source.value, key: { node: source.node, attribute: key } });
    if (mine && source === mine) ownIds.push(input.id);
    if (input.type.k === "material" && !removed(input)) {
      const missing = typed && !input.instance ? !typed.held.has(key) : !source;
      if (missing) mark(typed && !input.instance ? type! : path, key, "missingMaterial");
    }
  }

  // The carrier checks of every slot value, one that an own key overrides included.
  const slotsOf = [...(typed ? [...typed.held].map(([key, held]) => ({ key, ...held })) : []), ...names(own).map((key) => ({ key, value: own[key]!, node: path }))];
  for (const { key, value, node } of slotsOf) {
    const named = parse(key);
    if (named?.family !== "slot" || isMarked(node, key) || !d.inputs.get(named.id)?.slot) continue;
    const faults: Diagnostic[] = [];
    carrier(library, value as JsonObject, slotDemands(d, named.id), (pointer, code, kind = "validation") =>
      faults.push({ kind, code, node, attribute: key, ...(pointer ? { pointer } : {}) }));
    for (const fault of faults) diagnostics.push(fault);
    if (faults[0]) marked.set(JSON.stringify([node, key]), faults[0]);
  }

  // Rows
  const rowHeld = typed?.held.get(ROW);
  const rowUsable = rowHeld !== undefined && !isMarked(rowHeld.node, ROW) && !whole.conflicts.has(ROW);
  const catalogUsable = !(catalog && isMarked(catalog.node, CATALOG)) && !whole.conflicts.has(CATALOG) && !(type !== undefined && typed!.conflicts.has(CATALOG));
  const needsPin = d.catalog !== undefined && !pack;
  if (needsPin && catalogUsable) mark(type === undefined ? path : (catalog?.node ?? type), CATALOG, "catalogMissing");
  const tables = new Map<string, LoadedTable>();
  for (const [name, table] of d.tables) {
    if (name === d.catalog) {
      if (pack) tables.set(name, { ...pack, mustMatchRow: table.mustMatchRow });
    } else if (!table.package) tables.set(name, table);
  }
  if (pack && d.catalog === undefined) tables.set("", pack);
  let named: { name: string; table: LoadedTable; row: string } | undefined;
  let stopTables = false;
  if (rowUsable && !needsPin) {
    const row = rowHeld.value as string;
    const among = [...tables].filter(([name, table]) => (pack ? name === (d.catalog ?? "") : true) && has(table.source, row));
    if (among.length !== 1) {
      mark(rowHeld.node, ROW, among.length === 0 ? "rowUnknown" : "rowAmbiguous");
      stopTables = true;
    } else named = { name: among[0]![0], table: among[0]![1], row };
  }
  const keyOf = (id: string) => valueKey(d.inputs.get(id)!);
  const typeHeld = (id: string) => typed?.held.get(keyOf(id));
  if (named?.table.mustMatchRow) {
    const cells = comparedCells(named.table, d).get(named.row)!;
    for (const id of named.table.compared) {
      const held = typeHeld(id);
      if (removed(d.inputs.get(id)!) || (held && isMarked(held.node, keyOf(id)))) continue;
      if ((held?.value as Value | undefined) === cells.get(id)) continue;
      mark(held?.node ?? type!, keyOf(id), "rowMismatch");
      stopTables = true;
    }
  }
  const conflictOfRow = (id: string) => whole.conflicts.has(keyOf(id));
  if (typed) {
    for (const input of d.inputs.values()) {
      const held = typed.held.get(valueKey(input));
      if (input.slot || !held || isMarked(held.node, valueKey(input))) continue;
      const code = testValue(held.value as Value, input.constraint);
      if (code) mark(held.node, valueKey(input), code);
    }
  }

  // Tables that check themselves
  const typeValues = new Map<string, Value>();
  const occurrenceValues = new Map<string, Value>();
  for (const input of d.inputs.values()) {
    if (input.slot || input.type.k === "material") continue;
    const held = typeHeld(input.id);
    const typeValue = held && !isMarked(held.node, valueKey(input)) ? (held.value as Value) : input.default;
    if (typeValue !== undefined) typeValues.set(input.id, typeValue);
    const value = given.has(input.id) ? (given.get(input.id)!.value as Value) : input.default;
    if (value !== undefined) occurrenceValues.set(input.id, value);
  }
  let otherRow: { path: string; row: string } | undefined;
  let typeMismatch = false;
  let mismatch = false;
  const unmatched = (table: LoadedTable, name: string, node: string, attributes: JsonObject): void => {
    const held = table.compared.find((id) => has(attributes, keyOf(id)));
    mark(node, held === undefined ? REF : keyOf(held), "rowNoMatch", { path: `#/tables${step(name)}` });
  };
  const inOrder = [...tables].sort(([a], [b]) => (a === named?.name ? -1 : b === named?.name ? 1 : byCodeUnit(a, b)));
  const before = new Map(marked);
  const wasMarked = (node: string | undefined, key: string) => node !== undefined && before.has(JSON.stringify([node, key]));
  if (!stopTables) {
    for (const [name, table] of inOrder) {
      if (table.compared.length === 0 || mismatch) continue;
      const open = typed ? table.compared.filter((id) => d.inputs.get(id)!.instance && !typeValues.has(id)) : [];
      const typeFaulty = typed !== undefined && table.compared.some((id) => wasMarked(typeHeld(id)?.node, keyOf(id)) || wasMarked(type, keyOf(id)) || conflictOfRow(id));
      const isNamed = named?.name === name;
      const against = (values: Map<string, Value>, allowed: readonly string[], holder: (id: string) => string): string | undefined => {
        const cells = comparedCells(table, d).get(named!.row)!;
        const differ = table.compared.filter((id) => cells.get(id) !== values.get(id));
        if (differ.length === 0) return undefined;
        const row = matchingRow(table, d, values);
        if (row === undefined) return "none";
        const wrong = differ.filter((id) => !allowed.includes(id));
        for (const id of wrong) mark(holder(id), keyOf(id), "rowMismatch");
        if (wrong.length > 0) mismatch = true;
        else otherRow = { path: `#/tables${step(name)}`, row };
        return undefined;
      };
      if (typed && open.length === 0 && !typeFaulty) {
        const result = isNamed ? against(typeValues, [], (id) => typeHeld(id)?.node ?? type!) : matchingRow(table, d, typeValues) === undefined ? "none" : undefined;
        if (result === "none") {
          unmatched(table, name, type!, nodes.get(type!)!.attributes);
          typeMismatch = true;
        }
      }
      const holdsOwn = table.compared.some((id) => has(own, keyOf(id)));
      if (typed && !holdsOwn && open.length === 0) continue;
      if (typeFaulty || mismatch) continue;
      if (table.compared.some((id) => wasMarked(path, keyOf(id)))) continue;
      if (table.compared.some((id) => ownIds.includes(id) && testValue(given.get(id)!.value as Value, d.inputs.get(id)!.constraint))) continue;
      const result = isNamed
        ? against(occurrenceValues, open, (id) => (has(own, keyOf(id)) ? path : (typeHeld(id)?.node ?? type!)))
        : matchingRow(table, d, occurrenceValues) === undefined ? "none" : undefined;
      if (result === "none") unmatched(table, name, path, own);
    }
  }

  // Catalog fields of a row
  if (typed && type !== undefined) {
    const rowBad = (rowHeld && isMarked(rowHeld.node, ROW)) || whole.conflicts.has(ROW) || typed.conflicts.has(ROW);
    const skip = rowBad || !catalogUsable || needsPin || mismatch || stopTables || (catalog && isMarked(catalog.node, CATALOG));
    if (!skip) {
      const nodeOf = (key: string) => typed.held.get(key)?.node ?? type;
      let differs = false;
      if (named && !typed.conflicts.has(TYPE_NAME)) {
        if (typeName?.value !== named.row) {
          mark(nodeOf(TYPE_NAME), TYPE_NAME, "catalogField");
          differs = typeName !== undefined;
        }
      }
      if (!differs) {
        if (named) {
          for (const [key, value] of propertyCells(named.table, named.row, d)) {
            const held = typed.held.get(key);
            if (!same(held?.value, value)) mark(nodeOf(key), key, "catalogField");
          }
        }
        const stored = isObject(catalog?.value as Json) ? (catalog!.value as JsonObject) : object();
        const fields = named ? catalogFields(named.table, named.row) : object();
        for (const member of [...ROLE_MEMBERS].sort(byCodeUnit)) {
          if (!same(has(stored, member) ? stored[member] : undefined, fields[member])) mark(catalog?.node ?? type, CATALOG, "catalogField", { pointer: step(member) });
        }
        const inputs = pack && isObject(pack.package!.doc.accessories) ? pack.package!.doc.accessories : object();
        const selecting = names(inputs).map((id) => String((inputs[id] as JsonObject).input));
        const faulty = selecting.some((id) => d.inputs.has(id) && (wasMarked(typeHeld(id)?.node, keyOf(id)) || conflictOfRow(id)));
        if (!typeMismatch && !faulty) {
          const offered = named ? accessories(named.table, named.row, typeValues) : { chosen: undefined, refused: [] };
          for (const id of offered.refused) mark(typeHeld(id)?.node ?? type, keyOf(id), "accessoryNotOffered");
          if (offered.refused.length === 0 && !same(has(stored, "accessories") ? stored.accessories : undefined, offered.chosen)) {
            mark(catalog?.node ?? type, CATALOG, "catalogField", { pointer: "/accessories" });
          }
        }
      }
    }
    if (typeName && !isMarked(typeName.node, TYPE_NAME)) {
      const others = composition.edges(path).filter(([, target]) => target !== type).map(([, target]) => composition.node(target).held.get(TYPE_NAME));
      if (others.some((other) => other && !equalJson(other.value, typeName.value))) mark(path, TYPE_NAME, "inheritsConflict");
      else if (has(own, TYPE_NAME) && !equalJson(own[TYPE_NAME], typeName.value)) mark(path, TYPE_NAME, "typeOverride");
    }
  }

  const resolution = finish(library, d, given, ownIds, diagnostics);
  if ("instance" in resolution) {
    resolution.occurrence = { path, type, composition };
    if (otherRow && diagnostics.length === 0) resolution.otherRow = otherRow;
  }
  return resolution;
}

const same = (a: Json | undefined, b: Json | undefined): boolean =>
  a === undefined || b === undefined ? a === b : canonical(a) === canonical(b);

/** The package a type node pins, as the definition's catalog table. */
export function catalogPackage(library: Library, d: Definition, pin: JsonObject): { table: LoadedTable } | { faults: Diagnostic[] } {
  const doc = library.options.packages?.get(String(pin.package));
  if (!doc || digest(doc) !== pin.digest) {
    return { faults: [{ kind: "load", code: elsewhere(library.options.packages, String(pin.digest)) ? "pinMismatch" : "unresolved" }] };
  }
  if (`${doc.id}@${doc.version}` !== pin.package) return { faults: [{ kind: "load", code: "pinMismatch" }] };
  const loaded = loadPackage(doc);
  const found = loaded.faults.length > 0 ? loaded.faults : packageForDefinition(loaded, d);
  if (found.length > 0) return { faults: found.map(({ code, path }) => ({ kind: "load", code, path: "#" + path })) };
  const columns = doc.columns as JsonObject;
  const compared = names(columns).filter((name) => {
    const input = d.inputs.get(name);
    return (columns[name] as JsonObject).role === "input" && input && input.type.k !== "material" && !input.slot;
  });
  return {
    table: {
      ...readTable(doc, d.scope.enums, () => {}), package: { definition: String(pin.package), digest: String(pin.digest), doc },
      mustMatchRow: false, source: doc.rows as JsonObject, columns, compared,
    },
  };
}

const ROLE_MEMBERS: readonly string[] = ["articleNumber", "gtin", "gln", "status", "successor", "validFrom", "validTo", "text"];
const memberOf = (role: string): string => (role === "article" ? "articleNumber" : role);

/** The catalog members a row gives its product, or one of its accessories. */
function roleCells(table: LoadedTable, row: string, accessory: string | undefined): JsonObject {
  const made = object();
  const cells = table.source[row] as JsonObject;
  for (const name of names(table.columns)) {
    const column = table.columns[name] as JsonObject;
    const member = memberOf(String(column.role));
    if (!ROLE_MEMBERS.includes(member) || (column.accessory as string | undefined) !== accessory) continue;
    const cell = has(cells, name) ? cells[name]! : null;
    if (cell !== null) made[member] = cell;
  }
  return made;
}
const catalogFields = (table: LoadedTable, row: string): JsonObject => roleCells(table, row, undefined);

/** The accessories the values select, or the inputs that select one the row does not offer. */
function accessories(table: LoadedTable, row: string, values: ReadonlyMap<string, Value>): { chosen: JsonObject | undefined; refused: string[] } {
  const declared = table.package && isObject(table.package.doc.accessories) ? table.package.doc.accessories : object();
  const chosen = object();
  const refused = new Set<string>();
  for (const id of names(declared)) {
    const input = String((declared[id] as JsonObject).input);
    if (values.get(input) !== true) continue;
    const cells = roleCells(table, row, id);
    if (has(cells, "articleNumber")) chosen[id] = cells;
    else refused.add(input);
  }
  return { chosen: names(chosen).length > 0 ? chosen : undefined, refused: [...refused] };
}

/** Each `property` column's target with its cell in stored form, nothing for an empty one. */
function propertyCells(table: LoadedTable, row: string, _d: Definition): [string, Json | undefined][] {
  const cells = table.rows.find((one) => one.id === row)!.cells;
  return names(table.columns).flatMap((name): [string, Json | undefined][] => {
    const column = table.columns[name] as JsonObject;
    return column.role === "property" ? [[String(column.property), (cells.get(name) ?? undefined) as Json | undefined]] : [];
  });
}

// Writing a type node from a row

export type Written = { attributes: JsonObject; values: JsonObject } | { diagnostics: Diagnostic[] };

/** Steps 1 to 5 of expanding a row into a type node (docs/spec-sketch.md, Expanding a type node). */
export function expandRow(library: Library, d: Definition, digestOf: string, row: JsonObject): Written {
  const diagnostics: Diagnostic[] = [];
  const report = (code: string, attribute: string, more: Partial<Diagnostic> = {}) =>
    void diagnostics.push({ kind: "validation", code, attribute, ...more });
  let pack: LoadedTable | undefined;
  if (has(row, "package")) {
    const read = catalogPackage(library, d, row);
    if ("faults" in read) return { diagnostics: read.faults.map((fault) => ({ ...fault, attribute: CATALOG })) };
    pack = { ...read.table, mustMatchRow: d.catalog !== undefined && d.tables.get(d.catalog)!.mustMatchRow };
  } else if (d.catalog !== undefined) {
    report("catalogMissing", CATALOG);
    return { diagnostics };
  }
  const tables = new Map([...d.tables].filter(([name, table]) => name !== d.catalog && !table.package));
  const id = String(row.id);
  const searched: [string, LoadedTable][] = pack ? [[d.catalog!, pack]] : [...tables];
  const among = searched.filter(([, table]) => has(table.source, id));
  if (among.length !== 1) {
    report(among.length === 0 ? "rowUnknown" : "rowAmbiguous", ROW);
    return { diagnostics };
  }
  for (const member of ["manufacturer", "uri"]) if (!has(d.doc, member)) report("catalogField", CATALOG, { pointer: step(member) });
  const [name, table] = among[0]!;
  if (pack) tables.set(d.catalog!, pack);

  const beside = typedValues(library, d, isObject(row.values) ? row.values : object(), (one) => diagnostics.push(one));
  const given = new Map<string, { value: Json; key: Key }>();
  for (const column of names(table.columns)) {
    if ((table.columns[column] as JsonObject).role !== "input") continue;
    const cell = (table.source[id] as JsonObject)[column] ?? null;
    const input = d.inputs.get(column)!;
    if (cell === null || (!input.instance && isObject(row.values) && has(row.values, column))) continue;
    if (input.slot && has(cell as JsonObject, "values") && !library.options.definitions?.has(String((cell as JsonObject).definition))) {
      diagnostics.push({ kind: "load", code: "unresolved", attribute: column });
      continue;
    }
    for (const [key, held] of typedValues(library, d, object({ [column]: cell }), (one) => {
      if (one.code !== "unresolved") diagnostics.push(one);
    })) given.set(key, held);
  }
  // A value beside the row goes over the cell on the type node; one of an instance-scoped input is an occurrence's.
  const onType = new Map(given);
  for (const [key, held] of beside) {
    given.set(key, held);
    if (!d.inputs.get(key)!.instance) onType.set(key, held);
  }
  const faulty = new Set(diagnostics.map((one) => one.attribute));
  for (const [key, held] of given) {
    const input = d.inputs.get(key)!;
    const code = input.slot || faulty.has(key) ? undefined : testValue(held.value as Value, input.constraint);
    if (code) {
      report(code, key);
      faulty.add(key);
    }
  }
  const values = new Map<string, Value>();
  for (const input of d.inputs.values()) {
    if (input.slot || input.type.k === "material") continue;
    const value = given.has(input.id) ? (given.get(input.id)!.value as Value) : input.default;
    if (value !== undefined) values.set(input.id, value);
  }
  let matched = true;
  if (table.mustMatchRow) {
    const cells = comparedCells(table, d).get(id)!;
    for (const one of table.compared) {
      if (faulty.has(one) || (onType.get(one)?.value as Value | undefined) === cells.get(one)) continue;
      report("rowMismatch", one);
      matched = false;
    }
  }
  if (matched) {
    for (const [other, checked] of [...tables].sort(([a], [b]) => (a === name ? -1 : b === name ? 1 : byCodeUnit(a, b)))) {
      if (checked.compared.length === 0 || checked.compared.some((one) => faulty.has(one))) continue;
      const instanceIds = checked.compared.filter((one) => d.inputs.get(one)!.instance);
      if (instanceIds.some((one) => !values.has(one)) && !instanceIds.some((one) => beside.has(one))) continue;
      const found = matchingRow(checked, d, values);
      if (found === undefined) {
        const held = checked.compared.find((one) => beside.has(one)) ?? checked.compared.find((one) => given.has(one));
        report("rowNoMatch", held ?? REF, { path: `#/tables${step(other)}` });
        matched = false;
      } else if (other === name) {
        const cells = comparedCells(checked, d).get(id)!;
        const differ = checked.compared.filter((one) => cells.get(one) !== values.get(one));
        for (const one of differ) report("rowMismatch", one);
        if (differ.length > 0) {
          matched = false;
          break;
        }
      }
    }
  }
  const chosen = accessories(table, id, values);
  if (matched) for (const input of chosen.refused) if (!faulty.has(input)) report("accessoryNotOffered", input);
  if (diagnostics.length > 0) return { diagnostics };

  const attributes = object({ [REF]: object({ definition: d.pin, digest: digestOf }), [ROW]: id, [TYPE_NAME]: id });
  const stated = object();
  for (const [key, { value }] of given) stated[key] = value;
  for (const [key, { value }] of onType) {
    const input = d.inputs.get(key)!;
    if (input.type.k === "material" && !has(value as JsonObject, "ref")) continue;
    attributes[`ifcxparam::${input.slot ? "slot" : "value"}::${definitionKey(d.id)}::${key}`] = value;
  }
  const catalog = catalogFields(table, id);
  catalog.manufacturer = d.doc.manufacturer!;
  catalog.uri = d.doc.uri!;
  if (has(d.doc, "disclaimer")) catalog.disclaimer = d.doc.disclaimer!;
  if (pack) {
    catalog.package = row.package!;
    catalog.digest = row.digest!;
  }
  if (chosen.chosen) catalog.accessories = chosen.chosen;
  attributes[CATALOG] = catalog;
  if (has(d.doc, "classification")) attributes["ifcxparam::classification"] = d.doc.classification!;
  for (const [key, value] of propertyCells(table, id, d)) if (value !== undefined) attributes[key] = value;
  return { attributes, values: stated };
}

// Materials and generated children

/** The stored materials whose node is not there, each once on the node that holds its key. */
export function missingMaterials(nodes: ReadonlyMap<string, FileNode>): { node: string; attribute: string; pointer?: string; material: string }[] {
  const found: { node: string; attribute: string; pointer?: string; material: string }[] = [];
  for (const [node, { attributes }] of nodes) {
    for (const attribute of names(attributes)) {
      const family = /^ifcxparam::(value|slot)::/.exec(attribute)?.[1];
      if (!family) continue;
      const visit = (value: Json, pointer: string): void => {
        if (isObject(value) && names(value).length === 1 && typeof value.ref === "string") {
          if (!nodes.has(value.ref)) found.push({ node, attribute, ...(pointer ? { pointer } : {}), material: value.ref });
        } else if (isSlotLiteral(value) && isObject(value.values)) {
          for (const id of names(value.values)) visit(value.values[id]!, `${pointer}/values${step(id)}`);
        }
      };
      visit(attributes[attribute]!, "");
    }
  }
  return found;
}

export { isId };
