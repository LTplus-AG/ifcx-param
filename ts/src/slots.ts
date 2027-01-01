// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// Slot values in effect, and the nodes of step 4 (spec/limits.md, Nodes in step 4; spec/evaluation.md,
// Canonical order item 1).

import { everyOp, exceeded, isSlotLiteral, Recurrence, type BoundNode, type Totals } from "./bounds.ts";
import type { Value } from "./expression.ts";
import { canonical, isObject, names, object, type Json, type JsonObject } from "./json.ts";
import { readLiteral, step } from "./literal.ts";
import type { Library } from "./load.ts";
import type { Definition, Input, Op } from "./model.ts";

/** Who holds a value: a key of a node, or the input of a case that has no node. */
export interface Key {
  node?: string;
  attribute: string;
}

export interface SlotInEffect {
  /** In stored form, each quantity in SI. */
  value: JsonObject;
  candidate: Definition;
  /** The instance's own slot input that this value came in through, or its `default`. */
  top: string | undefined;
  /** The key that holds it; without one a `default` does, at the field path `at`. */
  key: Key | undefined;
  at: string;
  /** Its pointer within the key's value or the `default`. */
  pointer: string;
}

/** A typed literal as a node stores it. */
export function storedLiteral(value: Json, input: Input, d: Definition): Json {
  const read = readLiteral(value, input.type, { enums: d.scope.enums }, () => {});
  return (read ?? null) as Json;
}

const defaults = new WeakMap<Input, JsonObject>();
/** A slot `default` in stored form. */
function storedDefault(input: Input, candidate: Definition): JsonObject {
  let made = defaults.get(input);
  if (!made) {
    const value = input.default as JsonObject;
    made = object({ definition: value.definition!, digest: value.digest! });
    if (isObject(value.values)) {
      const values = object();
      for (const id of names(value.values)) values[id] = storedLiteral(value.values[id]!, candidate.inputs.get(id)!, candidate);
      made.values = values;
    }
    defaults.set(input, made);
  }
  return made;
}

export function candidateOf(library: Library, value: JsonObject): Definition | undefined {
  const found = library.definition(String(value.definition), String(value.digest));
  return "definition" in found ? found.definition : undefined;
}

/** The slot value a definition's own `default` gives. */
export function defaultSlot(library: Library, input: Input, site: string, top: boolean): SlotInEffect | undefined {
  if (!isObject(input.default as Json)) return undefined;
  const candidate = candidateOf(library, input.default as JsonObject);
  if (!candidate) return undefined;
  return {
    value: storedDefault(input, candidate), candidate, top: top ? input.id : undefined, key: undefined,
    at: `${site}#/inputs${step(input.id)}/default`, pointer: "",
  };
}

/** The slot value nested in the `values` of another. */
export function nestedSlot(library: Library, outer: SlotInEffect, id: string): SlotInEffect | undefined {
  const value = isObject(outer.value.values) ? outer.value.values[id] : undefined;
  if (!isSlotLiteral(value)) return undefined;
  const candidate = candidateOf(library, value);
  return candidate && { ...outer, value, candidate, pointer: `${outer.pointer}/values${step(id)}` };
}

export const LIMIT_NODE_OPS = 1_000_000;
const LIMIT_NODES = 4096;
const LIMIT_KEY_WORK = 1_000_000;

interface Node {
  definition: Definition;
  slots: Map<string, SlotInEffect | undefined>;
  refs: Map<Op, Node>;
  candidates: Map<string, Node>;
}

const holder = (slot: SlotInEffect): string =>
  slot.top === undefined ? "" : JSON.stringify([slot.key ? "value" : "default", slot.top, slot.pointer]);

/** A slot value as it compares: an absent `values` counts as `{}`. */
const normal = (value: JsonObject): string => canonical(isObject(value.values) ? value : object({ ...value, values: object() }));

