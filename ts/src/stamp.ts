// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// The stamp of an evaluated body and the check of stored generated children (spec/hashes-records.md,
// Stamp and Body key; spec/value-resolution.md, Generated children).

import { everyOp, isSlotLiteral } from "./bounds.ts";
import { valuesForm, type Body } from "./evaluate.ts";
import { digest } from "./hash.ts";
import { byCodeUnit, canonical, has, isObject, names, object, type Json, type JsonObject } from "./json.ts";
import type { Library } from "./load.ts";
import type { Definition, Expr, Op } from "./model.ts";
import { definitionKey, evaluationProjection, packageProjection } from "./projection.ts";
import { REF, type FileNode } from "./resolve.ts";
import { nestedSlot, type SlotInEffect } from "./slots.ts";

const evaluated = new WeakMap<JsonObject, string>();
/** The evaluation digest of a definition or package. */
export function evaluationDigest(doc: JsonObject): string {
  let known = evaluated.get(doc);
  if (known === undefined) {
    known = digest(doc.kind === "package" ? packageProjection(doc) : evaluationProjection(doc));
    evaluated.set(doc, known);
  }
  return known;
}

/** Every expression of an op and of what it holds, its profile included. */
function* expressions(ops: readonly Op[]): Generator<Expr> {
  for (const op of everyOp(ops)) {
    for (const one of op.profile ? [op, op.profile] : [op]) {
      const frame = one.at;
      for (const expr of [one.when, one.key, frame?.origin, frame?.axis, frame?.refDirection, ...one.members.values(), ...one.values.values()]) if (expr) yield expr;
    }
  }
}

/** The names some expressions read, closed over derived values. */
function closure(d: Definition, exprs: Iterable<Expr>, more: Iterable<string> = []): Set<string> {
  const found = new Set<string>(more);
  const visit = (names: ReadonlySet<string>): void => {
    for (const name of names) {
      if (found.has(name)) continue;
      found.add(name);
      const derived = d.derived.get(name);
      if (derived) visit(derived.reads);
    }
  };
  for (const expr of exprs) visit(expr.reads);
  return found;
}

function namesHandedness(d: Definition): boolean {
  const text = canonical(d.doc);
  return text.includes('{"args":["handedness"],"op":"ref"}');
}

const keyed = <T>(map: ReadonlyMap<string, T>, value: (item: T) => Json): JsonObject => {
  const made = object();
  for (const [key, item] of map) made[key] = value(item);
  return made;
};

/** `context` of a body: `handedness` where an expression names it, and always for a generated child. */
function contextOf(body: Body, named: boolean): JsonObject {
  return named || body.steps.length > 0 ? object({ handedness: "normal" }) : object();
}

export function sourcePreimage(body: Body, more: JsonObject = object()): JsonObject {
  const d = body.root.definition;
  return object({
    v: "ifcx-param-source/1",
    language: d.doc.language!,
    definition: evaluationDigest(d.doc),
    uses: keyed(body.uses, (one) => evaluationDigest(one.doc)),
    packages: keyed(body.packages, (table) => evaluationDigest(table.package!.doc)),
    bakeProfile: object({ representations: [...body.profile] }),
    values: valuesForm(body.root),
    context: contextOf(body, namesHandedness(d)),
    cuts: [],
    ...more,
  });
}

export function dependencies(body: Body): JsonObject {
  const made = object({
    definition: digest(body.root.definition.doc),
    uses: keyed(body.uses, (one) => digest(one.doc)),
    packages: keyed(body.packages, (table) => digest(table.package!.doc)),
  });
  if (body.meshes.size > 0) made.meshes = [...body.meshes].sort(byCodeUnit);
  return made;
}

