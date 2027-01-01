// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// The checks a reader makes on the bytes of an IFCX file before it parses them (spec/limits.md,
// Counting at intake). One pass over the bytes; nothing is decoded but member names and embedded meshes.

import { isUtf8 } from "node:buffer";

export interface IntakeLimits {
  limitFileBytes: { file: number };
  limitEmbedded: { each: number; file: number };
  limitMesh: { node: number; file: number };
  limitStructure: { entries: number; attributes: number; depth: number };
  limitJsonDepth: { mesh: number };
}

export const INTAKE_LIMITS: IntakeLimits = {
  limitFileBytes: { file: 500_000_000 },
  limitEmbedded: { each: 4_194_304, file: 67_108_864 },
  limitMesh: { node: 1_000_000, file: 50_000_000 },
  limitStructure: { entries: 1_000_000, attributes: 10_000_000, depth: 64 },
  limitJsonDepth: { mesh: 600 },
};

class Refused extends Error {
  readonly code: string;
  constructor(code: string) {
    super(code);
    this.code = code;
  }
}

const QUOTE = 0x22, BACKSLASH = 0x5c, COMMA = 0x2c, COLON = 0x3a;
const OPEN_LIST = 0x5b, CLOSE_LIST = 0x5d, OPEN_OBJECT = 0x7b, CLOSE_OBJECT = 0x7d;
const isSpace = (byte: number): boolean => byte === 0x20 || byte === 0x0a || byte === 0x0d || byte === 0x09;

/** What an open array or object is to the counters. */
type Role = "other" | "file" | "data" | "entry" | "attributes" | "mesh" | "points";

interface Open {
  role: Role;
  /** The names so far, for an object. */
  names: Set<string> | undefined;
  /** The name of the member that is being read, for an object. */
  name: string;
  /** Whether an element of the array has begun. */
  begun: boolean;
  points: number;
}

/** The code of the check that a file fails, or `undefined` when it passes them all. */
export function intakeFault(file: Uint8Array, limits: IntakeLimits = INTAKE_LIMITS): string | undefined {
  if (file.length > limits.limitFileBytes.file) return "limitFileBytes";
  if (!isUtf8(file) || (file[0] === 0xef && file[1] === 0xbb && file[2] === 0xbf)) return "fileEncoding";
  try {
    count(Buffer.from(file.buffer, file.byteOffset, file.byteLength), limits);
  } catch (error) {
    if (error instanceof Refused) return error.code;
    throw error;
  }
  return undefined;
}

function count(file: Buffer, limits: IntakeLimits): void {
  const open: Open[] = [];
  let entries = 0, attributes = 0, embedded = 0, points = 0;

  const over = (code: string, passed: boolean) => {
    if (passed) throw new Refused(code);
  };
  const addPoint = (to: Open) => {
    over("limitMesh", ++to.points > limits.limitMesh.node || ++points > limits.limitMesh.file);
  };
  /** A value starts: it is an element of the array it stands in, if it stands in one. */
  const begin = () => {
    const top = open.at(-1);
    if (!top || top.names || top.begun) return;
    top.begun = true;
    if (top.role === "data") over("limitStructure", ++entries > limits.limitStructure.entries);
    if (top.role === "points") addPoint(top);
  };
  const roleOf = (isObject: boolean): Role => {
    const top = open.at(-1);
    if (!top) return isObject ? "file" : "other";
    if (top.role === "file") return !isObject && top.name === "data" ? "data" : "other";
    if (top.role === "data") return isObject ? "entry" : "other";
    if (top.role === "entry") return isObject && top.name === "attributes" ? "attributes" : "other";
    if (top.role === "attributes") return isObject && top.name === "usd::usdgeom::mesh" ? "mesh" : "other";
    return top.role === "mesh" && !isObject && top.name === "points" ? "points" : "other";
  };

  for (let i = 0; i < file.length; i++) {
    const byte = file[i]!;
    if (isSpace(byte) || byte === COLON) continue;
    if (byte === COMMA) {
      const top = open.at(-1);
      if (top) top.begun = false;
    } else if (byte === OPEN_LIST || byte === OPEN_OBJECT) {
      begin();
      const isObject = byte === OPEN_OBJECT;
      open.push({ role: roleOf(isObject), names: isObject ? new Set() : undefined, name: "", begun: false, points: 0 });
      over("limitStructure", open.length > limits.limitStructure.depth);
    } else if (byte === CLOSE_LIST || byte === CLOSE_OBJECT) open.pop();
    else if (byte === QUOTE) {
      const top = open.at(-1);
      const end = stringEnd(file, i);
      if (top?.names && !top.begun) {
        // The first string after `{` or `,` is a member name; the one after it is a value.
        top.begun = true;
        top.name = text(file, i, end);
        over("duplicateMember", top.names.has(top.name));
        top.names.add(top.name);
        if (top.role === "attributes") over("limitStructure", ++attributes > limits.limitStructure.attributes);
      } else {
        begin();
        if (top?.role === "attributes" && (top.name === "ifcxparam::definition" || top.name === "ifcxparam::mesh")) {
          const size = unescapedBytes(file, i + 1, end);
          over("limitEmbedded", size > limits.limitEmbedded.each || (embedded += size) > limits.limitEmbedded.file);
          if (top.name === "ifcxparam::mesh") {
            const held = embeddedPoints(text(file, i, end), limits);
            over("limitMesh", held > limits.limitMesh.node || (points += held) > limits.limitMesh.file);
          }
        }
      }
      i = end;
    } else {
      begin();
      while (i + 1 < file.length && !ends(file[i + 1]!)) i++;
    }
  }
}

