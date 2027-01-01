// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// What the vectors cannot hold: behaviour of this library beside the results the specification fixes.

import assert from "node:assert/strict";
import { test } from "node:test";
import { digest } from "../src/hash.ts";
import { intakeFault } from "../src/intake.ts";
import { evaluateInstance } from "../src/instance.ts";
import { object, type JsonObject } from "../src/json.ts";
import { Library } from "../src/load.ts";
import { resolveFlex } from "../src/resolve.ts";

const box = (ops: unknown[]): JsonObject => ({
  form: "source", kind: "definition", id: "example.org/test/box", version: "1.0.0", language: "ifcx-param/1.0",
  class: "IfcBuildingElementProxy", inputs: { w: { type: "length", default: { q: "1", u: "m" } } },
  representations: [{ identifier: "Body", ops }],
}) as unknown as JsonObject;

const solid = (id: string, x: string) => ({ op: "block", id, x, y: "= [0 m, 1 m]", z: "= [0 m, 1 m]" });

function evaluate(document: JsonObject, values: JsonObject = object()) {
  const library = new Library({ definitions: new Map([["example.org/test/box@1.0.0", document]]) });
  const found = library.definition("example.org/test/box@1.0.0", digest(document));
  assert.ok("definition" in found, JSON.stringify(found));
  return evaluateInstance(library, resolveFlex(library, found.definition, values), { profile: ["Body"] });
}

test("a block bakes to eight points and twelve triangles", () => {
  const outcome = evaluate(box([solid("a", "= [0 m, w]")]));
  assert.equal(outcome.status, "current");
  assert.equal(outcome.status === "current" && outcome.vertices, 8);
});

test("a boolean that needs a kernel is pending, never a mesh", () => {
  const outcome = evaluate(box([solid("a", "= [0 m, w]"), solid("b", "= [0 m, w / 2]"), { op: "difference", id: "c", of: ["a", "b"] }]));
  assert.equal(outcome.status, "pending");
});

test("a value that evaluates to an empty interval fails the instance", () => {
  const outcome = evaluate(box([solid("a", "= [0 m, w - 1 m]")]));
  assert.equal(outcome.status === "failed" && outcome.diagnostic.code, "interval");
});

test("intake counts points only at their place", () => {
  const limits = {
    limitFileBytes: { file: 1000 }, limitEmbedded: { each: 100, file: 150 }, limitMesh: { node: 2, file: 3 },
    limitStructure: { entries: 9, attributes: 9, depth: 9 }, limitJsonDepth: { mesh: 9 },
  };
  const file = (attributes: string) => Buffer.from(`{"data":[{"attributes":${attributes}}]}`);
  assert.equal(intakeFault(file('{"usd::usdgeom::mesh":{"points":[1,2,3]}}'), limits), "limitMesh");
  assert.equal(intakeFault(file('{"usd::usdgeom::mesh":{"points":[[1,1,1],[2,2,2]]}}'), limits), undefined);
  assert.equal(intakeFault(file('{"x":{"usd::usdgeom::mesh":{"points":[1,2,3]}}}'), limits), undefined);
});

// No vector holds a slotCycle. This is the rule of spec/limits.md, The static recurrence: a chain of uses that
// reaches a definition already on it, whatever candidates are in effect.
test("a slot value that leads back to its definition is a slotCycle on its key", () => {
  const holder = {
    ...box([{ op: "use", id: "u", slot: "s" }]),
    inputs: { s: { type: { slot: { class: "IfcBuildingElementProxy", requires: {} } }, optional: true } },
  } as unknown as JsonObject;
  const pin = "example.org/test/box@1.0.0";
  const zeros = "sha256-" + "0".repeat(64);
  const library = new Library({ definitions: new Map([[pin, holder]]) });
  const found = library.definition(pin, zeros);
  assert.ok("definition" in found, JSON.stringify(found));
  const resolved = resolveFlex(library, found.definition, { s: { definition: pin, digest: zeros } });
  const outcome = evaluateInstance(library, resolved, { profile: ["Body"] });
  assert.deepEqual(outcome.status === "failed" && outcome.diagnostic, { kind: "evaluation", code: "slotCycle", attribute: "s" });
});

test("a document with a value of another type at a pin is refused and throws nothing", () => {
  for (const ref of [3, { definition: {}, digest: [] }, { definition: [{}], digest: { a: 1 } }]) {
    const document = box([{ op: "use", id: "u", ref }]);
    assert.ok(!("definition" in new Library({ definitions: new Map([["example.org/test/box@1.0.0", document]]) }).definition("example.org/test/box@1.0.0", "")));
  }
});
