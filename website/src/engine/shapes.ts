/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

/**
 * The solids of an evaluated instance as shapes and where each stands. The evaluator writes one record for every
 * solid: its profile and sweep, or the operands of a boolean, apart from the frames that place it. Two bolts have
 * the same shape in two places, and a shape keeps its mesh while a slider moves it. So a drag evaluates the shapes it
 * has not seen, each as a definition of literal ops, by the same kernel that evaluates the product.
 */

import type { Frame } from './frames.js';
import type { ShapeJob } from './types.js';

type Vec2 = readonly [number, number];
interface Profile { profile: string; points?: Vec2[]; origin?: Vec2; radius?: number; wall?: number; x?: number; y?: number; frame?: Frame }
interface Block { x: Vec2; y: Vec2; z: Vec2 }

/** A procedural record (spec/hashes-records.md), of the members read here. */
export interface SolidRecord {
  record: string;
  /** Of a boolean: `difference` or `union`. */
  operation?: string;
  frames: Frame[];
  profile?: Profile;
  depth?: number;
  angle?: number;
  block?: Block;
  operands?: SolidRecord[];
}

/** One shape and the frames that place it, innermost first. */
export interface PlacedShape { key: string; record: SolidRecord; frames: readonly Frame[]; boolean: boolean }

const same = (a: Frame, b: Frame) => a === b || JSON.stringify(a) === JSON.stringify(b);

function leaves(record: SolidRecord): SolidRecord[] {
  return record.operands ? record.operands.flatMap(leaves) : [record];
}

/** How many of the outermost frames all operands share: those place the whole boolean. */
function sharedFrames(solids: readonly SolidRecord[]): number {
  const [first, ...others] = solids.map(({ frames }) => frames);
  let count = 0;
  while (count < first.length && others.every((frames) => count < frames.length && same(first[first.length - 1 - count], frames[frames.length - 1 - count]))) count += 1;
  return count;
}

/** The record without its outer `count` frames and without what does not shape it: material, part and path. */
function bare(record: SolidRecord, count: number): SolidRecord {
  const { record: kind, operation, profile, depth, angle, block, operands } = record;
  return {
    record: kind, frames: operands ? [] : record.frames.slice(0, record.frames.length - count),
    ...(profile ? { profile } : {}), ...(depth === undefined ? {} : { depth }), ...(angle === undefined ? {} : { angle }), ...(block ? { block } : {}),
    ...(operands ? { operation, operands: operands.map((operand) => bare(operand, count)) } : {}),
  };
}

export function placedShape(record: SolidRecord): PlacedShape {
  const solids = leaves(record);
  const count = record.operands ? sharedFrames(solids) : record.frames.length;
  const shape = bare(record, count);
  return { key: JSON.stringify(shape), record: shape, frames: solids[0].frames.slice(solids[0].frames.length - count), boolean: record.operands !== undefined };
}

/** The shortest decimal that reads back as the same number, without the exponent that a quantity may not have. */
export function decimal(value: number): string {
  const text = String(value);
  const [, sign, first, rest = '', power] = /^(-?)(\d)(?:\.(\d+))?e([+-]\d+)$/.exec(text) ?? [];
  if (power === undefined) return text;
  const [digits, exponent] = [first + rest, Number(power)];
  return sign + (exponent < 0 ? `0.${'0'.repeat(-exponent - 1)}${digits}` : digits.padEnd(exponent + 1, '0'));
}

const quantity = (unit: string) => (value: number) => ({ q: decimal(value), u: unit });
const metres = quantity('m');
const plain = quantity('1');

const literalFrame = ({ origin, axis, refDirection }: Frame) => ({
  ...(origin ? { origin: origin.map(metres) } : {}),
  ...(axis && refDirection ? { axis: axis.map(plain), refDirection: refDirection.map(plain) } : {}),
});

function literalProfile({ profile, points, origin, frame, ...lengths }: Profile) {
  return {
    op: profile, ...(points ? { points: points.map((point) => point.map(metres)) } : {}), ...(origin ? { origin: origin.map(metres) } : {}), ...(frame ? { at: literalFrame(frame) } : {}),
    ...Object.fromEntries(Object.entries(lengths).map(([name, value]) => [name, metres(value)])),
  };
}

/** One op that draws a record, with ids below `id`. */
function literalOp(record: SolidRecord, id: string, material: string): Record<string, unknown> {
  if (record.operands) {
    const ops = record.operands.map((operand, index) => literalOp(operand, `${id}o${index}`, material));
    return { id, op: 'group', ops: [...ops, { id: `${id}b`, op: record.operation, of: ops.map((op) => op.id), material }] };
  }
  const [own, ...outer] = record.frames;
  const { profile, depth, angle, block } = record;
  const solid = {
    id: outer.length ? `${id}s` : id, material, ...(own ? { at: literalFrame(own) } : {}),
    ...(block ? { op: 'block', x: block.x.map(metres), y: block.y.map(metres), z: block.z.map(metres) } : {
      op: record.record, ...(profile ? { profile: literalProfile(profile) } : {}),
      ...(depth === undefined ? {} : { depth: metres(depth) }), ...(angle === undefined ? {} : { angle: quantity('rad')(angle) }),
    }),
  };
  return outer.reduce<Record<string, unknown>>((inner, frame, index) => ({
    id: index === outer.length - 1 ? id : `${id}g${index}`, op: 'group', at: literalFrame(frame), ops: [inner],
  }), solid);
}

const MATERIAL = 'https://identifier.buildingsmart.org/uri/fish/midas-materials/26/class/STEEL';

/** A definition that draws each shape as a part of its own, `Body.m0`, `Body.m1` and so on. */
export function shapeJob(shapes: readonly PlacedShape[]): ShapeJob {
  const definition = {
    form: 'source', kind: 'definition', language: 'ifcx-param/1.0', id: 'ifclite.dev/live/shapes', version: '1.0.0', class: 'IfcBuildingElementProxy',
    licence: 'Apache-2.0', outputGrant: 'ifcx-param-output-1.0', label: { en: 'Shapes' },
    inputs: Object.fromEntries(shapes.map((_, index) => [`m${index}`, { type: 'material', default: { uri: MATERIAL } }])),
    representations: [{ identifier: 'Body', ops: shapes.map(({ record }, index) => literalOp(record, `a${index}`, `= m${index}`)) }],
  };
  return { definition: JSON.stringify(definition), keys: shapes.map(({ key }) => key) };
}
