/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

/**
 * How a product is built, op by op. Each step is a definition of its own: the canonical one with the ops after the
 * step left out, evaluated by the same engine. A `difference` or `union` is taken apart, so that every cutter is one
 * step, and the cutter itself is evaluated too, to draw what goes.
 */

import { record } from '../definition/definition.js';
import type { ProductEngine } from './core.js';
import type { ConstructionStep, PartMesh, StepKind, Values } from './types.js';

type Op = Readonly<Record<string, unknown>> & { id: string; op: string };
interface Plan { id: string; op: string; kind: StepKind; ops: Op[]; tool?: Op[] }

const isOp = (value: unknown): value is Op => typeof record(value)?.id === 'string' && typeof record(value)?.op === 'string';
const operands = (op: Op): string[] => ((op.op === 'difference' || op.op === 'union') && Array.isArray(op.of) ? op.of.filter((id) => typeof id === 'string') : []);
/** One entry per op id. Op ids are unique in a definition, so a shared operand is listed once. */
const distinct = (ops: Op[]): Op[] => [...new Map(ops.map((op) => [op.id, op])).values()];

/** The ops of each step, in the order they are written. */
export function planSteps(ops: readonly Op[]): Plan[] {
  const byId = new Map(ops.map((op) => [op.id, op]));
  const shownId = (id: string): string => { let shown = `${id}Shown`; while (byId.has(shown)) shown += '_'; return shown; };
  const consumed = new Set(ops.flatMap(operands));
  /** An op with every op it is made of. */
  const closure = (op: Op): Op[] => distinct([...operands(op).flatMap((id) => closure(byId.get(id)!)), op]);
  // An operand has no material of its own, and a group or a repeat cannot take one. A union of it alone is drawn with one.
  const emitted = (op: Op, material: unknown): Op[] => (
    op.material !== undefined || material === undefined ? closure(op) : [...closure(op), { id: shownId(op.id), op: 'union', of: [op.id], material }]
  );
  const plan: Plan[] = [];
  let done: Op[] = [];
  for (const op of ops) {
    if (consumed.has(op.id)) continue;
    const parts = operands(op).map((id) => byId.get(id)).filter((part) => part !== undefined);
    if (parts.length < 2) {
      done = distinct([...done, ...closure(op)]);
      plan.push({ id: op.id, op: op.op, kind: 'solid', ops: done });
      continue;
    }
    const before = done;
    plan.push({ id: parts[0].id, op: parts[0].op, kind: 'solid', ops: distinct([...before, ...emitted(parts[0], op.material)]) });
    for (let count = 2; count <= parts.length; count += 1) {
      const used = parts.slice(0, count);
      const partial = count === parts.length ? op : { ...op, of: used.map((part) => part.id) };
      const tool = used[count - 1];
      done = distinct([...before, ...used.flatMap(closure), partial]);
      plan.push({ id: tool.id, op: op.op, kind: op.op === 'union' ? 'join' : 'cut', ops: done, tool: emitted(tool, op.material) });
    }
  }
  return plan;
}

/** The first material input that some ops name. */
function materialOf(value: unknown): string | undefined {
  if (Array.isArray(value)) {
    for (const entry of value) { const found = materialOf(entry); if (found) return found; }
    return undefined;
  }
  const entry = record(value);
  if (!entry) return undefined;
  const named = record(entry.material);
  if (named?.op === 'ref' && Array.isArray(named.args) && typeof named.args[0] === 'string') return named.args[0];
  return materialOf(entry.ops) ?? materialOf(entry.body);
}

export async function constructionSteps(engine: ProductEngine, text: string, values: Values): Promise<ConstructionStep[]> {
  const canonical = record(JSON.parse(text)) ?? {};
  const representations = Array.isArray(canonical.representations) ? canonical.representations : [];
  const body = representations.find((entry) => record(entry)?.identifier === 'Body');
  const ops = record(body)?.ops;
  if (!Array.isArray(ops)) return [];
  const evaluate = async (variant: Op[]): Promise<PartMesh[]> => {
    const others = representations.filter((entry) => entry !== body);
    const { flex: _cases, ...definition } = canonical;
    const opened = engine.open(JSON.stringify({ ...definition, representations: [{ ...record(body), ops: variant }, ...others] }));
    if (!opened.ok) throw new Error(opened.check.messages[0]?.message ?? 'A step of this definition does not load');
    // The solids that a step shares with the one before are already there.
    const flexed = await engine.flex(opened.product.digest, values);
    engine.release(opened.product.digest);
    if (!flexed.ok) throw new Error(flexed.message);
    // The kernel does not split a step of one material, and the step still has to look like it.
    const material = materialOf([...variant].reverse());
    return flexed.parts.map((part) => (part.name === 'Body' && material ? { ...part, name: `Body.${material}` } : part));
  };
  const steps: ConstructionStep[] = [];
  let shown = '';
  for (const { id, op, kind, ops: variant, tool } of planSteps(ops.filter(isOp))) {
    const parts = await evaluate(variant);
    const measures = parts.map(({ name, triangles, volume, area }) => [name, triangles, volume, area].join()).join();
    // An op whose `when` is false adds nothing, so it is no step of this instance.
    if (measures === shown) continue;
    shown = measures;
    steps.push({ id, op, kind, parts, ...(tool ? { tool: await evaluate(tool) } : {}) });
  }
  return steps;
}