const opsOf = new WeakMap<Definition, number>();
function fixedOps(d: Definition): number {
  let count = opsOf.get(d);
  if (count !== undefined) return count;
  count = d.envelopes.length;
  for (const entry of d.entries) for (const op of everyOp(entry.ops)) count += 1 + op.cases.size + op.ofCount + op.values.size;
  for (const input of d.inputs.values()) count += 1 + (input.slot ? input.slot.inputs.size + input.slot.ports.length : 0);
  opsOf.set(d, count);
  return count;
}

const slotted = new WeakMap<Definition, boolean>();
function reachesSlot(d: Definition): boolean {
  let known = slotted.get(d);
  if (known === undefined) {
    known = [...d.inputs.values()].some((input) => input.slot) || d.uses.some((use) => use.ref !== undefined && reachesSlot(use.ref));
    slotted.set(d, known);
  }
  return known;
}

/** The expanded definitions of an instance, each by what it is and what its slots hold. */
export class Graph {
  readonly root: Node;
  /** The limit the nodes themselves pass. */
  over: string | undefined;
  nodeOps = 0;
  private readonly library: Library;
  private readonly nodes = new Map<string, Node>();
  private readonly given: ReadonlyMap<string, SlotInEffect>;

  constructor(library: Library, root: Definition, slots: ReadonlyMap<string, SlotInEffect>) {
    this.library = library;
    this.given = slots;
    this.root = { definition: root, slots: new Map(slots), refs: new Map(), candidates: new Map() };
    if (!reachesSlot(root)) return;
    this.nodeOps = this.weigh(this.root);
    if (this.nodeOps > LIMIT_NODE_OPS) this.over = "limitNodeOps";
    const queue = [this.root];
    for (let i = 0; i < queue.length && !this.over; i++) this.expand(queue[i]!, queue);
  }

  private weigh(node: Node): number {
    let sum = fixedOps(node.definition);
    for (const slot of node.slots.values()) if (slot && isObject(slot.value.values)) sum += names(slot.value.values).length;
    return sum;
  }

  private expand(node: Node, queue: Node[]): void {
    for (const use of node.definition.uses) {
      if (this.over || !use.ref) continue;
      const set = new Map<string, SlotInEffect | undefined>();
      for (const [id, expr] of use.values) if (use.ref.inputs.get(id)?.slot) set.set(id, node.slots.get([...expr.reads][0]!));
      node.refs.set(use, this.node(use.ref, `${use.refPin!.definition} ${use.refPin!.digest}`, set, "", queue));
    }
    for (const [id, slot] of node.slots) {
      if (this.over || !slot) continue;
      const set = new Map<string, SlotInEffect | undefined>();
      for (const input of slot.candidate.inputs.values()) {
        const nested = input.slot && nestedSlot(this.library, slot, input.id);
        if (nested) set.set(input.id, nested);
      }
      node.candidates.set(id, this.node(slot.candidate, `${slot.value.definition} ${slot.value.digest}`, set, slot.key ? slot.top! : "", queue));
    }
  }

  private node(definition: Definition, pin: string, set: Map<string, SlotInEffect | undefined>, selected: string, queue: Node[]): Node {
    const settings = [...set].map(([id, slot]) => [id, slot ? normal(slot.value) : null, slot ? holder(slot) : null]);
    const key = JSON.stringify([pin, selected, settings.sort((a, b) => (a[0]! < b[0]! ? -1 : 1))]);
    const known = this.nodes.get(key);
    if (known) return known;
    const slots = new Map(set);
    for (const input of definition.inputs.values()) {
      if (input.slot && !slots.has(input.id)) slots.set(input.id, defaultSlot(this.library, input, "", false));
    }
    const made: Node = { definition, slots, refs: new Map(), candidates: new Map() };
    if (this.nodes.size + 1 > LIMIT_NODES) this.over = "limitUseCount";
    else if ((this.nodeOps += this.weigh(made)) > LIMIT_NODE_OPS) this.over = "limitNodeOps";
    this.nodes.set(key, made);
    queue.push(made);
    return made;
  }

  private target(node: Node, use: Op, blank: string | undefined): Node | undefined {
    if (use.ref) return node.refs.get(use) ?? this.plain(use.ref);
    const slot = use.slot === undefined ? undefined : node.slots.get(use.slot);
    if (!slot || (blank !== undefined && slot.key && slot.top === blank)) return undefined;
    return node.candidates.get(use.slot!);
  }