const ends = (byte: number): boolean => byte === COMMA || byte === CLOSE_LIST || byte === CLOSE_OBJECT || isSpace(byte);

/** The index of the quote that ends the string at `start`. */
function stringEnd(bytes: Buffer, start: number): number {
  let end = start;
  for (;;) {
    end = bytes.indexOf(QUOTE, end + 1);
    if (end < 0) return bytes.length;
    let slashes = 0;
    while (bytes[end - 1 - slashes] === BACKSLASH) slashes++;
    if (slashes % 2 === 0) return end;
  }
}

function text(bytes: Buffer, start: number, end: number): string {
  const raw = bytes.toString("utf8", start + 1, end);
  if (!raw.includes("\\")) return raw;
  try {
    return JSON.parse(`"${raw}"`) as string;
  } catch {
    return raw;
  }
}

/** The UTF-8 length of a string's value, counted without making it. */
function unescapedBytes(bytes: Buffer, start: number, end: number): number {
  let size = end - start;
  for (let i = bytes.indexOf(BACKSLASH, start); i >= 0 && i < end; i = bytes.indexOf(BACKSLASH, i)) {
    if (bytes[i + 1] !== 0x75) {
      size -= 1;
      i += 2;
      continue;
    }
    const unit = (at: number) => Number.parseInt(bytes.toString("latin1", at + 2, at + 6), 16);
    const first = unit(i);
    const isPair = first >= 0xd800 && first < 0xdc00 && bytes[i + 6] === BACKSLASH && bytes[i + 7] === 0x75 && unit(i + 6) >= 0xdc00 && unit(i + 6) < 0xe000;
    size += isPair ? 4 - 12 : (first < 0x80 ? 1 : first < 0x800 ? 2 : 3) - 6;
    i += isPair ? 12 : 6;
  }
  return size;
}

/** The points of an embedded mesh, every member `points` of its object; none where the text is not JSON. */
function embeddedPoints(mesh: string, limits: IntakeLimits): number {
  let depth = 0;
  let inString = false;
  let points = 0;
  let name = "";
  let start = 0;
  let inPoints = false;
  let begun = false;
  for (let i = 0; i < mesh.length; i++) {
    const c = mesh[i]!;
    if (inString) {
      if (c === "\\") i++;
      else if (c === '"') {
        inString = false;
        if (depth === 1) name = mesh.slice(start, i + 1);
      }
      continue;
    }
    if (c === " " || c === "\n" || c === "\r" || c === "\t") continue;
    if (inPoints && depth === 2 && c !== "]" && c !== ",") {
      if (!begun) points++;
      begun = true;
    }
    if (c === '"') {
      inString = true;
      start = i;
    } else if (c === "[" || c === "{") {
      if (++depth > limits.limitJsonDepth.mesh) throw new Refused("limitJsonDepth");
      if (depth === 2 && c === "[" && mesh.trimStart()[0] === "{" && isPoints(name)) {
        inPoints = true;
        begun = false;
      }
    } else if (c === "]" || c === "}") {
      if (--depth === 1) inPoints = false;
    } else if (c === "," && depth === 2) begun = false;
  }
  try {
    JSON.parse(mesh);
  } catch {
    return 0;
  }
  return points;
}

function isPoints(quoted: string): boolean {
  try {
    return JSON.parse(quoted) === "points";
  } catch {
    return false;
  }
}
