// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// The static recurrence (spec/limits.md, The static recurrence and Op weights).

import { isObject, names, type Json, type JsonObject } from "./json.ts";
import type { Definition, Op } from "./model.ts";

export const LIMIT_USE_DEPTH = 8;
export const LIMIT_USE_COUNT = 4096;
export const LIMIT_SLOT_BYTES = 16_777_216;
export const LIMIT_COST = 10_000_000;
export const LIMIT_BOOLEAN_DEPTH = 256;

const WEIGHT: Readonly<Record<string, number>> = {
  group: 1, switch: 1, repeat: 1, use: 13, block: 49, extrude: 1, revolve: 309, mesh: 69, difference: 1, union: 1,
  rectangle: 68, rectangleHollow: 141, circle: 669, circleHollow: 1339, polygon: 55,
};
const PACKAGE_UNITS = 11;
const MEMBER_UNITS = 3;
/** What one path of a body key's slots counts beside its own bytes. */
const SLOT_UNITS = 77;
/** Counts stop here, far past every limit and far below where a double skips integers. */
const CAP = 1e15;
const cap = (x: number) => (x < CAP ? x : CAP);

/** A definition with the slot values in effect. At load a node has none, and a slot reaches nothing. */
export interface BoundNode {
  definition: Definition;
  /** The node a `use` reaches. */
  reach(op: Op): BoundNode | undefined;
  /** The slot value in effect for a slot input. */
  slotValue(slot: string): JsonObject | undefined;
}

export interface Totals {
  depth: number;
  uses: number;
  slotBytes: number;
  cost: number;
  booleans: number;
}

interface PathSize {
  count: number;
  bytes: number;
}

/** What each placement reads again: inputs, pinned packages and tables that check their values. */
function placement(d: Definition): number {
  let units = d.inputs.size;
  for (const table of d.tables.values()) {
    if (table.package) units += PACKAGE_UNITS;
    else if (table.compared.length > 0) units += 1 + table.compared.length;
  }
  return units;
}

export function* everyOp(ops: readonly Op[]): Generator<Op> {
  const stack = [...ops].reverse();
  while (stack.length > 0) {
    const op = stack.pop()!;
    yield op;
    const held = [...op.ops, ...[...op.cases.values()].flat()];
    for (let i = held.length - 1; i >= 0; i--) stack.push(held[i]!);
  }
}

export class Recurrence {
  private readonly totalsOf = new Map<BoundNode, Totals>();
  private readonly pathsOf = new Map<BoundNode, Map<string, PathSize>>();
  private readonly placedOf = new Map<BoundNode, number>();

  totals(node: BoundNode): Totals {
    const known = this.totalsOf.get(node);
    if (known) return known;
    const d = node.definition;
    const totals: Totals = { depth: 0, uses: 0, slotBytes: 0, cost: d.outsideCost, booleans: 0 };
    for (const entry of d.entries) {
      for (const op of everyOp(entry.ops)) {
        if (op.kind !== "use") continue;
        const reached = node.reach(op);
        totals.depth = Math.max(totals.depth, reached ? 1 + this.totals(reached).depth : op.ref || op.slot === undefined ? 1 : 0);
      }
      totals.uses = cap(totals.uses + this.sum(entry.ops, (op) => this.usesOf(node, op)));
      totals.cost = cap(totals.cost + Math.max(1, (entry.when?.cost ?? 0) + this.sum(entry.ops, (op) => this.costOf(node, op))));
      const nesting = new Map<Op, number>();
      for (const op of entry.ops) totals.booleans = Math.max(totals.booleans, this.booleansOf(node, op, nesting));
    }
    for (const envelope of d.envelopes) totals.cost = cap(totals.cost + this.costOf(node, envelope.op));
    totals.slotBytes = cap(this.slotBytes(node) + this.placed(node));
    this.totalsOf.set(node, totals);
    return totals;
  }

  private sum(ops: readonly Op[], of: (op: Op) => number): number {
    return ops.reduce((total, op) => cap(total + of(op)), 0);
  }

  private usesOf(node: BoundNode, op: Op): number {
    if (op.kind === "use") {
      const reached = node.reach(op);
      return reached ? cap(1 + this.totals(reached).uses) : op.slot === undefined ? 1 : 0;
    }
    if (op.kind === "repeat") return cap(op.max * this.sum(op.ops, (inner) => this.usesOf(node, inner)));
    if (op.kind === "switch") return Math.max(0, ...[...op.cases.values()].map((ops) => this.sum(ops, (inner) => this.usesOf(node, inner))));
    return this.sum(op.ops, (inner) => this.usesOf(node, inner));
  }

