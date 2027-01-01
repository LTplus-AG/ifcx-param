// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// SHA-256 digests and UUIDv5 (RFC 9562 section 5.5). The hash functions themselves are Node's.

import { createHash } from "node:crypto";
import { canonical, type Json } from "./json.ts";

/** `sha256-` and 64 lowercase hex digits over the UTF-8 bytes of a text. */
export function digestText(text: string | Uint8Array): string {
  return "sha256-" + createHash("sha256").update(text).digest("hex");
}

/** The digest of a preimage's RFC 8785 bytes. */
export function digest(preimage: Json): string {
  return digestText(canonical(preimage));
}

export function uuidBytes(uuid: string): Uint8Array {
  return Uint8Array.from(Buffer.from(uuid.replaceAll("-", ""), "hex"));
}

export function uuid5(namespace: string, name: string): string {
  const hash = createHash("sha1").update(uuidBytes(namespace)).update(name, "utf8").digest().subarray(0, 16);
  hash[6] = (hash[6]! & 0x0f) | 0x50;
  hash[8] = (hash[8]! & 0x3f) | 0x80;
  const hex = hash.toString("hex");
  return [hex.slice(0, 8), hex.slice(8, 12), hex.slice(12, 16), hex.slice(16, 20), hex.slice(20)].join("-");
}
