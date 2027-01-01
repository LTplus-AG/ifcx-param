// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// Supplied meshes as a file bundle carries them (docs/spec-sketch.md, Supplied meshes).

import type { Mesh, Triangle } from "./geometry.ts";
import type { Vec3 } from "./frames.ts";
import { digestText } from "./hash.ts";
import { canonical, has, isObject, names, parseJson, type Json } from "./json.ts";

/** The mesh that canonical bytes hold, or `undefined` where the digest is to count as unresolved. */
export function suppliedMesh(bytes: string, digest: string): Mesh | undefined {
  let value: Json;
  try {
    value = parseJson(bytes);
    if (canonical(value) !== bytes || digestText(bytes) !== digest) return undefined;
  } catch {
    return undefined;
  }
  if (!isObject(value) || names(value).length !== 2 || !has(value, "points") || !has(value, "faceVertexIndices")) return undefined;
  const { points, faceVertexIndices: indices } = value;
  if (!Array.isArray(points) || !Array.isArray(indices) || indices.length === 0 || indices.length % 3 !== 0) return undefined;
  const isPoint = (p: Json): boolean => Array.isArray(p) && p.length === 3 && p.every((x) => typeof x === "number" && Number.isFinite(x));
  if (!points.every(isPoint)) return undefined;
  if (!indices.every((i) => typeof i === "number" && Number.isInteger(i) && i >= 0 && i < points.length)) return undefined;
  const triangles: Triangle[] = [];
  for (let i = 0; i < indices.length; i += 3) triangles.push([indices[i], indices[i + 1], indices[i + 2]] as unknown as Triangle);
  return { points: points as unknown as Vec3[], triangles };
}