  private costOf(node: BoundNode, op: Op): number {
    const own = (WEIGHT[op.kind] ?? 1) + op.cost;
    const costs = (ops: readonly Op[]) => this.sum(ops, (inner) => this.costOf(node, inner));
    if (op.kind === "use") {
      const reached = node.reach(op);
      if (!reached) return own;
      const members = op.slot === undefined ? 0 : slotMembers(node.slotValue(op.slot));
      return cap(own + placement(reached.definition) + members * MEMBER_UNITS + this.totals(reached).cost);
    }
    if (op.kind === "repeat") return cap(own + op.max * Math.max(1, (op.key?.cost ?? 0) + costs(op.ops)));
    if (op.kind === "switch") return cap(own + Math.max(0, ...[...op.cases.values()].map(costs)));
    return cap(own + costs(op.ops) + (op.profile ? this.costOf(node, op.profile) : 0));
  }

  private booleansOf(node: BoundNode, op: Op, known: Map<Op, number>): number {
    const done = known.get(op);
    if (done !== undefined) return done;
    known.set(op, 0);
    let most = 0;
    if (op.kind === "difference" || op.kind === "union") {
      for (const operand of op.of) {
        const composed = ["group", "switch", "repeat", "use"].includes(operand.kind) ? 1 : 0;
        most = Math.max(most, composed + this.booleansOf(node, operand, known));
      }
      most++;
    } else if (op.kind === "use") {
      const reached = node.reach(op);
      most = reached ? this.totals(reached).booleans : 0;
    } else {
      for (const inner of [...op.ops, ...[...op.cases.values()].flat()]) most = Math.max(most, this.booleansOf(node, inner, known));
    }
    known.set(op, most);
    return most;
  }

  private slotBytes(node: BoundNode): number {
    let most = 0;
    for (const identifier of new Set(node.definition.entries.map((entry) => entry.identifier))) {
      const { count, bytes } = this.paths(node, identifier);
      most = Math.max(most, bytes + count * SLOT_UNITS);
    }
    return most;
  }

  /** How many slot paths a body key of this identifier can hold, and their bytes. */
  private paths(node: BoundNode, identifier: string): PathSize {
    let byIdentifier = this.pathsOf.get(node);
    if (!byIdentifier) this.pathsOf.set(node, (byIdentifier = new Map()));
    const known = byIdentifier.get(identifier);
    if (known) return known;
    const size: PathSize = { count: 0, bytes: 0 };
    const slots = new Set<string>();
    for (const entry of node.definition.entries) {
      if (entry.identifier !== identifier) continue;
      for (const op of everyOp(entry.ops)) {
        if (op.kind !== "use" || op.shared) continue;
        if (op.slot !== undefined) slots.add(op.slot);
        else {
          const reached = node.reach(op);
          if (!reached) continue;
          const inner = this.paths(reached, identifier);
          size.count = cap(size.count + inner.count);
          size.bytes = cap(size.bytes + inner.bytes + inner.count * ((op.id?.length ?? 0) + 1));
        }
      }
    }
    for (const slot of slots) {
      const add = (path: number, value: Json | undefined): void => {
        size.count++;
        size.bytes += path;
        const values = isObject(value) && isObject(value.values) ? value.values : undefined;
        if (values) for (const id of names(values)) if (isSlotLiteral(values[id])) add(path + 1 + id.length, values[id]);
      };
      add(slot.length, node.slotValue(slot));
    }
    byIdentifier.set(identifier, size);
    return size;
  }

  /** SlotBytes of every shared child a node places. */
  private placed(node: BoundNode): number {
    const known = this.placedOf.get(node);
    if (known !== undefined) return known;
    const of = (op: Op): number => {
      if (op.kind === "use") {
        const reached = node.reach(op);
        if (!reached) return 0;
        return op.shared ? this.totals(reached).slotBytes : this.placed(reached);
      }
      if (op.kind === "repeat") return cap(op.max * this.sum(op.ops, of));
      if (op.kind === "switch") return Math.max(0, ...[...op.cases.values()].map((ops) => this.sum(ops, of)));
      return this.sum(op.ops, of);
    };
    const total = node.definition.entries.reduce((sum, entry) => cap(sum + this.sum(entry.ops, of)), 0);
    this.placedOf.set(node, total);
    return total;
  }
}

export function isSlotLiteral(value: Json | undefined): value is JsonObject {
  return isObject(value) && typeof value.definition === "string";
}

function slotMembers(value: JsonObject | undefined): number {
  return value && isObject(value.values) ? names(value.values).length : 0;
}

/** The limits the totals pass, in the order they are reported. */
export function exceeded(totals: Totals): string[] {
  const codes: string[] = [];
  if (totals.depth > LIMIT_USE_DEPTH) codes.push("limitUseDepth");
  if (totals.uses > LIMIT_USE_COUNT) codes.push("limitUseCount");
  if (totals.slotBytes > LIMIT_SLOT_BYTES) codes.push("limitSlotBytes");
  if (totals.cost > LIMIT_COST) codes.push("limitCost");
  if (totals.booleans > LIMIT_BOOLEAN_DEPTH) codes.push("limitBooleanDepth");
  return codes;
}
export const STATIC_CODES: readonly string[] = ["limitUseDepth", "limitUseCount", "limitSlotBytes", "limitCost", "limitBooleanDepth"];