  private readonly plains = new Map<Definition, Node>();
  /** A definition that reaches no slot has one node, which counts nothing. */
  private plain(definition: Definition): Node {
    let node = this.plains.get(definition);
    if (!node) this.plains.set(definition, (node = { definition, slots: new Map(), refs: new Map(), candidates: new Map() }));
    return node;
  }

  private *targets(node: Node): Generator<{ next: Node; slot: SlotInEffect | undefined }> {
    for (const use of node.definition.uses) {
      const next = this.target(node, use, undefined);
      if (next) yield { next, slot: use.slot === undefined ? undefined : node.slots.get(use.slot) };
    }
  }

  /**
   * The slot value that closes a cycle, if one does: a chain of uses that reaches a definition already on it,
   * whatever candidates are in effect at each (spec/limits.md, The static recurrence).
   */
  cycle(): SlotInEffect | undefined {
    const open: { definition: Definition; slot: SlotInEffect | undefined }[] = [];
    const reached = new Map<Node, Set<Definition>>();
    const named = (way: readonly (SlotInEffect | undefined)[]): SlotInEffect | undefined =>
      way.find((slot) => slot?.key) ?? way.find((slot) => slot !== undefined);
    const wayTo = (node: Node, definition: Definition, seen: Set<Node>): (SlotInEffect | undefined)[] | undefined => {
      if (node.definition === definition) return [];
      if (seen.has(node)) return undefined;
      seen.add(node);
      for (const { next, slot } of this.targets(node)) {
        const rest = wayTo(next, definition, seen);
        if (rest) return [slot, ...rest];
      }
      return undefined;
    };
    const visit = (node: Node, slot: SlotInEffect | undefined): SlotInEffect | undefined => {
      const at = open.findIndex((frame) => frame.definition === node.definition);
      if (at >= 0) return named([...open.slice(at + 1).map((frame) => frame.slot), slot]);
      const known = reached.get(node);
      if (known) {
        const back = open.findIndex((frame) => known.has(frame.definition));
        if (back < 0) return undefined;
        return named([...open.slice(back + 1).map((frame) => frame.slot), slot, ...(wayTo(node, open[back]!.definition, new Set()) ?? [])]);
      }
      const reach = new Set([node.definition]);
      open.push({ definition: node.definition, slot });
      for (const { next, slot: through } of this.targets(node)) {
        const found = visit(next, through);
        if (found) return found;
        for (const definition of reached.get(next)!) reach.add(definition);
      }
      open.pop();
      reached.set(node, reach);
      return undefined;
    };
    return visit(this.root, undefined);
  }

  totals(blank?: string): Totals {
    const views = new Map<Node, BoundNode>();
    const view = (node: Node): BoundNode => {
      let made = views.get(node);
      if (!made) {
        made = {
          definition: node.definition,
          reach: (op) => {
            const next = this.target(node, op, blank);
            return next && view(next);
          },
          slotValue: (slot) => {
            const held = node.slots.get(slot);
            return blank !== undefined && held?.key && held.top === blank ? undefined : held?.value;
          },
        };
        views.set(node, made);
      }
      return made;
    };
    return new Recurrence().totals(view(this.root));
  }

  /** The one slot input whose key a charge names: without its uses the charge would pass. */
  blame(code: string): Key | undefined {
    const keys = [...this.given].filter(([, slot]) => slot.key);
    let count = 0;
    const visit = (value: Json): void => {
      if (!isSlotLiteral(value)) return;
      count++;
      if (isObject(value.values)) for (const id of names(value.values)) visit(value.values[id]!);
    };
    for (const [, slot] of keys) visit(slot.value);
    if (count * this.nodeOps > LIMIT_KEY_WORK) return undefined;
    const able = keys.filter(([id]) => !exceeded(this.totals(id)).includes(code));
    return able.length === 1 ? able[0]![1].key : undefined;
  }
}

export type Values = Map<string, Value>;
