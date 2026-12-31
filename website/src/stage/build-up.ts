/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

/**
 * What the stage shows of one construction step. A step has two moments: first the solid it works with, standing
 * where it will act, then the result, with the faces it made marked.
 */

import type { ConstructionStep, PartMesh, Vec3 } from '../engine/types.js';
import { splitCut } from './fresh.js';
import { boxOf } from './scene.js';

export type Moment = 'before' | 'after';

export interface StepView {
  parts: readonly PartMesh[];
  /** The cutter's volume, while it has not cut yet. */
  ghost?: readonly PartMesh[];
  /** The solid the step adds, cuts with or joins. */
  marked: readonly PartMesh[];
  /** Cubic metres the product gained; negative for a cut. */
  change: number;
}

/** The part name of the faces that a cut made. */
const CUT = 'Cut:';
export const isCutFace = (name: string) => name.startsWith(CUT);

const volumeOf = (parts: readonly PartMesh[]) => parts.reduce((sum, { volume }) => sum + volume, 0);

/** Three corners of a triangle, on a grid coarse enough for two evaluations of one shape. */
function triangleKeys({ positions }: PartMesh): string[] {
  const keys: string[] = [];
  for (let at = 0; at < positions.length; at += 9) {
    let key = '';
    for (let index = at; index < at + 9; index += 1) key += `${Math.round(positions[index] * 1e5)},`;
    keys.push(key);
  }
  return keys;
}

/** The triangles that a step added. */
function added(parts: readonly PartMesh[], before: readonly PartMesh[]): PartMesh[] {
  const there = new Set(before.flatMap(triangleKeys));
  return parts.flatMap((part) => {
    const fresh = triangleKeys(part).flatMap((key, triangle) => (there.has(key) ? [] : [triangle]));
    if (!fresh.length) return [];
    if (fresh.length === part.positions.length / 9) return [part];
    const [positions, normals] = [new Float32Array(fresh.length * 9), new Float32Array(fresh.length * 9)];
    fresh.forEach((triangle, to) => {
      positions.set(part.positions.subarray(triangle * 9, triangle * 9 + 9), to * 9);
      normals.set(part.normals.subarray(triangle * 9, triangle * 9 + 9), to * 9);
    });
    return [{ ...part, triangles: fresh.length, positions, normals }];
  });
}

export function stepView(steps: readonly ConstructionStep[], index: number, moment: Moment): StepView {
  const step = steps[index];
  const before = steps[index - 1]?.parts ?? [];
  const change = volumeOf(step.parts) - volumeOf(before);
  if (!step.tool) {
    const marked = added(step.parts, before);
    return { parts: moment === 'before' ? before : step.parts, marked, change };
  }
  if (moment === 'before') return { parts: before, ghost: step.tool, marked: step.tool, change };
  if (step.kind === 'join') return { parts: step.parts, marked: step.tool, change };
  const { old, cut } = splitCut(step.parts, step.tool);
  return { parts: [...old, ...cut.map((part) => ({ ...part, name: `${CUT}${part.name}` }))], marked: step.tool, change };
}

/** Width, depth and height of some parts in metres, as the file has them. */
export function sizeOf(parts: readonly PartMesh[]): Vec3 | undefined {
  const box = boxOf(parts);
  return box && [box.max[0] - box.min[0], box.max[2] - box.min[2], box.max[1] - box.min[1]];
}

/** A volume with three significant digits, in the unit that keeps it readable. */
export function volume(cubicMetres: number): string {
  const [value, unit] = cubicMetres < 1e-3 ? [cubicMetres * 1e6, 'cm³'] : cubicMetres < 1 ? [cubicMetres * 1e3, 'dm³'] : [cubicMetres, 'm³'];
  const places = value === 0 ? 0 : Math.min(3, Math.max(0, 2 - Math.floor(Math.log10(value))));
  return `${value.toFixed(places)} ${unit}`;
}
