/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

/**
 * What the evaluation of a gallery product with its defaults gives, stored in advance. The first visit draws it while
 * the evaluator is still loading; then the page evaluates the product itself and puts its own result in place.
 *
 * The file is gzip: the length of a JSON head, the head, the corners of all parts and their triangles. Corners are whole
 * micrometres, the grid of the kernel, and normals are two numbers on an octahedron, which is finer than a pixel shows.
 */

import type { Flexed, Opened, PartMesh } from '../engine/types.js';
import { fetched } from './fetched.js';

export interface Opening { opened: Opened; source: string; flexed: Flexed }

interface Head extends Omit<Opening, 'flexed'> {
  flexed: Omit<Flexed, 'parts'>;
  parts: (Omit<PartMesh, 'positions' | 'normals'> & { corners: number })[];
}

const MICRON = 1e6;
const UNIT = 32_767;
/** Three coordinates and two numbers for the normal. */
const NUMBERS = 5;
const PLANES = 4;

const folded = (value: number, other: number) => (1 - Math.abs(other)) * (value < 0 ? -1 : 1);

function cornersOf({ positions: p, normals: n }: PartMesh): { corners: number[]; order: number[] } {
  const known = new Map<string, number>();
  const corners: number[] = [];
  const order: number[] = [];
  for (let at = 0; at < p.length; at += 3) {
    const sum = Math.abs(n[at]) + Math.abs(n[at + 1]) + Math.abs(n[at + 2]) || 1;
    const [x, y] = [n[at] / sum, n[at + 1] / sum];
    const [u, v] = n[at + 2] < 0 ? [folded(x, y), folded(y, x)] : [x, y];
    const corner = [p[at] * MICRON, p[at + 1] * MICRON, p[at + 2] * MICRON, u * UNIT, v * UNIT].map(Math.round);
    const key = corner.join();
    let index = known.get(key);
    if (index === undefined) {
      index = known.size;
      known.set(key, index);
      corners.push(...corner);
    }
    order.push(index);
  }
  return { corners, order };
}

/** Differences to the entry `stride` before, byte by byte in planes: numbers that lie close together then compress well. */
function pack(values: readonly number[], stride: number): Uint8Array {
  const count = values.length;
  const bytes = new Uint8Array(count * PLANES);
  const rows = count / stride;
  values.forEach((value, index) => {
    const step = value - (index >= stride ? values[index - stride] : 0);
    const plain = ((step << 1) ^ (step >> 31)) >>> 0;
    const at = (index % stride) * rows + Math.floor(index / stride);
    for (let plane = 0; plane < PLANES; plane += 1) bytes[plane * count + at] = plain >>> (8 * plane);
  });
  return bytes;
}

function unpack(bytes: Uint8Array, stride: number): Int32Array {
  const count = bytes.length / PLANES;
  const rows = count / stride;
  const values = new Int32Array(count);
  for (let index = 0; index < count; index += 1) {
    const at = (index % stride) * rows + Math.floor(index / stride);
    const plain = bytes[at] | (bytes[count + at] << 8) | (bytes[2 * count + at] << 16) | (bytes[3 * count + at] << 24);
    values[index] = ((plain >>> 1) ^ -(plain & 1)) + (index >= stride ? values[index - stride] : 0);
  }
  return values;
}

export function encodeOpening({ opened, source, flexed: { parts, ...flexed } }: Opening): Uint8Array<ArrayBuffer> {
  const meshes = parts.map(cornersOf);
  const head: Head = {
    opened, source, flexed,
    parts: parts.map(({ name, triangles, volume, area }, index) => ({ name, triangles, volume, area, corners: meshes[index].corners.length / NUMBERS })),
  };
  const blocks = [new TextEncoder().encode(JSON.stringify(head)), ...meshes.flatMap(({ corners, order }) => [pack(corners, NUMBERS), pack(order, 3)])];
  const bytes = new Uint8Array(blocks.reduce((sum, block) => sum + block.length, 4));
  new DataView(bytes.buffer).setUint32(0, blocks[0].length, true);
  let at = 4;
  for (const block of blocks) { bytes.set(block, at); at += block.length; }
  return bytes;
}

function meshOf(corners: Int32Array, order: Int32Array): Pick<PartMesh, 'positions' | 'normals'> {
  const [positions, normals] = [new Float32Array(order.length * 3), new Float32Array(order.length * 3)];
  order.forEach((corner, index) => {
    const [from, to] = [corner * NUMBERS, index * 3];
    for (let axis = 0; axis < 3; axis += 1) positions[to + axis] = corners[from + axis] / MICRON;
    const [u, v] = [corners[from + 3] / UNIT, corners[from + 4] / UNIT];
    const z = 1 - Math.abs(u) - Math.abs(v);
    const [x, y] = z < 0 ? [folded(u, v), folded(v, u)] : [u, v];
    const length = Math.hypot(x, y, z) || 1;
    normals.set([x / length, y / length, z / length], to);
  });
  return { positions, normals };
}

export function decodeOpening(bytes: Uint8Array): Opening {
  const start = 4 + new DataView(bytes.buffer, bytes.byteOffset).getUint32(0, true);
  const { parts, flexed, ...rest } = JSON.parse(new TextDecoder().decode(bytes.subarray(4, start))) as Head;
  let at = start;
  const next = (numbers: number) => bytes.subarray(at, at += numbers * PLANES);
  return {
    ...rest,
    flexed: {
      ...flexed,
      parts: parts.map(({ corners, ...part }) => {
        const table = unpack(next(corners * NUMBERS), NUMBERS);
        return { ...part, ...meshOf(table, unpack(next(part.triangles * 3), 3)) };
      }),
    },
  };
}

export const openingPath = (slug: string): string => `gallery/openings/${slug}.bin`;

export async function loadOpening(slug: string): Promise<Opening> {
  const { body } = await fetched(openingPath(slug));
  if (!body) throw new Error('The stored evaluation is empty');
  const plain = body.pipeThrough(new DecompressionStream('gzip'));
  return decodeOpening(new Uint8Array(await new Response(plain).arrayBuffer()));
}
