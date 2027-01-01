// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

import assert from "node:assert/strict";
import { test } from "node:test";
import { atan2, cos, sin, tan } from "../src/math.ts";

const bits = new DataView(new ArrayBuffer(8));
function ordinal(x: number): bigint {
  bits.setFloat64(0, x);
  const n = bits.getBigInt64(0);
  return n < 0n ? -(n & 0x7fffffffffffffffn) : n;
}
const ulps = (a: number, b: number) => {
  const d = ordinal(a) - ordinal(b);
  return Number(d < 0n ? -d : d);
};

/** A seeded generator, so that a failure can be repeated. */
function random(seed: number): () => number {
  let state = seed;
  return () => {
    state = (Math.imul(state, 1664525) + 1013904223) >>> 0;
    return state / 4294967296;
  };
}

// V8's functions are no reference: they only show a mistyped constant, which moves results by more.
test("the elementary functions stay within 2 ulp of the host's", () => {
  const next = random(1);
  let worst = 0;
  for (let i = 0; i < 200000; i++) {
    const x = (next() - 0.5) * 10 ** (next() * 12 - 4);
    const y = (next() - 0.5) * 10 ** (next() * 12 - 4);
    worst = Math.max(worst, ulps(sin(x), Math.sin(x)), ulps(cos(x), Math.cos(x)), ulps(tan(x), Math.tan(x)), ulps(atan2(y, x), Math.atan2(y, x)));
  }
  assert.ok(worst <= 2, `${worst} ulp`);
});

test("arguments past 2^20 times half pi are reduced with enough bits", () => {
  // sin and cos of 1e22 to more digits than a double holds; cos lies about half way between two doubles,
  // so an algorithm that errs by less than 1 ulp may give either.
  assert.ok(ulps(sin(1e22), -0.852200849767188806) <= 1);
  assert.ok(ulps(cos(1e22), 0.523214785395138945) <= 1);
  const next = random(2);
  let worst = 0;
  for (let i = 0; i < 20000; i++) {
    const x = (next() - 0.5) * 10 ** (next() * 300);
    worst = Math.max(worst, ulps(sin(x), Math.sin(x)), ulps(cos(x), Math.cos(x)), ulps(tan(x), Math.tan(x)));
  }
  assert.ok(worst <= 2, `${worst} ulp`);
});
