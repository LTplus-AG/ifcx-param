// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// Generated identity (spec/transforms-identity.md, Generated identity; spec/hashes-records.md,
// Baked nodes and embedded documents).

import { uuid5, uuidBytes } from "./hash.ts";

export const IDENTITY_NAMESPACE = "6694cf7f-4e93-5e1a-b699-8a6a365d411b";

/** One step of an address: an op id and the keys of the repeats around that op, outermost first. */
export interface Step {
  op: string;
  keys: readonly string[];
}

const KEY = /^[A-Za-z0-9_.-]{1,64}$/;

export function isKey(key: string): boolean {
  return KEY.test(key);
}

export function useSite(steps: readonly Step[]): string {
  return steps.map((step) => [step.op, ...step.keys].join(":")).join("/");
}

export function childName(site: string): string {
  return site.replaceAll("/", "~");
}

export function addressName(parentPath: string, steps: readonly Step[]): string {
  return [parentPath, ...steps.flatMap((step) => [step.op, ...step.keys])].join("/");
}

export function identityPath(name: string): string {
  return uuid5(IDENTITY_NAMESPACE, name);
}

const ALPHABET = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz_$";

/** The path's 128 bits in 22 characters: the first holds the top 2 bits, each later one 6. */
export function globalId(path: string): string {
  let bits = 0n;
  for (const byte of uuidBytes(path)) bits = (bits << 8n) | BigInt(byte);
  let out = "";
  for (let i = 0; i < 22; i++) {
    out = ALPHABET[Number(bits & 63n)]! + out;
    bits >>= 6n;
  }
  return out;
}