/** The body key's preimage of one representation identifier. */
export function bodyPreimage(library: Library, body: Body, identifier: string): JsonObject {
  const d = body.root.definition;
  const entries = d.entries.filter((entry) => entry.identifier === identifier);
  const envelopes = identifier === "Clearance" ? d.envelopes.map((envelope) => envelope.op) : [];
  const ops = [...entries.flatMap((entry) => entry.ops), ...envelopes];
  const held = [...everyOp(ops)];
  const inputs = held.flatMap((op) => [...(op.material ? [op.material.input] : []), ...(op.slot !== undefined && !op.shared ? [op.slot] : [])]);
  const reads = closure(d, [...expressions(ops), ...entries.flatMap((entry) => (entry.when ? [entry.when] : []))], inputs);
  const ids = new Set(held.filter((op) => op.kind === "use").map((op) => op.id!));
  const first = (key: string) => key.split(/[/:]/, 1)[0]!;
  const full = sourcePreimage(body);
  const pick = (value: Json, keep: (key: string) => boolean): JsonObject => {
    const made = object();
    for (const name of names(value as JsonObject)) if (keep(name)) made[name] = (value as JsonObject)[name]!;
    return made;
  };
  const made = object({
    v: "ifcx-param-body/1",
    language: full.language!,
    definition: full.definition!,
    uses: pick(full.uses!, (site) => ids.has(first(site))),
    packages: pick(full.packages!, (key) => (key.includes("/") ? ids.has(first(key)) : reads.has(key))),
    representation: identifier,
    values: pick(full.values!, (id) => reads.has(id)),
    context: contextOf(body, reads.has("handedness")),
    cuts: [],
  });
  const slots = object();
  const nested = (path: string, slot: SlotInEffect | undefined): void => {
    if (!slot) return;
    slots[path] = evaluationDigest(slot.candidate.doc);
    const values = isObject(slot.value.values) ? slot.value.values : object();
    for (const id of names(values)) if (isSlotLiteral(values[id])) nested(`${path}.${id}`, nestedSlot(library, slot, id));
  };
  const walk = (definition: Definition, slotOf: (id: string) => SlotInEffect | undefined, prefix: string): void => {
    for (const entry of definition.entries) {
      if (entry.identifier !== identifier) continue;
      for (const op of everyOp(entry.ops)) {
        if (op.kind !== "use" || op.shared) continue;
        if (op.slot !== undefined) nested(prefix + op.slot, slotOf(op.slot));
        else if (op.ref) {
          const inner = op.ref;
          for (const site of sitesOf(body, prefix, op)) {
            walk(inner, (id) => {
              const bound = op.values.get(id);
              if (bound) return slotOf([...bound.reads][0]!);
              const fallback = inner.inputs.get(id)?.default;
              const found = fallback === undefined ? undefined : library.definition(String((fallback as JsonObject).definition), String((fallback as JsonObject).digest));
              return found && "definition" in found ? { value: fallback as JsonObject, candidate: found.definition, top: undefined, key: undefined, at: "", pointer: "" } : undefined;
            }, `${site}/`);
          }
        }
      }
    }
  };
  walk(d, (id) => body.root.slots.get(id), "");
  if (names(slots).length > 0) made.slots = slots;
  return made;
}

/** The sites a use is expanded at below a prefix, or its id where no evaluation expands it. */
function sitesOf(body: Body, prefix: string, op: Op): string[] {
  const found = [...body.uses.keys()].filter((site) => {
    if (!site.startsWith(prefix)) return false;
    const rest = site.slice(prefix.length);
    return !rest.includes("/") && (rest === op.id || rest.startsWith(op.id + ":"));
  });
  return found.length > 0 ? found : [prefix + op.id!];
}

export interface ChildValue {
  kind: "validation";
  code: "childValue";
  node: string;
  attribute: string;
}

/** The stored keys of the generated children that differ from what their use sites resolve. */
export function childValues(body: Body, path: string, nodes: ReadonlyMap<string, FileNode>): ChildValue[] {
  return body.children.flatMap((child) => {
    const at = child.path(path);
    const node = nodes.get(at);
    return node ? [...compareChild(child, at, node, nodes), ...childValues(child, at, nodes)] : [];
  });
}

function compareChild(child: Body, at: string, node: FileNode, nodes: ReadonlyMap<string, FileNode>): ChildValue[] {
  const { definition, values, slots } = child.root;
  const fault = (attribute: string): ChildValue => ({ kind: "validation", code: "childValue", node: at, attribute });
  const own = node.attributes;
  const pin = has(own, REF) ? own[REF] : undefined;
  if (!isObject(pin) || pin.definition !== definition.pin) return [fault(REF)];
  const found: ChildValue[] = [];
  const prefix = definitionKey(definition.id);
  const known = new Set<string>();
  const sameMaterial = (stored: Json, value: JsonObject): boolean => {
    if (!isObject(stored) || names(stored).length !== 1 || typeof stored.ref !== "string") return false;
    if (typeof value.ref === "string") return stored.ref === value.ref;
    const material = nodes.get(stored.ref)?.attributes["bsi::ifc::material"];
    return isObject(material) && material.uri === value.uri;
  };
  for (const input of definition.inputs.values()) {
    const key = `ifcxparam::${input.slot ? "slot" : "value"}::${prefix}::${input.id}`;
    known.add(key);
    const wanted = input.slot ? slots.get(input.id)?.value : values.get(input.id);
    const stored = has(own, key) ? own[key]! : undefined;
    if (wanted === undefined || stored === undefined) {
      if (wanted !== stored) found.push(fault(key));
      continue;
    }
    let same: boolean;
    if (input.slot) same = sameSlot(stored, wanted as JsonObject);
    else if (input.type.k === "material") same = sameMaterial(stored, wanted as JsonObject);
    else same = stored === wanted;
    if (!same) found.push(fault(key));
  }
  for (const key of names(own)) {
    if (known.has(key)) continue;
    if (key.startsWith(`ifcxparam::value::${prefix}::`) || key.startsWith(`ifcxparam::slot::${prefix}::`)) found.push(fault(key));
  }
  return found;
}

/** Slot values compare whole, where an absent `values` is an empty one. */
function sameSlot(a: Json, b: JsonObject): boolean {
  const whole = (value: Json): Json => {
    if (!isSlotLiteral(value)) return value;
    const made = object();
    for (const name of names(value)) made[name] = value[name]!;
    const values = object();
    if (isObject(value.values)) for (const id of names(value.values)) values[id] = whole(value.values[id]!);
    made.values = has(value, "values") && !isObject(value.values) ? value.values! : values;
    return made;
  };
  return canonical(whole(a)) === canonical(whole(b));
}
